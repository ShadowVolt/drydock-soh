// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The game's silhouettes (geometry/silhouette.ts): three pictures of a part, along z, y and x, that say what is solid,
//! as AuScSilhouette3d keeps and asks them (OpenShoresMain@5972fc2 src/lib/math/auscsilhouette.cpp). Here are the lookups
//! and the reading of stored ones; rasterise.rs paints them.

// The comparisons are the original's, NaN and all.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use super::recent::once;
use crate::format::binary::Reader;
use crate::format::errors::SohError;
use crate::format::part_types::{BARRIER, DOOR, HULL, LANDING_GEAR, WINDOW};
use crate::format::parts::{Part, PartBody, StateId};
use crate::format::units::FEET_PER_METER;
use crate::geometry::fill::Bits;
use crate::geometry::png::{decode_png, is_opaque_white, DecodedPng};
use crate::js::jsmath;
use crate::js::jsnum::{fround as to_f32, js_max, js_min};
use crate::model::body_common::body_version;
use crate::model::mat4::Mat4;
use crate::model::state_parts::{door_silhouette_start, gear_silhouette_starts, silhouette_has_margin};
use crate::model::transform::silhouette_at;
use crate::planned::Makers;
use crate::rev::Rev;
use crate::vec3::{Bounds, Vec2, Vec3};
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// One silhouette pixel is half a metre on a side (OpenShoresMain@5972fc2 src/lib/math/auscsilhouette.cpp:201-219).
pub const PIXEL_FT: f64 = 0.5 * FEET_PER_METER;

/// d_ObstructMargin, in feet (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:46): the margin every silhouette the game builds is painted with.
pub const OBSTRUCT_MARGIN_FT: f64 = 2.0;

/// One view of a silhouette: how far it reaches on the axis the view looks along, and its image, a bit a pixel. The XY
/// image is extruded along z between `min` and `max`, the XZ image along y, and the YZ image along x
/// (OpenShoresMain@5972fc2 src/lib/math/auscsilhouette.cpp:45-50).
#[derive(Clone)]
pub struct Plane {
    pub min: f64,
    pub max: f64,
    pub px: Bits,
}

/// A part's shadow on the three planes, as the game keeps it to say what is solid. Always an `Arc`: it lives in the
/// memo of the shape, the part or the state it was made from. Made by `Silhouette::new` alone.
#[derive(Clone)]
pub struct Silhouette {
    pub margin: f64,
    pub xy: Plane,
    pub xz: Plane,
    pub yz: Plane,
    /// A number for what it blocks by: movement.rs `path_deps`.
    pub(crate) rev: Rev,
    /// The lookup's matrices, worked out once.
    look: [Mat4; 3],
}

impl Silhouette {
    pub fn new(margin: f64, xy: Plane, xz: Plane, yz: Plane) -> Silhouette {
        // IsInside (OpenShoresMain@5972fc2 src/lib/math/auscsilhouette.cpp:91-109, 250-256).
        let dims = [&xy, &xz, &yz].map(|q| [f64::from(q.px.w), f64::from(q.px.h)]);
        let look = plane_matrices(&center_of(&xy, &xz, &yz), &dims, PlaneMatricesOrigin::Lookup);
        Silhouette { margin, xy, xz, yz, rev: Rev::mint(), look }
    }

    /// The box its extents make: IsInside is false on it and outside.
    pub fn extents(&self) -> Bounds {
        Bounds { min: [self.yz.min, self.xz.min, self.xy.min], max: [self.yz.max, self.xz.max, self.xy.max] }
    }

    /// Center (OpenShoresMain@5972fc2 src/lib/math/auscsilhouette.h:88).
    pub fn center(&self) -> Vec3 {
        center_of(&self.xy, &self.xz, &self.yz)
    }
}

fn center_of(xy: &Plane, xz: &Plane, yz: &Plane) -> Vec3 {
    [(yz.min + yz.max) / 2.0, (xz.min + xz.max) / 2.0, (xy.min + xy.max) / 2.0]
}

