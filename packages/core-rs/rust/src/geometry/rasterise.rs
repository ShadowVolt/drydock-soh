// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! Painting silhouettes as the game does (geometry/rasterise.ts): a face's triangles (AuScFace), PaintSilhouette
//! (OpenShoresMain@5972fc2 src/lib/math/auscsilhouette.cpp) on fill.rs's painter, and which other parts a hull's
//! silhouette folds in (AuScHull::RefreshObstructionsCache).

// The comparisons are the original's, NaN and all.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::format::clamp::FaceOf;
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::{DOOR, LIFT, ROOM, ROOM_VOID, WINDOW};
use crate::format::parts::{Part, PartBody, PartId, StateId, BIT_OMIT};
use crate::format::units::{FEET_PER_METER, HULL_SIZE_LIMIT_FT};
use crate::geometry::fill::{fill_polygon, stroke_cosmetic_path, Bits, FillRule};
use crate::geometry::silhouette::{is_inside_silhouette, plane_matrices, project, Plane, PlaneMatricesOrigin, Silhouette, OBSTRUCT_MARGIN_FT};
use crate::js::jsmath::hypot2;
use crate::js::jsnum::fround;
use crate::mesh::{Columns, Mesh, MeshBuilder};
use crate::model::bodies::lift_body;
use crate::model::index::{Box3, BoxTree};
use crate::model::mat4::Mat4;
use crate::model::state_parts::{DOOR_CLOSED, LIFT_CAR, LIFT_ROOM_VOID};
use crate::planned::Makers;
use crate::rev::Rev;
use crate::vec3::{box_of, cross, dot, each, lerp_weighted, sub, unit_div_or_x as unit, Bounds, Vec2, Vec3};
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

// ------------------------------------------------------------------ faces to triangles (AuScFace)

/// OpenShoresMain@5972fc2 src/lib/math/aumath.h:151.
pub const FUZZ: f64 = 0.00001;

pub type Tri = [Vec3; 3];

/// Within FUZZ of zero.
#[inline(always)]
pub fn fuzzy_zero(v: f64) -> bool {
    v.abs() <= FUZZ
}

/// The same point within FUZZ on each axis.
#[inline(always)]
pub fn fuzzy_eq(a: &Vec3, b: &Vec3) -> bool {
    fuzzy_zero(a[0] - b[0]) && fuzzy_zero(a[1] - b[1]) && fuzzy_zero(a[2] - b[2])
}

/// AuScTri::RecalcNormal (OpenShoresMain@5972fc2 src/lib/math/auscface.h:797).
#[inline]
pub fn tri_normal(t: &[Vec3; 3]) -> Vec3 {
    unit(&cross(&unit(&sub(&t[2], &t[0])), &unit(&sub(&t[1], &t[0]))))
}

/// AuScTri::Collapsed (OpenShoresMain@5972fc2 src/lib/math/auscface.cpp:487).
#[inline]
pub fn tri_collapsed(t: &[Vec3; 3]) -> bool {
    if fuzzy_eq(&t[0], &t[1]) || fuzzy_eq(&t[1], &t[2]) || fuzzy_eq(&t[2], &t[0]) {
        return true;
    }
    // The game's exact rule, `fabs(v1.Dot(v2)) == 1.` (OpenShoresMain@5972fc2 src/lib/math/auscface.cpp:497-498), deliberately not fuzzy: the
    // source comments out the fuzzy IsParallel as "too fuzzy" (OpenShoresMain@5972fc2 src/lib/math/auscface.cpp:499). Most off-axis collinear triangles round to just under 1 and are
    // kept, by the game and here. Don't swap in a tolerance: the checks and clean_faces must judge as the game does.
    dot(&unit(&sub(&t[1], &t[0])), &unit(&sub(&t[2], &t[0]))).abs() == 1.0
}

/// A face's stored triangles, one by one, with no list made.
#[inline]
pub fn each_tri(f: FaceOf<'_>) -> impl ExactSizeIterator<Item = Tri> + Clone + '_ {
    f.0.shape.pos.view().tris_of(f.0.tris(f.1)).map(|[a, b, c]| [*a, *b, *c])
}

/// Every stored triangle of a mesh.
#[inline]
pub fn mesh_tris(m: &Mesh) -> impl ExactSizeIterator<Item = Tri> + Clone + '_ {
    m.shape.pos.view().tris().map(|[a, b, c]| [*a, *b, *c])
}

