// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The design header (format/header.ts), from the version/state byte to the end of the saved views: the part of
//! AuDesign::operator<< (OpenShoresMain@063e763 src/lib/data/designs/audesign.cpp:280-340) after the id, name and
//! architect.
//!
//! It is held in pieces that join to the bytes read (`head_rest`), so changing one image copies no other. Each image
//! keeps the marker it was read with until an edit of the header, which writes every one as 1 (`encode_header`), as
//! the TypeScript core does.

use crate::format::binary::{Bytes, QImage, QStr, Reader, Writer};
use crate::format::design::{Design, DesignHead};
use crate::format::errors::SohError;
use crate::rev::Rev;
use std::sync::{Arc, OnceLock};

pub const PALETTE_SIZE: usize = 15;

/// The largest width or height Drydock writes for a palette image: the game's own limit, DESIGNER_IMAGE_LIMIT_PX (2048).
/// The game scales a larger image down to fit it when it opens or finalizes the design (AuDesignTex::RepairPalette,
/// OpenShoresMain@063e763 src/lib/data/designs/audesign.cpp:61-79), so a larger one would never reach the game as
/// written. Before 1c4a45c the game's limit was 256, enforced only on palette edits in its designer, and Drydock wrote
/// up to 4096. The memory limit charges the decoded image (1 bit a pixel for a
/// 1-bit PNG, 1 byte for indexed, 4 for RGBA; knowledge/images.ts decodedImageBytes).
pub const IMAGE_WRITE_LIMIT_PX: u32 = 2048;

/// Why IMAGE_WRITE_LIMIT_PX, as the refusals of a larger palette image or sheet say it.
pub const IMAGE_LIMIT_WHY: &str = "the game scales a larger palette image down to fit 2048 px when it opens or finalizes a design";

/// The largest width or height the game keeps for a palette image (AuDesignTex::MaxImageDimension,
/// OpenShoresMain@063e763 src/lib/data/designs/audesign.cpp:56-59; 256 before 1c4a45c). AuDesignTex::RepairPalette
/// (OpenShoresMain@063e763 src/lib/data/designs/audesign.cpp:61-79) scales a larger image down to fit 2048x2048, keeping
/// its aspect ratio, with no message. The game runs it when a design file is opened in the designer
/// (OpenShoresMain@063e763 src/lib/client/core/auapp.cpp:5373-5376; OpenShoresMain@063e763
/// src/lib/atom/core/auatominterface.cpp:455-457; OpenShoresMain@063e763
/// src/lib/atom/entities/design/dadesigner.cpp:1866), when a palette edit is applied (OpenShoresMain@063e763
/// src/lib/client/core/auapp.cpp:6662-6668; OpenShoresMain@063e763 src/lib/atom/core/auatominterface.cpp:1190-1196), and
/// at Finalize (OpenShoresMain@063e763 src/lib/data/designs/auscdesign.cpp:2806, 2819). Drydock doesn't enforce it: the
/// checks note it, and the memory estimate charges the scaled image. The one place the number is kept.
pub const DESIGNER_IMAGE_LIMIT_PX: u32 = 2048;

/// A face's stored texture index as the game keeps it: the low four bits (OpenShoresMain@063e763
/// src/lib/math/auscface.cpp:1214-1217), 0 when the face stores none (OpenShoresMain@063e763
/// src/lib/math/auscface.cpp:1219-1220). 0 to 15.
pub fn masked_tex_index(tex_index: Option<u8>) -> u8 {
    tex_index.unwrap_or(0) & 0x0f
}

/// The palette slot a face shows, from its stored texture index: the masked index, with 15 drawn as slot 14, as every
/// index past 13 is (OpenShoresMain@063e763 src/lib/graphics/resources/shaders/Sc.f.glsl:44-73). Everything that asks
/// which slot a face uses asks this.
pub fn shown_slot(tex_index: Option<u8>) -> u8 {
    masked_tex_index(tex_index).min(PALETTE_SIZE as u8 - 1)
}

/// The library textures that repeat both ways: TEX_LIBRARY ids 0 to 121, every one before TEXLIB_OldSpacecraft
/// (OpenShoresMain@063e763 src/lib/graphics/autexturelib.h:13-136). The seven from TEXLIB_OldSpacecraft to
/// TEXLIB_OldBuildingVulcium (ids 122 to 128, OpenShoresMain@063e763 src/lib/graphics/autexturelib.h:137-143) are made to
/// repeat sideways only (AuTextureLibItem::LibraryTexture, OpenShoresMain@063e763
/// src/lib/graphics/augleffects.cpp:672-693; clampEdges 3, OpenShoresMain@063e763
/// src/lib/graphics/augleffects.cpp:1196-1200).
pub const ARCHIVE_LIBRARY_TEXTURE_COUNT: u16 = 122;

