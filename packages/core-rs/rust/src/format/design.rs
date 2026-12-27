// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! Design layer (format/design.ts): ties the container payload to the part list. Everything that is not understood
//! (the type-specific fields before and after the parts) is kept as raw bytes, so unedited data round-trips byte-exact.

use crate::boundary::{self, Bound};
use crate::format::binary::{is_cut_short, Bytes, QStr, Reader, Writer};
use crate::format::container::{expected_len, pack_file_cut, pack_file_kept, unpack_file_with, FileVersion, KeptChunks};
use crate::companion::DesignState;
use crate::geometry::obstruction::ModelParts;
use crate::geometry::recent::Keyed;
use crate::geometry::volume::HullVolumeParts;
use crate::format::errors::{room, SohError};
use crate::format::geometry::FaceListMode;
use crate::format::header::{read_header, state_of, version_of, write_header, Header};
use crate::format::parts::{part_room, read_parts, write_parts, PartId, PartList};
use crate::format::payload_v2::v2_payload;
use crate::format::props::{read_bd_tail, read_checklist, read_sc_tail, skip_sc_modules, MAX_BD_VERSION, MAX_SC_VERSION, SC_VERSION_0};
use crate::rev::Rev;
use std::ops::Range;
use std::sync::{Arc, OnceLock};

/// A design: always passed as `Arc<Design>` and never changed; an edit makes another.
pub struct Design {
    pub rev: Rev,
    pub head: Arc<DesignHead>,
    pub parts: PartList,
    pub memo: OnceLock<Box<DesignMemo>>,
}

impl Design {
    /// The same design, by its number and all it holds, without the answers kept on it and on its list of parts. Those kept
    /// on a part stay.
    pub(crate) fn bare(&self) -> Arc<Design> {
        Arc::new(Design { rev: self.rev, head: self.head.clone(), parts: self.parts.bare(), memo: OnceLock::new() })
    }

    /// Whether it or its list of parts keeps any answer.
    pub(crate) fn is_warm(&self) -> bool {
        self.memo.get().is_some() || self.parts.is_warm()
    }
}

/// Answers kept on a design. Each unit adds its own.
#[derive(Default)]
pub struct DesignMemo {
    /// Unit 2A: what is solid, by the doors' and gear's state (geometry/obstruction.rs), and the hull volume.
    pub obstruction: Keyed<DesignState, Arc<ModelParts>, 8>,
    pub hull_volume: OnceLock<HullVolumeParts>,
    /// 3A-1: the compressed-size figures made (checks/blueprint_v2.rs).
    pub sizes: crate::checks::blueprint_v2::SizesMade,
    /// 3A-1: the ship reports made, by the quality asked for (checks/report.rs).
    pub reports: crate::checks::report::ReportsMade,
    /// 4C-6: the finalize pass's quick check and volume search (build/finalize.rs).
    pub finalize: crate::build::finalize::FinalizeKept,
    /// 5B-2: the palette as textures, by where the bundled ones were read from (render/face_colours.rs).
    pub slot_textures: Keyed<(String, String), Arc<crate::render::sampler::SlotTextures>, 1>,
    /// 5A-6: the sheets committed last (texture/paint/commit.rs).
    pub committed: crate::texture::paint::commit::CommittedHeld,
    /// 5B-1: the scenes made last (render/scene.rs).
    pub(crate) scenes: crate::render::scene::ScenesMade,
}

/// Everything of a design but its parts.
#[derive(Clone)]
pub struct DesignHead {
    pub design_type: DesignType,
    /// Spacecraft (version byte >> 4) or building (version byte) type version.
    pub type_version: u8,
    pub id: u32,
    pub arch_id: u32,
    pub name: Option<QStr>,
    pub arch_name: Option<QStr>,
    pub header: Arc<Header>,
    /// Type-specific fields before the part list.
    pub pre: Bytes,
    /// Type-specific fields after the part list.
    pub tail: Bytes,
}

