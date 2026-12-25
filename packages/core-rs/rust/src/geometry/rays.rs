// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The game's ray tests against a face list (geometry/rays.ts), and a face list's extents. Drydock's own rays, which
//! take no plane near their start for a hit, are ray_index.rs's.

// The comparisons are the original's, NaN and all.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use super::rasterise::{each_tri, fuzzy_eq, in_triangle_fuzzy_3d, mesh_tris, tri_collapsed, tri_normal, Tri};
use crate::format::clamp::FaceOf;
use crate::js::jsnum::{js_max, js_min};
use crate::mesh::Mesh;
use crate::planned::Makers;
use crate::vec3::{add, box_of, cross, distance, dot, each, length, scale, sub, unit_div_or_x as unit, Bounds, Vec3};
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

#[derive(Clone)]
pub struct FindNearestFaceResult {
    pub loc: Vec3,
    pub normal: Vec3,
}

/// AuScTri::IntersectRay: the point where the ray meets the triangle. A plane within FUZZ of the ray's start is a hit
/// with no test that it is inside.
pub(crate) fn tri_intersect_ray(t: &Tri, loc: &Vec3, vec: &Vec3) -> Option<Vec3> {
    let n = tri_normal(t);
    let pn = unit(&n);
    let r_dot = dot(vec, &pn);
    if r_dot == 0.0 {
        return None;
    }
    let tt = (dot(&t[0], &pn) - dot(loc, &pn)) / r_dot;
    let hit = add(loc, &scale(vec, tt));
    if fuzzy_eq(&hit, loc) {
        return Some(hit);
    }
    if dot(&sub(&hit, loc), vec) < 0.0 {
        return None;
    }
    in_triangle_fuzzy_3d(&hit, t, &n).then_some(hit)
}

pub(crate) fn face_intersect_ray(f: FaceOf<'_>, loc: &Vec3, vec: &Vec3) -> Option<Vec3> {
    each_tri(f).find_map(|t| tri_intersect_ray(&t, loc, vec))
}

/// AuScFace::FaceNormal: a quad's Tri1 unless collapsed (OpenShoresMain@5972fc2 src/lib/math/auscface.cpp:2425), a polygon's first (OpenShoresMain@5972fc2 src/lib/math/auscface.h:2583).
pub fn face_normal(f: FaceOf<'_>) -> Vec3 {
    let mut ts = each_tri(f);
    let quad = f.0.kind(f.1) == 2 && ts.len() == 2;
    match (ts.next(), ts.next()) {
        (Some(a), Some(b)) if quad && tri_collapsed(&a) => tri_normal(&b),
        (Some(a), _) => tri_normal(&a),
        _ => [0.0, 0.0, 1.0],
    }
}

/// AuScFaceList::IntersectRay (OpenShoresMain@5972fc2 src/lib/math/auscface.cpp:6234-6258): the nearest face hit, or null.
pub fn intersect_ray_faces(faces: &Arc<Mesh>, loc: &Vec3, vec: &Vec3) -> Option<Vec3> {
    let mut best: Option<(Vec3, f64)> = None;
    for f in 0..faces.faces() {
        let Some(hit) = face_intersect_ray((faces, f), loc, vec) else { continue };
        let dist = distance(&hit, loc);
        if best.is_none_or(|b| b.1 > dist) {
            best = Some((hit, dist));
        }
    }
    best.map(|b| b.0)
}

/// AuScFaceList::FindNearestFace (OpenShoresMain@5972fc2 src/lib/math/auscface.cpp:3953-3992): the nearest hit of the ray from `loc` along `dir` (a hit at `loc` ends the search) and that face's normal turned against `dir`; null when
/// nothing is hit.
///
/// A ray straight up or down only looks at the triangles it can meet (`VerticalData`), with the same answer.
pub fn find_nearest_face(faces: &Arc<Mesh>, loc: &Vec3, dir: &Vec3) -> Option<FindNearestFaceResult> {
    if dir[0] == 0.0 && dir[1] == 0.0 && (dir[2] == 1.0 || dir[2] == -1.0) {
        let v = faces.shape.memo.get_or_init(Box::default).vertical.get_or_init(|| VerticalData::new(faces));
        let pos = faces.shape.pos.view();
        let mut done = None;
        let hits = (0..v.of.len()).filter_map(|i| {
            let k = v.of[i].face;
            if done == Some(k) || !v.of[i].candidate(loc, dir[2]) {
                return None;
            }
            let hit = tri_intersect_ray(&each(pos.tri(i as u32), |p| *p), loc, dir)?;
            done = Some(k);
            Some((k, hit))
        });
        return nearest(faces, hits, loc, dir);
    }
    find_nearest_face_linear(faces, loc, dir)
}