/// A face's stored triangles.
pub fn tris_of(f: FaceOf<'_>) -> Vec<[Vec3; 3]> {
    each_tri(f).collect()
}

/// AuScFace::Collapsed: a triangle's, both of a quad's (OpenShoresMain@5972fc2 src/lib/math/auscface.cpp:2420), all of a polygon's (OpenShoresMain@5972fc2 src/lib/math/auscface.cpp:3156).
pub fn face_collapsed(f: FaceOf<'_>) -> bool {
    each_tri(f).all(|t| tri_collapsed(&t))
}

/// Which side of the line a-b the point is on: -1, 0 or 1 (SideOfLine_2D, OpenShoresMain@1c4a45c
/// src/lib/math/aupoint.h:1466-1479).
#[inline(always)]
pub(crate) fn side(x: f64, y: f64, ax: f64, ay: f64, bx: f64, by: f64) -> i32 {
    let c = (ax - x) * (by - y) - (bx - x) * (ay - y);
    i32::from(c > 0.0) - i32::from(c < 0.0)
}

/// AuPoint::InTriangle with bClockwiseOnly false (OpenShoresMain@1c4a45c src/lib/math/aupoint.h:1745-1756), by
/// SideOfLine_2D's signs, on two axes alone. Also AuPoint::InTriangleFuzzy (:1726-1740): its tolerance is compared
/// against those -1, 0 or 1 signs, so it changes nothing and the two are the same test.
#[inline(always)]
pub(crate) fn in_triangle2(x: f64, y: f64, a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> bool {
    let s = [side(x, y, a[0], a[1], b[0], b[1]), side(x, y, b[0], b[1], c[0], c[1]), side(x, y, c[0], c[1], a[0], a[1])];
    (s[0] <= 0 && s[1] <= 0 && s[2] <= 0) || (s[0] >= 0 && s[1] >= 0 && s[2] >= 0)
}

/// Whether `v` lies off all of 0, `a` and `b`, on one side of them, by more than FUZZ: the test of a triangle's extents in
/// its plane, by FuzzyLessThan and FuzzyGreaterThan (OpenShoresMain@1c4a45c src/lib/math/aumath.h:181-196).
#[inline(always)]
pub(crate) fn beyond(v: f64, a: f64, b: f64) -> bool {
    (0.0 - v > FUZZ && a - v > FUZZ && b - v > FUZZ) || (v - 0.0 > FUZZ && v - a > FUZZ && v - b > FUZZ)
}

/// AuPoint::InTriangleFuzzy_3D with the triangle's normal and a plane tolerance of FUZZ (OpenShoresMain@1c4a45c
/// src/lib/math/aupoint.cpp:397-450; d_InTrianglePlaneTol, OpenShoresMain@1c4a45c src/lib/math/auscface.h:26). A triangle
/// level in z (its three z exactly equal) is tested in x and y alone, whatever the point's z. Otherwise the point must be
/// within FUZZ of the triangle's plane, inside the triangle's extents along two axes in that plane (fuzzily), then inside
/// the triangle in those axes.
pub(crate) fn in_triangle_fuzzy_3d(p: &Vec3, t: &Tri, n: &Vec3) -> bool {
    let [f1, f2, f3] = t;
    if f1[2] == f2[2] && f2[2] == f3[2] {
        return in_triangle2(p[0], p[1], [f1[0], f1[1]], [f2[0], f2[1]], [f3[0], f3[1]]);
    }
    let v = sub(p, f1);
    if dot(&v, n).abs() > FUZZ {
        return false;
    }
    let (v2, v3) = (sub(f2, f1), sub(f3, f1));
    let vx = unit(&v3);
    let (t2x, t3x, tx) = (dot(&v2, &vx), dot(&v3, &vx), dot(&v, &vx));
    if beyond(tx, t2x, t3x) {
        return false;
    }
    let vy = unit(&cross(n, &vx));
    let (t2y, t3y, ty) = (dot(&v2, &vy), dot(&v3, &vy), dot(&v, &vy));
    !beyond(ty, t2y, t3y) && in_triangle2(tx, ty, [0.0, 0.0], [t2x, t2y], [t3x, t3y])
}

/// A quad triangle's ContainsFuzzy: point `v` in triangle `t` (AuScTriOps, OpenShoresMain@1c4a45c
/// src/lib/math/auscface.h:1978-1981; ContainsFuzzyP, :750-753).
pub fn tri_contains_fuzzy(t: &Tri, v: &Vec3) -> bool {
    in_triangle_fuzzy_3d(v, t, &tri_normal(t))
}

/// AuScFace::Triangles. A tri face gives its triangle and a polygon all of its triangles (OpenShoresMain@5972fc2 src/lib/math/auscface.h:2079,
/// 2683). A quad (AuScFaceQuad::Triangles, OpenShoresMain@1c4a45c src/lib/math/auscface.cpp:2952-2996; its triangles
/// are ll, ul, ur and ur, lr, ll, OpenShoresMain@1c4a45c src/lib/math/auscface.h:2582) gives the other triangle when one is collapsed. A planar one gives its
/// two triangles, unless a vertex was dragged into the other triangle (the first triangle fuzzily holds the second's
/// middle corner, or the second the first's): then it is split across the other diagonal, as lr, ll, ul and ul, ur, lr
/// (OpenShoresMain@1c4a45c src/lib/math/auscface.cpp:2966-2982). One that isn't planar gives four triangles meeting at the average center. The game's volume
/// silhouettes (build_silhouette) and fit_to_reference's masks (fit/outline.rs) both split by this.
pub fn face_triangles(f: FaceOf<'_>, out: &mut Vec<[Vec3; 3]>) {
    let mut ts = each_tri(f);
    if f.0.kind(f.1) != 2 || ts.len() != 2 {
        out.extend(ts);
        return;
    }
    let (Some(t1), Some(t2)) = (ts.next(), ts.next()) else { return };
    if tri_collapsed(&t1) {
        out.push(t2);
        return;
    }
    if tri_collapsed(&t2) {
        out.push(t1);
        return;
    }
    // IsPlane (OpenShoresMain@1c4a45c src/lib/math/auscface.cpp:2881-2889).
    if fuzzy_zero(dot(&sub(&t2[1], &t1[0]), &tri_normal(&t1))) {
        if tri_contains_fuzzy(&t1, &t2[1]) || tri_contains_fuzzy(&t2, &t1[1]) {
            out.extend([[t2[1], t1[0], t1[1]], [t1[1], t2[0], t2[1]]]);
        } else {
            out.extend([t1, t2]);
        }
        return;
    }
    let c1 = lerp_weighted(&t1[0], &t2[0], 0.5);
    let c2 = lerp_weighted(&t1[1], &t2[1], 0.5);
    let cp = lerp_weighted(&c1, &c2, 0.5);
    out.extend([[t1[0], t1[1], cp], [t1[1], t1[2], cp], [t2[0], t2[1], cp], [t2[1], t2[2], cp]]);
}

// ------------------------------------------------------------------ painting

// The aliased fill and the one-pixel pen are fill.rs's. What follows is how the game drives them (PaintSilhouette) and
// the wide pen, which is built on the fill.

/// QPointF operator== (qpoint.h): qFuzzyIsNull on each difference, |d| <= 1e-12.
fn same_spot(a: &Vec2, b: &Vec2) -> bool {
    (a[0] - b[0]).abs() <= 1e-12 && (a[1] - b[1]).abs() <= 1e-12
}

/// Strokes a triangle's first two sides with a pen `hw` pixels either side, as QStroker does for QPen's defaults
/// (Qt::SquareCap, Qt::BevelJoin): each segment is a rectangle 2 * hw wide, the joint gets a bevel triangle on the outside
/// of the turn, and the two ends are extended by hw (square caps). Zero-length segments are skipped. A subpath that
/// ends where it starts is closed: no caps, and its first point gets a join instead.
fn stroke_wide(out: &mut Bits, raw: &[Vec2; 3], hw: f64) {
    let mut pts = [[0.0; 2]; 3];
    let mut n = 0;
    for p in raw {
        if n == 0 || !same_spot(&pts[n - 1], p) {
            pts[n] = *p;
            n += 1;
        }
    }
    if n < 2 {
        return;
    }
    let pts = &pts[..n];
    let closed = same_spot(&pts[0], &pts[n - 1]);
    let nseg = n - 1;
    let mut dirs = [[0.0; 2]; 2];
    for k in 0..nseg {
        let d = [pts[k + 1][0] - pts[k][0], pts[k + 1][1] - pts[k][1]];
        let len = hypot2(d[0], d[1]);
        dirs[k] = [d[0] / len, d[1] / len];
    }
    let mut fill = |poly: &[Vec2]| fill_polygon(poly, FillRule::OddEven, out);
    for k in 0..nseg {
        let [dx, dy] = dirs[k];
        let (nx, ny) = (-dy * hw, dx * hw);
        let (a, b) = (pts[k], pts[k + 1]);
        let ca = if !closed && k == 0 { hw } else { 0.0 };
        let cb = if !closed && k == nseg - 1 { hw } else { 0.0 };
        let (ax, ay, bx, by) = (a[0] - dx * ca, a[1] - dy * ca, b[0] + dx * cb, b[1] + dy * cb);
        fill(&[[ax + nx, ay + ny], [bx + nx, by + ny], [bx - nx, by - ny], [ax - nx, ay - ny]]);
    }
    let mut join = |p: &Vec2, d1: &Vec2, d2: &Vec2| {
        let turn = d1[0] * d2[1] - d1[1] * d2[0];
        if turn == 0.0 {
            return;
        }
        // The outside of the turn is to the right of a left turn (positive cross) and to the left of a right turn.
        let s = if turn > 0.0 { -1.0 } else { 1.0 };
        fill(&[*p, [p[0] - d1[1] * hw * s, p[1] + d1[0] * hw * s], [p[0] - d2[1] * hw * s, p[1] + d2[0] * hw * s]]);
    };
    if nseg > 1 {
        join(&pts[1], &dirs[0], &dirs[1]);
        if closed {
            join(&pts[0], &dirs[1], &dirs[0]);
        }
    }
}

/// An image's side in pixels: ceil(length / 0.5 m), at least 1.
fn pixels(len: f64) -> f64 {
    (len / (FEET_PER_METER / 2.0)).ceil().max(1.0)
}

/// PaintSilhouette (OpenShoresMain@5972fc2 src/lib/math/auscsilhouette.cpp:201-246): a Format_Mono image of ceil(width / 0.5 m) by ceil(height / 0.5 m)
/// pixels, at least 1 by 1, with each triangle drawn as a QPainterPath polygon: filled, and stroked with a pen of
/// width (margin * 2) / 0.5 m pixels. QPainterPath::addPolygon leaves the subpath open, so the edge from the third
/// vertex back to the first is filled but not stroked. A pen of width 0 (margin 0) is Qt's one-pixel cosmetic pen.
fn paint(tris: &[Tri], m: &Mat4, dims: Vec2, margin: f64, min: f64, max: f64) -> Plane {
    let penwid = fround(fround(margin * 2.0) / (FEET_PER_METER / 2.0));
    let polys = tris.iter().map(|t| [project(m, &t[0]), project(m, &t[1]), project(m, &t[2])]);
    Plane { min, max, px: paint_triangles(dims[0] as u32, dims[1] as u32, polys, penwid) }
}

/// PaintSilhouette's loop (OpenShoresMain@5972fc2 src/lib/math/auscsilhouette.cpp:225-245) in pixel coordinates: each triangle filled, then stroked with a
/// pen `penwid` pixels wide (0: the cosmetic pen), into a new `width` x `height` image.
pub fn paint_triangles(width: u32, height: u32, polys: impl IntoIterator<Item = [Vec2; 3]>, penwid: f64) -> Bits {
    let mut bits = Bits::new(width, height);
    let hw = penwid / 2.0;
    // How far past a polygon's box its fill and stroke can reach, in pixels: the stroke's half width, its square caps and
    // bevels (at most hw * sqrt 2 out), and the rounding to pixels, with room to spare.
    let pad = (hw * 1.5).ceil() + 2.0;
    for poly in polys {
        // Painting only ever sets pixels, and each polygon's fill and stroke stay within its box widened by `pad`: when
        // every pixel there is already set, painting it changes nothing, so it is skipped (the same image, sooner).
        if covered(&bits, &poly, pad) {
            continue;
        }
        fill_polygon(&poly, FillRule::OddEven, &mut bits);
        if hw > 0.0 {
            stroke_wide(&mut bits, &poly, hw);
        } else {
            stroke_cosmetic_path(&poly, &mut bits);
        }
    }
    bits
}

/// Whether every pixel of `bits` in `poly`'s box widened by `pad` pixels (clipped to the image) is set. False for a
/// point that isn't finite, which is left to the painter.
fn covered(bits: &Bits, poly: &[Vec2; 3], pad: f64) -> bool {
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for p in poly {
        for k in 0..2 {
            if !(p[k] >= lo[k]) {
                lo[k] = p[k];
            }
            if !(p[k] <= hi[k]) {
                hi[k] = p[k];
            }
        }
    }
    if !(0..2).all(|k| lo[k].is_finite() && hi[k].is_finite()) {
        return false;
    }
    let from = each(lo, |x| (x.floor() - pad).max(0.0));
    let to = [(hi[0].floor() + pad).min(f64::from(bits.w) - 1.0), (hi[1].floor() + pad).min(f64::from(bits.h) - 1.0)];
    // Wholly outside the image: nothing would be painted, and the painter returns at once anyway.
    if from[0] > to[0] || from[1] > to[1] {
        return false;
    }
    let (x0, x1) = (from[0] as usize, to[0] as usize);
    let (first, last) = (!0u64 << (x0 % 64), !0u64 >> (63 - x1 % 64));
    let (a, b) = (x0 / 64, x1 / 64);
    bits.words.chunks_exact(bits.stride()).take(to[1] as usize + 1).skip(from[1] as usize).all(|row| {
        if a == b {
            return !row[a] & first & last == 0;
        }
        !row[a] & first == 0 && !row[b] & last == 0 && row[a + 1..b].iter().all(|w| *w == !0)
    })
}

/// AuScSilhouette3d::Build (OpenShoresMain@5972fc2 src/lib/math/auscsilhouette.cpp:21-75) from these triangles, as
/// build_silhouette has them from its faces.
///
/// A margin of 0 (the game's volume silhouettes, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:9863, 9915) paints with Qt's cosmetic one-pixel pen.
/// None too when a coordinate or the margin isn't finite, or when the
/// faces span more than the game's size bound (2 * HULL_SIZE_LIMIT_FT, 1600 m, plus the margin) on some axis, so no
/// absurd image is allocated: the game would paint any size, but such a part is past its bounds and Finalize refuses the
/// design ("Model is out of bounds", OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:618-663). PaintSilhouette is
/// sized for 1600 m ("Largest ship dimension is 1600m", OpenShoresMain@5972fc2 src/lib/math/auscsilhouette.cpp:204); within the bound the images are at most 3200 px plus the margin on a side.
pub fn silhouette_of_triangles(tris: &[Tri], margin: f64) -> Option<Arc<Silhouette>> {
    let mg = fround(margin);
    let Bounds { min, max } = box_of(tris.iter().flatten())?;
    // A coordinate or margin that isn't finite would make an image of absurd or NaN size; the game has no such input.
    if !mg.is_finite() || !tris.iter().flatten().flatten().all(|x| x.is_finite()) || (0..3).any(|a| max[a] - min[a] > 2.0 * HULL_SIZE_LIMIT_FT) {
        return None;
    }
    let (lo, hi) = (min.map(|x| x - mg), max.map(|x| x + mg));
    // float xlen = max.x - min.x + margin*2 (OpenShoresMain@5972fc2 src/lib/math/auscsilhouette.cpp:52-54).
    let [x, y, z] = std::array::from_fn(|a| pixels(fround(max[a] - min[a] + fround(mg * 2.0))));
    let c = std::array::from_fn(|a| (lo[a] + hi[a]) / 2.0);
    let dims = [[x, y], [x, z], [y, z]];
    let m = plane_matrices(&c, &dims, PlaneMatricesOrigin::Paint);
    let [xy, xz, yz] = [(0, 2), (1, 1), (2, 0)].map(|(i, a)| paint(tris, &m[i], dims[i], mg, lo[a], hi[a]));
    Some(Arc::new(Silhouette::new(mg, xy, xz, yz)))
}

/// Every face's triangles as the game draws them (face_triangles), added to `out`.
pub fn mesh_triangles(m: &Mesh, out: &mut Vec<Tri>) {
    out.reserve(m.corners_len() / 3);
    (0..m.faces()).for_each(|f| face_triangles((m, f), out));
}

/// AuScSilhouette3d::Build (OpenShoresMain@5972fc2 src/lib/math/auscsilhouette.cpp:21-75) from these faces with this
/// margin (feet): the extents of their triangles plus the margin, and the three images PaintSilhouette draws. None when
/// there are no triangles, where the game sets three null images. Kept with the mesh's shape.
pub fn build_silhouette(faces: &Arc<Mesh>, margin: f64) -> Option<Arc<Silhouette>> {
    faces.shape.memo.get_or_init(Box::default).silhouettes.get_or(margin.to_bits(), || {
        let mut tris = vec![];
        mesh_triangles(faces, &mut tris);
        silhouette_of_triangles(&tris, margin)
    })
}

// ------------------------------------------------------------------ hull folding (AuScHull::RefreshObstructionsCache)

/// The faces of a part that isn't a state part or a path.
pub(crate) fn part_faces(p: &Part) -> Option<&Arc<Mesh>> {
    match &p.body {
        PartBody::List { mesh, .. } | PartBody::Quad { mesh, .. } => Some(mesh),
        _ => None,
    }
}

/// A state part's mesh for a state, by reference.
pub(crate) fn state_mesh(p: &Part, state: StateId) -> Option<&Arc<Mesh>> {
    match &p.body {
        PartBody::State(s) => s.meshes.iter().find(|m| m.state == state).map(|m| &m.mesh),
        _ => None,
    }
}

/// A state part's faces for `state`, or None when it has no such state.
pub fn state_faces(p: &Arc<Part>, state: StateId) -> Result<Option<Arc<Mesh>>, SohError> {
    Ok(state_mesh(p, state).cloned())
}

/// A lift state mesh's faces (the car by default) moved to each stop, one list per stop in file order
/// (AuScLift::FacesInHullSilhouette, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:13587-13601; the stops as
/// model/bodies.rs lift_body reads them). None when the lift has no such state or its body doesn't decode.
/// (`state` is LIFT_CAR when left out.)
pub fn lift_stop_meshes(p: &Arc<Part>, state: Option<StateId>) -> Result<Vec<Arc<Mesh>>, SohError> {
    let (Some(body), Some(mesh)) = (lift_body(p), state_mesh(p, state.unwrap_or(LIFT_CAR))) else { return Ok(vec![]) };
    // AuScFace::Transform on positions only (nothing here needs more).
    Ok(body.stops.iter().map(|s| Columns { pos: mesh.shape.pos.map(|q| project3(&s.matrix, q)), hints: None, ..Columns::of(mesh) }.finish(Some(mesh))).collect())
}

/// AuMatrix4x4::Project (OpenShoresMain@5972fc2 src/lib/math/aumatrix4x4.h:857-930): the matrix times [x, y, z, 1], divided by w unless w is 0 or 1. For
/// the origin the game adds C[3] + C[7] + C[11] + C[15] as w (a quirk, ported as is).
pub fn project3(m: &Mat4, p: &Vec3) -> Vec3 {
    let [x, y, z] = *p;
    let w = if x == 0.0 && y == 0.0 && z == 0.0 { m[3] + m[7] + m[11] + m[15] } else { m[3] * x + m[7] * y + m[11] * z + m[15] };
    let q = [0, 1, 2].map(|r| m[r] * x + m[4 + r] * y + m[8 + r] * z + m[12 + r]);
    if w != 0.0 && w != 1.0 { q.map(|v| v / w) } else { q }
}

/// What a part that can fold into a hull brings, kept with the part.
pub struct FoldCandidate {
    /// AuScPart::VertexIds and VertexLoc: a mesh's or void's faces, a state part's current state
    /// (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:10791-10805).
    vertices: Arc<Mesh>,
    bounds: Bounds,
    /// FacesInHullSilhouette: a door's Closed state (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:11888-11894), a window's, room's or room void's
    /// faces (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:12160, 10178, 23752), and a lift's car moved to each of its stops
    /// (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:13587-13601).
    faces: Vec<Arc<Mesh>>,
}

impl FoldCandidate {
    /// Its faces less the collapsed ones, which AddFaces skips (OpenShoresMain@5972fc2 src/lib/math/auscface.cpp:3947, 3894-3897).
    fn each_face(&self) -> impl Iterator<Item = FaceOf<'_>> {
        self.faces.iter().flat_map(|m| (0..m.faces()).map(move |f| (&**m, f))).filter(|f| !face_collapsed(*f))
    }
}

