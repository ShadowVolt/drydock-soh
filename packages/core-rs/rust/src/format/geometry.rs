// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! Faces, corners and face attributes, as aumath/auscface.cpp streams them (format/geometry.ts), read into and written
//! from a `Mesh`. Attribute blocks and corner trailers are kept as the file's bytes, so unedited data round-trips.
//!
//! Where geometry.ts reads and writes one face at a time, a whole face list goes at once here: `read_face_list` and
//! `write_face_list` for readFaceList and writeFaceList, `read_quad` and `write_quad` for readFace and writeFace of a
//! screen's one quad. What checkFace refuses a Mesh can't hold. The mapping hints (faceHint and the others) are the
//! mesh's `hints` column; guardSharedTrailer has nothing to guard, as a column is never written in place.
//!
//! **Reading is in two passes** over a list's bytes. The first counts its triangles and faces by the lengths alone, so
//! the second writes each column once, where it stays. The count takes no stated number on trust: it counts what has
//! its bytes there, and refuses nothing. So a damaged count of four billion reserves nothing, and the second pass gives
//! the refusal. Between the two, `Counted::room` refuses a list whose columns there is no memory for.

use crate::format::binary::{u32_at, QColor, Reader, Writer};
use crate::format::errors::{room, SohError};
use crate::format::face_list_v2::face_list_v2;
use crate::mesh::{Mesh, MeshBuilder, Uvs, V3};
use crate::vec3::each;
use std::sync::Arc;

/// The bytes of an AuSegment.
pub const EDGE_SIZE: usize = 48;
/// AuPointTexN: a position (three doubles), texture coordinates (two floats) and a normal (three doubles).
pub const POINT_SIZE: usize = 56;

/// What each bit of a block's has-what byte adds to it, bit 0 first.
type Fields = [u8; 8];
/// AuScFace::operator<< (OpenShoresMain@063e763 src/lib/math/auscface.cpp:1204-1250): m_ColorTheme (u8), m_TexIndex
/// (u8), m_Opacity (f32), m_Paint (QColor), m_Reflectivity, m_SelfIllumination and m_Shine (f32 each), m_Effect (u8).
const ATTR_FIELDS: Fields = [1, 1, 4, 11, 4, 4, 4, 1];
/// AuScPoint (OpenShoresMain@063e763 src/lib/math/auscface.h:506-533): m_EffTx and m_EffTy (f32 each), m_EffInt (f32),
/// m_Glow (QColor). The other bits add nothing.
const TRAILER_FIELDS: Fields = [0, 8, 4, 0, 11, 0, 0, 0];

/// A block's whole length by its has-what byte.
const fn lengths(fields: Fields) -> [u8; 256] {
    let mut out = [1; 256];
    let mut has = 0;
    while has < 256 {
        let mut bit = 0;
        while bit < 8 {
            if has >> bit & 1 != 0 {
                out[has] += fields[bit];
            }
            bit += 1;
        }
        has += 1;
    }
    out
}
pub const ATTR_LEN: [u8; 256] = lengths(ATTR_FIELDS);
pub const TRAILER_LEN: [u8; 256] = lengths(TRAILER_FIELDS);

/// A block from its has-what byte on. One that runs past the end is refused at the field that does.
#[inline(always)]
fn read_block<'a>(r: &mut Reader<'a>, len: &[u8; 256], fields: &Fields) -> Result<&'a [u8], SohError> {
    if let Some(b) = r.data.get(r.pos..) {
        if let Some(b) = b.first().and_then(|&has| b.get(..len[has as usize] as usize)) {
            r.pos += b.len();
            return Ok(b);
        }
    }
    cut_block(r, fields)
}

#[cold]
fn cut_block<'a>(r: &mut Reader<'a>, fields: &Fields) -> Result<&'a [u8], SohError> {
    let start = r.pos;
    let has = r.u8()?;
    for (bit, &n) in fields.iter().enumerate() {
        if has >> bit & 1 != 0 {
            r.skip(n as usize)?;
        }
    }
    Ok(r.since(start))
}