named! {
    pub enum PlaneMatricesOrigin {
        Paint = "paint",
        Lookup = "lookup",
    }
}

named! {
    pub enum IsInsidePlanePlane {
        Xy = "xy",
        Xz = "xz",
        Yz = "yz",
    }
}

// ------------------------------------------------------------------ the game's matrices (AuMatrix4x4)
// Column-major as in AuMatrix4x4 (C[12..14] is the translation), unlike model/mat4.rs. Every operation post-multiplies
// (this = this * M), so the last one applied is the first to act on a point.

const IDENT: Mat4 = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];

/// operator* (OpenShoresMain@5972fc2 src/lib/math/aumatrix4x4.h:171).
fn times(a: &Mat4, b: &Mat4) -> Mat4 {
    let mut o = [0.0; 16];
    for c in 0..4 {
        for r in 0..4 {
            o[c * 4 + r] = a[r] * b[c * 4] + a[4 + r] * b[c * 4 + 1] + a[8 + r] * b[c * 4 + 2] + a[12 + r] * b[c * 4 + 3];
        }
    }
    o
}

/// Translate (OpenShoresMain@5972fc2 src/lib/math/aumatrix4x4.h:1575).
fn translated(m: &Mat4, x: f64, y: f64, z: f64) -> Mat4 {
    let mut o = *m;
    for r in 0..4 {
        o[12 + r] = m[12 + r] + (m[r] * x + m[4 + r] * y + m[8 + r] * z);
    }
    o
}

/// Scale (OpenShoresMain@5972fc2 src/lib/math/aumatrix4x4.h:1517).
fn scaled(m: &Mat4, x: f64, y: f64, z: f64) -> Mat4 {
    let mut o = *m;
    for r in 0..4 {
        o[r] = m[r] * x;
        o[4 + r] = m[4 + r] * y;
        o[8 + r] = m[8 + r] * z;
    }
    o
}

/// RotateX / RotateY / RotateZ (OpenShoresMain@5972fc2 src/lib/math/aumatrix4x4.h:1278, 1351, 1424), angle in radians;
/// `at` is where cos, sin, -sin and cos go.
fn rotated(m: &Mat4, at: [usize; 4], a: f64) -> Mat4 {
    let (c, s) = (jsmath::cos(a), jsmath::sin(a));
    let mut t = IDENT;
    t[at[0]] = c;
    t[at[1]] = s;
    t[at[2]] = -s;
    t[at[3]] = c;
    times(m, &t)
}
const ABOUT_X: [usize; 4] = [5, 6, 9, 10];
const ABOUT_Y: [usize; 4] = [0, 8, 2, 10];
const ABOUT_Z: [usize; 4] = [0, 1, 4, 5];

/// @internal Project (OpenShoresMain@5972fc2 src/lib/math/aumatrix4x4.h:857), x and y only; these matrices are affine (w = 1).
#[inline(always)]
pub fn project(m: &Mat4, p: &Vec3) -> Vec2 {
    let [x, y, z] = *p;
    [m[0] * x + m[4] * y + m[8] * z + m[12], m[1] * x + m[5] * y + m[9] * z + m[13]]
}

/// FROUND(v, 1.) (OpenShoresMain@5972fc2 src/lib/math/aumath.h:46), then the (int) cast in IsPointInSilhouette: round half away from zero.
#[inline(always)]
fn fround(v: f64) -> f64 {
    (v + if v > 0.0 { 0.5 } else { -0.5 }).trunc()
}