/// IsDoor, IsWindow, IsRoomMesh or IsRoomVoid: doors, windows, rooms and room voids (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:4599, 4768,
/// 4133, 11894), and lifts that have a RoomVoid state (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:5150-5153).
/// None for another part, an omitted one, and one with no vertex. It depends on the part alone.
fn fold_candidate(p: &Arc<Part>) -> Option<&FoldCandidate> {
    if !matches!(p.ty, WINDOW | ROOM | ROOM_VOID | DOOR | LIFT) {
        return None;
    }
    let make = || {
        if p.header.bits & BIT_OMIT != 0 {
            return None;
        }
        let (vertices, faces) = match (p.ty, &p.body) {
            (DOOR | LIFT, PartBody::State(s)) => {
                if p.ty == LIFT && state_mesh(p, LIFT_ROOM_VOID).is_none() {
                    return None;
                }
                let faces = if p.ty == DOOR { state_mesh(p, DOOR_CLOSED).cloned().into_iter().collect() } else { lift_stop_meshes(p, None).ok()? };
                (state_mesh(p, s.current)?.clone(), faces)
            }
            (WINDOW | ROOM | ROOM_VOID, _) => (part_faces(p)?.clone(), vec![part_faces(p)?.clone()]),
            _ => return None,
        };
        let bounds = box_of(vertices.shape.pos.view().iter())?;
        Some(FoldCandidate { vertices, bounds, faces })
    };
    p.memo.get_or_init(Box::default).fold.get_or_init(make).as_ref()
}