/// Two numbers' bytes turned round at a time: wasm has no instruction for one, and one shuffle for both.
#[cfg(target_arch = "wasm32")]
#[inline(always)]
fn swap2(a: u64, b: u64) -> [u64; 2] {
    use core::arch::wasm32::{i8x16_shuffle, u64x2, u64x2_extract_lane};
    let v = u64x2(a, b);
    let r = i8x16_shuffle::<7, 6, 5, 4, 3, 2, 1, 0, 15, 14, 13, 12, 11, 10, 9, 8>(v, v);
    [u64x2_extract_lane::<0>(r), u64x2_extract_lane::<1>(r)]
}
#[cfg(not(target_arch = "wasm32"))]
#[inline(always)]
fn swap2(a: u64, b: u64) -> [u64; 2] {
    [a.swap_bytes(), b.swap_bytes()]
}

/// The seven words of a corner, turned round.
#[inline(always)]
fn swap7(w: [u64; 7]) -> [u64; 7] {
    let ([a, b], [c, d], [e, f], [g, _]) = (swap2(w[0], w[1]), swap2(w[2], w[3]), swap2(w[4], w[5]), swap2(w[6], 0));
    [a, b, c, d, e, f, g]
}

/// A corner's position, UV and normal from its bytes, every bit kept.
#[inline(always)]
fn corner_of(b: &[u8; POINT_SIZE]) -> (V3, [f32; 2], V3) {
    let (words, _) = b.as_chunks::<8>();
    let w = swap7(std::array::from_fn(|k| u64::from_le_bytes(words[k])));
    let f = f64::from_bits;
    ([f(w[0]), f(w[1]), f(w[2])], [f32::from_bits((w[3] >> 32) as u32), f32::from_bits(w[3] as u32)], [f(w[4]), f(w[5]), f(w[6])])
}

#[inline(always)]
fn bytes_of(p: &V3, uv: [f32; 2], n: &V3) -> [u64; 7] {
    let uv = u64::from(uv[0].to_bits()) << 32 | u64::from(uv[1].to_bits());
    swap7([p[0].to_bits(), p[1].to_bits(), p[2].to_bits(), uv, n[0].to_bits(), n[1].to_bits(), n[2].to_bits()])
}

/// The words in memory order at the start of `b`. By their places: a zip with an array asks for its length by a call that isn't
/// inlined across codegen units, at every corner.
#[inline(always)]
fn put_words(b: &mut [u8], w: &[u64; 7]) {
    for (k, o) in b.as_chunks_mut::<8>().0.iter_mut().enumerate() {
        *o = w[k].to_le_bytes();
    }
}

#[inline(always)]
fn read_corner(r: &mut Reader, b: &mut MeshBuilder) -> Result<(), SohError> {
    let Some(head) = r.data.get(r.pos..).and_then(|d| d.first_chunk::<POINT_SIZE>()) else { return cut_corner(r) };
    let (pos, uv, nrm) = corner_of(head);
    r.pos += POINT_SIZE;
    let trailer = read_block(r, &TRAILER_LEN, &TRAILER_FIELDS)?;
    b.corner_read(pos, nrm, uv, trailer);
    Ok(())
}

/// The refusal of a corner whose fixed part runs past the end: at the number that does.
#[cold]
fn cut_corner(r: &mut Reader) -> Result<(), SohError> {
    r.point()?;
    r.f32()?;
    r.f32()?;
    r.point()?;
    Ok(())
}

/// What the first pass finds of a face list.
#[derive(Default)]
struct Counted {
    tris: usize,
    faces: usize,
    /// The bytes of its polygons' edges.
    edges: usize,
    /// Its attribute blocks longer than the lone byte 0, and their bytes.
    blocks: usize,
    block_bytes: usize,
    /// Whether a corner has a trailer other than the lone byte 0.
    trailers: bool,
    /// Where it ends, or the data does.
    end: usize,
}

impl Counted {
    /// Refuses a list at `start` whose mesh, and then the rest of the payload, there is no room for. The figures are the
    /// most a `MeshBuilder` holds at once: three times a column that grows by doubling, where the old and the new are
    /// both there while it moves.
    fn room(&self, r: &Reader) -> Result<(), SohError> {
        let corners = self.tris * 3;
        // The mesh's own small blocks, the corners' columns, and a face's kind, start, block number and edges' start.
        let mut n = 512 + corners * size_of::<(V3, V3, [f32; 2])>() + self.faces * 24 + self.edges * 3;
        if self.trailers {
            let most = (self.end - r.pos).saturating_sub(corners * POINT_SIZE + self.edges + self.block_bytes);
            n += most * 3 + corners * 12;
        }
        // Where every face has a block of its own, each is in a table by content too: its slot and its copy there.
        room(n, self.blocks * 90 + self.block_bytes * 4 + (r.data.len() - self.end))
    }
}