impl DesignHead {
    /// Whether each field is the very one of `o`: two heads may hold the same fields.
    pub fn same_fields(&self, o: &DesignHead) -> bool {
        (self.design_type, self.type_version, self.id, self.arch_id) == (o.design_type, o.type_version, o.id, o.arch_id)
            && (&self.name, &self.arch_name) == (&o.name, &o.arch_name)
            && Arc::ptr_eq(&self.header, &o.header)
            && Arc::ptr_eq(&self.pre, &o.pre)
            && Arc::ptr_eq(&self.tail, &o.tail)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DesignType {
    Spacecraft = 1,
    Building = 2,
}

impl DesignType {
    pub fn name(self) -> &'static str {
        match self {
            DesignType::Spacecraft => "spacecraft",
            DesignType::Building => "building",
        }
    }
}

impl Design {
    /// A new design of these.
    pub fn made(head: DesignHead, parts: PartList) -> Arc<Design> {
        Arc::new(Design { rev: Rev::mint(), head: Arc::new(head), parts, memo: OnceLock::new() })
    }
}

/// The header's version and its state (header.rs `version_of` and `state_of`).
pub fn design_version(d: &Design) -> u8 {
    version_of(d.head.header.ver_state)
}
pub fn design_state(d: &Design) -> u8 {
    state_of(d.head.header.ver_state)
}

/// Walks the type-specific fields after the part list without keeping them, so a file cut short inside them fails
/// instead of silently losing data. Bytes past the last known field are left in `tail`. Versions above the known maximum
/// are not walked.
fn skip_tail(r: &mut Reader, design_type: DesignType, v: u8) -> Result<(), SohError> {
    match design_type {
        DesignType::Spacecraft if v <= MAX_SC_VERSION => read_sc_tail(r, v).map(|_| ()),
        DesignType::Building if v <= MAX_BD_VERSION => read_bd_tail(r, v).map(|_| ()),
        _ => Ok(()),
    }
}

/// What a design may take in memory: this many times its payload, and SPARE. The full-size designs take 1.0 to 1.14
/// times theirs. Only millions of empty meshes or attribute blocks reach four, which no design has: they are refused.
const MOST_TIMES: usize = 4;
const SPARE: usize = 64 << 20;

pub fn decode_design(payload: &[u8]) -> Result<Arc<Design>, SohError> {
    let _bound = Bound::new(payload.len().saturating_mul(MOST_TIMES).saturating_add(SPARE));
    // What isn't geometry is copied as it is, so with this much room the copies can't fail; each face list and each part
    // asks for what it takes beyond its bytes.
    room(payload.len(), 0)?;
    let mut r = Reader::new(payload);
    let design_type = match r.u8()? {
        1 => DesignType::Spacecraft,
        2 => DesignType::Building,
        // Out of scope for good: the game's item designer was never finished and likely never will be.
        3 => return Err(SohError::new("item designs are not supported: the game's item designer was never finished")),
        t => return Err(SohError::new(format!("unknown design type {t}: only spacecraft (1) and building (2) designs can be read"))),
    };
    let id = r.u32()?;
    let name = r.qstring()?;
    let arch_id = r.u32()?;
    let arch_name = r.qstring()?;
    let header = Arc::new(read_header(&mut r)?);

    let pre_start = r.pos;
    // The fields before the part list: AuScDesign::operator<< (OpenShoresMain@063e763
    // src/lib/data/designs/auscdesign.cpp:782-906) and AuBdDesign's (OpenShoresMain@063e763
    // src/lib/data/designs/aubddesign.cpp:746-758). From spacecraft version 7 and building version 6 a checklist comes
    // first, which the game skips (AuDesign::SkipStarshipChecklist, OpenShoresMain@063e763
    // src/lib/data/designs/audesign.cpp:264-278). Type versions above the newest known are accepted and their tail kept
    // opaque, but this walk assumes they keep that layout.
    let version_byte = r.u8()?;
    let type_version = match design_type {
        DesignType::Spacecraft => {
            // The version is the high nibble. Version 0 kept a different field order, which no known file has.
            let v = version_byte >> 4;
            if v == 0 {
                return Err(SohError::new(SC_VERSION_0));
            }
            if v >= 7 {
                read_checklist(&mut r)?;
            }
            r.u32()?; // m_HullVolume
            if v >= 6 {
                r.u8()?; // m_LandingOrient
            }
            skip_sc_modules(&mut r)?;
            v
        }
        DesignType::Building => {
            if version_byte >= 6 {
                read_checklist(&mut r)?;
            }
            r.u32()?; // m_HullVolume
            r.skip(9)?; // m_Modules (AuBdModules): a version byte and four u16 module ids
            version_byte
        }
    };
    let pre = r.since(pre_start).into();
    let parts = PartList::new(read_parts(&mut r)?.into());
    let tail_start = r.pos;
    skip_tail(&mut r, design_type, type_version)?;
    let tail = payload[tail_start..].into();
    Ok(Design::made(DesignHead { design_type, type_version, id, arch_id, name, arch_name, header, pre, tail }, parts))
}

/// The design's payload, AuDesign::Pack (OpenShoresMain@063e763 src/lib/data/designs/audesign.cpp:459-467). In mode V2,
/// every face list, a state part's included, in the blueprint v2 layout, as the game packs a design inside
/// AuScFaceListV2::Scope(1) for its size check (OpenShoresMain@063e763 src/lib/data/designs/aubpv2.cpp:424-428); refused
/// where the game's encoder refuses a face list.
pub fn encode_design(d: &Design, face_lists: FaceListMode) -> Result<Vec<u8>, SohError> {
    let old = encode_design_with_parts(d)?;
    match face_lists {
        FaceListMode::Old => Ok(old.payload),
        FaceListMode::V2 => v2_payload(&old, &d.parts),
    }
}

/// A design's payload, and where its parts are in it.
pub struct Encoded {
    pub payload: Vec<u8>,
    /// Each part's bytes, in the list's order: from its type byte to its end (its id is left out).
    pub parts: Vec<Range<usize>>,
    /// Where the part list's u16 count is.
    pub parts_at: usize,
}

/// encode_design, plus each part's place in the payload.
pub fn encode_design_with_parts(d: &Design) -> Result<Encoded, SohError> {
    let h = &d.head;
    let mut w = Writer::new();
    w.u8(h.design_type as u8);
    w.u32(h.id);
    w.qstring(h.name.as_deref());
    w.u32(h.arch_id);
    w.qstring(h.arch_name.as_deref());
    write_header(&mut w, &h.header);
    w.raw(&h.pre);
    let parts_at = w.len();
    // Room for all of it at once: a payload grown by doubling would be copied again and again, and held twice.
    let rest = 2 + d.parts.iter().map(|p| part_room(p)).sum::<usize>() + h.tail.len();
    room(parts_at + rest, 0)?;
    w.buf.reserve_exact(rest);
    let mut parts = Vec::with_capacity(d.parts.len());
    write_parts(&mut w, &d.parts, |_, at| parts.push(at))?;
    w.raw(&h.tail);
    Ok(Encoded { payload: w.buf, parts, parts_at })
}

pub fn load_soh(blob: &[u8]) -> Result<Arc<Design>, SohError> {
    // The payload, and columns of about the same size; for a large one, first the start of it.
    boundary::reserve(expected_len(blob).saturating_mul(21) / 10);
    let (payload, _) = unpack_file_with(blob, &design_start)?;
    boundary::reserve(payload.len() / 10 * 11);
    decode_design(&payload)
}

/// Refuses the start of a payload that no more bytes can make a design's.
fn design_start(start: &[u8]) -> Result<(), SohError> {
    match decode_design(start) {
        Err(e) if !is_cut_short(&e) => Err(e),
        _ => Ok(()),
    }
}

pub fn save_soh(d: &Design, version: FileVersion) -> Result<Vec<u8>, SohError> {
    let e = encode_design_with_parts(d)?;
    // The chunks and the file made of them, then the file's copies on its way out. No file is longer than its payload by
    // more than a few bytes a chunk, and nearly all are a tenth of it: so far from memory's end one payload is reserved.
    room(e.payload.len(), e.payload.len().saturating_mul(2))?;
    Ok(pack_file_cut(&e.payload, &chunk_cuts(&d.parts, &e), version))
}

/// `save_soh`, the same bytes, for a document saved again and again: the chunks an edit left alone are taken from `kept`,
/// which goes when memory is short.
pub fn save_soh_kept(d: &Design, version: FileVersion, kept: &mut KeptChunks) -> Result<Vec<u8>, SohError> {
    let e = encode_design_with_parts(d)?;
    let fits = || room(e.payload.len(), e.payload.len().saturating_mul(2));
    if fits().is_err() {
        kept.clear();
        fits()?;
    }
    Ok(pack_file_kept(&e.payload, &chunk_cuts(&d.parts, &e), version, kept))
}

// ------------------------------------------------------------------ where a payload is cut

/// About how long a compressed chunk's content is.
const CHUNK: usize = 1 << 20;
/// A header is a chunk of its own from here on (it is mostly images, which an edit of a part leaves alone).
const HEAD_CHUNK: usize = CHUNK / 4;

/// Whether a payload is cut after this part. The part's id and length alone say so, so a part that is moved, painted,
/// added or deleted moves no other cut: it is a throw of a die, made of the id, that a part of n bytes wins with a chance
/// of n in CHUNK. So chunks are a CHUNK long on average, and always end after a part longer than that.
fn cut_after(id: PartId, len: usize) -> bool {
    // A 32-bit mix of the id (the finalizer of MurmurHash3): neighboring ids fall far apart.
    let mut h = u32::from(id.0).wrapping_add(0x9e37_79b9);
    h = (h ^ h >> 16).wrapping_mul(0x85eb_ca6b);
    h = (h ^ h >> 13).wrapping_mul(0xc2b2_ae35);
    h ^= h >> 16;
    (u64::from(h) * CHUNK as u64) >> 32 < len as u64
}

/// Where `save_soh` cuts a payload: after its header when that is long, and after parts by `cut_after`. A part longer
/// than a CHUNK is cut inside too, every CHUNK bytes from its start while more than one is left.
pub fn chunk_cuts(parts: &PartList, e: &Encoded) -> Vec<usize> {
    let mut cuts = Vec::new();
    if e.parts_at >= HEAD_CHUNK {
        cuts.push(e.parts_at);
    }
    for (p, at) in parts.iter().zip(&e.parts) {
        cuts.extend((at.start..at.end.saturating_sub(CHUNK)).step_by(CHUNK).skip(1));
        if cut_after(p.id, at.len()) {
            cuts.push(at.end);
        }
    }
    cuts
}

/// A part among others: for tests.
#[cfg(test)]
pub(crate) fn replaced(d: &Design, i: u32, p: crate::format::parts::Part) -> Arc<Design> {
    Design::made((*d.head).clone(), d.parts.with_replaced(&[(i, Arc::new(p))]))
}

#[cfg(any(test, feature = "test-support"))]
pub(crate) mod tests {
    use super::*;
    #[cfg(test)]
    use crate::format::container::{pack_file, unpack_file};
    use crate::format::header::tests::header;
    use crate::format::parts::{tests::part, Part};