/// The game's library textures, ids 0 to 128 (TEX_LIBRARY, OpenShoresMain@063e763 src/lib/graphics/autexturelib.h:13-145;
/// AuTextureLibItem::LibraryTextureCount, OpenShoresMain@063e763 src/lib/graphics/augleffects.cpp:711-714). A palette
/// slot without an image names one.
pub const LIBRARY_TEXTURE_COUNT: u16 = 129;

/// Newest design (header) version whose layout is known.
pub const DESIGN_MAX_VERSION: u8 = 5;

pub struct Header {
    /// Version in the high nibble, state in the low nibble.
    pub ver_state: u8,
    /// The version 5 and newer i64, otherwise None.
    pub extra64: Option<i64>,
    pub slots: [Slot; PALETTE_SIZE],
    pub thumb: Option<Stored>,
    /// None both when absent (version < 3) and for a null QString.
    pub description: Option<QStr>,
    /// Raw grid and view bytes; empty unless version >= 4 and state not Final/Deleted.
    pub positions: Bytes,
    pub memo: OnceLock<Box<HeaderMemo>>,
}

/// A copy without the answers kept on the original: what an edit starts from.
impl Clone for Header {
    fn clone(&self) -> Header {
        Header {
            ver_state: self.ver_state,
            extra64: self.extra64,
            slots: self.slots.clone(),
            thumb: self.thumb.clone(),
            description: self.description.clone(),
            positions: self.positions.clone(),
            memo: OnceLock::new(),
        }
    }
}

/// Answers kept on a header: what the TypeScript core keys by `headRest`. Each unit adds its own.
#[derive(Default)]
pub struct HeaderMemo {}

/// A palette slot (format/design.ts PaletteSlot).
#[derive(Clone)]
pub struct Slot {
    pub tex_lib_id: u16,
    pub image: Option<Stored>,
    pub name: Option<QStr>,
}

/// An image as the file stores it: the QImage marker as read (any number but 0) and its PNG.
#[derive(Clone)]
pub struct Stored {
    pub marker: i32,
    pub png: Arc<Png>,
}

pub struct Png {
    pub rev: Rev,
    pub bytes: Box<[u8]>,
    pub memo: OnceLock<Box<PngMemo>>,
}

/// Answers kept on an image, decoded pixels above all. Each unit adds its own.
#[derive(Default)]
pub struct PngMemo {
    /// 3A-1: why it can't be decoded, None when it can (checks/textures.rs).
    pub undecodable: OnceLock<Option<String>>,
    /// The SHA-256 of its bytes (build/pictures.rs).
    pub sha256: OnceLock<crate::companion::Text>,
    /// The SHA-256 of its decoded pixels, None for one that can't be decoded (build/pictures.rs).
    pub pixels: OnceLock<Option<crate::companion::Text>>,
    /// 5B-1: the texture it decodes to, while somebody holds that (render/sampler.rs).
    pub texture: crate::render::sampler::Decoded,
    /// How much of it is clear (geometry/joins/drawn.rs).
    pub clear: OnceLock<crate::geometry::joins::drawn::Clear>,
}

impl Stored {
    /// An image to store, with the marker the game writes.
    pub fn new(png: &[u8]) -> Stored {
        Stored::read(QImage { marker: 1, png })
    }

    fn read(i: QImage) -> Stored {
        Stored { marker: i.marker, png: Arc::new(Png { rev: Rev::mint(), bytes: i.png.into(), memo: OnceLock::new() }) }
    }
}

/// The version/state byte's two halves: the version, and the state (0 being edited, 1 final, 2 deleted, 3 a final
/// assembly).
pub const fn version_of(ver_state: u8) -> u8 {
    ver_state >> 4
}
pub const fn state_of(ver_state: u8) -> u8 {
    ver_state & 0x0f
}
/// Whether the saved grid and view positions are stored: from version 4, unless the design is Final (1) or Deleted (2).
const fn has_positions(ver_state: u8) -> bool {
    version_of(ver_state) >= 4 && !matches!(state_of(ver_state), 1 | 2)
}