/// How many triangles and faces the list at `p` really has, by its lengths alone (see the top of the file).
fn count(b: &[u8], p: usize, quad: bool) -> Counted {
    let mut c = Counted::default();
    c.end = walk(b, p, quad, &mut c).min(b.len());
    c
}

/// Counts a list's faces, and gives where it got to.
fn walk(b: &[u8], mut p: usize, quad: bool, c: &mut Counted) -> usize {
    let stated = if quad {
        1
    } else {
        let Some(n) = u32_at(b, p) else { return p };
        p += 4;
        n
    };
    for _ in 0..stated {
        let kind = if quad {
            2
        } else {
            let Some(&k) = b.get(p) else { break };
            p += 1;
            k
        };
        let Some(&has) = b.get(p) else { break };
        if has != 0 {
            c.blocks += 1;
            c.block_bytes += ATTR_LEN[has as usize] as usize;
        }
        p += ATTR_LEN[has as usize] as usize;
        let of_face = match kind {
            1 | 2 => u32::from(kind),
            3 => {
                let Some(edges) = u32_at(b, p) else { break };
                let edges = (edges as usize).saturating_mul(EDGE_SIZE);
                p = p.saturating_add(4).saturating_add(edges);
                let Some(n) = u32_at(b, p) else { break };
                c.edges += edges;
                p += 4;
                n
            }
            _ => break,
        };
        for _ in 0..of_face {
            for _ in 0..3 {
                let Some(&has) = b.get(p + POINT_SIZE) else { return p };
                p += POINT_SIZE + TRAILER_LEN[has as usize] as usize;
                c.trailers |= has != 0;
            }
            c.tris += 1;
        }
        c.faces += 1;
    }
    p
}

/// AuScFaceList::operator<< (OpenShoresMain@063e763 src/lib/math/auscface.cpp:4257-4279): a u32 count, then each face's
/// type byte and body. AuScFaceTri (OpenShoresMain@063e763 src/lib/math/auscface.cpp:2289) holds one triangle,
/// AuScFaceQuad (OpenShoresMain@063e763 src/lib/math/auscface.cpp:2859) two, and AuScFacePolygon (OpenShoresMain@063e763
/// src/lib/math/auscface.cpp:3596) its edges and then its triangles, each a u32-counted list.
pub fn read_face_list(r: &mut Reader) -> Result<Arc<Mesh>, SohError> {
    let c = count(r.data, r.pos, false);
    c.room(r)?;
    let stated = r.u32()?;
    let mut b = MeshBuilder::new(c.tris, c.faces);
    for _ in 0..stated {
        let kind = r.u8()?;
        read_face(r, kind, &mut b)?;
    }
    Ok(b.finish(None))
}

/// A screen's face: one quad, with no count and no type byte.
pub fn read_quad(r: &mut Reader) -> Result<Arc<Mesh>, SohError> {
    let c = count(r.data, r.pos, true);
    c.room(r)?;
    let mut b = MeshBuilder::new(c.tris, c.faces);
    read_face(r, 2, &mut b)?;
    Ok(b.finish(None))
}

/// A face's body; the type byte has already been read.
#[inline]
fn read_face(r: &mut Reader, kind: u8, b: &mut MeshBuilder) -> Result<(), SohError> {
    if !(1..=3).contains(&kind) {
        return Err(SohError::new(format!("invalid face type {kind} at offset {}", r.pos)));
    }
    let attr = read_block(r, &ATTR_LEN, &ATTR_FIELDS)?;
    if kind != 3 {
        for _ in 0..u32::from(kind) * 3 {
            read_corner(r, b)?;
        }
        b.face(kind, attr, &[], None);
        return Ok(());
    }
    let n = r.u32()? as usize;
    // All of them at once when they are there; else up to the one that isn't.
    let edges = match r.data[r.pos..].get(..n.saturating_mul(EDGE_SIZE)) {
        Some(e) => r.bytes(e.len())?,
        None => loop {
            r.bytes(EDGE_SIZE)?;
        },
    };
    let tris = r.u32()?;
    for _ in 0..tris {
        for _ in 0..3 {
            read_corner(r, b)?;
        }
    }
    b.face(kind, attr, edges.as_chunks::<EDGE_SIZE>().0, None);
    Ok(())
}

