// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The game's blueprint memory size (checks/memory.ts): a structural port of AuScDesign::MemoryUsage
//! (OpenShoresMain@1c4a45c src/lib/data/designs/auscdesign.cpp:3115-3138) and the MemoryUsage chain below it, on the design
//! as Finalize leaves it. The game sums sizeof() of members (not of whole classes, so no vtables or padding between
//! members), the sizeof() of a few whole classes (AuScParts, AuScTriPack, AuScQuadPack, AuScTri), QString capacities and
//! decoded QImage sizes; the sizeofs below come from the headers under x86-64 layout rules (the game is a 64-bit Qt 5
//! build; MSVC and GCC agree for these types). Since the new blueprint format (OpenShoresMain@ae5f268) a tri or quad face
//! keeps its corners packed: positions and texture coordinates always, the corner normals and corner extras only when they
//! differ from the defaults (AuScTriPack, AuScQuadPack). Before the report runs, AuScDesign::FinalizeDesign
//! (OpenShoresMain@1c4a45c src/lib/data/designs/auscdesign.cpp:2814-2861) repairs the texture palette (images past 2048 px
//! are scaled down), removes jigs and omitted parts and drops two lift states, so this does the same. Line numbers in
//! parentheses with no file named are of the official src/lib/data/designs/auscparts.cpp at 5972fc2, whose MemoryUsage
//! functions 1c4a45c leaves as they were.

use crate::format::binary::{QStr, Reader, Writer};
use crate::format::design::{Design, DesignType};
use crate::format::errors::SohError;
use crate::format::header::DESIGNER_IMAGE_LIMIT_PX;
use crate::format::part_types::*;
use crate::format::parts::{write_state_body, Part, PartBody, PartList, StateBody, StateId, BIT_OMIT};
use crate::format::units::FEET_PER_METER;
use crate::geometry::silhouette::OBSTRUCT_MARGIN_FT;
use crate::js::jsnum::{fround, js_max, js_sum};
use crate::mesh::{Mesh, Uvs, V3};
use crate::model::bodies::path_segment;
use crate::model::body_common::body_version;
use crate::vec3::{box_of, cross, sub, unit_div_or_x, Vec3};
use std::collections::BTreeMap;
use std::sync::Arc;
use crate::planned::Makers;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

pub type QImageDepth = f64;

named! {
    /// How faces are counted: 'packed', as the game counts them since the new blueprint format (OpenShoresMain@ae5f268), or 'whole', as it did before (every tri and quad face kept its AuScTris whole, OpenShoresMain@5972fc2 ...
    pub enum FaceLayout {
        Packed = "packed",
        Whole = "whole",
    }
}

#[derive(Clone)]
pub struct MemoryBreakdown {
    /// AuDesign::MemoryUsage without the images: ids, strings and the palette array.
    pub design: f64,
    /// Decoded texture palette images (as Finalize's palette repair leaves them) and the thumbnail.
    pub images: f64,
    /// AuScParts::MemoryUsage: every part Finalize keeps.
    pub parts: f64,
    /// The spacecraft fields of AuScDesign::MemoryUsage.
    pub spacecraft: f64,
    pub total: f64,
}

#[derive(Clone)]
pub struct MemoryByPartTypeResult {
    pub ty: u8,
    pub parts: f64,
    pub bytes: f64,
}

// ------------------------------------------------------------------ sizeof() of the C++ types (x86-64, Qt 5)

/// QString and the other implicitly shared Qt containers (QList, QHash, QVector) hold one d-pointer.
const SIZEOF_QSTRING: f64 = 8.0;
/// QColor: Spec enum (4) + five ushort components (10), padded to 4 (qcolor.h).
pub const SIZEOF_QCOLOR: f64 = 16.0;
/// AuPoint: double x, y, z (OpenShoresMain@5972fc2 src/lib/math/aupoint.h:53-55).
pub const SIZEOF_AUPOINT: f64 = 24.0;
/// AuSegment: AuPoint m_fLoc1, m_fLoc2 (OpenShoresMain@5972fc2 src/lib/math/ausegment.h:19-20).
const SIZEOF_AUSEGMENT: f64 = 48.0;
/// AuMatrix4x4: double C[16], mutable double I[16], mutable bool Iok, padded to 8 (OpenShoresMain@5972fc2 src/lib/math/aumatrix4x4.h:60-62).
const SIZEOF_AUMATRIX4X4: f64 = 264.0;
/// AuId: unsigned int m_Id (OpenShoresMain@5972fc2 src/lib/util/auid.h:22).
const SIZEOF_AUID: f64 = 4.0;
/// AuScPoint (OpenShoresMain@5972fc2 src/lib/math/auscface.h:399-404): AuPointTexN (AuPoint 24 + float m_Tx, m_Ty 8
/// (OpenShoresMain@5972fc2 src/lib/math/aupoint.h:3180-3181) + AuPoint m_N 24 (3306)) = 56, + float m_EffInt, m_EffTx,
/// m_EffTy 12 + QColor m_Glow 16 = 84, padded to the 8-byte alignment of its doubles = 88.
const SIZEOF_AUSCPOINT: f64 = 88.0;
/// AuScTri: AuPoint m_N + AuScPoint m_V[3] (OpenShoresMain@1c4a45c src/lib/math/auscface.h:649-650) = 24 + 3 x 88 = 288. A
/// polygon face still keeps whole AuScTris, and so does a quad whose triangles don't share their corners.
pub const SIZEOF_AUSCTRI: f64 = SIZEOF_AUPOINT + 3.0 * SIZEOF_AUSCPOINT;
/// sizeof(AuScTriPack) (OpenShoresMain@1c4a45c src/lib/math/auscface.h:2155-2161): AuPoint m_P[3] 72 + float m_T[3][2] 24 +
/// AuPoint m_N 24 + quintptr m_VN 8 + quintptr m_X 8 = 136, already a multiple of 8. Its base AuScTriOps (1928) has no
/// members or virtuals and takes no room (the empty base optimization, which MSVC applies to a single base).
pub const SIZEOF_AUSCTRIPACK: f64 = 3.0 * SIZEOF_AUPOINT + 3.0 * 2.0 * 4.0 + SIZEOF_AUPOINT + 8.0 + 8.0;
/// sizeof(AuScQuadPack) (OpenShoresMain@1c4a45c src/lib/math/auscface.h:2227-2234): AuPoint m_P[4] 96 + float m_T[4][2] 32 +
/// AuPoint m_N[2] 48 + quintptr m_VN 8 + quintptr m_X 8 + AuScTri* m_Full 8 = 200, already a multiple of 8.
pub const SIZEOF_AUSCQUADPACK: f64 = 4.0 * SIZEOF_AUPOINT + 4.0 * 2.0 * 4.0 + 2.0 * SIZEOF_AUPOINT + 8.0 + 8.0 + 8.0;
/// sizeof(AuScCornerExtra) (OpenShoresMain@1c4a45c src/lib/math/auscface.h:1896-1902): float m_EffInt, m_EffTx, m_EffTy 12 +
/// QColor m_Glow 16 = 28, a multiple of the 4-byte alignment of both.
pub const SIZEOF_AUSCCORNEREXTRA: f64 = 3.0 * 4.0 + SIZEOF_QCOLOR;