/// Reads a header from r, leaving r just past the views. In the order the game reads them: the version/state byte, from
/// version 5 an i64 (a Steam id the game reads and drops, OpenShoresMain@063e763
/// src/lib/data/designs/audesign.cpp:292-296), the texture palette (ReadTextures, OpenShoresMain@063e763
/// src/lib/data/designs/audesign.cpp:196-205: a count of 15, then each slot's library id, image and name), the
/// thumbnail, the description from version 3, and from version 4, unless the design is Final or Deleted, the grid and
/// view positions. Versions 0 and 1 kept an older palette (ReadTexturesOld) and are not read.
pub fn read_header(r: &mut Reader) -> Result<Header, SohError> {
    let ver_state = r.u8()?;
    let ver = version_of(ver_state);
    if ver > DESIGN_MAX_VERSION {
        return Err(SohError::new(format!(
            "design version {ver} is not supported (newest known {DESIGN_MAX_VERSION}); this file was saved by a newer game build"
        )));
    }
    if ver < 2 {
        return Err(SohError::new(format!("design version {ver} keeps the old texture palette, which can't be read")));
    }
    let extra64 = if ver >= 5 { Some(r.i64()?) } else { None };
    let n = r.u8()?;
    if n as usize != PALETTE_SIZE {
        return Err(SohError::new(format!("the texture palette has {n} slots at offset {}; a design has {PALETTE_SIZE}", r.pos - 1)));
    }
    let mut slots = empty_slots([0; PALETTE_SIZE]);
    for s in &mut slots {
        *s = Slot { tex_lib_id: r.u16()?, image: r.qimage()?.map(Stored::read), name: r.qstring()? };
    }
    let thumb = r.qimage()?.map(Stored::read);
    let description = if ver >= 3 { r.qstring()? } else { None };
    let start = r.pos;
    if has_positions(ver_state) {
        // m_GridPos: a count, then each id and its AuMatrix4x4.
        for _ in 0..r.u8()? {
            r.u8()?;
            r.matrix()?;
        }
        // m_ViewPos: a count, then each id and its AuDesignPosition (OpenShoresMain@063e763
        // src/lib/data/designs/audesign.h:158-163): m_Pose (a byte), m_HeadTilt (a float), m_EnvM (a matrix).
        for _ in 0..r.u8()? {
            r.u8()?;
            r.u8()?;
            r.f32()?;
            r.matrix()?;
        }
    }
    Ok(Header { ver_state, extra64, slots, thumb, description, positions: r.since(start).into(), memo: OnceLock::new() })
}

/// Slots with these library textures and no images or names.
pub fn empty_slots(tex_lib_ids: [u16; PALETTE_SIZE]) -> [Slot; PALETTE_SIZE] {
    tex_lib_ids.map(|tex_lib_id| Slot { tex_lib_id, image: None, name: None })
}

/// The header of these bytes, which hold nothing more.
pub fn decode_header(head_rest: &[u8]) -> Result<Header, SohError> {
    let mut r = Reader::new(head_rest);
    let h = read_header(&mut r)?;
    if r.pos != head_rest.len() {
        return Err(SohError::new(format!("unexpected data after the design header at offset {}", r.pos)));
    }
    Ok(h)
}

/// Writes the pieces in the file's order. `marker` replaces each image's own.
fn write(w: &mut Writer, h: &Header, marker: Option<i32>) {
    let ver = version_of(h.ver_state);
    let image = |s: &Option<Stored>| s.as_ref().map_or(0, |s| s.png.bytes.len()) + 64;
    w.buf.reserve(h.slots.iter().map(|s| image(&s.image)).sum::<usize>() + image(&h.thumb) + h.positions.len());
    let put = |w: &mut Writer, s: &Option<Stored>| w.qimage(s.as_ref().map(|s| QImage { marker: marker.unwrap_or(s.marker), png: &s.png.bytes }));
    w.u8(h.ver_state);
    if ver >= 5 {
        w.i64(h.extra64.unwrap_or(0));
    }
    w.u8(PALETTE_SIZE as u8);
    for s in &h.slots {
        w.u16(s.tex_lib_id);
        put(w, &s.image);
        w.qstring(s.name.as_deref());
    }
    put(w, &h.thumb);
    if ver >= 3 {
        w.qstring(h.description.as_deref());
    }
    if has_positions(h.ver_state) {
        w.raw(&h.positions);
    }
}