/// find_nearest_face by every face in turn.
pub fn find_nearest_face_linear(faces: &Arc<Mesh>, loc: &Vec3, dir: &Vec3) -> Option<FindNearestFaceResult> {
    nearest(faces, (0..faces.faces()).filter_map(|f| Some((f, face_intersect_ray((faces, f), loc, dir)?))), loc, dir)
}

/// The nearest of the faces' hits, in face order; one at `loc` ends the search.
fn nearest(faces: &Mesh, hits: impl Iterator<Item = (u32, Vec3)>, loc: &Vec3, dir: &Vec3) -> Option<FindNearestFaceResult> {
    let mut best: Option<(u32, Vec3, f64)> = None;
    for (f, at) in hits {
        if fuzzy_eq(loc, &at) {
            best = Some((f, at, 0.0));
            break;
        }
        let d = sub(loc, &at);
        let dist2 = dot(&d, &d);
        if best.is_none_or(|b| dist2 < b.2) {
            best = Some((f, at, dist2));
        }
    }
    let (f, loc, _) = best?;
    let mut normal = face_normal((faces, f));
    if dot(&normal, dir) > 0.0 {
        normal = scale(&normal, -1.0);
    }
    Some(FindNearestFaceResult { loc, normal })
}

// What the search straight up or down leaves out: a triangle whose box in x and y, with some slack, the line misses, unless
// its plane passes within VERTICAL_START_T of the start (tri_intersect_ray takes that as a hit wherever the triangle is).
// A triangle so thin that its normal is mostly rounding, or with a number that isn't finite, is always looked at.

const VERTICAL_MIN_CROSS: f64 = 1e-6;
const VERTICAL_BOX_SLACK_FT: f64 = 1e-3;
const VERTICAL_START_T: f64 = 1e-3;

/// A mesh's triangles as a vertical ray's search has them, kept with its shape.
pub struct VerticalData {
    of: Box<[VerticalTri]>,
}

struct VerticalTri {
    face: u32,
    always: bool,
    /// The unit normal, and its product with the first corner.
    plane: [f64; 4],
    /// The least and most x, then y.
    bounds: [f64; 4],
}

impl VerticalData {
    fn new(m: &Mesh) -> VerticalData {
        let of = (0..m.faces()).flat_map(|face| each_tri((m, face)).map(move |t| VerticalTri::new(face, &t))).collect();
        VerticalData { of }
    }
}

impl VerticalTri {
    fn new(face: u32, t: &Tri) -> VerticalTri {
        let pn = unit(&tri_normal(t));
        let plane = [pn[0], pn[1], pn[2], dot(&t[0], &pn)];
        let lo = |k: usize| js_min(js_min(t[0][k], t[1][k]), t[2][k]);
        let hi = |k: usize| js_max(js_max(t[0][k], t[1][k]), t[2][k]);
        let bounds = [lo(0), hi(0), lo(1), hi(1)];
        let c = cross(&unit(&sub(&t[2], &t[0])), &unit(&sub(&t[1], &t[0])));
        let finite = plane.iter().chain(&bounds).all(|x| x.is_finite());
        VerticalTri { face, always: !finite || !(length(&c) >= VERTICAL_MIN_CROSS), plane, bounds }
    }

    fn candidate(&self, loc: &Vec3, dz: f64) -> bool {
        if self.always {
            return true;
        }
        let b = &self.bounds;
        let s = VERTICAL_BOX_SLACK_FT + 1e-9 * js_max(loc[0].abs(), loc[1].abs());
        if !(loc[0] < b[0] - s || loc[0] > b[1] + s || loc[1] < b[2] - s || loc[1] > b[3] + s) {
            return true;
        }
        let p = &self.plane;
        let t = (p[3] - (loc[0] * p[0] + loc[1] * p[1] + loc[2] * p[2])) / (dz * p[2]);
        !(t.is_finite() && t.abs() > VERTICAL_START_T)
    }
}

/// AuScTri::Sight: where the line from `eye` to `sight` meets the triangle before its end.
fn tri_sight(t: &Tri, eye: &Vec3, sight: &Vec3) -> Option<Vec3> {
    if eye == sight {
        return None;
    }
    let n = tri_normal(t);
    let v = sub(sight, eye);
    let sight_dist = length(&v);
    let v = [v[0] / sight_dist, v[1] / sight_dist, v[2] / sight_dist];
    let r_dot = dot(&v, &n);
    if r_dot == 0.0 {
        return None;
    }
    let tt = (dot(&t[0], &n) - dot(eye, &n)) / r_dot;
    if tt < 0.0 {
        return None;
    }
    if tt == 0.0 {
        return Some(*eye);
    }
    if tt >= sight_dist {
        return None;
    }
    let hit = add(eye, &scale(&v, tt));
    in_triangle_fuzzy_3d(&hit, t, &n).then_some(hit)
}