/// How a face list is written: `Old`, the file's own layout; `V2`, the blueprint v2 block the game writes while it packs
/// a design for its size check (AuScFaceListV2::Write, OpenShoresMain@063e763 src/lib/math/auscfacelistv2.cpp:523-535).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FaceListMode {
    Old,
    V2,
}

/// The bytes `write_face_list` writes in the file's own layout, or `write_quad` for a `quad`.
pub fn written_len(m: &Mesh, quad: bool) -> usize {
    let (faces, corners) = (m.faces() as usize, m.corners_len());
    // A block of no bytes is written as the byte 0.
    let block = |b: usize| m.attrs.block(b).len().max(1);
    let attrs = match m.attrs.blocks() {
        0 => 0,
        1 => block(0) * faces,
        _ => m.attrs.of.iter().map(|&b| block(b as usize)).sum(),
    };
    let trailers = m.trail.as_ref().map_or(corners, |t| t.bytes.len() + t.at.windows(2).filter(|w| w[0] == w[1]).count());
    let polygons = m.shape.topo.kind.iter().filter(|&&k| k == 3).count();
    let edges = m.edges.as_ref().map_or(0, |e| e.seg.len());
    (if quad { 0 } else { 4 + faces }) + attrs + corners * POINT_SIZE + trailers + polygons * 8 + edges * EDGE_SIZE
}

/// Writes a face list. In mode V2, a u32 length and the v2 block of the old list's bytes; refused where the game's
/// Encode fails.
pub fn write_face_list(w: &mut Writer, m: &Mesh, mode: FaceListMode) -> Result<(), SohError> {
    if mode == FaceListMode::V2 {
        let mut old = Writer::with_capacity(written_len(m, false));
        write_faces(&mut old, m, false);
        return write_face_list_v2(w, &old.buf);
    }
    write_faces(w, m, false);
    Ok(())
}

/// Writes a screen's one quad.
pub fn write_quad(w: &mut Writer, m: &Mesh) {
    write_faces(w, m, true);
}

/// AuScFaceListV2::Write for a face list given as its old bytes: a u32 length and the block.
pub fn write_face_list_v2(w: &mut Writer, old: &[u8]) -> Result<(), SohError> {
    let block = face_list_v2(old).ok_or_else(|| crate::format::face_list_v2::refused(""))?;
    w.u32(block.len() as u32);
    w.raw(&block);
    Ok(())
}