/// Writes a design's header as it was read or last edited.
pub fn write_header(w: &mut Writer, h: &Header) {
    write(w, h, None);
}

/// The bytes from the version/state byte to the end of the views (the TypeScript core's Design.headRest).
pub fn head_rest(h: &Header) -> Vec<u8> {
    let mut w = Writer::new();
    write_header(&mut w, h);
    w.buf
}

/// What an edited header must hold to be written.
fn check(h: &Header) -> Result<(), SohError> {
    let ver = version_of(h.ver_state);
    if !(2..=DESIGN_MAX_VERSION).contains(&ver) {
        return Err(SohError::new(format!("design version {ver} cannot be written")));
    }
    if ver >= 5 && h.extra64.is_none() {
        return Err(SohError::new("design version 5 needs its extra 64-bit value"));
    }
    if ver < 3 && h.description.as_ref().is_some_and(|d| !d.is_empty()) {
        return Err(SohError::new(format!(
            "a design header of version {ver} has no description, so this one would be lost (bring the header to version 4 first)"
        )));
    }
    if has_positions(h.ver_state) && h.positions.is_empty() {
        return Err(SohError::new("this design state needs its grid and view positions"));
    }
    Ok(())
}

/// An edited header's bytes, with the marker 1 for every image.
pub fn encode_header(h: &Header) -> Result<Vec<u8>, SohError> {
    check(h)?;
    let mut w = Writer::new();
    write(&mut w, h, Some(1));
    Ok(w.buf)
}

/// Brings a header to version 4 (same state), so a description can be stored. None for one at version 4 or newer, which
/// stays as it is.
pub fn upgrade_header(h: &Header) -> Option<Header> {
    if version_of(h.ver_state) >= 4 {
        return None;
    }
    let ver_state = 4 << 4 | state_of(h.ver_state);
    let positions: &[u8] = if has_positions(ver_state) { &[0, 0] } else { &[] };
    Some(Header {
        ver_state,
        extra64: None,
        description: Some(h.description.clone().unwrap_or_else(|| [].into())),
        positions: positions.into(),
        ..h.clone()
    })
}

/// A new Design carrying header h, with every image's marker as the game writes it.
pub fn with_header(d: &Design, mut h: Header) -> Result<Arc<Design>, SohError> {
    check(&h)?;
    for i in h.slots.iter_mut().map(|s| &mut s.image).chain([&mut h.thumb]).flatten() {
        i.marker = 1;
    }
    // What a version doesn't store it doesn't hold, so the header is what its bytes say.
    if version_of(h.ver_state) < 5 {
        h.extra64 = None;
    }
    if version_of(h.ver_state) < 3 {
        h.description = None;
    }
    if !has_positions(h.ver_state) {
        h.positions = [].into();
    }
    Ok(Design::made(DesignHead { header: Arc::new(h), ..(*d.head).clone() }, d.parts.clone()))
}

