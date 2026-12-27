// SPDX-License-Identifier: MIT
//! Bevel over the surface (over.rs): faces so narrow near a rim that no line can cross them there. Nothing here is ported from
//! the game. Units are feet.
//!
//! A cut or a union leaves triangles that run to a point on its edge, and so does every twisted quad of a long form whose
//! diagonal ends there: 84 ft long and 9 in wide at the far end, a hundredth of a foot wide 1 ft from the edge. A bevel's line
//! across such a needle leaves a sliver, and a narrower bevel, nearer the tip, a worse one. So a rim with needles on it pinched
//! out where it had all the room.
//!
//! `draw_back` takes the tip off the rim: it moves out along the needle to where the bevel doesn't reach, and the faces on both
//! sides meet in one edge from there to the rim. The new tip lies where the planes of those two faces meet, or as near as the
//! needle allows, so the surface stays where it is. Needles side by side at one corner go together.
//!
//! `blunt` is for those that are too short for that, or whose faces are too much askew: the edge between a needle and its
//! neighbor is turned to the other two corners of the pair, where that moves the surface by next to nothing.

use crate::build::hull::bevel::common::DEG;
use crate::build::hull::kernel::{Corner, HullMesh, MeshTri, NEW_FACE, NO_GROUP, SNAP_FT, Tri, bary_corner, edge_uses, lerp_corner, new_group, segment_distance};
use crate::build::hull::recut::{same_carried, same_picture};
use crate::build::hull::surface_walk::{Around, FanTri, ROUTE_FT, fan_of, key_of, on_segment};
use crate::build::hull::thin::is_thin;
use crate::geometry::rasterise::{tri_collapsed, tri_normal};
use crate::js::jsmath::{atan2, cos};
use crate::js::jsnum::{js_max, js_min};
use crate::vec3::{Vec3, cross, distance, dot, length as len, lerp_weighted as lerp, mid, sub};
use std::collections::{BTreeMap, HashMap, HashSet};

/// Neighbors that turn more than this from where they lay aren't made.
const STRAIGHT_DEG: f64 = 5.0;

/// How far turning the edge beside a needle may move the surface.
const BLUNT_OFF_FT: f64 = 0.004;
/// The widest angle at the tip of a needle, in radians, and how wide a trim line must find a face half its width from the tip.
const NEEDLE: f64 = 0.05;
const CROSS_FT: f64 = 2.0 * SNAP_FT;
/// How far from the rim needles are looked for, in widths, and how often: turning one edge can leave the next.
const NEAR_WIDTHS: f64 = 2.0;
const BLUNT_ROUNDS: usize = 8;
/// Tips up to this many widths from the rim are drawn back, to at least so many from it, along the needle by the first of these
/// that is enough; or, on a short needle, to just past the bevel's line.
const TIP_WIDTHS: f64 = 1.2;
const DRAWN_WIDTHS: f64 = 1.25;
const DRAWN_BY: [f64; 4] = [1.5, 1.9, 2.4, 3.0];
/// How far off either face beside it a tip drawn back may lie, as a share of the width and at most.
const DRAWN_OFF_SHARE: f64 = 0.01;
const DRAWN_OFF_FT: f64 = 0.02;
/// How narrow a face counts as one of the needles at a tip, as shares of the widest angle, in turn: where faces side by side
/// are too much together to go at once, the narrowest go alone.
const SLIM_SHARES: [f64; 4] = [1.0, 0.5, 0.25, 0.1];
/// How much of a needle is left at least.
const LEFT_SHARE: f64 = 0.2;

/// The angle at corner `k` of a triangle.
fn angle_at(t: &Tri, k: usize) -> f64 {
    let (a, b) = (sub(&t[(k + 1) % 3], &t[k]), sub(&t[(k + 2) % 3], &t[k]));
    atan2(len(&cross(&a, &b)), dot(&a, &b))
}

/// The weights of a point in a triangle's plane, by areas; past its sides some are under 0.
fn weights_in([a, b, c]: &Tri, p: &Vec3) -> Vec3 {
    let n = cross(&sub(b, a), &sub(c, a));
    let share = |q: &Vec3, r: &Vec3| dot(&cross(&sub(q, p), &sub(r, p)), &n) / dot(&n, &n);
    let (u, v) = (share(b, c), share(c, a));
    [u, v, 1.0 - u - v]
}

/// The most the angle at a needle's tip is, in radians, for a bevel so wide: a line may cross it at a slant.
fn needle_angle(width: f64) -> f64 {
    js_min(NEEDLE, 2.5 * CROSS_FT / width)
}