/// AuScFace::MemoryUsage (OpenShoresMain@5972fc2 src/lib/math/auscface.cpp:1782-1794): quint8 m_ColorTheme, quint8 m_Effect,
/// float m_Opacity, QColor m_Paint, float m_Reflectivity, float m_SelfIllumination, float m_Shine, quint8 m_TexIndex
/// (OpenShoresMain@5972fc2 src/lib/math/auscface.h:1397-1405). The quint16 m_Look declared among them (1399) is not counted.
pub const FACE_FIELDS: f64 = 1.0 + 1.0 + 4.0 + SIZEOF_QCOLOR + 4.0 + 4.0 + 4.0 + 1.0;
/// The least a tri face takes: AuScFaceTri::MemoryUsage (OpenShoresMain@1c4a45c src/lib/math/auscface.cpp:2818-2823), the
/// face fields + sizeof(AuScTriPack), when every corner's normal is the triangle's and no corner has extras. 171.
pub const TRI_FACE_BYTES: f64 = FACE_FIELDS + SIZEOF_AUSCTRIPACK;
/// The least a quad face takes: AuScFaceQuad::MemoryUsage (OpenShoresMain@1c4a45c src/lib/math/auscface.cpp:3463-3468), the
/// face fields + sizeof(AuScQuadPack), when its triangles share their corners, take their own normals and have no corner
/// extras. 235.
pub const QUAD_FACE_BYTES: f64 = FACE_FIELDS + SIZEOF_AUSCQUADPACK;
/// sizeof(AuScFaceList), a QList<AuScFace*> (OpenShoresMain@5972fc2 src/lib/math/auscface.cpp:6837).
const SIZEOF_FACELIST: f64 = 8.0;

/// AuScPart::MemoryUsage (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:680-689) without its strings: AuId
/// m_ArchId, quint8 m_Bits, quint8 m_StreamVersion (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:1419-1423).
const PART_FIELDS: f64 = SIZEOF_AUID + 1.0 + 1.0;
/// AuScSilhouette3d::MemoryUsage (OpenShoresMain@5972fc2 src/lib/math/auscsilhouette.cpp:269-289) without its images: float +
/// 6 doubles.
const SILHOUETTE_FIELDS: f64 = 4.0 + 6.0 * 8.0;
/// AuScPathSeg::MemoryUsage (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:64-74) without its strings: quint16
/// m_Cost, bool m_Ladder, quint16 m_LiftId, AuSegment m_Seg (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:57-60).
const PATH_SEG_FIELDS: f64 = 2.0 + 1.0 + 2.0 + SIZEOF_AUSEGMENT;
/// sizeof(AuScPathSegList), a QList<AuScPathSeg> (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:119).
const SIZEOF_PATHSEGLIST: f64 = 8.0;
/// sizeof(AuDesignTex): QImage m_Image, QString m_ImageName, quint16 m_TexLib (OpenShoresMain@5972fc2
/// src/lib/data/designs/audesign.h:1054-1056), padded to 8.
const SIZEOF_AUDESIGNTEX: f64 = 48.0;
/// SCTEXI_Count: the 15 texture palette slots.
const PALETTE_SLOTS: f64 = 15.0;
/// AuScDesign::MemoryUsage (OpenShoresMain@5972fc2 src/lib/data/designs/auscdesign.cpp:3092-3118) without the parts and the
/// two QHash capacities: quint32 m_HullVolume, quint8 m_LandingOrient, AuScModules m_Modules (six quint16,
/// OpenShoresMain@5972fc2 src/lib/data/designs/auscmodules.h:23-28), four quint8 (m_StationOrient, m_Streamline, m_Structure,
/// m_MinQuality) and eleven quint32 volumes (OpenShoresMain@5972fc2 src/lib/data/designs/auscdesign.h:47-69).
const SC_DESIGN_FIELDS: f64 = 4.0 + 1.0 + 12.0 + 4.0 * 1.0 + 11.0 * 4.0;
/// sizeof(AuScParts) + sizeof(m_PartId) (OpenShoresMain@1c4a45c src/lib/data/designs/auscparts.cpp:8706-8713). AuScParts
/// (OpenShoresMain@1c4a45c src/lib/data/designs/auscparts.h:338-346), no virtuals: its QHash<quint16, AuScPart*> base 8,
/// quint16 m_PartId 2 (padded to 8 for what follows), QSet m_Generated 8, QSet m_Refilled 8, std::atomic<int>
/// m_PlanCacheSize 4 and m_PlanCacheKey 4, std::atomic<const AuScPart*> m_PlanCachePart 8 = 48.
const PARTS_FIELDS: f64 = 48.0 + 2.0;

/// StringMemoryUsage (OpenShoresMain@5972fc2 src/lib/util/audef.h:2545-2548): sizeof(QChar) x capacity. A string read from a
/// stream is allocated to its exact length, so capacity = length; a null string has none.
fn string_mem(s: Option<&QStr>) -> f64 {
    s.map_or(0.0, |s| 2.0 * s.len() as f64)
}

// ------------------------------------------------------------------ QVector capacity

