// SPDX-License-Identifier: MIT
//! The narrow faces round a window that opens a hull and the inner walls set in from it: they close the space between the two skins, so that nobody
//! looks in between them. They are faces of the walls, look as the wall beside them does, and come and go with the window's hole in it.
//! A drawn room's own surfaces can stand farther in: there the same faces are a shaft, a part of the room's own that is made with it.
//!
//! The rim of the hole in each skin is a loop. The two loops of a window lie beside each other all round, and are joined corner to corner, by
//! the shorter way across at each step.

use super::canopy::{canopy_cutter_solid, canopy_records};
use super::work::Work;
use crate::build::hull::kernel::{corner_of, Corner};
use crate::build::hull::regions::field_corner;
use crate::build::rooms::list_mesh;
use crate::companion::RoomRecord;
use crate::format::errors::SohError;
use crate::format::part_types::HULL;
use crate::geometry::rasterise::{tri_collapsed, tri_normal};
use crate::geometry::voids::open_edges;
use crate::geometry::walls::{skin_distance, skin_of_faces};
use crate::mesh::{Mesh, MeshBuilder};
use crate::model::mat4::{apply_point, invert_affine};
use crate::model::transform::transform_faces;
use crate::vec3::{add, add_scaled, distance, dot, length, sub, Vec2, Vec3};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// Two rims farther from each other than this, all in all, aren't of one window.
const BESIDE_FT: f64 = 1.5;
/// So near the shape that a window cuts with, a rim is on it.
const ON_SHAPE_FT: f64 = 0.02;

type Key = [i64; 3];

fn key(p: &Vec3) -> Key {
    p.map(|x| (x * 1e4).round() as i64)
}

/// A side of a rim, the way round that its face has it: the triangle it is of, from where the side begins, and the face.
struct Side {
    tri: [Corner; 3],
    face: u32,
}

impl Side {
    /// The texture's place at a point off the rim, as if the face went on over the side and were folded to there.
    fn over_the_edge(&self, p: &Vec3) -> Vec2 {
        let [a, b, c] = [0, 1, 2].map(|k| self.tri[k].pos);
        let d = sub(&b, &a);
        let e = d.map(|x| x / length(&d).max(1e-12));
        let off = |p: &Vec3| { let r = sub(p, &a); (dot(&r, &e), add_scaled(&r, &e, -dot(&r, &e))) };
        let ((t, r), (_, inner)) = (off(p), off(&c));
        let out = -length(&r) / length(&inner).max(1e-12);
        field_corner(&self.tri, &add(&a, &add_scaled(&e.map(|x| x * t), &inner, out))).uv
    }
}

/// A rim's places the other way round: a hull faces out where a room's faces face in, so its rims go round the other way.
fn turned(l: &[Side]) -> Vec<Vec3> {
    l.iter().rev().map(|s| s.tri[0].pos).collect()
}

/// The rims of the holes in a skin.
fn rims(m: &Arc<Mesh>) -> Vec<Vec<Side>> {
    let open: HashSet<[Key; 2]> = open_edges(m).iter().flat_map(|e| [[key(&e.a), key(&e.b)], [key(&e.b), key(&e.a)]]).collect();
    if open.is_empty() {
        return vec![];
    }
    let mut from: HashMap<Key, Vec<(Key, Side)>> = HashMap::new();
    let mut starts = vec![];
    for f in 0..m.faces() {
        for t in m.tris(f) {
            let c = [0, 1, 2].map(|k| corner_of(m, 3 * t + k));
            for k in 0..3 {
                let (a, b) = (key(&c[k].pos), key(&c[(k + 1) % 3].pos));
                if a != b && open.contains(&[a, b]) {
                    from.entry(a).or_default().push((b, Side { tri: [0, 1, 2].map(|i| c[(k + i) % 3].clone()), face: f }));
                    starts.push(a);
                }
            }
        }
    }
    let mut out = vec![];
    for start in starts {
        let (mut at, mut l) = (start, vec![]);
        while let Some((to, side)) = from.get_mut(&at).and_then(Vec::pop) {
            l.push(side);
            at = to;
            if at == start {
                break;
            }
        }
        // One that doesn't come round is no hole.
        if at == start && l.len() >= 3 {
            out.push(l);
        }
    }
    out
}

/// How far a place is from a rim.
fn off(p: &Vec3, l: &[Vec3]) -> f64 {
    let nearest = |a: &Vec3, b: &Vec3| {
        let d = sub(b, a);
        distance(p, &add_scaled(a, &d, (dot(&sub(p, a), &d) / dot(&d, &d).max(1e-12)).clamp(0.0, 1.0)))
    };
    (0..l.len()).map(|i| nearest(&l[i], &l[(i + 1) % l.len()])).fold(f64::INFINITY, f64::min)
}

/// How far two rims are from each other, all in all.
fn apart(a: &[Vec3], b: &[Vec3]) -> f64 {
    let one = |a: &[Vec3], b: &[Vec3]| a.iter().map(|p| off(p, b)).sum::<f64>() / a.len() as f64;
    one(a, b).max(one(b, a))
}