/// The box a fold candidate is found by, for the part list's index: every vertex the test below reads is in it.
pub(crate) fn fold_box(p: &Arc<Part>) -> Option<Box3> {
    let c = fold_candidate(p)?;
    // box_of passes a NaN over; such a vertex is never inside, so the box of the others does.
    Some(Box3::around(&c.bounds))
}

/// The hull's own fold scans: the test silhouette and the candidates whose boxes meet its extents, by number.
#[derive(PartialEq)]
pub struct FoldKey {
    own: Rev,
    boxed: Box<[Rev]>,
}

/// The parts that fold into `hull` under this test, in part-id order. The inside test depends on nothing else than the
/// candidates whose boxes meet the test's extents, so an edit elsewhere runs only the search of the tree.
fn folded<'d>(d: &'d Design, hull: &Part, test: Option<(Rev, &Arc<Silhouette>)>) -> Vec<(&'d Arc<Part>, &'d FoldCandidate)> {
    let Some((own, sil)) = test else { return vec![] };
    let tree: &BoxTree = d.parts.index().folds(&d.parts);
    let e = sil.extents();
    let mut places = vec![];
    tree.meeting(&Box3::around(&e), &mut places);
    let mut boxed: Vec<(PartId, &Arc<Part>, &FoldCandidate)> = places
        .into_iter()
        .filter_map(|i| d.parts.get(i as usize))
        .filter(|p| p.id != hull.id)
        .filter_map(|p| Some((p.id, p, fold_candidate(p)?)))
        // IsInside is false outside the open extents box, so a part whose vertices all lie outside it has none inside.
        .filter(|(_, _, c)| !(0..3).any(|a| c.bounds.max[a] <= e.min[a] || c.bounds.min[a] >= e.max[a]))
        .collect();
    boxed.sort_by_key(|x| x.0);
    let key = FoldKey { own, boxed: boxed.iter().map(|x| x.1.rev).collect() };
    let held = hull.memo.get_or_init(Box::default).fold_scans.get_or(key, || {
        boxed.iter().map(|(_, _, c)| c.vertices.shape.pos.view().iter().any(|v| is_inside_silhouette(sil, v))).collect::<Arc<[bool]>>()
    });
    boxed.into_iter().zip(held.iter()).filter(|(_, inside)| **inside).map(|((_, p, c), _)| (p, c)).collect()
}

