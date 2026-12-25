// SPDX-License-Identifier: MIT
//! Z-fighting (geometry/coplanar.ts): pairs of drawn faces that lie in one plane, face the same way and overlap, so the
//! depth test can't keep one in front of the other and they flicker in the game.
//!
//! How the client draws a ship (DaSc's render passes): ordinary faces with back-face culling on and depth test GL_LESS,
//! no polygon offset (OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:17724-17763 and 17895-17926 set the
//! offset only round the decal and own-texture passes, and turn culling back on after them); Decals and own-texture parts
//! (icons, screens, sketches: the quads of stations, consoles, screens and panels) with glPolygonOffset(-1, 0) and
//! GL_LEQUAL, so they are meant to lie on a surface and are left out here. With culling on, two coplanar faces back to
//! back never both show, so only faces that face the same way are paired.
//!
//! Depth precision: a perspective depth buffer separates surfaces about d² / (near × 2^bits) apart at distance d. The
//! smallest near clip is the designer's microscope's, 0.1 ft (OpenShoresMain@5972fc2
//! src/lib/atom/entities/actors/daperson.cpp:4093-4096); the walking camera's is 3 ft
//! (OpenShoresMain@5972fc2 src/lib/atom/entities/actors/dacreature.cpp:3376-3385). With the 24 bits Qt 5 most likely
//! gives (this tree doesn't say), that is 0.00006 ft at 10 ft and 0.0005 ft at 30 ft at 0.1 ft, and COPLANAR_GAP_FT is a
//! choice above both. Two faces closer than it are counted as one plane. The same triangle twice (the same three
//! corners) is not counted: both get the same depth at every pixel, so with GL_LESS the first drawn wins everywhere and
//! nothing flickers (the community designs layer faces that way).

// The comparisons are the original's, NaN and all.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use super::rasterise::{each_tri, part_faces};
use super::voids::is_inside_stored_faces;
use crate::format::design::Design;
use crate::format::part_types::{HULL, ROOM};
use crate::format::parts::{part_kind_of, part_type_name, Part, PartBody, PartKind, StateId};
use crate::js::jsmath;
use crate::js::jsnum::{js_max, js_min, js_round};
use crate::js::map::JsMap;
use crate::mesh::Mesh;
use crate::model::commands::FaceRef;
use crate::planned::Makers;
use crate::vec3::{cross, dot, length_hypot, sub, unit_div_hypot, Vec2, Vec3};
use std::cmp::Ordering;
use std::collections::HashSet;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// How close two parallel faces are taken as one plane, in feet (a choice: see the file's header).
pub const COPLANAR_GAP_FT: f64 = 0.002;
/// The least overlap counted, in square feet (a choice: a sliver smaller than this is never seen).
pub const COPLANAR_MIN_AREA_FT2: f64 = 0.0005;

/// How close in direction two faces are taken as parallel: the cosine of 0.5 degrees (a choice).
pub fn coplanar_cos() -> f64 {
    jsmath::cos((0.5 * std::f64::consts::PI) / 180.0)
}

#[derive(Clone)]
pub struct CoplanarPair {
    /// `state`: the state a door's, gear leg's, lift's or turret's face was in; absent for a part with one mesh.
    pub a: FaceRef,
    pub b: FaceRef,
    /// The area the two overlap, in square feet.
    pub area: f64,
    /// How far apart their planes are, in feet.
    pub gap: f64,
    /// A point in the overlap.
    pub at: Vec3,
    /// Where the pair is seen from: 'room' when the space in front of them (0.03 ft out along their drawn side) is inside a Room part, 'outside' when it is outside every Hull part, 'hidden' when it is neither (inside the hull's walls, under
    /// a deck, in a jamb), where nobody looks.
    pub seen: CoplanarPairSeen,
}

named! {
    pub enum CoplanarPairSeen {
        Room = "room",
        Outside = "outside",
        Hidden = "hidden",
    }
}

#[derive(Default)]
pub struct CoplanarPairsOpts<'a> {
    /// The parts looked at; all when left out.
    pub parts: Option<Box<dyn Fn(&Arc<Part>) -> bool + 'a>>,
    /// COPLANAR_GAP_FT when left out.
    pub gap_ft: Option<f64>,
    /// Pairs this close or closer are left out; none when left out.
    pub min_gap_ft: Option<f64>,
    /// `states: 'current'`: only the state a part is saved in.
    pub current: bool,
}

/// Triangles here carry n = (b - a) x (c - a); the side the game draws is the other one, (c - a) x (b - a), the outward
/// normal its faces are wound to (calibrated on the Draco's and the Lancer's station quads, and the builder's shells).
struct Drawn {
    r: FaceRef,
    p: [Vec3; 3],
    n: Vec3,
    d: f64,
    lo: Vec3,
    hi: Vec3,
}