/// AuScFaceList::Sight: the first thing on the line from `eye` to `sight`, with that face's normal; each hit shortens the
/// line for the faces after it.
pub fn sight_faces(faces: &Arc<Mesh>, eye: &Vec3, sight: &Vec3) -> Option<FindNearestFaceResult> {
    let mut at = *sight;
    let mut by = None;
    for f in 0..faces.faces() {
        if let Some(hit) = each_tri((faces, f)).find_map(|t| tri_sight(&t, eye, &at)) {
            at = hit;
            by = Some(f);
        }
    }
    by.map(|f| FindNearestFaceResult { loc: at, normal: face_normal((faces, f)) })
}

/// sight_faces, passing over the triangles that sight_hits does: the same answer, for a line that meets few of many.
pub(crate) fn sight_faces_near(faces: &Arc<Mesh>, eye: &Vec3, sight: &Vec3) -> Option<FindNearestFaceResult> {
    let data = faces.shape.memo.get_or_init(Box::default).sight.get_or_init(|| SightData::new(faces));
    let lo: Vec3 = std::array::from_fn(|k| js_min(eye[k], sight[k]));
    let hi: Vec3 = std::array::from_fn(|k| js_max(eye[k], sight[k]));
    let pos = faces.shape.pos.view();
    let mut at = *sight;
    let mut by = None;
    for f in 0..faces.faces() {
        let hit = faces.tris(f).find_map(|i| {
            let (b, p) = &data.of[i as usize];
            let off = (0..3).any(|k| hi[k] < b.min[k] || lo[k] > b.max[k]);
            if off && p[3] - (eye[0] * p[0] + eye[1] * p[1] + eye[2] * p[2]) != 0.0 {
                return None;
            }
            tri_sight(&pos.tri(i).map(|p| *p), eye, &at)
        });
        if let Some(hit) = hit {
            at = hit;
            by = Some(f);
        }
    }
    by.map(|f| FindNearestFaceResult { loc: at, normal: face_normal((faces, f)) })
}

const SIGHT_BOX_SLACK_FT: f64 = 1e-3;

/// A mesh's triangles as sight_hits passes them over, kept with its shape: each one's box with some slack, and its plane.
pub struct SightData {
    of: Box<[(Bounds, [f64; 4])]>,
}

impl SightData {
    fn new(m: &Mesh) -> SightData {
        let of = mesh_tris(m).map(|t| {
            let mut b = Bounds { min: [f64::NEG_INFINITY; 3], max: [f64::INFINITY; 3] };
            for a in 0..3 {
                let (lo, hi) = (js_min(js_min(t[0][a], t[1][a]), t[2][a]), js_max(js_max(t[0][a], t[1][a]), t[2][a]));
                if lo.is_finite() && hi.is_finite() {
                    (b.min[a], b.max[a]) = (lo - SIGHT_BOX_SLACK_FT, hi + SIGHT_BOX_SLACK_FT);
                }
            }
            let n = tri_normal(&t);
            (b, [n[0], n[1], n[2], dot(&t[0], &n)])
        });
        SightData { of: of.collect() }
    }
}

/// Whether sight_faces(faces, eye, sight) hits anything (is not None), faster: it is not None exactly when some triangle's Sight hits the whole line (the first hit only shortens the line for the faces after it).
pub fn sight_hits(faces: &Arc<Mesh>, eye: &Vec3, sight: &Vec3) -> bool {
    if eye == sight {
        return false;
    }
    let data = faces.shape.memo.get_or_init(Box::default).sight.get_or_init(|| SightData::new(faces));
    let lo: Vec3 = std::array::from_fn(|k| js_min(eye[k], sight[k]));
    let hi: Vec3 = std::array::from_fn(|k| js_max(eye[k], sight[k]));
    let pos = faces.shape.pos.view();
    data.of.iter().enumerate().any(|(i, (b, p))| {
        let off = (0..3).any(|k| hi[k] < b.min[k] || lo[k] > b.max[k]);
        // A start on the triangle's plane is a hit wherever the triangle is.
        if off && p[3] - (eye[0] * p[0] + eye[1] * p[1] + eye[2] * p[2]) != 0.0 {
            return false;
        }
        tri_sight(&pos.tri(i as u32).map(|p| *p), eye, sight).is_some()
    })
}

/// The lowest corner of a face list's extents (AuScFaceList::Min after RecalcExtents); (0, 0, 0) when it has none.
pub fn face_list_min(faces: &Arc<Mesh>) -> Vec3 {
    face_list_extents(faces).map_or([0.0; 3], |b| b.min)
}

/// A face list's extents (min, max) over its triangles, or null when it has none. Kept with the mesh's shape.
pub fn face_list_extents(faces: &Arc<Mesh>) -> Option<Bounds> {
    *faces.shape.memo.get_or_init(Box::default).extents.get_or_init(|| box_of(faces.shape.pos.view().iter()).filter(|b| b.min[0] != f64::INFINITY))
}