/// A hull's own faces built into a silhouette with the obstruction margin: the fold test of RefreshObstructionsCache.
pub fn own_hull_silhouette(hull: &Arc<Part>) -> Option<Arc<Silhouette>> {
    build_silhouette(part_faces(hull)?, OBSTRUCT_MARGIN_FT)
}

/// What the fold tests by, with a number for it: the hull's own silhouette is its shape's, and another is kept on the
/// hull, found again by its address while it lives there.
fn fold_test<'t>(hull: &Part, own: Option<&'t Arc<Silhouette>>, given: Option<&'t Arc<Silhouette>>) -> Option<(Rev, &'t Arc<Silhouette>)> {
    if let Some(s) = given {
        let rev = hull.memo.get_or_init(Box::default).fold_tests.get_or(SameSilhouette(s.clone()), Rev::mint);
        return Some((rev, s));
    }
    Some((part_faces(hull)?.shape.rev, own?))
}

/// A silhouette compared by its address, which it keeps while this holds it.
pub struct SameSilhouette(pub Arc<Silhouette>);

impl PartialEq for SameSilhouette {
    fn eq(&self, o: &SameSilhouette) -> bool {
        Arc::ptr_eq(&self.0, &o.0)
    }
}

/// How a hull's fold is tested: by its own silhouette, or by one that is given (or by none, which folds nothing).
#[derive(Clone, Copy)]
pub enum FoldTest<'t> {
    Own,
    Given(Option<&'t Arc<Silhouette>>),
}