/// Draws the tips of needles near a rim, given by its edges, back past the bevel's line (see the file comment). Whether
/// anything changed.
pub(super) fn draw_back(m: &mut HullMesh, rim: &[[Vec3; 2]], width: f64) -> bool {
    let most = needle_angle(width);
    let off = |p: &Vec3| rim.iter().fold(f64::INFINITY, |d, [s, e]| js_min(d, distance(p, &on_segment(p, s, e))));
    let mut changed = false;
    for _ in 0..BLUNT_ROUNDS {
        // Each tip near the rim, with one needle that has it.
        let mut tips: BTreeMap<u32, u32> = BTreeMap::new();
        for (i, t) in m.tris.iter().enumerate() {
            let tri = t.v.map(|v| m.pos[v as usize]);
            if tri_collapsed(&tri) {
                continue;
            }
            for k in (0..3).filter(|k| angle_at(&tri, *k) <= most) {
                tips.entry(t.v[k]).or_insert(i as u32);
            }
        }
        tips.retain(|v, _| off(&m.pos[*v as usize]) <= TIP_WIDTHS * width);
        let around = Around::of(m);
        let mut busy: HashSet<u32> = HashSet::new();
        let mut renamed: HashMap<u32, u32> = HashMap::new();
        for (tip, first) in tips {
            let Some(mut fan) = fan_of(m, &around, tip, first) else { continue };
            let angles: HashMap<u32, f64> = fan.iter().map(|f| (f.tri, angle_at(&[tip, f.x, f.y].map(|v| m.pos[v as usize]), 0))).collect();
            for share in SLIM_SHARES {
                let slim = |f: &FanTri| angles[&f.tri] <= share * most;
                let Some(from) = fan.iter().position(|f| !slim(f)) else { continue };
                fan.rotate_left(from);
                let mut i = 0;
                while i < fan.len() {
                    let n = fan[i..].iter().take_while(|f| slim(f)).count();
                    if n > 0 {
                        // (The first is none, so there is one before; the one after the last is the first.)
                        let (before, needles, after) = (fan[i - 1], &fan[i..i + n], fan[(i + n) % fan.len()]);
                        let all: Vec<u32> = needles.iter().chain([&before, &after]).map(|f| f.tri).collect();
                        if before.tri != after.tri && !all.iter().any(|t| busy.contains(t)) && draw(m, tip, &before, needles, &after, width, &off) {
                            for t in &all {
                                let g = m.tris[*t as usize].group;
                                if g != NO_GROUP {
                                    renamed.entry(g).or_insert_with(new_group);
                                }
                            }
                            busy.extend(all);
                        }
                    }
                    i += n + 1;
                }
            }
        }
        if busy.is_empty() {
            break;
        }
        // A face that has another outline is one all the same, under another name.
        for t in &mut m.tris {
            t.group = renamed.get(&t.group).copied().unwrap_or(t.group);
        }
        changed = true;
    }
    changed
}