/// sizeof(QArrayData) on x86-64 (int ref, int size, uint alloc:31 + capacityReserved:1, qptrdiff offset), which is already a
/// multiple of the 8-byte alignment of the element types here (qarraydata.h, qarraydata.cpp allocate).
const QARRAYDATA_HEADER: u64 = 24;

/// QVector::capacity after `n` appends to an empty vector, as the game's stream readers build AuSegmentArray
/// (OpenShoresMain@5972fc2 src/lib/math/ausegment.h:143-153) and transporter pads (OpenShoresMain@5972fc2
/// src/lib/data/designs/auscparts.cpp:16743-16750). Qt 5's QVector::append grows a full vector to size + 1 with
/// QArrayData::Grow, which rounds the block (header + elements) up to the next power of two, the smallest one strictly
/// greater (qCalculateGrowingBlockSize in qarraydata.cpp, qNextPowerOfTwo in qmath.h; qAllocMore before Qt 5.7 gives the same).
pub fn qvector_append_capacity(n: usize, element_size: f64) -> f64 {
    let (n, size, mut cap) = (n as u64, element_size as u64, 0);
    while cap < n {
        let bytes = (QARRAYDATA_HEADER + (cap + 1) * size + 1).next_power_of_two();
        cap = (bytes - QARRAYDATA_HEADER) / size;
    }
    cap as f64
}

// ------------------------------------------------------------------ decoded QImage sizes

/// QImage::bytesPerLine: each row padded to 32 bits ((width * depth + 31) / 32 * 4).
pub fn qimage_bytes_per_line(width: f64, depth: &QImageDepth) -> f64 {
    ((width * depth + 31.0) / 32.0).floor() * 4.0
}

/// QImage::sizeInBytes: bytesPerLine x height. The color table isn't counted.
pub fn qimage_size_in_bytes(width: f64, height: f64, depth: &QImageDepth) -> f64 {
    qimage_bytes_per_line(width, depth) * height
}

fn u32be(b: &[u8], at: usize) -> Option<u32> {
    b.get(at..at + 4).map(|b| b.iter().fold(0, |x, y| x << 8 | u32::from(*y)))
}

/// Whether the PNG has a chunk of this type before IDAT.
fn has_chunk_before_data(png: &[u8], ty: &[u8; 4]) -> bool {
    let mut at = 8;
    while let (Some(len), Some(t)) = (u32be(png, at), png.get(at + 4..at + 8)) {
        if t == ty {
            return true;
        }
        if t == b"IDAT" || t == b"IEND" {
            return false;
        }
        let Some(next) = at.checked_add(12).and_then(|a| a.checked_add(len as usize)).filter(|n| *n < png.len()) else { return false };
        at = next;
    }
    false
}

/// The bits per pixel of the QImage the game's Qt (5.15) decodes this PNG to. Measured by loading a PNG of each type through
/// the OpenShores client's own Qt5Gui.dll (section 9): palette 1-bit -> Mono; palette 2-, 4- and
/// 8-bit -> Indexed8; gray 1-bit -> Mono; gray 2- and 4-bit, and 8-bit with tRNS -> Indexed8; gray 8-bit -> Grayscale8; gray
/// 16-bit -> Grayscale16, with tRNS -> RGBA64; 16-bit RGB(A) -> RGBX64 / RGBA64; everything else (gray + alpha, RGB, RGBA at
/// 8 bits) -> RGB32 / ARGB32.
pub fn png_q_image_depth(png: &[u8]) -> QImageDepth {
    match (png.get(25), png.get(24)) {
        (Some(0 | 3), Some(1)) => 1.0,
        (Some(0), Some(16)) => if has_chunk_before_data(png, b"tRNS") { 64.0 } else { 16.0 },
        (Some(0 | 3), _) => 8.0,
        (_, Some(16)) => 64.0,
        _ => 32.0,
    }
}

/// A PNG's width and height. IHDR is the first chunk: width (16), height (20), bit depth (24), color type (25).
fn png_size(png: Option<&[u8]>) -> Option<(&[u8], f64, f64)> {
    let png = png.filter(|p| p.len() >= 26)?;
    Some((png, f64::from(u32be(png, 16)?), f64::from(u32be(png, 20)?)))
}

/// The memory the game charges for a PNG: QImage::sizeInBytes of the image it decodes to (AuDesignTex::MemoryUsage,
/// OpenShoresMain@5972fc2 src/lib/data/designs/audesign.cpp:80-91), by color type and bit depth. A 1-bit image costs 1 bit a
/// pixel, an indexed or 8-bit gray one 1 byte, RGB or RGBA 4 bytes; each row is padded to 4 bytes. 0 for a null image.
pub fn decoded_image_bytes(png: Option<&[u8]>) -> f64 {
    png_size(png).map_or(0.0, |(png, w, h)| qimage_size_in_bytes(w, h, &png_q_image_depth(png)))
}

/// QSize::scaled(limit, limit, Qt::KeepAspectRatio) (qsize.cpp): the largest size of the same aspect ratio within the
/// square, in integer arithmetic with truncation; then each side at least 1, as QImage::scaled makes it.
fn scaled_to_fit(w: f64, h: f64, limit: f64) -> (f64, f64) {
    let rw = ((limit * w) / h).floor();
    if rw <= limit { (js_max(1.0, rw), limit) } else { (limit, js_max(1.0, ((limit * h) / w).floor())) }
}

/// The memory the game charges for a palette slot's PNG after AuDesignTex::RepairPalette (OpenShoresMain@1c4a45c
/// src/lib/data/designs/audesign.cpp:61-79), which Finalize runs first (AuScDesign::FinalizeDesign, OpenShoresMain@1c4a45c
/// src/lib/data/designs/auscdesign.cpp:2819): an image of up to DESIGNER_IMAGE_LIMIT_PX (2048) a side is kept as it is; a
/// larger one is scaled to fit 2048 x 2048, keeping its aspect ratio, with Qt::SmoothTransformation, which gives a 32-bit
/// image: RGB32 or ARGB32_Premultiplied for every 1-, 4-, 8- and 16-bit gray, palette, RGB and RGBA PNG, while the 64-bit
/// ones (16-bit RGB(A), 16-bit gray with tRNS) stay 64-bit. Measured through the client's own Qt5Gui.dll (Qt 5.15) on
/// 2026-12-14 (9.1).
pub fn palette_image_bytes(png: Option<&[u8]>) -> f64 {
    let Some((png, w, h)) = png_size(png) else { return 0.0 };
    let limit = f64::from(DESIGNER_IMAGE_LIMIT_PX);
    if w <= limit && h <= limit {
        return decoded_image_bytes(Some(png));
    }
    let (sw, sh) = scaled_to_fit(w, h, limit);
    qimage_size_in_bytes(sw, sh, if png_q_image_depth(png) == 64.0 { &64.0 } else { &32.0 })
}