fn folded_by<'d>(d: &'d Design, hull: &Arc<Part>, test: FoldTest) -> Vec<(&'d Arc<Part>, &'d FoldCandidate)> {
    match test {
        FoldTest::Own => {
            let own = own_hull_silhouette(hull);
            folded(d, hull, fold_test(hull, own.as_ref(), None))
        }
        FoldTest::Given(s) => folded(d, hull, s.and_then(|s| fold_test(hull, None, Some(s)))),
    }
}

/// What `fold` gives: the numbers of the parts folded in, in the order their faces are added, and the hull's triangles
/// with theirs, made only when asked.
pub struct Fold<'d> {
    hull: &'d Arc<Part>,
    parts: Vec<(&'d Arc<Part>, &'d FoldCandidate)>,
}

impl Fold<'_> {
    /// Their faces depend on nothing else, so the same parts fold in the same faces: callers keep answers by this.
    pub fn revs(&self) -> Box<[Rev]> {
        self.parts.iter().map(|x| x.0.rev).collect()
    }

    /// The triangles of the faces hull_silhouette_faces gives, as the game draws them.
    pub fn triangles(&self) -> Vec<Tri> {
        let mut out = vec![];
        if let Some(m) = part_faces(self.hull) {
            mesh_triangles(m, &mut out);
        }
        self.parts.iter().flat_map(|x| x.1.each_face()).for_each(|f| face_triangles(f, &mut out));
        out
    }
}