#[cfg(any(test, feature = "test-support"))]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn png(fill: u8, n: usize) -> Vec<u8> {
        [&[0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a][..], &(n as u32).to_be_bytes(), b"IDAT", &vec![fill; n], &[1; 4], &[0; 4], b"IEND", &[2; 4]].concat()
    }
    /// A header of this version and state with an image, names and views, its images under these markers.
    pub(crate) fn header(ver_state: u8, markers: [i32; 2]) -> Vec<u8> {
        let ver = ver_state >> 4;
        let mut w = Writer::new();
        w.u8(ver_state);
        if ver >= 5 {
            w.i64(-7);
        }
        w.u8(15);
        for i in 0..15 {
            w.u16(i * 3);
            let image = png(4, 9);
            w.qimage((i == 4).then_some(QImage { marker: markers[0], png: &image }));
            let name = [0xd800, i];
            w.qstring((i % 2 != 0).then_some(&name[..]));
        }
        w.qimage(Some(QImage { marker: markers[1], png: &png(5, 3) }));
        if ver >= 3 {
            w.qstring(Some(&[72, 105]));
        }
        if has_positions(ver_state) {
            w.raw(&[1, 9, 0]);
            w.raw(&[2, 1, 0, 0, 0, 0, 0, 0]);
            w.raw(&[2, 3, 0, 0, 0, 0, 0x81]);
            w.raw(&[3; 80]);
        }
        w.buf
    }
    fn said<T>(r: Result<T, SohError>) -> String {
        r.err().map_or("it read".to_owned(), |e| e.message)
    }

    #[test]
    fn every_version_and_state_reads_and_joins_to_the_same_bytes() {
        for ver in 2..=5u8 {
            for state in 0..=3u8 {
                for markers in [[1, 1], [-3, 0x7fff_ffff]] {
                    let b = header(ver << 4 | state, markers);
                    let h = decode_header(&b).unwrap();
                    assert_eq!(head_rest(&h), b);
                    assert_eq!((h.extra64, h.description.is_some()), ((ver == 5).then_some(-7), ver >= 3));
                    assert_eq!(h.positions.is_empty(), ver < 4 || state == 1 || state == 2);
                    assert_eq!((h.slots[14].tex_lib_id, h.slots[4].image.as_ref().map(|i| i.png.bytes.len())), (42, Some(png(4, 9).len())));
                    // An edit writes every marker as 1.
                    assert_eq!(encode_header(&h).unwrap(), header(ver << 4 | state, [1, 1]));
                    for n in 0..b.len() {
                        assert!(decode_header(&b[..n]).is_err(), "cut at {n}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_header_that_cannot_be_read_is_refused_in_words() {
        let b = header(0x40, [1, 1]);
        let with = |at: usize, x: u8| {
            let mut b = b.clone();
            b[at] = x;
            said(decode_header(&b))
        };
        assert_eq!(with(0, 0x60), "design version 6 is not supported (newest known 5); this file was saved by a newer game build");
        assert_eq!(with(0, 0x13), "design version 1 keeps the old texture palette, which can't be read");
        assert_eq!(with(1, 14), "the texture palette has 14 slots at offset 1; a design has 15");
        assert_eq!(said(decode_header(&[&b[..], &[0]].concat())), format!("unexpected data after the design header at offset {}", b.len()));
    }

    #[test]
    fn an_edited_header_is_written_only_when_nothing_of_it_would_be_lost() {
        let read = |v: u8| decode_header(&header(v, [1, 1])).unwrap();
        assert_eq!(said(encode_header(&Header { ver_state: 0x10, ..read(0x40) })), "design version 1 cannot be written");
        assert_eq!(said(encode_header(&Header { ver_state: 0x60, ..read(0x40) })), "design version 6 cannot be written");
        assert_eq!(said(encode_header(&Header { ver_state: 0x50, ..read(0x40) })), "design version 5 needs its extra 64-bit value");
        assert!(said(encode_header(&Header { ver_state: 0x20, ..read(0x40) })).starts_with("a design header of version 2 has no description"));
        assert!(encode_header(&Header { ver_state: 0x20, description: Some([].into()), ..read(0x40) }).is_ok());
        assert_eq!(said(encode_header(&Header { ver_state: 0x40, ..read(0x41) })), "this design state needs its grid and view positions");
    }

    #[test]
    fn an_edit_of_the_header_writes_every_marker_as_1() {
        use crate::format::design::{decode_design, tests::payload};
        let d = decode_design(&payload(1, 6, false)).unwrap();
        for ver_state in [0x23, 0x31, 0x40, 0x53] {
            let edited = with_header(&d, decode_header(&header(ver_state, [-3, 9])).unwrap()).unwrap();
            assert_eq!(head_rest(&edited.head.header), header(ver_state, [1, 1]), "{ver_state:x}");
        }
    }

    #[test]
    fn an_old_header_comes_up_to_version_4_with_its_state() {
        let h = decode_header(&header(0x23, [1, 1])).unwrap();
        let up = upgrade_header(&h).unwrap();
        assert_eq!((up.ver_state, up.description.as_deref(), &up.positions[..]), (0x43, Some(&[][..]), &[0, 0][..]));
        assert_eq!(decode_header(&encode_header(&up).unwrap()).unwrap().slots[4].tex_lib_id, 12);
        // A final design has no views; a description stays.
        let up = upgrade_header(&decode_header(&header(0x31, [1, 1])).unwrap()).unwrap();
        assert_eq!((up.ver_state, up.description.as_deref(), up.positions.len()), (0x41, Some(&[72, 105][..]), 0));
        assert!(upgrade_header(&decode_header(&header(0x40, [1, 1])).unwrap()).is_none());
    }

    #[test]
    fn a_slot_is_the_low_four_bits_with_15_shown_as_14() {
        assert_eq!([None, Some(3), Some(14), Some(15), Some(0x1f), Some(0x23)].map(shown_slot), [0, 3, 14, 14, 14, 3]);
        assert_eq!(masked_tex_index(Some(0xff)), 15);
    }
}