/// Draws the tip of needles side by side back between the faces before and after them; whether it could.
fn draw(m: &mut HullMesh, tip: u32, before: &FanTri, needles: &[FanTri], after: &FanTri, width: f64, off: &dyn Fn(&Vec3) -> f64) -> bool {
    let at = |v: u32| m.pos[v as usize];
    let tri = |t: [u32; 3]| -> Tri { t.map(at) };
    let (a, z) = (before.y, after.x);
    let o = at(tip);
    let angle = needles.iter().fold(0.0, |s, f| s + angle_at(&tri([tip, f.x, f.y]), 0));
    let long = needles.iter().flat_map(|f| [f.x, f.y]).fold(f64::INFINITY, |l, v| js_min(l, distance(&o, &at(v))));
    let (ta, tz) = (tri(m.tris[before.tri as usize].v), tri(m.tris[after.tri as usize].v));
    if angle > NEEDLE || tri_collapsed(&ta) || tri_collapsed(&tz) {
        return false;
    }
    let (na, nz) = (tri_normal(&ta), tri_normal(&tz));
    // The place `l` along, where the two planes meet or nearest it.
    let place = |l: f64| -> Vec3 {
        let (p, q) = (lerp(&o, &at(a), l / distance(&o, &at(a))), lerp(&o, &at(z), l / distance(&o, &at(z))));
        let (over_z, over_a) = (dot(&nz, &sub(&p, &o)).abs(), dot(&na, &sub(&q, &o)).abs());
        lerp(&p, &q, if over_z + over_a > 0.0 { over_z / (over_z + over_a) } else { 0.0 })
    };
    let most = (1.0 - LEFT_SHARE) * long;
    let far = DRAWN_BY.iter().map(|x| x * width).filter(|l| *l <= most).map(|l| (place(l), DRAWN_WIDTHS * width));
    let Some(p) = far.chain([(place(most), width + 2.0 * ROUTE_FT)]).find(|(p, least)| off(p) >= *least).map(|x| x.0) else { return false };
    if js_max(dot(&na, &sub(&p, &o)).abs(), dot(&nz, &sub(&p, &o)).abs()) > js_max(BLUNT_OFF_FT, js_min(DRAWN_OFF_FT, DRAWN_OFF_SHARE * width)) {
        return false;
    }
    // Each of the two faces is parted by a line to the new tip.
    let new = m.pos.len() as u32;
    let swap = |t: [u32; 3], a: u32, b: u32| t.map(|v| if v == a { b } else { v });
    let parts = [(before.tri, a, &ta, na), (after.tri, z, &tz, nz)].map(|(t, side, was, n)| {
        let own = &m.tris[t as usize];
        let c = Corner { pos: p, ..bary_corner(&own.c, &weights_in(was, &p)) };
        [tip, side].map(|gone| {
            let v = swap(own.v, gone, new);
            let shape: Tri = v.map(|w| if w == new { p } else { at(w) });
            let sound = !is_thin(&shape) && dot(&tri_normal(&shape), &n) > cos(STRAIGHT_DEG * DEG);
            let corners: [Corner; 3] = std::array::from_fn(|k| if v[k] == new { c.clone() } else { own.c[k].clone() });
            (sound, t, MeshTri { v, c: corners, attr: own.attr.clone(), face: NEW_FACE, quad_of: None, group: own.group })
        })
    });
    if parts.iter().flatten().any(|x| !x.0) {
        return false;
    }
    m.pos.push(p);
    let mut parted: Vec<u32> = needles.iter().map(|f| f.tri).collect();
    for f in needles {
        let own = &mut m.tris[f.tri as usize];
        let slot = |v: u32| own.v.iter().position(|w| *w == v).unwrap_or(0);
        let (k, j) = (slot(tip), slot(f.x));
        let share = distance(&o, &p) / distance(&o, &m.pos[f.x as usize]);
        own.c[k] = Corner { pos: p, ..lerp_corner(&own.c[k], &own.c[j], share) };
        (own.v[k], own.face) = (new, NEW_FACE);
    }
    for [(_, t, outer), (_, _, inner)] in parts {
        parted.push(t);
        let half = m.tris[t as usize].quad_of;
        m.tris[t as usize] = outer;
        m.tris.push(inner);
        parted.extend(half);
    }
    for t in parted {
        if let Some(j) = m.tris[t as usize].quad_of.take() {
            m.tris[j as usize].quad_of = None;
        }
    }
    true
}