    fn said<T>(r: Result<T, SohError>) -> String {
        r.err().map_or("it read".to_owned(), |e| e.message)
    }
    /// A checklist of one entry.
    fn checklist(w: &mut Writer) {
        w.u8(1);
        w.u32(1);
        w.raw(&[2, 3]);
        w.qstring(Some(&[1]));
        w.qstring(None);
        w.qstring(Some(&[2, 3]));
    }
    /// A design's payload at this type version, with a new or an old module layout, two parts, and one byte of every
    /// value 9 in its tail fields' places.
    pub(crate) fn payload(ty: u8, v: u8, old_modules: bool) -> Vec<u8> {
        let mut w = Writer::new();
        w.u8(ty);
        w.u32(77);
        w.qstring(Some(&[0x52, 0xd800]));
        w.u32(6);
        w.qstring(None);
        w.raw(&header(if v.is_multiple_of(2) { 0x40 } else { 0x53 }, [1, 1]));
        w.u8(if ty == 1 { v << 4 } else { v });
        if v >= if ty == 1 { 7 } else { 6 } {
            checklist(&mut w);
        }
        w.u32(1000);
        if ty == 1 {
            if v >= 6 {
                w.u8(1);
            }
            let modules: &[u16] = if old_modules { &[1, 4, 5, 77, 0, 1, 2, 3, 0, 4, 5, 6, 2, 1, 1, 2, 2, 0] } else { &[0xc0ea, 237, 351, 235, 239, 352] };
            modules.iter().for_each(|&m| w.u16(m));
        } else {
            w.raw(&[0, 2, 125, 0, 0, 0, 0, 0, 0]);
        }
        w.u16(2);
        for (id, ty, fields) in [(5, 1, &[][..]), (2, 73, &[0; 50][..])] {
            w.u16(id);
            w.u8(ty);
            w.raw(&part(ty, 0x11, fields));
        }
        tail(&mut w, ty, v);
        w.buf
    }
    fn tail(w: &mut Writer, ty: u8, v: u8) {
        let bays = |w: &mut Writer| {
            w.u16(2);
            for id in [5, 2] {
                w.u16(id);
                w.u32(100);
            }
        };
        let words = |w: &mut Writer, n: usize| (0..n).for_each(|k| w.u32(9 + k as u32));
        if ty == 1 {
            w.raw(&[4, 1, 1, 9][usize::from(v < 3)..]);
            words(w, usize::from(v >= 2));
            bays(w);
            words(w, 2);
            bays(w);
            words(w, 7 + usize::from(v >= 5));
        } else {
            w.u8(3);
            match v {
                0..=2 => {}
                3 | 4 => w.u8(8),
                _ => w.raw(&[2, 8, 11]),
            }
            words(w, 3);
            bays(w);
            words(w, 1 + usize::from(v < 2) + 11 + usize::from(v >= 4) + 1);
        }
    }