// ------------------------------------------------------------------ packed corners (OpenShoresMain@1c4a45c src/lib/math/auscface.cpp:1845-2236)

/// The game compares corners bit for bit (memcmp; SameBits, SameNormal, SameColor), so +0 and -0 differ.
#[inline(always)]
fn same_vec(a: &V3, b: &V3) -> bool {
    a[0].to_bits() == b[0].to_bits() && a[1].to_bits() == b[1].to_bits() && a[2].to_bits() == b[2].to_bits()
}

/// A corner's extras as the game keeps them after AuScPoint::operator<< (OpenShoresMain@1c4a45c
/// src/lib/math/auscface.h:507-530): the bits of m_EffTx, m_EffTy and m_EffInt, and the streamed QColor's qint8 spec and
/// quint16 alpha, red, green, blue and pad, exactly what SameColor compares.
#[derive(Clone, Copy, PartialEq)]
struct Extras {
    uv: [u32; 2],
    int: u32,
    glow: (u8, [u16; 5]),
}

/// The defaults: an intensity of 1.0f when the has-what lacks 0x04, and with no 0x10 bit QColor(0, 0, 0): spec Rgb (1),
/// alpha 0xffff, the rest 0.
const PLAIN: Extras = Extras { uv: [0; 2], int: 0x3f80_0000, glow: (1, [0xffff, 0, 0, 0, 0]) };

fn corner_extras(extra: &[u8]) -> Extras {
    let has = extra.first().copied().unwrap_or(0);
    // What is past the end reads as 0, as `undefined` does in the original's shifts.
    let mut rest = extra.iter().skip(1).copied().chain(std::iter::repeat(0));
    let mut bytes = |n: usize| rest.by_ref().take(n).fold(0u32, |x, b| x << 8 | u32::from(b));
    let mut x = PLAIN;
    if has & 0x02 != 0 {
        x.uv = [bytes(4), bytes(4)];
    }
    if has & 0x04 != 0 {
        x.int = bytes(4);
    }
    if has & 0x10 != 0 {
        x.glow = (bytes(1) as u8, std::array::from_fn(|_| bytes(2) as u16));
    }
    x
}

/// Whether the has-what byte says the corner has no extras at all (the common case, read without decoding).
fn plain_corner(extra: &[u8]) -> bool {
    matches!(extra, [] | [0, ..])
}

/// AuScCornerPack::Same (1880-1886): position, texture coordinates, normal and extras, bit for bit.
fn same_corner(m: &Mesh, a: u32, b: u32) -> bool {
    let (pos, nrm) = (m.shape.pos.view(), m.nrm.view());
    if !same_vec(pos.at(a), pos.at(b)) || !same_vec(nrm.at(a), nrm.at(b)) {
        return false;
    }
    let bits = |c: u32| match &m.uv {
        Uvs::F32(uv) => uv.view().at(c).map(f32::to_bits),
        Uvs::F64(uv) => uv.view().at(c).map(|x| (x as f32).to_bits()),
    };
    if bits(a) != bits(b) {
        return false;
    }
    let (xa, xb) = (m.trailer(a), m.trailer(b));
    plain_corner(xa) && plain_corner(xb) || corner_extras(xa) == corner_extras(xb)
}

/// AuScTri::RecalcNormal (OpenShoresMain@1c4a45c src/lib/math/auscface.h:833-841), which AuScTri::operator<< runs on every
/// streamed triangle (703-709): the unit (v2 - v0) crossed with the unit (v1 - v0) (AuPoint::Cross, OpenShoresMain@1c4a45c
/// src/lib/math/aupoint.h:597-600), made a unit (AuPoint::Unit, OpenShoresMain@5972fc2 src/lib/math/aupoint.h:681-688, with Length as the square root, 494;
/// USE_SSE_MATH is off, OpenShoresMain@1c4a45c src/lib/math/aumath.h:30). Plain IEEE double arithmetic in the same order, so the bits match the game's.
pub fn recalc_normal(v0: &Vec3, v1: &Vec3, v2: &Vec3) -> Vec3 {
    unit_div_or_x(&cross(&unit_div_or_x(&sub(v2, v0)), &unit_div_or_x(&sub(v1, v0))))
}

/// AuScCornerPack::PackNormals then NormalsMemory (1907-1956): none stored when every corner's normal is its triangle's
/// (`flat`), one AuPoint when the corners share one, else one per corner.
fn normals_memory(m: &Mesh, corners: &[u32], flat: bool) -> f64 {
    let nrm = m.nrm.view();
    if flat {
        0.0
    } else if corners.iter().all(|c| same_vec(nrm.at(*c), nrm.at(corners[0]))) {
        SIZEOF_AUPOINT
    } else {
        corners.len() as f64 * SIZEOF_AUPOINT
    }
}

/// AuScCornerPack::PackExtras then ExtrasMemory (1971-2041): none when no corner has extras (HasExtra, 1857-1862: an effect
/// intensity other than 1, effect coordinates other than +0, or a glow); two floats a corner when the only extras are effect
/// coordinates; else one AuScCornerExtra a corner.
fn extras_memory(m: &Mesh, corners: &[u32]) -> f64 {
    if m.trail.is_none() {
        return 0.0;
    }
    let (mut any, mut uv_only) = (false, true);
    for c in corners {
        let extra = m.trailer(*c);
        if !plain_corner(extra) {
            let x = corner_extras(extra);
            any |= x != PLAIN;
            uv_only &= x.int == PLAIN.int && x.glow == PLAIN.glow;
        }
    }
    if !any { 0.0 } else { corners.len() as f64 * if uv_only { 2.0 * 4.0 } else { SIZEOF_AUSCCORNEREXTRA } }
}