/// @internal The world-to-pixel matrices for the XY, XZ and YZ images of a silhouette centered at `c` with images of
/// `dims` ([width, height] each): the model matrices Build and IsInside both make (OpenShoresMain@5972fc2 src/lib/math/auscsilhouette.cpp:56-72, 91-109),
/// each combined with a projection that puts the origin at the image center at 2 / d_FeetPerMeter pixels per foot.
/// PaintSilhouette's origin is the double pxwid/2 (OpenShoresMain@5972fc2 src/lib/math/auscsilhouette.cpp:217, `Paint`); IsPointInSilhouette's is
/// img.width()/2 and img.height()/2 in int arithmetic (OpenShoresMain@5972fc2 src/lib/math/auscsilhouette.cpp:252, `Lookup`), so it truncates. Ported as is: see in_plane.
pub fn plane_matrices(c: &Vec3, dims: &[Vec2], origin: PlaneMatricesOrigin) -> [Mat4; 3] {
    const TURN: f64 = -std::f64::consts::PI / 2.0;
    let models = [IDENT, rotated(&IDENT, ABOUT_X, TURN), rotated(&rotated(&IDENT, ABOUT_Z, TURN), ABOUT_Y, TURN)];
    let half = |n: f64| if origin == PlaneMatricesOrigin::Lookup { (n / 2.0).trunc() } else { n / 2.0 };
    std::array::from_fn(|i| {
        let to_pixels = scaled(&translated(&IDENT, half(dims[i][0]), half(dims[i][1]), 0.0), 2.0 / FEET_PER_METER, 2.0 / FEET_PER_METER, 1.0);
        times(&to_pixels, &translated(&models[i], -c[0], -c[1], -c[2]))
    })
}

/// IsPointInSilhouette (OpenShoresMain@5972fc2 src/lib/math/auscsilhouette.cpp:248-267). Known game quirk, ported as is: Qt paints pixel i over
/// [i, i + 1) around the origin n/2, while the lookup rounds to the nearest index around the origin trunc(n/2)
/// (OpenShoresMain@5972fc2 src/lib/math/auscsilhouette.cpp:252).
/// Along an odd-length image axis the two offsets cancel (the lookup reads pixel floor(u) for painted coordinate u);
/// along an even-length axis the lookup reads half a pixel (0.82 ft) off from where PaintSilhouette drew. The margin
/// hides it except at sharp tips and on parts a few pixels across.
#[inline(always)]
fn in_plane(loc: &Vec3, img: &Plane, m: &Mat4) -> bool {
    let [px, py] = project(m, loc);
    let (x, y) = (fround(px), fround(py));
    x >= 0.0 && x < f64::from(img.px.w) && y >= 0.0 && y < f64::from(img.px.h) && img.px.get(x as u32, y as u32)
}

/// @internal The lookup's world-to-pixel matrices for the XY, XZ and YZ images of `s`, cached (see plane_matrices).
pub fn lookup_matrices(s: &Arc<Silhouette>) -> [Mat4; 3] {
    s.look
}

/// AuScSilhouette3d::IsInside (OpenShoresMain@5972fc2 src/lib/math/auscsilhouette.cpp:77-112).
pub fn is_inside_silhouette(s: &Arc<Silhouette>, loc: &Vec3) -> bool {
    // IsValid is implied: a Silhouette always has its three images.
    if loc[2] <= s.xy.min || loc[2] >= s.xy.max || loc[1] <= s.xz.min || loc[1] >= s.xz.max || loc[0] <= s.yz.min || loc[0] >= s.yz.max {
        return false;
    }
    in_plane(loc, &s.xy, &s.look[0]) && in_plane(loc, &s.xz, &s.look[1]) && in_plane(loc, &s.yz, &s.look[2])
}

/// The columns and rows an image's set pixels lie in, first and last; None when none is set.
fn set_box(b: &Bits) -> Option<[u32; 4]> {
    let stride = b.stride();
    let mut out: Option<[u32; 4]> = None;
    for (y, row) in b.words.chunks_exact(stride.max(1)).enumerate() {
        let Some(first) = row.iter().position(|w| *w != 0) else { continue };
        let last = row.iter().rposition(|w| *w != 0).unwrap_or(first);
        let (x0, x1) = (first as u32 * 64 + row[first].trailing_zeros(), last as u32 * 64 + 63 - row[last].leading_zeros());
        let o = out.get_or_insert([x0, x1, y as u32, y as u32]);
        *o = [o[0].min(x0), o[1].max(x1), o[2], y as u32];
    }
    out
}