    #[test]
    fn every_type_version_reads_and_writes_back_byte_for_byte() {
        for (ty, versions) in [(1, 1..=7), (2, 0..=6)] {
            for v in versions {
                for old_modules in [false, true] {
                    let b = payload(ty, v, old_modules);
                    let d = decode_design(&b).unwrap_or_else(|e| panic!("type {ty} version {v}: {}", e.message));
                    assert_eq!((d.head.design_type as u8, d.head.type_version, d.head.id, d.parts.len()), (ty, v, 77, 2));
                    assert_eq!(encode_design(&d, FaceListMode::Old), Ok(b.clone()));
                    // Cut anywhere, it is refused; with bytes after it, they are kept.
                    for n in 0..b.len() {
                        assert!(decode_design(&b[..n]).is_err(), "type {ty} version {v} cut at {n}");
                    }
                    let more = [&b[..], &[1, 2, 3]].concat();
                    assert_eq!(decode_design(&more).and_then(|d| encode_design(&d, FaceListMode::Old)), Ok(more));
                }
            }
        }
    }

    #[test]
    fn a_newer_type_version_keeps_its_tail_as_it_is() {
        for (ty, v) in [(1, 8), (1, 15), (2, 7), (2, 255)] {
            let b = payload(ty, v, false);
            let short = &b[..b.len() - 5];
            assert_eq!(decode_design(short).and_then(|d| encode_design(&d, FaceListMode::Old)), Ok(short.to_vec()));
        }
    }