/// Whether every corner of a triangle has, bit for bit, the normal the game works out for it.
pub(crate) fn flat(m: &Mesh, tri: u32) -> bool {
    let [a, b, c] = m.shape.pos.view().tri(tri);
    let n = recalc_normal(a, b, c);
    m.nrm.view().tri(tri).iter().all(|v| same_vec(v, &n))
}

/// AuScTriPack::MemoryUsage (OpenShoresMain@1c4a45c src/lib/math/auscface.cpp:2120-2123) of a triangle as streamed
/// (AuScTriPack::Set, 2093-2108): sizeof(AuScTriPack) + its packed normals + its packed extras.
pub fn tri_pack_bytes(m: &Mesh, tri: u32) -> f64 {
    let corners = [tri * 3, tri * 3 + 1, tri * 3 + 2];
    SIZEOF_AUSCTRIPACK + normals_memory(m, &corners, flat(m, tri)) + extras_memory(m, &corners)
}

/// AuScQuadPack::MemoryUsage (OpenShoresMain@1c4a45c src/lib/math/auscface.cpp:2232-2238) of a quad as streamed
/// (AuScFaceQuad::operator<<, 2859-2866; AuScQuadPack::Set, 2171-2198). When t1's third corner and t2's first, and t1's first
/// and t2's third, are the same bit for bit, the quad keeps 4 corners (t1's three and t2's second) with their normals and
/// extras packed; otherwise it keeps both whole AuScTris in m_Full and packs nothing.
pub fn quad_pack_bytes(m: &Mesh, t1: u32, t2: u32) -> f64 {
    let (a, b) = (t1 * 3, t2 * 3);
    if !same_corner(m, a + 2, b) || !same_corner(m, a, b + 2) {
        return SIZEOF_AUSCQUADPACK + 2.0 * SIZEOF_AUSCTRI;
    }
    let corners = [a, a + 1, a + 2, b + 1];
    SIZEOF_AUSCQUADPACK + normals_memory(m, &corners, flat(m, t1) && flat(m, t2)) + extras_memory(m, &corners)
}

// ------------------------------------------------------------------ faces

/// AuScFaceTri / AuScFaceQuad / AuScFacePolygon::MemoryUsage (OpenShoresMain@1c4a45c src/lib/math/auscface.cpp:2818, 3463,
/// 4203): the face fields and its triangles.
pub fn face_memory_usage(m: &Mesh, face: u32, layout: FaceLayout) -> f64 {
    let (kind, tris) = (m.kind(face), m.tris(face));
    if kind == 3 {
        // m_Edges: AuSegmentArray, sizeof(AuSegment) x capacity (OpenShoresMain@1c4a45c src/lib/math/ausegment.h:205-208),
        // built by appends when streamed; m_Tris: AuScTriList, sizeof(AuScTri) x size (OpenShoresMain@1c4a45c
        // src/lib/math/auscface.h:1142-1145).
        let edges = SIZEOF_AUSEGMENT * qvector_append_capacity(m.face_edges(face).len(), SIZEOF_AUSEGMENT);
        return FACE_FIELDS + edges + SIZEOF_AUSCTRI * tris.len() as f64;
    }
    if layout == FaceLayout::Whole {
        return FACE_FIELDS + SIZEOF_AUSCTRI * if kind == 2 { 2.0 } else { 1.0 };
    }
    FACE_FIELDS + if kind == 2 { quad_pack_bytes(m, tris.start, tris.start + 1) } else { tri_pack_bytes(m, tris.start) }
}

/// Every face of a mesh. The packed figure is kept on it.
fn faces_mem(m: &Mesh, layout: FaceLayout) -> f64 {
    let sum = || js_sum((0..m.faces()).map(|f| face_memory_usage(m, f, layout)));
    match layout {
        FaceLayout::Packed => *m.memo.get_or_init(Box::default).memory.get_or_init(sum),
        FaceLayout::Whole => sum(),
    }
}

/// AuScFaceList::MemoryUsage (OpenShoresMain@1c4a45c src/lib/math/auscface.cpp:7293-7299).
fn face_list_mem(m: &Mesh, layout: FaceLayout) -> f64 {
    SIZEOF_FACELIST + faces_mem(m, layout)
}

// ------------------------------------------------------------------ silhouettes

/// The image bytes of a silhouette AuScSilhouette3d::Build (OpenShoresMain@5972fc2 src/lib/math/auscsilhouette.cpp:21-75)
/// makes from these faces: three Format_Mono images (212) of the XY, XZ and YZ extents plus the margin, one pixel per half
/// meter; three null images for no triangles (28-40). Used when the stored silhouette is invalid, so Finalize's
/// RefreshObstructionsCacheIfNeeded rebuilds it. A hull's rebuilt silhouette also takes in the windows and rooms inside it
/// (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:9735-9780); that is left out here.
pub(crate) fn built_silhouette_bytes(faces: Option<&Mesh>) -> f64 {
    let Some(b) = faces.and_then(|m| box_of(m.shape.pos.view().iter())).filter(|b| b.min[0] != f64::INFINITY) else { return 0.0 };
    let px = |k: usize| {
        let len = fround(b.max[k] - b.min[k] + OBSTRUCT_MARGIN_FT * 2.0);
        js_max(1.0, (len / (FEET_PER_METER / 2.0)).ceil())
    };
    let (x, y, z) = (px(0), px(1), px(2));
    qimage_size_in_bytes(x, y, &1.0) + qimage_size_in_bytes(x, z, &1.0) + qimage_size_in_bytes(y, z, &1.0)
}