/// The axis with the largest of an image row's three factors: the matrices only turn by quarter turns, so the row follows
/// one world axis.
pub(super) fn axis_of(m: &Mat4, row: usize) -> (usize, f64) {
    let a = [m[row], m[4 + row], m[8 + row]];
    let mut k = 0;
    for i in 1..3 {
        if a[i].abs() > a[k].abs() {
            k = i;
        }
    }
    (k, a[k])
}

/// The box of a silhouette's solid pixels: on each axis, the stretch the lookup (lookup_matrices, fround) reads solid
/// pixels over in the two images that see that axis, within the extents IsInside tests along it. None when an image
/// has no solid pixel, or the stretches don't overlap: then IsInside holds nowhere.
pub fn silhouette_box(s: &Arc<Silhouette>) -> Option<Bounds> {
    // x is extruded by the YZ image's extents, y by the XZ image's, z by the XY image's (is_inside_silhouette).
    let Bounds { mut min, mut max } = s.extents();
    for (img, m) in [&s.xy, &s.xz, &s.yz].into_iter().zip(&s.look) {
        let [x0, x1, y0, y1] = set_box(&img.px)?;
        // Pixel i is read for the projected coordinate from i - 0.5 to i + 0.5 (fround), a stretch of that world axis.
        for (row, lo, hi) in [(0, x0, x1), (1, y0, y1)] {
            let (k, a) = axis_of(m, row);
            let w0 = (f64::from(lo) - 0.5 - m[12 + row]) / a;
            let w1 = (f64::from(hi) + 0.5 - m[12 + row]) / a;
            min[k] = js_max(min[k], js_min(w0, w1));
            max[k] = js_min(max[k], js_max(w0, w1));
        }
    }
    (0..3).all(|k| min[k] <= max[k]).then_some(Bounds { min, max })
}

/// One of IsInside's three image tests on its own (see is_inside_silhouette): the pixel `loc` falls on in the XY, XZ or
/// YZ image, without the extents test along the axis the image is seen down. A point is inside the silhouette only when
/// all three images hold it, and the YZ image's pixel doesn't change along a straight walk in x (nor the XZ image's along
/// y), so a walk that the image doesn't hold at one point never enters the silhouette.
pub fn is_inside_plane(s: &Arc<Silhouette>, loc: &Vec3, plane: IsInsidePlanePlane) -> bool {
    match plane {
        IsInsidePlanePlane::Xy => in_plane(loc, &s.xy, &s.look[0]),
        IsInsidePlanePlane::Xz => in_plane(loc, &s.xz, &s.look[1]),
        IsInsidePlanePlane::Yz => in_plane(loc, &s.yz, &s.look[2]),
    }
}

use super::rasterise::fuzzy_eq;

/// AuPoint::PointOnSegment (OpenShoresMain@5972fc2 src/lib/math/aupoint.h:1399): the point of segment a-b closest to `p`.
pub(crate) fn point_on_segment(p: &Vec3, a: &Vec3, b: &Vec3) -> Vec3 {
    let s = crate::vec3::sub(b, a);
    let len = crate::vec3::length(&s);
    if len == 0.0 {
        return *a;
    }
    let d = ((p[0] - a[0]) * s[0] + (p[1] - a[1]) * s[1] + (p[2] - a[2]) * s[2]) / len;
    if d <= 0.0 {
        return *a;
    }
    if d >= len {
        return *b;
    }
    [a[0] + (s[0] * d) / len, a[1] + (s[1] * d) / len, a[2] + (s[2] * d) / len]
}