/// The parts that fold into a hull.
pub fn fold<'d>(d: &'d Design, hull: &'d Arc<Part>, test: FoldTest) -> Fold<'d> {
    Fold { hull, parts: folded_by(d, hull, test) }
}

/// The faces the game builds a hull's silhouette from (AuScHull::RefreshObstructionsCache,
/// OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:9735-9781): the hull's own faces, then, in part-id order,
/// those of every door, window, room, room void and lift with a room void that isn't omitted and has a vertex inside the
/// hull's own silhouette (built from its faces alone).
///
/// `test` replaces that silhouette as the inside test: HullVolume and HullVolumeVoxels fold the same parts but test
/// them against the hull's obstruction model, m_Silhouette (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:9848, 9898).
/// (The original's null, which folds nothing, is `FoldTest::Given(None)` of `fold`.)
pub fn hull_silhouette_faces(d: &Arc<Design>, hull: &Arc<Part>, test: Option<&Arc<Silhouette>>) -> Result<Arc<Mesh>, SohError> {
    let parts = folded_by(d, hull, test.map_or(FoldTest::Own, |s| FoldTest::Given(Some(s))));
    let own = part_faces(hull);
    if let (Some(m), true) = (own, parts.is_empty()) {
        return Ok(m.clone());
    }
    let mut b = MeshBuilder::new(0, 0);
    if let Some(m) = own {
        b.copy_faces(m, 0..m.faces());
    }
    parts.iter().flat_map(|x| x.1.each_face()).for_each(|(m, f)| {
        b.copy_face(m, f);
    });
    Ok(b.finish(own))
}

/// The parts hull_silhouette_faces folds into `hull` (with `test` as there), in the order it adds their faces.
pub fn hull_fold_parts(d: &Arc<Design>, hull: &Arc<Part>, test: Option<&Arc<Silhouette>>) -> Result<Vec<Arc<Part>>, SohError> {
    Ok(folded_by(d, hull, test.map_or(FoldTest::Own, |s| FoldTest::Given(Some(s)))).into_iter().map(|x| x.0.clone()).collect())
}