/// Reads a stored silhouette (format/parts.rs `silhouette3d`) and gives AuScSilhouette3d::MemoryUsage. When any of its images
/// is null the silhouette is invalid (OpenShoresMain@5972fc2 src/lib/math/auscsilhouette.cpp:16-19) and Finalize rebuilds it
/// from `rebuild_from`.
fn silhouette_mem(r: &mut Reader, with_margin: bool, rebuild_from: Option<&Mesh>) -> Result<f64, SohError> {
    if with_margin {
        r.f32()?;
    }
    let (mut bytes, mut valid) = (0.0, true);
    for _ in 0..3 {
        r.skip(16)?;
        let image = r.qimage()?;
        valid &= image.is_some();
        bytes += decoded_image_bytes(image.map(|i| i.png));
    }
    Ok(SILHOUETTE_FIELDS + if valid { bytes } else { built_silhouette_bytes(rebuild_from) })
}

// ------------------------------------------------------------------ parts

/// Removed by their Finalize: DoorJig, WindowJig, LaunchTubeJig, CuttingJig, DecalJig (OpenShoresMain@5972fc2
/// src/lib/data/designs/auscparts.h:3801, 3904, 10510, 10614, 11402).
pub const JIG_TYPES: [u8; 5] = [DOOR_JIG, WINDOW_JIG, LAUNCH_TUBE_JIG, CUTTING_JIG, DECAL_JIG];

/// The fixed fields a MeshBase type's MemoryUsage adds after the face list (auscparts.cpp).
fn mesh_extra(ty: u8) -> f64 {
    match ty {
        ROOM => 1.0 + 1.0,                                     // AuScRoom: quint8 m_InitLight, bool m_IsSunlit (10208)
        NAV_LIGHT_LENS => SIZEOF_QCOLOR,                       // m_Color (20226)
        ROTATING_BEACON_LENS => SIZEOF_QCOLOR + SIZEOF_AUPOINT, // m_Color, m_RotationAxis (20351)
        STROBE_LENS => SIZEOF_QCOLOR,                          // m_Color (20460)
        SITE => 7.0,                                           // seven quint8 (26178)
        _ => 0.0,
    }
}

/// A quad (screen, station, icon) type's fixed fields after AuScScreen's (auscparts.cpp). Known limit: an Old Plan (94)
/// counts as its icon only; the rest of AuScOldPlan::MemoryUsage (OpenShoresMain@5972fc2
/// src/lib/data/designs/auscparts.cpp:28341-28352) isn't ported (model/old_plan.rs).
fn quad_extra(ty: u8) -> f64 {
    // AuScStation (15760): AuPoint m_Location, quint16 m_Module, AuPoint m_OperatorFacing, quint8 m_Position.
    const STATION: f64 = 24.0 + 2.0 + 24.0 + 1.0;
    // AuScConsole (17093): quint16 m_Module.
    const CONSOLE: f64 = 2.0;
    match ty {
        STATUS_LIFE_SUPPORT | PANEL_FTL_DRIVE | PANEL_WEAPON | BERTH_NAME => 2.0, // m_PartId (14818, 15054, 15521, 28492)
        STATION_ENGINEER => STATION + 1.0,                                       // m_WhichEffect (15986)
        STATION_FIRE_CONTROL => STATION + 24.0 + 1.0,                            // m_EmitLoc, m_WhichEffect (16118)
        STATION_MEDIC => STATION + 24.0 + 24.0 + 1.0,                            // m_PatientFacing, m_PatientLoc, m_PatientPos (16425)
        STATION_TRANSPORTER => STATION + 1.0,                                    // m_WhichEffect, + pads (16851)
        CONSOLE_ENGINEER => CONSOLE + 1.0,                                       // (17234)
        CONSOLE_FIRE_CONTROL => CONSOLE + 24.0 + 1.0,                            // (17359)
        CONSOLE_MEDIC => CONSOLE + 24.0 + 24.0 + 1.0,                            // (17651)
        CONSOLE_TRANSPORTER => CONSOLE + 1.0,                                    // + pads (18042)
        TROOP_POST | CITIZEN_POST | LIVESTOCK_POST => 1.0,                       // AuScPost: m_Position (18168)
        SPACE_VEHICLE_LAUNCHER => 24.0,                                          // m_ExitLoc (19215)
        LIGHT_BULB => SIZEOF_QCOLOR + 4.0 * 4.0,                                 // (21936)
        TREE | SHRUB => 2.0,                                                     // m_PlantCID (26351, 26493)
        STATION_COMMAND..=STATION_TRANSPORTER | STATION_DESIGNER => STATION,
        CONSOLE_COMMAND..=CONSOLE_TRANSPORTER => CONSOLE,
        _ => 0.0,
    }
}

/// A quad part's suffix-dependent memory: transporter pads (AuPointArray, sizeof(AuPoint) x capacity, OpenShoresMain@5972fc2
/// src/lib/math/aupoint.h:2240, appended one by one when streamed) and a sketch's file path (21429).
fn quad_variable(p: &Part, s: &[u8]) -> Result<f64, SohError> {
    let v = p.header.version;
    let at = match p.ty {
        SKETCH => return Ok(string_mem(Reader::new(s).qstring()?.as_ref())),
        STATION_TRANSPORTER => 1 + 24 + if v >= 0x01 { 2 } else { 0 } + if s.first().is_some_and(|has| has & 0x80 != 0) { 24 } else { 0 },
        CONSOLE_TRANSPORTER if v >= 0x01 => 2,
        CONSOLE_TRANSPORTER => 0,
        _ => return Ok(0.0),
    };
    Ok(SIZEOF_AUPOINT * qvector_append_capacity(s.get(at).copied().unwrap_or(0).into(), SIZEOF_AUPOINT))
}

/// A void's or barrier's faces and fields (format/parts.ts skipVoidTail).
fn void_mem(p: &Part, mesh: &Mesh, suffix: &[u8], layout: FaceLayout) -> Result<f64, SohError> {
    // AuScVoid (23394): faces, quint16 m_PartId, quint8 m_PartState.
    let mut mem = face_list_mem(mesh, layout) + 2.0 + 1.0;
    if p.ty == ROOM_VOID {
        mem += 1.0 + 1.0 + 24.0; // AuScRoomVoid: m_Access, m_GravityType, m_GravityUp (23765)
    }
    if p.ty == BARRIER {
        // AuScBarrier (25529): its silhouette, stored when has-what bit 0x40 is set; otherwise an empty (invalid) one.
        let mut r = Reader::new(suffix);
        let has = r.u8()?;
        if has & 0x80 != 0 {
            r.u16()?;
        }
        mem += if has & 0x40 != 0 { silhouette_mem(&mut r, p.header.version >= 0x0d, Some(mesh))? } else { SILHOUETTE_FIELDS + built_silhouette_bytes(Some(mesh)) };
    }
    Ok(mem)
}