    #[test]
    fn what_is_no_such_design_is_refused_in_words() {
        let b = payload(1, 6, false);
        let first = |x: u8| said(decode_design(&[&[x], &b[1..]].concat()));
        assert_eq!(first(3), "item designs are not supported: the game's item designer was never finished");
        assert_eq!(first(9), "unknown design type 9: only spacecraft (1) and building (2) designs can be read");
        assert_eq!(said(decode_design(&[])), "the data ends early, at offset 0");
        assert_eq!(said(decode_design(&payload(1, 0, false))), SC_VERSION_0);
    }

    #[test]
    fn the_start_of_a_payload_is_refused_only_when_nothing_after_it_could_help() {
        let b = payload(1, 6, false);
        for n in 0..=b.len() {
            assert_eq!(design_start(&b[..n]), Ok(()), "{n} bytes");
        }
        assert_eq!(said(design_start(&[0; 40])), "unknown design type 0: only spacecraft (1) and building (2) designs can be read");
        // An unknown part type, far in.
        let mut bad = b.clone();
        let at = encode_design_with_parts(&decode_design(&b).unwrap()).unwrap().parts[1].start;
        bad[at] = 200;
        assert_eq!(design_start(&bad[..at]), Ok(()));
        assert!(said(design_start(&bad[..at + 1])).contains("has type 200"));
    }