/// Joins a hole's rim in a room's faces to the rim in the hull, `hull`, that goes round the same way. Its faces go into `b`, each with the look of the face beside it: the texture runs on over the edge.
fn join(b: &mut MeshBuilder, of: &Mesh, l: &[Side], hull: &[Vec3]) {
    let (n, m) = (l.len(), hull.len());
    let at = |i: usize| l[i % n].tri[0].pos;
    let pairs = (0..n).flat_map(|i| (0..m).map(move |j| (i, j)));
    let Some((i0, j0)) = pairs.min_by(|a, b| distance(&at(a.0), &hull[a.1]).total_cmp(&distance(&at(b.0), &hull[b.1]))) else { return };
    let (mut i, mut j) = (0, 0);
    while i < n || j < m {
        let (here, next) = (at(i0 + i), at(i0 + i + 1));
        let (h, over) = (hull[(j0 + j) % m], hull[(j0 + j + 1) % m]);
        let along = j >= m || i < n && distance(&next, &h) <= distance(&here, &over);
        let side = &l[(i0 + i) % n];
        let t = if along { [next, here, h] } else { [h, over, here] };
        if along { i += 1 } else { j += 1 }
        if tri_collapsed(&t) {
            continue;
        }
        let nrm = tri_normal(&t);
        t.iter().for_each(|p| b.corner(*p, nrm, side.over_the_edge(p), &side.tri[0].extra));
        b.face(1, of.attr(side.face), &[], None);
    }
}

/// Inner walls that windows were cut through, with the faces that join each hole's rim to the rim of the hole in the hull. `hulls`: those the windows cut, as they are cut.
/// And whether a hole was left without, as no rim in the hull goes with its own.
pub(super) fn with_reveals(wall: &Arc<Mesh>, hulls: &[Arc<Mesh>]) -> (Arc<Mesh>, bool) {
    let mine = rims(wall);
    if mine.is_empty() {
        return (wall.clone(), false);
    }
    let mut theirs: Vec<Vec<Vec3>> = hulls.iter().flat_map(rims).map(|l| turned(&l)).collect();
    let mut b = MeshBuilder::new(wall.corners_len() / 3, wall.faces() as usize);
    for f in 0..wall.faces() {
        b.copy_face(wall, f);
    }
    let mut missed = false;
    for l in mine {
        let at: Vec<Vec3> = l.iter().map(|s| s.tri[0].pos).collect();
        let best = theirs.iter().enumerate().map(|(i, h)| (apart(&at, h), i)).min_by(|a, b| a.0.total_cmp(&b.0)).filter(|x| x.0 <= BESIDE_FT);
        match best {
            Some((_, i)) => join(&mut b, wall, &l, &theirs.swap_remove(i)),
            None => missed = true,
        }
    }
    (b.finish(Some(wall)), missed)
}

/// The shafts from the holes that windows cut in a drawn room's surfaces to their holes in the hull, through whatever space there is between, in the room's frame. `seen`: the surfaces, cut and
/// with their looks. None where no window opens both.
pub(super) fn shafts(w: &Work, r: &RoomRecord, seen: &Arc<Mesh>) -> Result<Option<Arc<Mesh>>, SohError> {
    let recs = canopy_records(&w.rooms());
    if recs.is_empty() {
        return Ok(None);
    }
    let mut mine = rims(seen);
    let to_room = invert_affine(&r.frame)?;
    let mut b = MeshBuilder::new(0, 0);
    for rec in &recs {
        if mine.is_empty() {
            break;
        }
        // A hole is this window's where its rim lies on the shape that the window cuts with.
        let Some(shape) = canopy_cutter_solid(w.design(), w.companion(), rec).map(|m| transform_faces(&m, &to_room)).transpose()?.and_then(|m| skin_of_faces(&m)) else { continue };
        let on = |p: &Vec3| skin_distance(&shape, p, 1.0) < ON_SHAPE_FT;
        let (its, others): (Vec<Vec<Side>>, Vec<Vec<Side>>) = mine.into_iter().partition(|l| l.iter().all(|s| on(&s.tri[0].pos)));
        mine = others;
        if its.is_empty() {
            continue;
        }
        let hulls = rec.cuts.iter().filter_map(|c| w.design().parts.held(c.part)).filter(|p| p.ty == HULL).filter_map(|p| list_mesh(p));
        let mut theirs: Vec<Vec<Vec3>> = hulls.flat_map(rims).map(|l| turned(&l).iter().map(|p| apply_point(&to_room, p)).collect::<Vec<_>>()).filter(|l| l.iter().all(on)).collect();
        for l in its {
            let at: Vec<Vec3> = l.iter().map(|s| s.tri[0].pos).collect();
            let Some((_, i)) = theirs.iter().enumerate().map(|(i, h)| (apart(&at, h), i)).min_by(|a, b| a.0.total_cmp(&b.0)) else { break };
            join(&mut b, seen, &l, &theirs.swap_remove(i));
        }
    }
    let m = b.finish(None);
    Ok((m.faces() > 0).then_some(m))
}