/// The meshes a part can show: its own, or each state's of a door, a gear leg, a lift or a turret (a door swinging
/// open is seen in every one of them), or only the state it is saved in when `current` is asked for. Voids, paths,
/// barriers and decals (drawn offset onto a surface) aren't drawn as solid faces.
pub(crate) fn drawn_meshes(p: &Part, current: bool) -> Vec<(Option<StateId>, &Arc<Mesh>)> {
    let name = part_type_name(p.ty);
    if name.ends_with("Void") || name.starts_with("Path") || name == "Barrier" || name == "Decal" {
        return vec![];
    }
    match (part_kind_of(p.ty), &p.body) {
        // Own-texture quads: stations, consoles, screens, panels (drawn offset).
        (Some(PartKind::Quad), _) => vec![],
        (_, PartBody::State(s)) if current => s.meshes.iter().find(|m| m.state == s.current).or(s.meshes.first()).map(|m| (Some(m.state), &m.mesh)).into_iter().collect(),
        (_, PartBody::State(s)) => s.meshes.iter().map(|m| (Some(m.state), &m.mesh)).collect(),
        _ => part_faces(p).map(|m| (None, m)).into_iter().collect(),
    }
}

/// A convex polygon in 2D clipped by another (Sutherland-Hodgman); both anticlockwise.
fn clip2(poly: &[Vec2], by: &[Vec2]) -> Vec<Vec2> {
    let mut out = poly.to_vec();
    for (i, a) in by.iter().enumerate() {
        let b = by[(i + 1) % by.len()];
        let side = |p: &Vec2| (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
        let mut next = vec![];
        for (j, p) in out.iter().enumerate() {
            let q = out[(j + 1) % out.len()];
            let (sp, sq) = (side(p), side(&q));
            if sp >= 0.0 {
                next.push(*p);
            }
            if (sp >= 0.0) != (sq >= 0.0) {
                let t = sp / (sp - sq);
                next.push([p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t]);
            }
        }
        out = next;
    }
    out
}

/// A polygon's area, by its way round. (vec3.rs `area_twice` adds the same products in another order.)
fn overlap(p: &[Vec2]) -> f64 {
    let mut s = 0.0;
    for (i, a) in p.iter().enumerate() {
        let b = &p[(i + 1) % p.len()];
        s = s + a[0] * b[1] - b[0] * a[1];
    }
    s / 2.0
}

/// Every pair of drawn faces, in one part or two, that lie in one plane within COPLANAR_GAP_FT, face the same way within
/// half a degree, and overlap by COPLANAR_MIN_AREA_FT2 or more. Each pair of faces is listed once, with the largest
/// overlap of any of their triangles.
///
/// A door, gear leg, lift or turret is checked in every state it has, each against the fixed parts, against its own
/// faces in that state, and against the other moving parts in every state of theirs (they move on their own, so any
/// two states can be on screen together); a pair is listed once for each state it is found in. `current`
/// checks each only in the state it is saved in.
pub fn coplanar_pairs(d: &Arc<Design>, opts: &CoplanarPairsOpts<'_>) -> Vec<CoplanarPair> {
    let gap_ft = opts.gap_ft.unwrap_or(COPLANAR_GAP_FT);
    let min_gap = opts.min_gap_ft.unwrap_or(-1.0);
    let least_cos = coplanar_cos();
    let mut tris: Vec<Drawn> = vec![];
    for p in d.parts.iter().filter(|p| opts.parts.as_ref().is_none_or(|f| f(p))) {
        for (state, m) in drawn_meshes(p, opts.current) {
            for face in 0..m.faces() {
                for q in each_tri((m, face)) {
                    let n0 = cross(&sub(&q[1], &q[0]), &sub(&q[2], &q[0]));
                    let l = length_hypot(&n0);
                    if !(l > 1e-9) {
                        continue;
                    }
                    let n = [n0[0] / l, n0[1] / l, n0[2] / l];
                    let lo = std::array::from_fn(|k| js_min(js_min(q[0][k], q[1][k]), q[2][k]));
                    let hi = std::array::from_fn(|k| js_max(js_max(q[0][k], q[1][k]), q[2][k]));
                    tris.push(Drawn { r: FaceRef { part: p.id, face, state }, p: q, n, d: dot(&n, &q[0]), lo, hi });
                }
            }
        }
    }
    // Grouped by direction (to 0.05 per component, neighbors looked in too), then by plane offset.
    type Way = [i32; 3];
    let mut groups: JsMap<Way, Vec<usize>> = JsMap::new();
    for (i, t) in tris.iter().enumerate() {
        groups.get_or_set(t.n.map(|x| js_round(x * 20.0) as i32), Vec::new).push(i);
    }
    for (_, g) in groups.iter_mut() {
        g.sort_by(|x, y| tris[*x].d.partial_cmp(&tris[*y].d).unwrap_or(Ordering::Equal));
    }
    let mut best: JsMap<[(u16, u32, Option<StateId>); 2], (CoplanarPair, Vec3)> = JsMap::new();
    let mut seen: HashSet<(Way, Way)> = HashSet::new();
    for (k, g) in groups.iter() {
        for step in 0..27 {
            let k2 = [k[0] + step / 9 - 1, k[1] + step / 3 % 3 - 1, k[2] + step % 3 - 1];
            let Some(h) = groups.get(&k2) else { continue };
            if seen.contains(&(k2, *k)) {
                continue;
            }
            seen.insert((*k, k2));
            for &ia in g {
                let a = &tris[ia];
                // The others whose plane offset is within the gap (h is sorted by d; directions within half a degree differ
                // little in d over a ship's size, so a margin of the gap plus 0.01 ft per 100 ft of distance is used).
                let margin = gap_ft + 1e-4 * length_hypot(&a.p[0]);
                let from = h.partition_point(|i| tris[*i].d < a.d - margin);
                for &ib in h[from..].iter().take_while(|i| tris[**i].d <= a.d + margin) {
                    let b = &tris[ib];
                    let same_part = a.r.part == b.r.part;
                    // One part's faces meet only within one state of it.
                    if ia == ib || (same_part && (a.r.face == b.r.face || a.r.state != b.r.state)) {
                        continue;
                    }
                    if *k == k2 && (a.r.part > b.r.part || (same_part && a.r.face >= b.r.face)) {
                        continue;
                    }
                    if dot(&a.n, &b.n) < least_cos || (0..3).any(|c| a.lo[c] > b.hi[c] + gap_ft || b.lo[c] > a.hi[c] + gap_ft) {
                        continue;
                    }
                    let off = b.p.map(|q| dot(&a.n, &sub(&q, &a.p[0])).abs());
                    let gap = js_max(js_max(off[0], off[1]), off[2]);
                    if gap > gap_ft || gap <= min_gap {
                        continue;
                    }
                    // The same triangle twice (the same three corners): layering, not z-fighting.
                    let close = |q: &Vec3, r: &Vec3| (q[0] - r[0]).abs() + (q[1] - r[1]).abs() + (q[2] - r[2]).abs() < 1e-5;
                    if a.p.iter().all(|q| b.p.iter().any(|r| close(q, r))) {
                        continue;
                    }
                    // Both into a's plane: u along its first edge, v square to it.
                    let u = unit_div_hypot(&sub(&a.p[1], &a.p[0]));
                    let v = cross(&a.n, &u);
                    let flat = |t: &[Vec3; 3]| {
                        let mut f = t.map(|q| [dot(&sub(&q, &a.p[0]), &u), dot(&sub(&q, &a.p[0]), &v)]);
                        if overlap(&f) < 0.0 {
                            f.reverse();
                        }
                        f
                    };
                    let ov = clip2(&flat(&a.p), &flat(&b.p));
                    let area = if ov.len() >= 3 { overlap(&ov).abs() } else { 0.0 };
                    if area < COPLANAR_MIN_AREA_FT2 {
                        continue;
                    }
                    let (first, second) = if a.r.part < b.r.part || (same_part && a.r.face < b.r.face) { (a, b) } else { (b, a) };
                    let id = [first, second].map(|t| (t.r.part.0, t.r.face, t.r.state));
                    if best.get(&id).is_some_and(|x| !(area > x.0.area)) {
                        continue;
                    }
                    let mean = |k: usize| ov.iter().fold(0.0, |s, q| s + q[k]) / ov.len() as f64;
                    let (cx, cy) = (mean(0), mean(1));
                    let at = std::array::from_fn(|c| a.p[0][c] + u[c] * cx + v[c] * cy);
                    let pair = CoplanarPair { a: first.r, b: second.r, area, gap, at, seen: CoplanarPairSeen::Hidden };
                    best.set(id, (pair, a.n.map(|x| -x)));
                }
            }
        }
    }
    // Where each is seen from.
    let of_type = |ty: u8| d.parts.iter().filter(move |p| p.ty == ty).filter_map(|p| part_faces(p)).filter(|m| m.faces() > 0);
    let mut out: Vec<CoplanarPair> = best
        .into_entries()
        .map(|(_, (mut x, f))| {
            let q = std::array::from_fn(|c| x.at[c] + f[c] * 0.03);
            x.seen = if of_type(ROOM).any(|m| is_inside_stored_faces(m, &q)) {
                CoplanarPairSeen::Room
            } else if of_type(HULL).any(|m| is_inside_stored_faces(m, &q)) {
                CoplanarPairSeen::Hidden
            } else {
                CoplanarPairSeen::Outside
            };
            x
        })
        .collect();
    out.sort_by(|x, y| y.area.partial_cmp(&x.area).unwrap_or(Ordering::Equal));
    out
}