    #[test]
    fn a_file_saves_and_loads_in_both_versions() {
        let b = payload(1, 6, false);
        for version in [FileVersion::Plain, FileVersion::Compressed] {
            let d = load_soh(&pack_file(&b, version)).unwrap();
            let f = save_soh(&d, version).unwrap();
            assert_eq!(unpack_file(&f), Ok((b.clone(), version)));
        }
        let d = decode_design(&b).unwrap();
        assert_eq!((design_version(&d), design_state(&d)), (4, 0));
    }

    fn encoded(lens: &[(u16, usize)]) -> (PartList, Encoded) {
        let template = decode_design(&payload(1, 6, false)).unwrap();
        let one = template.parts.get(1).unwrap();
        let mut at = 1002;
        let (mut parts, mut items) = (vec![], vec![]);
        for &(id, len) in lens {
            at += 2;
            parts.push(at..at + len);
            at += len;
            items.push(Arc::new(Part { rev: Rev::mint(), id: PartId(id), ty: 73, stored_ty: None, read_version: None, header: one.header.clone(), body: crate::format::parts::PartBody::Path([].into()), memo: OnceLock::new() }));
        }
        (PartList::new(items.into()), Encoded { payload: vec![], parts, parts_at: 1000 })
    }

    /// The parts a cut comes after, by id.
    fn cut_ids(lens: &[(u16, usize)]) -> Vec<u16> {
        let (list, e) = encoded(lens);
        let cuts = chunk_cuts(&list, &e);
        assert!(cuts.is_sorted());
        lens.iter().zip(&e.parts).filter(|(_, at)| cuts.contains(&at.end)).map(|((id, _), _)| *id).collect()
    }

    #[test]
    fn adding_or_deleting_a_part_moves_no_other_cut() {
        let lens: Vec<(u16, usize)> = (1..=2000).map(|id| (id, 2000 + (id as usize * 7919) % 30_000)).collect();
        let cuts = cut_ids(&lens);
        // 34 MB: about one a megabyte.
        assert!((20..55).contains(&cuts.len()), "{} cuts", cuts.len());
        for gone in [1, 500, cuts[3], 2000] {
            let without: Vec<_> = lens.iter().copied().filter(|(id, _)| *id != gone).collect();
            assert!(cut_ids(&without).into_iter().eq(cuts.iter().copied().filter(|id| *id != gone)), "without {gone}");
        }
    }

    #[test]
    fn a_long_part_and_a_long_header_are_cut_on_their_own() {
        let (list, e) = encoded(&[(1, 10), (2, 5 * CHUNK / 2), (3, 10), (4, CHUNK)]);
        let at = e.parts[1].start;
        let cuts = chunk_cuts(&list, &e);
        assert!(cuts.contains(&(at + CHUNK)) && !cuts.contains(&(at + 2 * CHUNK)) && cuts.contains(&(at + 5 * CHUNK / 2)));
        assert!(cuts.contains(&e.parts[3].end) && !cuts.contains(&(e.parts[3].start + CHUNK / 2)));
        assert!(!cuts.contains(&1000));
        assert_eq!(chunk_cuts(&PartList::new([].into()), &Encoded { payload: vec![], parts: vec![], parts_at: HEAD_CHUNK }), [HEAD_CHUNK]);
    }

    #[test]
    fn a_design_of_no_part_and_of_one_part_is_saved_whole() {
        let d = decode_design(&payload(1, 6, false)).unwrap();
        for n in [0, 1] {
            let parts: Vec<_> = d.parts.iter().take(n).cloned().collect();
            let d = Design::made((*d.head).clone(), PartList::new(parts.into()));
            let b = encode_design(&d, FaceListMode::Old).unwrap();
            assert_eq!(unpack_file(&save_soh(&d, FileVersion::Compressed).unwrap()), Ok((b, FileVersion::Compressed)));
        }
    }
}