/// AuScSilhouette3d::IsPathBlocked (OpenShoresMain@5972fc2 src/lib/math/auscsilhouette.cpp:114-148): a move from `from` to `to` is blocked when the point
/// of the move closest to the silhouette's center lies strictly between the ends and inside (so nothing phases through
/// a whole part in one step), or when `to` is inside and so is the point margin + 0.1 m further on (so whoever is
/// already inside can walk out).
pub fn silhouette_path_blocked(s: &Arc<Silhouette>, from: &Vec3, to: &Vec3) -> bool {
    if !fuzzy_eq(from, to) {
        let po = point_on_segment(&s.center(), from, to);
        if !fuzzy_eq(&po, to) && !fuzzy_eq(&po, from) && is_inside_silhouette(s, &po) {
            return true;
        }
    }
    if !is_inside_silhouette(s, to) {
        return false;
    }
    // v.Unit(m_Margin + d_FeetPerMeter / 10) (OpenShoresMain@5972fc2 src/lib/math/aupoint.h:665): a zero vector becomes (len, 0, 0).
    let mut v = crate::vec3::sub(to, from);
    let mut len = s.margin + FEET_PER_METER / 10.0;
    let vlen = crate::vec3::length(&v);
    if vlen != 0.0 {
        if vlen != 1.0 {
            len /= vlen;
        }
        if len != 1.0 {
            v = crate::vec3::scale(&v, len);
        }
    } else {
        v[0] = len;
    }
    is_inside_silhouette(s, &[to[0] + v[0], to[1] + v[1], to[2] + v[2]])
}

// ------------------------------------------------------------------ stored silhouettes

/// One image's pixels as solid bits. The game counts a pixel as inside when it is opaque white
/// (OpenShoresMain@5972fc2 src/lib/math/auscsilhouette.cpp:266); the stored images are 1-bit with palette [black, white], so palette index 1 is solid.
/// Checked against the shipped blueprints:, "Collision model".
fn plane_bits(png: &[u8]) -> Result<Bits, SohError> {
    let img = decode_png(png, None)?;
    let mut out = Bits::new(img.width, img.height);
    let (stride, d) = (out.stride(), img.bit_depth as u32);
    // Palette images of 1, 2 or 4 bits (the game's are 1-bit): which indices are opaque white, then the rows, a byte at a
    // time for one bit. The same answer as is_opaque_white for each pixel.
    let white: Vec<bool> = if img.color_type == 3.0 && d < 8 {
        (0..1u8 << d)
            .map(|k| is_opaque_white(&DecodedPng { width: 1, height: 1, rows: vec![vec![k << (8 - d)]], palette: img.palette.clone(), transparency: img.transparency.clone(), ..img }, 0, 0))
            .collect()
    } else {
        vec![]
    };
    for (y, (row, words)) in img.rows.iter().zip(out.words.chunks_exact_mut(stride)).enumerate() {
        if let [zero, one] = white[..] {
            let pick = |b: u8| (if one { b } else { 0 }) | (if zero { !b } else { 0 });
            for (word, bytes) in words.iter_mut().zip(row.chunks(8)) {
                *word = bytes.iter().enumerate().fold(0, |w, (i, b)| w | u64::from(pick(*b).reverse_bits()) << (8 * i));
            }
            let over = img.width % 64;
            if over != 0 {
                words[stride - 1] &= (1 << over) - 1;
            }
            continue;
        }
        for x in 0..img.width {
            let solid = if white.is_empty() {
                is_opaque_white(&img, x, y as u32)
            } else {
                let bit = x * d;
                white[usize::from(row[bit as usize >> 3] >> (8 - d - (bit & 7))) & (white.len() - 1)]
            };
            words[x as usize / 64] |= u64::from(solid) << (x % 64);
        }
    }
    Ok(out)
}