fn write_faces(w: &mut Writer, m: &Mesh, quad: bool) {
    if !quad {
        w.u32(m.faces());
    }
    // Each variant has a loop of its own: a UV that a caller gave in f64 is rounded as it is written.
    match &m.uv {
        Uvs::F32(c) => {
            let v = c.view();
            write_faces_with(w, m, quad, #[inline(always)] |c| *v.at(c));
        }
        Uvs::F64(c) => {
            let v = c.view();
            write_faces_with(w, m, quad, #[inline(always)] |c| each(*v.at(c), |x| x as f32));
        }
    }
}

#[inline(always)]
fn or_zero(b: &[u8]) -> &[u8] {
    if b.is_empty() { &[0] } else { b }
}

fn write_faces_with(w: &mut Writer, m: &Mesh, quad: bool, uv: impl Fn(u32) -> [f32; 2]) {
    let (pos, nrm) = (m.shape.pos.view(), m.nrm.view());
    for f in 0..m.faces() {
        let kind = m.kind(f);
        if !quad {
            w.u8(kind);
        }
        w.raw(or_zero(m.attr(f)));
        let corners = m.corners(f);
        if kind == 3 {
            let edges = m.face_edges(f);
            w.u32(edges.len() as u32);
            w.raw(edges.as_flattened());
            w.u32(corners.len() as u32 / 3);
        }
        match &m.trail {
            // The lone 0 goes with the numbers, in one copy of a known length.
            None => {
                for c in corners {
                    let mut b = [0u8; POINT_SIZE + 1];
                    put_words(&mut b, &bytes_of(pos.at(c), uv(c), nrm.at(c)));
                    w.raw(&b);
                }
            }
            Some(t) => {
                for c in corners {
                    let mut b = [0u8; POINT_SIZE];
                    put_words(&mut b, &bytes_of(pos.at(c), uv(c), nrm.at(c)));
                    w.raw(&b);
                    w.raw(or_zero(t.of(c)));
                }
            }
        }
    }
}

/// A face's attributes, each where its block stores it.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct FaceAttr {
    pub color_theme: Option<u8>,
    pub tex_index: Option<u8>,
    pub opacity: Option<f32>,
    pub paint: Option<QColor>,
    pub reflectivity: Option<f32>,
    pub self_illumination: Option<f32>,
    pub shine: Option<f32>,
    pub surface_effect: Option<u8>,
}

pub fn decode_face_attr(b: &[u8]) -> Result<FaceAttr, SohError> {
    let mut r = Reader::new(b);
    let has = r.u8()?;
    let on = |bit: u8| has & bit != 0;
    Ok(FaceAttr {
        color_theme: on(0x01).then(|| r.u8()).transpose()?,
        tex_index: on(0x02).then(|| r.u8()).transpose()?,
        opacity: on(0x04).then(|| r.f32()).transpose()?,
        paint: on(0x08).then(|| r.qcolor()).transpose()?,
        reflectivity: on(0x10).then(|| r.f32()).transpose()?,
        self_illumination: on(0x20).then(|| r.f32()).transpose()?,
        shine: on(0x40).then(|| r.f32()).transpose()?,
        surface_effect: on(0x80).then(|| r.u8()).transpose()?,
    })
}

pub fn encode_face_attr(a: &FaceAttr) -> Vec<u8> {
    let mut w = Writer::new();
    w.u8(0);
    let mut has = 0;
    let mut mark = |bit: u8| has |= bit;
    if let Some(v) = a.color_theme {
        mark(0x01);
        w.u8(v);
    }
    if let Some(v) = a.tex_index {
        mark(0x02);
        w.u8(v);
    }
    if let Some(v) = a.opacity {
        mark(0x04);
        w.f32(v);
    }
    if let Some(v) = &a.paint {
        mark(0x08);
        w.qcolor(v);
    }
    if let Some(v) = a.reflectivity {
        mark(0x10);
        w.f32(v);
    }
    if let Some(v) = a.self_illumination {
        mark(0x20);
        w.f32(v);
    }
    if let Some(v) = a.shine {
        mark(0x40);
        w.f32(v);
    }
    if let Some(v) = a.surface_effect {
        mark(0x80);
        w.u8(v);
    }
    w.buf[0] = has;
    w.buf
}

#[cfg(any(test, feature = "test-support"))]
pub(crate) mod tests {
    use super::*;

    fn number(w: &mut Writer, k: usize) {
        w.f64(k as f64 * 1.25 - 3.0);
    }
    /// A corner's bytes, told apart by `k`, with a trailer of these flags.
    fn corner(w: &mut Writer, k: usize, has: u8) {
        (0..3).for_each(|i| number(w, k + i));
        w.f32(k as f32 * 0.5);
        w.f32(-0.0);
        (3..6).for_each(|i| number(w, k + i));
        w.u8(has);
        w.raw(&[k as u8; 32][..TRAILER_LEN[has as usize] as usize - 1]);
    }
    /// A list of every face type: a triangle, a quad with trailers, a polygon with two edges and three triangles, one
    /// with nothing, and a triangle with every attribute.
    pub(crate) fn every_type() -> Vec<u8> {
        let mut w = Writer::new();
        w.u32(5);
        w.raw(&[1, 0]);
        (0..3).for_each(|k| corner(&mut w, k, 0));
        w.raw(&[2, 0x03, 7, 5]);
        (3..9).for_each(|k| corner(&mut w, k, [0, 0x02, 0x04, 0x10, 0x16, 0][k - 3]));
        w.raw(&[3, 0]);
        w.u32(2);
        w.raw(&[8; 48]);
        w.raw(&[9; 48]);
        w.u32(3);
        (9..18).for_each(|k| corner(&mut w, k, 0));
        w.raw(&[3, 0]);
        w.u32(0);
        w.u32(0);
        w.raw(&[1, 0xff]);
        w.raw(&[4; 30]);
        (18..21).for_each(|k| corner(&mut w, k, 0));
        w.buf
    }
    fn written(m: &Mesh) -> Vec<u8> {
        let mut w = Writer::new();
        assert!(write_face_list(&mut w, m, FaceListMode::Old).is_ok());
        w.buf
    }
    fn said<T>(r: Result<T, SohError>) -> String {
        r.err().map_or("it read".to_owned(), |e| e.message)
    }

    #[test]
    fn a_list_of_every_face_type_reads_and_writes_back() {
        let b = every_type();
        let mut r = Reader::new(&b);
        let m = read_face_list(&mut r).unwrap();
        assert_eq!(r.pos, b.len());
        assert_eq!((0..5).map(|f| (m.kind(f), m.tris(f).len())).collect::<Vec<_>>(), [(1, 1), (2, 2), (3, 3), (3, 0), (1, 1)]);
        assert_eq!((m.attr(1), m.attr(4).len(), m.trailer(7).len(), m.trailer(8)), (&[3, 7, 5][..], 31, 24, &[0][..]));
        assert_eq!(m.face_edges(2), [[8; 48], [9; 48]]);
        assert_eq!(m.shape.pos.view().at(4), &[2.0, 3.25, 4.5]);
        assert_eq!(m.nrm.view().at(4), &[5.75, 7.0, 8.25]);
        assert_eq!(m.uv.at(4).map(f64::to_bits), [2.0f64, -0.0].map(f64::to_bits));
        assert_eq!(written(&m), b);
        assert_eq!(written_len(&m, false), b.len());
    }

    #[test]
    fn the_count_takes_no_stated_number_on_trust() {
        let b = every_type();
        let count = |b: &[u8]| {
            let c = count(b, 0, false);
            assert!(c.end <= b.len());
            (c.tris, c.faces)
        };
        assert_eq!(count(&b), (7, 5));
        for n in 0..b.len() {
            let (t, f) = count(&b[..n]);
            assert!(t <= 7 && f < 5, "cut at {n}");
        }
        let mut huge = b.clone();
        huge[..4].fill(0xff);
        assert_eq!(count(&huge), (7, 5));
        assert_eq!(said(read_face_list(&mut Reader::new(&huge))), format!("the data ends early, at offset {}", b.len()));
        // A polygon's counts, too, and a type that is none.
        let polygon = 4 + 2 + 3 * 57 + 4 + (6 * 57 + 8 + 4 + 11 + 23) + 2;
        for at in [polygon, polygon + 4 + 96] {
            let mut huge = b.clone();
            assert!(huge[at..at + 4] == [0, 0, 0, 2] || huge[at..at + 4] == [0, 0, 0, 3]);
            huge[at..at + 4].fill(0xff);
            assert!(count(&huge).0 <= 10);
            assert!(said(read_face_list(&mut Reader::new(&huge))).starts_with("the data ends early"));
        }
        let mut none = b.clone();
        none[4 + 2 + 3 * 57] = 4;
        assert_eq!(count(&none), (1, 1));
        assert_eq!(said(read_face_list(&mut Reader::new(&none))), "invalid face type 4 at offset 178");
    }

    #[test]
    fn the_count_finds_what_a_mesh_takes_beside_its_corners() {
        let b = every_type();
        let c = count(&b, 0, false);
        assert_eq!((c.edges, c.blocks, c.block_bytes, c.trailers, c.end), (96, 2, 3 + 31, true, b.len()));
        // The lone 0 as every trailer and every block.
        let mut w = Writer::new();
        w.u32(1);
        w.u8(1);
        w.raw(&[0; 1 + 3 * 57]);
        let c = count(&w.buf, 0, false);
        assert_eq!((c.tris, c.blocks, c.trailers), (1, 0, false));
    }

    #[test]
    fn a_cut_list_is_refused_at_the_value_that_runs_out() {
        let b = every_type();
        let at = |n: usize| said(read_face_list(&mut Reader::new(&b[..n])));
        let ends = |n: usize| format!("the data ends early, at offset {n}");
        assert_eq!(at(3), ends(0));
        assert_eq!(at(4), ends(4));
        assert_eq!(at(5), ends(5));
        // The first corner's fifth number, its UV's second float, its trailer.
        assert_eq!(at(6 + 33), ends(6 + 32));
        assert_eq!(at(6 + 30), ends(6 + 28));
        assert_eq!(at(6 + 56), ends(6 + 56));
        // The quad's attributes: the second field is the one missing.
        assert_eq!(at(177 + 3), ends(177 + 3));
        // A trailer cut inside its last field, after the two before it.
        let long = 177 + 4 + 4 * 57 + 8 + 4 + 11 + 56;
        assert_eq!(b[long], 0x16);
        assert_eq!(at(long + 15), ends(long + 13));
        assert_eq!(at(long + 5), ends(long + 1));
        // The polygon's second edge.
        let edges = 177 + 4 + 6 * 57 + 8 + 4 + 11 + 23 + 6;
        assert_eq!(b[edges..edges + 2], [8, 8]);
        assert_eq!(at(edges + 60), ends(edges + 48));
    }

    #[test]
    fn a_quad_has_no_count_and_no_type() {
        let b = every_type();
        let quad = &b[178..178 + 3 + 6 * 57 + 8 + 4 + 11 + 23];
        let mut r = Reader::new(quad);
        let m = read_quad(&mut r).unwrap();
        assert_eq!((m.faces(), m.kind(0), m.corners_len(), r.pos), (1, 2, 6, quad.len()));
        let mut w = Writer::new();
        write_quad(&mut w, &m);
        assert_eq!(w.buf, quad);
        assert_eq!(written_len(&m, true), quad.len());
    }

    #[test]
    fn empty_blocks_and_trailers_are_written_as_the_byte_0_and_wide_uvs_rounded() {
        let mut b = MeshBuilder::new(2, 2);
        for k in 0..6 {
            b.corner([0.0; 3], [0.0; 3], [0.1, 0.5], if k == 2 { &[] } else { &[0] });
            if k % 3 == 2 {
                b.face(1, if k == 2 { &[] } else { &[1, 4] }, &[], None);
            }
        }
        let m = b.finish(None);
        assert!(matches!(m.uv, Uvs::F64(_)));
        let out = written(&m);
        assert_eq!(written_len(&m, false), out.len());
        let back = read_face_list(&mut Reader::new(&out)).unwrap();
        assert!(back.trail.is_none() && back.attr(0) == [0] && back.attr(1) == [1, 4]);
        assert_eq!(back.uv.at(3), [f64::from(0.1f32), 0.5]);
    }

    #[test]
    fn the_length_is_known_before_writing_with_no_block_one_or_many() {
        for blocks in 0..4u8 {
            let mut b = MeshBuilder::new(5, 5);
            for f in 0..if blocks == 0 { 0 } else { 5 } {
                (0..3).for_each(|_| b.corner([0.0; 3], [0.0; 3], [0.0; 2], &[0]));
                b.face(1, &[1, f % blocks], &[], None);
            }
            let m = b.finish(None);
            assert_eq!(m.attrs.blocks(), blocks as usize);
            assert_eq!(written_len(&m, false), written(&m).len(), "{blocks} blocks");
        }
    }

    #[test]
    fn every_bit_of_a_number_is_kept_signaling_nans_too() {
        let mut b = every_type();
        // The first corner's x and u: signaling NaNs, which a trip through a JavaScript number makes quiet.
        b[6..14].copy_from_slice(&0x7ff0_0000_0000_0001u64.to_be_bytes());
        b[30..34].copy_from_slice(&0x7f80_0001u32.to_be_bytes());
        let m = read_face_list(&mut Reader::new(&b)).unwrap();
        assert_eq!(written(&m), b);
    }

    #[test]
    fn attributes_decode_and_encode_by_their_bits() {
        for has in 0..=255u8 {
            let n = ATTR_LEN[has as usize] as usize;
            let mut b = vec![has];
            b.extend((1..n).map(|k| (k * 7) as u8));
            let a = decode_face_attr(&b).unwrap();
            assert_eq!(encode_face_attr(&a), b);
            assert_eq!(a.tex_index.is_some(), has & 2 != 0);
            assert!(n == 1 || said(decode_face_attr(&b[..n - 1])).starts_with("the data ends early"));
        }
        assert_eq!(encode_face_attr(&FaceAttr::default()), [0]);
        assert_eq!(said(decode_face_attr(&[])), "the data ends early, at offset 0");
    }
}