/// Door, landing gear, lift or turret (format/parts.ts skipStateful): AuScStatePart::MemoryUsage (11193) and more.
fn state_mem(p: &Part, body: &StateBody, layout: FaceLayout) -> Result<Option<f64>, SohError> {
    state_mem_in(p, body, layout, Reader::new(&body.rest)).or_else(|_| {
        // Read again from the whole body, so that the refusal's offset is the body's.
        let mut w = Writer::new();
        write_state_body(&mut w, body)?;
        let pos = w.buf.len() - body.rest.len();
        state_mem_in(p, body, layout, Reader { data: &w.buf, pos })
    })
}

/// state_mem, with a reader at what follows the state meshes.
fn state_mem_in(p: &Part, body: &StateBody, layout: FaceLayout, mut r: Reader) -> Result<Option<f64>, SohError> {
    let v = p.header.version;
    let faces_of = |s: StateId| body.meshes.iter().find(|m| m.state == s).map(|m| &*m.mesh);
    // AuScLift::Finalize (13321-13336): a lift without its RoomVoid (3) state is removed; the DoorJig (1) and CarOriginal
    // (2) states are dropped.
    if p.ty == LIFT && faces_of(StateId(3)).is_none() {
        return Ok(None);
    }
    // AuScStatePart: quint8 m_State + per state mesh, sizeof(quint8) + its face list (11193-11200).
    let mut mem = 1.0;
    for m in body.meshes.iter().filter(|m| p.ty != LIFT || !matches!(m.state.0, 1 | 2)) {
        mem += 1.0 + face_list_mem(&m.mesh, layout);
    }
    match p.ty {
        DOOR => {
            // AuScDoor (11984): quint8 m_Access, quint8 m_DoorBits, QString m_StopName, AuPoint m_OpLoc1, m_OpLoc2, and the
            // closed-state silhouette (state 0).
            mem += 1.0 + 1.0 + 24.0 + 24.0;
            let closed = faces_of(StateId(0));
            if v < 0x02 {
                mem += SILHOUETTE_FIELDS + built_silhouette_bytes(closed);
            } else {
                mem += silhouette_mem(&mut r, v >= 0x0d, closed)?;
            }
            if v >= 0x06 {
                let has = r.u8()?;
                if v >= 0x0e && has & 0x01 != 0 {
                    r.u8()?;
                }
                if has & 0x02 != 0 {
                    mem += string_mem(r.qstring()?.as_ref());
                }
            }
        }
        LANDING_GEAR => {
            // AuScLandingGear (12531): per state silhouette, sizeof(quint8) + its MemoryUsage.
            for _ in 0..r.u8()? {
                let state = StateId(r.u8()?);
                mem += 1.0 + silhouette_mem(&mut r, v >= 0x0d, faces_of(state))?;
            }
        }
        LIFT => {
            // AuScLift (13641): quint8 m_GravityType, AuPoint m_GravityUp, the path segments, QString m_Stop, and per stop its
            // name + sizeof(AuMatrix4x4).
            mem += 1.0 + 24.0;
            mem += string_mem(r.qstring()?.as_ref());
            if v >= 0x13 {
                r.u8()?;
            }
            let has = r.u8()?;
            let mut stops = vec![];
            for _ in 0..has & 0x1f {
                let name = string_mem(r.qstring()?.as_ref());
                stops.push(name);
                mem += name + SIZEOF_AUMATRIX4X4;
                r.matrix()?;
            }
            // Finalize rebuilds the path segments (13338-13407): one per unordered pair of stops, each naming both stops.
            // This assumes every stop has a door and a path (the report errors otherwise).
            mem += SIZEOF_PATHSEGLIST;
            for (i, a) in stops.iter().enumerate() {
                for b in &stops[i + 1..] {
                    mem += PATH_SEG_FIELDS + a + b;
                }
            }
        }
        // AuScTurret (21210): nine AuPoints, four floats, quint8 m_GunnerPosition, quint16 m_Module.
        TURRET => mem += 9.0 * 24.0 + 4.0 * 4.0 + 1.0 + 2.0,
        _ => {}
    }
    Ok(Some(mem))
}

/// A path segment's fields and strings (format/parts.ts, the path family and pathSeg).
fn path_mem(p: &Part) -> Result<f64, SohError> {
    if p.ty == FENCE {
        // AuScFence (27322): quint32 m_DesignId, AuSegment m_Segment, quint8 m_Style.
        return Ok(4.0 + SIZEOF_AUSEGMENT + 1.0);
    }
    // AuScPath (24469): quint16 m_PartId, quint8 m_PartState, AuScPathSeg m_Segment; AuScPathLadder adds m_Facing.
    let mem = 2.0 + 1.0 + PATH_SEG_FIELDS + if p.ty == PATH_LADDER { 24.0 } else { 0.0 };
    // The stop names, from version 0x09, at the version the body was read at.
    if body_version(p) < 0x09 {
        return Ok(mem);
    }
    let stops = path_segment(p).and_then(|s| s.stops.as_ref());
    let [a, b] = stops.ok_or_else(|| SohError::new(format!("part {}: its path segment can't be read, so its memory size can't be measured", p.id)))?;
    Ok(mem + string_mem(a.as_ref()) + string_mem(b.as_ref()))
}

/// The part's MemoryUsage, or None when Finalize removes it. Kept on the part, by layout; a part that can't be measured
/// refuses each time it is asked. (`layout` is 'packed' when left out.)
pub fn part_memory_usage(p: &Arc<Part>, layout: Option<FaceLayout>) -> Result<Option<f64>, SohError> {
    let layout = layout.unwrap_or(FaceLayout::Packed);
    let held = &p.memo.get_or_init(Box::default).memory[layout as usize];
    if let Some(m) = held.get() {
        return Ok(*m);
    }
    let m = part_memory_now(p, layout)?;
    Ok(*held.get_or_init(|| m))
}