/// AuScSilhouette3d::operator<< (OpenShoresMain@5972fc2 src/lib/math/auscsilhouette.cpp:304-316), or ReadOld (OpenShoresMain@5972fc2 src/lib/math/auscsilhouette.cpp:318-331) before
/// part version 0x0D, whose margin is d_FeetPerMeter as a float. None when any image is null (IsValid,
/// OpenShoresMain@5972fc2 src/lib/math/auscsilhouette.cpp:16-19).
fn read_silhouette(b: &[u8], at: usize, is_new: bool) -> Result<Option<Arc<Silhouette>>, SohError> {
    let mut r = Reader { data: b, pos: at };
    let margin = if is_new { f64::from(r.f32()?) } else { to_f32(FEET_PER_METER) };
    let mut planes = Vec::with_capacity(3);
    let mut valid = true;
    for _ in 0..3 {
        let (max, min) = (r.f64()?, r.f64()?);
        let Some(image) = r.qimage()? else {
            valid = false;
            continue;
        };
        if valid {
            planes.push(Plane { min, max, px: plane_bits(image.png)? });
        }
    }
    let Ok([xy, xz, yz]) = <[Plane; 3]>::try_from(planes) else { return Ok(None) };
    Ok(Some(Arc::new(Silhouette::new(margin, xy, xz, yz))))
}

// Where a door's and landing gear's silhouettes sit in their bodies, and which layout they have, is model/state_parts'
// (door_silhouette_start, gear_silhouette_starts, silhouette_has_margin), which decode_door and decode_landing_gear read
// them by; here their images are decoded. Each reads only as far as its silhouette, so bytes after it that don't decode
// don't hide it.

fn decode(p: &Part, state: Option<StateId>) -> Result<Option<Arc<Silhouette>>, SohError> {
    let v = body_version(p);
    match &p.body {
        PartBody::List { suffix, .. } if matches!(p.ty, HULL | WINDOW | BARRIER) => match silhouette_at(p) {
            Some((at, is_new)) if at < suffix.len() => read_silhouette(suffix, at, is_new),
            _ => Ok(None),
        },
        // After its state meshes (AuScDoor::operator<<, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:11263-11372).
        PartBody::State(s) if p.ty == DOOR => match door_silhouette_start(v) {
            Some(at) => read_silhouette(&s.rest, at, silhouette_has_margin(v)),
            None => Ok(None),
        },
        // After its state meshes (AuScLandingGear::operator<<, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:12209-12229).
        // Only the requested state's images are decoded, so a bad image in another state doesn't affect it.
        // QHash::insert replaces: the last entry for a state wins.
        PartBody::State(s) if p.ty == LANDING_GEAR => match gear_silhouette_starts(&s.rest, v)?.entries.iter().rfind(|e| Some(e.0) == state) {
            Some(e) => read_silhouette(&s.rest, e.1, silhouette_has_margin(v)),
            None => Ok(None),
        },
        _ => Ok(None),
    }
}

/// The states landing gear stores a silhouette for (the keys of m_StateSilhouettes, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:12209-12229), in file order without repeats; empty when none or the body doesn't decode.
pub fn gear_silhouette_states(p: &Arc<Part>) -> Result<Vec<StateId>, SohError> {
    let mut out = vec![];
    if let (LANDING_GEAR, PartBody::State(s)) = (p.ty, &p.body) {
        for (st, _) in gear_silhouette_starts(&s.rest, body_version(p)).map(|g| g.entries).unwrap_or_default() {
            if !out.contains(&st) {
                out.push(st);
            }
        }
    }
    Ok(out)
}

/// The silhouette stored in a hull (4), window (7), barrier (77, has-what bit 0x40), door (6) or landing gear (8);
/// None when the part has none, any image is null, or the bytes don't decode. A door has one silhouette, built from
/// its closed state (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:11547-11555). Landing gear keeps one per state (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:12348-12355):
/// `state` picks it, by default the state the part is in (as AuScLandingGear::IsPathBlocked uses m_State). Cached per
/// part.
pub fn silhouette_of(p: &Arc<Part>, state: Option<StateId>) -> Result<Option<Arc<Silhouette>>, SohError> {
    let memo = p.memo.get_or_init(Box::default);
    if let (LANDING_GEAR, PartBody::State(s)) = (p.ty, &p.body) {
        let st = state.unwrap_or(s.current);
        return Ok(memo.gear_stored.get_or(st, || decode(p, Some(st)).ok().flatten()));
    }
    Ok(once(&memo.stored, || Ok(decode(p, None).ok().flatten()))?.clone())
}