/// Turns the edges beside needles near a rim, given by its edges (see the file comment). Only between loose triangles of one
/// look, which are no part of a larger flat face, and never an edge that bends so much that it shows. The needle's far corner keeps
/// what it had where light and UVs run on from the neighbor to the needle; else the neighbor's own go on over it. Whether
/// anything changed.
pub(super) fn blunt(m: &mut HullMesh, rim: &[[Vec3; 2]], width: f64) -> bool {
    let most = needle_angle(width);
    let at = |m: &HullMesh, t: [u32; 3]| -> Tri { t.map(|v| m.pos[v as usize]) };
    let swap = |t: [u32; 3], a: u32, b: u32| t.map(|v| if v == a { b } else { v });
    let mut changed = false;
    for _ in 0..BLUNT_ROUNDS {
        let uses = edge_uses(m);
        let mut busy: HashSet<u32> = HashSet::new();
        let mut made: HashSet<(u32, u32)> = HashSet::new();
        for t in 0..m.tris.len() as u32 {
            let v = m.tris[t as usize].v;
            // The tip: the corner across from the shortest side.
            let side = |k: usize| distance(&m.pos[v[(k + 1) % 3] as usize], &m.pos[v[(k + 2) % 3] as usize]);
            let k = (0..3).fold(0, |b, k| if side(k) < side(b) { k } else { b });
            let (tip, p, q) = (v[k], v[(k + 1) % 3], v[(k + 2) % 3]);
            let [a, b, c] = at(m, [tip, p, q]);
            let (to_p, to_q) = (sub(&b, &a), sub(&c, &a));
            let long = len(&to_p) * len(&to_q);
            if busy.contains(&t) || m.tris[t as usize].group != NO_GROUP || !(long > 0.0) || len(&cross(&to_p, &to_q)) > most * long || side(k) < SNAP_FT {
                continue;
            }
            if !rim.iter().any(|[s, e]| segment_distance(&a, &mid(&b, &c), s, e).d <= NEAR_WIDTHS * width) {
                continue;
            }
            // Across each long side, the neighbor and what turning that side does.
            let turned = |far: u32, other: u32| -> Option<(f64, u32, [u32; 3], [u32; 3])> {
                let [i, j] = uses.get(&key_of(tip, far))?[..] else { return None };
                let n = if i == t { j } else { i };
                let (own, next) = (&m.tris[t as usize], &m.tris[n as usize]);
                let x = next.v.into_iter().find(|w| *w != tip && *w != far)?;
                let new = key_of(x, other);
                if busy.contains(&n) || next.group != NO_GROUP || next.attr != own.attr || x == other || uses.has(&new) || made.contains(&new) {
                    return None;
                }
                let d = segment_distance(&m.pos[tip as usize], &m.pos[far as usize], &m.pos[x as usize], &m.pos[other as usize]);
                let inside = |f: f64| f > 1e-6 && f < 1.0 - 1e-6;
                if !(d.d <= BLUNT_OFF_FT && inside(d.s) && inside(d.t)) {
                    return None;
                }
                // The needle's far corner takes the place of the edge's in the neighbor; what is left is the piece past it.
                let (whole, rest) = (swap(next.v, far, other), swap(v, tip, x));
                let was = tri_normal(&at(m, next.v));
                let sound = |t: [u32; 3]| { let t = at(m, t); !is_thin(&t) && dot(&tri_normal(&t), &was) > cos(STRAIGHT_DEG * DEG) };
                (!tri_collapsed(&at(m, next.v)) && sound(whole) && sound(rest)).then_some((d.d, n, whole, rest))
            };
            let ways = [turned(p, q).map(|w| (w, p, q)), turned(q, p).map(|w| (w, q, p))];
            let Some(((_, n, whole, rest), far, other)) = ways.into_iter().flatten().min_by(|x, y| x.0.0.total_cmp(&y.0.0)) else { continue };
            made.insert(key_of(whole.into_iter().find(|w| *w != tip && *w != other).unwrap_or(tip), other));
            busy.extend([t, n]);
            let (old, needle) = (m.tris[n as usize].clone(), m.tris[t as usize].clone());
            let of = |t: &MeshTri, w: u32| t.c[t.v.iter().position(|o| *o == w).unwrap_or(0)].clone();
            let runs_on = |same: fn(&Corner, &Corner) -> bool| [tip, far].iter().all(|w| same(&of(&old, *w), &of(&needle, *w)));
            // The needle's other corner, which the neighbor doesn't have.
            let (own, next) = (of(&needle, other), of(&old, far));
            let past = if runs_on(same_carried) {
                own
            } else if runs_on(same_picture) {
                Corner { normal: next.normal, ..own }
            } else {
                Corner { pos: own.pos, uv: bary_corner(&old.c, &weights_in(&at(m, old.v), &own.pos)).uv, ..next }
            };
            let corner = |w: u32| if w == other { past.clone() } else { of(&old, w) };
            for (i, v) in [(n, whole), (t, rest)] {
                for j in [m.tris[i as usize].quad_of].into_iter().flatten() {
                    m.tris[j as usize].quad_of = None;
                }
                let c = v.map(corner);
                m.tris[i as usize] = MeshTri { v, c, attr: old.attr.clone(), face: NEW_FACE, quad_of: None, group: NO_GROUP };
            }
            changed = true;
        }
        if made.is_empty() {
            break;
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::hull::kernel::{faces_from_corners, to_mesh, Poly};

    #[test]
    fn a_turned_edge_leaves_every_corner_its_place_in_the_picture() {
        // A needle with its tip on the rim, and the face beside it. `break_at`: how much further on in the picture the needle has its own place.
        let (tip, p, q, g) = ([10.0, 0.0, 4.0], [9.06, 7.0, 4.0], [9.0, 8.0, 4.0], [20.0, 8.0, 3.98]);
        let uv = |p: &Vec3| [p[0] / 8.0, p[1] / 8.0];
        for break_at in [0.0, 3.0] {
            let face = |ps: [Vec3; 3], on: f64| Poly { corners: ps.iter().map(|p| Corner { pos: *p, uv: [uv(p)[0] + on, uv(p)[1]], normal: [0.0, 0.0, 1.0], extra: vec![0] }).collect(), attr: vec![0] };
            let mut m = to_mesh(&faces_from_corners(&[face([tip, q, p], break_at), face([tip, g, q], 0.0)], "test").unwrap());
            assert!(blunt(&mut m, &[[[0.0, 0.0, 4.0], [20.0, 0.0, 4.0]]], 2.0));
            for t in &m.tris {
                for (v, c) in t.v.iter().zip(&t.c) {
                    let want = uv(&m.pos[*v as usize]);
                    assert!((0..2).all(|k| (c.uv[k] - want[k]).abs() < 1e-6), "{break_at}: {:?} at {:?}", c.uv, m.pos[*v as usize]);
                }
            }
        }
    }
}