fn part_memory_now(p: &Part, layout: FaceLayout) -> Result<Option<f64>, SohError> {
    if JIG_TYPES.contains(&p.ty) || p.header.bits & BIT_OMIT != 0 {
        return Ok(None);
    }
    // AuScPart (680-689).
    let mem = PART_FIELDS + string_mem(p.header.arch_name.as_ref()) + string_mem(p.header.group.as_ref());
    Ok(Some(mem + match &p.body {
        // AuScScreen (OpenShoresMain@1c4a45c src/lib/data/designs/auscparts.cpp:14668-14673): AuScFaceQuad m_Face.
        PartBody::Quad { mesh, suffix } => faces_mem(mesh, layout) + quad_extra(p.ty) + quad_variable(p, suffix)?,
        PartBody::List { mesh, suffix } if matches!(p.ty, ENVIRONMENT_VOID | HULL_VOID | ROOM_VOID | BARRIER) => void_mem(p, mesh, suffix, layout)?,
        PartBody::List { mesh, suffix } => {
            // AuScMeshBase (9392): m_Faces. AuScHull (10012) and AuScWindow (12175): the silhouette.
            let faces = face_list_mem(mesh, layout) + mesh_extra(p.ty);
            faces + match p.ty {
                HULL | WINDOW if p.header.version >= 0x02 => silhouette_mem(&mut Reader::new(suffix), p.header.version >= 0x0d, Some(mesh))?,
                HULL | WINDOW => SILHOUETTE_FIELDS + built_silhouette_bytes(Some(mesh)),
                _ => 0.0,
            }
        }
        PartBody::State(body) => match state_mem(p, body, layout)? {
            Some(m) => m,
            None => return Ok(None),
        },
        PartBody::Path(_) => path_mem(p)?,
    }))
}

// ------------------------------------------------------------------ the design

/// The parts the game holds, in the file's order: the last of each id, as its QHash keeps them.
pub(crate) fn last_of_each_id(parts: &PartList) -> impl Iterator<Item = &Arc<Part>> {
    parts.iter().filter(|p| parts.held(p.id).is_some_and(|q| q.rev == p.rev))
}

/// estimate_memory_usage, split up. `layout` is for the figures the game printed before the new blueprint format only.
/// ('packed' when left out.)
pub fn memory_breakdown(d: &Arc<Design>, layout: Option<FaceLayout>) -> Result<MemoryBreakdown, SohError> {
    // AuDesign::MemoryUsage (OpenShoresMain@1c4a45c src/lib/data/designs/audesign.cpp:2702-2720). AuDesignTex::MemoryUsage
    // (OpenShoresMain@1c4a45c src/lib/data/designs/audesign.cpp:81-92) adds each slot's image, sizeof(QString m_ImageName)
    // and sizeof(quint16 m_TexLib).
    let (head, h) = (&d.head, &d.head.header);
    let mut design = SIZEOF_AUID + string_mem(head.arch_name.as_ref()) + string_mem(h.description.as_ref()) + 4.0 + string_mem(head.name.as_ref()) + 1.0;
    design += SIZEOF_AUDESIGNTEX * PALETTE_SLOTS + PALETTE_SLOTS * (SIZEOF_QSTRING + 2.0);
    let mut images = decoded_image_bytes(h.thumb.as_ref().map(|t| &*t.png.bytes));
    for slot in &h.slots {
        images += palette_image_bytes(slot.image.as_ref().map(|i| &*i.png.bytes));
    }

    // AuScParts::MemoryUsage (OpenShoresMain@1c4a45c src/lib/data/designs/auscparts.cpp:8706-8713): sizeof(quint16) for each
    // part's key + its MemoryUsage. One part per id, the last in the file, as the QHash holds them, item and vehicle spots
    // included: with faces counted whole, the Lancer's estimate is closer to the figure the game printed before the new
    // blueprint format with them (21,733,294 rather than 21,676,673 bytes, against the game's 21,779,129).
    let mut parts = PARTS_FIELDS;
    for p in last_of_each_id(&d.parts) {
        if let Some(m) = part_memory_usage(p, layout)? {
            parts += 2.0 + m;
        }
    }

    // The (sizeof(quint16) + sizeof(quint32)) x capacity of m_Bays and m_FTLDrives is left out: a few hundred bytes at most,
    // and the QHash bucket counts aren't known here.
    let spacecraft = if head.design_type == DesignType::Spacecraft { SC_DESIGN_FIELDS } else { 0.0 };
    Ok(MemoryBreakdown { design, images, parts, spacecraft, total: design + images + parts + spacecraft })
}

/// memory_breakdown's `parts` by part type: for each type Finalize keeps a part of, how many and their bytes (each part's
/// MemoryUsage and its quint16 key, the last part of an id, as memory_breakdown counts them), the most bytes first. The bytes
/// add up to `parts` less the parts container's own fields (PARTS_FIELDS).
pub fn memory_by_part_type(d: &Arc<Design>) -> Result<Vec<MemoryByPartTypeResult>, SohError> {
    let mut by_type: BTreeMap<u8, MemoryByPartTypeResult> = BTreeMap::new();
    for p in last_of_each_id(&d.parts) {
        if let Some(m) = part_memory_usage(p, None)? {
            let row = by_type.entry(p.ty).or_insert(MemoryByPartTypeResult { ty: p.ty, parts: 0.0, bytes: 0.0 });
            row.parts += 1.0;
            row.bytes += 2.0 + m;
        }
    }
    let mut all: Vec<_> = by_type.into_values().collect();
    all.sort_by(|a, b| b.bytes.total_cmp(&a.bytes));
    Ok(all)
}

/// The game's "bytes blueprint data" figure: AuScDesign::MemoryUsage (OpenShoresMain@1c4a45c
/// src/lib/data/designs/auscdesign.cpp:3115-3138) on the design as Finalize leaves it. Refuses when a part body doesn't decode.
pub fn estimate_memory_usage(d: &Arc<Design>) -> Result<f64, SohError> {
    Ok(memory_breakdown(d, None)?.total)
}
