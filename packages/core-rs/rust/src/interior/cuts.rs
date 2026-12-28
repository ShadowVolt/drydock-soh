// SPDX-License-Identifier: MIT
//! The holes Drydock keeps in hulls and modeled walls, as one stack for each part. A hole remembers the very faces it went through
//! (keep.rs `Whole`), so closing it gives those faces back, and no wall ends up in more pieces for having been cut and closed.
//!
//! **Order.** Two doors in one flat hull side share its face: the second cut goes through pieces of the first, so the first can't be closed while
//! the second is open. Holes that share faces are therefore closed together, the last one first, and cut again in the order of the
//! ship's links. What a wall looks like then depends on which holes it has, never on the order they were made or moved in.
//!
//! **The user's own cuts.** A hull with Drydock's door in it has an open edge, and the hull tools that work on closed solids refuse one.
//! `with_walls_whole` closes the holes, has the tool work on the closed part, and cuts them again.
//!
//! Prior art: what CAD programs do with their feature tree, rolled back to before a feature, edited there and played forward again
//! (FreeCAD, "Topological naming problem"). Pitfall: a later feature that can't be built again on the changed solid: here that joint becomes a gap.

use super::keep::{made_of, CutMade, Looks, Whole};
use super::follow::{after_transform, wall_notes};
use super::given::Outline;
use super::links::{cant_cut, change_made, gap_words, heal_cuts, room_name, rooms_of, LinkPatch, SetRoomLink};
use super::make::{remake, Remake};
use super::openings::{cut_part_faces, facets, healed, on_rim, straight_corners, Opening, FACING, ROUND_OPENING_FT};
use super::outer::outer_set;
use super::shape::straight_outline;
use super::work::Work;
use crate::build::hull::faces::{faces_of, rounding, same_paint, twice_area, Walk};
use crate::build::hull::fold::FACE_FLAT_FT;
use crate::build::hull::forms::end_link_for_hole;
use crate::build::cdt::triangulate;
use crate::build::hull::kernel::{corner_of, inside2, plane_axes, to_mesh, Corner as MeshCorner, NO_GROUP};
use crate::build::hull::regions::field_corner;
use crate::build::hull::welded_view::welded_view;
use crate::build::room_owned::{owned_states, OwnedState};
use crate::build::rooms::list_mesh;
use crate::build::shapes::{faces_from_polygons, reverse_facing};
use crate::companion::rooms::link_frame;
use crate::companion::{Companion, Corner, Gap, GapReason, OwnedJob, RoomLink, RoomLinkKind, RoomsEntry, Text};
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::geometry::rasterise::tri_normal;
use crate::geometry::voids::{open_edges, COLLINEAR_TOL_FT};
use crate::mesh::{Columns, Mesh, MeshBuilder};
use crate::model::change::ChangeEvent;
use crate::model::commands::no_scale;
use crate::model::edit::{Made, State};
use crate::model::mat4::{apply_point, apply_vector, invert_affine, multiply, translation, Mat4};
use crate::vec3::{cross, dot, length, newell, sub, unit_div_over, Vec2, Vec3};
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

/// A corner this near a face is on it.
const NEAR_FT: f64 = 2e-3;
/// A lining's side stands along the hole's axis: its normal has no more than this share of it.
const STEEP: f64 = 0.05;

/// A face to compare others with: its triangles where the mesh is.
struct Flat {
    tris: Vec<([Vec3; 3], Vec3)>,
    lo: Vec3,
    hi: Vec3,
}

impl Flat {
    fn new(corners: &[Vec3]) -> Flat {
        let fold = |from: f64, f: fn(f64, f64) -> f64| std::array::from_fn(|k| corners.iter().fold(from, |m, p| f(m, p[k])));
        Flat { tris: corners.as_chunks::<3>().0.iter().map(|t| (*t, tri_normal(t))).collect(), lo: fold(f64::INFINITY, f64::min), hi: fold(f64::NEG_INFINITY, f64::max) }
    }

    /// Whether a point is on it, on a triangle that faces the way `n` does.
    fn holds(&self, p: &Vec3, n: &Vec3) -> bool {
        self.holds_facing(p, Some(n))
    }

    /// The same, whichever way the triangle faces when `n` is None.
    fn holds_facing(&self, p: &Vec3, n: Option<&Vec3>) -> bool {
        self.holds_seen(p, n, None)
    }

    /// The same for a corner of a hole's rim, with the hole's axis. The rim stands on the plan's grid (plan.rs), seen along that axis: on a face that slants
    /// away from it, a step of the grid is longer, and so the corner may lie farther beside the face it was cut from.
    fn holds_seen(&self, p: &Vec3, n: Option<&Vec3>, axis: Option<&Vec3>) -> bool {
        let slack = |across: f64| NEAR_FT / across.clamp(FACING, 1.0);
        let most = axis.map_or(NEAR_FT, |_| slack(0.0));
        if (0..3).any(|k| p[k] < self.lo[k] - most || p[k] > self.hi[k] + most) {
            return false;
        }
        self.tris.iter().any(|(t, m)| {
            // The way its corners go round, which isn't the way it faces: the game's faces go round clockwise.
            let round = cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0]));
            let Some(round) = unit_div_over(&round, length(&round), 1e-12) else { return false };
            let beside = |i: usize| {
                let e = sub(&t[(i + 1) % 3], &t[i]);
                dot(&cross(&e, &sub(p, &t[i])), &round) / length(&e).max(1e-9)
            };
            let off = axis.map_or(NEAR_FT, |a| slack(dot(m, a).abs()));
            n.is_none_or(|n| dot(m, n) > 0.999) && dot(&sub(p, &t[0]), m).abs() < NEAR_FT && (0..3).all(|i| beside(i) > -off)
        })
    }

    /// Whether a triangle is a piece of it. Corner by corner: a piece may lie across the line between two of the face's own triangles. With a hole's
    /// axis, the corners `at_rim` tells may lie as far off as its rim can.
    fn has(&self, t: &[Vec3; 3], axis: Option<&Vec3>, at_rim: &dyn Fn(&Vec3) -> bool) -> bool {
        // A sliver a grid step wide says nothing of the way it faces.
        let long = (0..3).map(|i| length(&sub(&t[(i + 1) % 3], &t[i]))).fold(0.0, f64::max);
        let n = (area(t) > 5.0 * NEAR_FT * long).then(|| tri_normal(t));
        t.iter().all(|p| self.holds_facing(p, n.as_ref()) || axis.is_some() && self.holds_seen(p, n.as_ref(), axis) && at_rim(p))
    }
}

fn middle(t: &[Vec3; 3]) -> Vec3 {
    std::array::from_fn(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0)
}

fn area(t: &[Vec3; 3]) -> f64 {
    let n = cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0]));
    length(&n) / 2.0
}

fn tris(m: &Mesh, f: u32) -> impl Iterator<Item = [Vec3; 3]> + '_ {
    m.shape.pos.view().tris_of(m.tris(f)).map(|t| t.map(|p| *p))
}

/// Which faces of a mesh are pieces of each of some others that a hole with this rim went through. A face is one's alone.
fn pieces(m: &Mesh, of: &[Flat], inv: &Mat4, rim: &[Vec2]) -> Vec<Vec<u32>> {
    let axis = [inv[8], inv[9], inv[10]];
    let at_rim = |p: &Vec3| { let q = apply_point(inv, p); on_rim(rim, &[q[0], q[1]]) };
    let mut out = vec![vec![]; of.len()];
    for f in 0..m.faces() {
        // One with no triangle is no piece of anything.
        if m.tris(f).is_empty() {
            continue;
        }
        let one = |axis: Option<&Vec3>| of.iter().position(|w| tris(m, f).all(|t| w.has(&t, axis, &at_rim)));
        if let Some(i) = one(None).or_else(|| one(Some(&axis))) {
            out[i].push(f);
        }
    }
    out
}

fn area_of(m: &Mesh, faces: &[u32]) -> f64 {
    faces.iter().flat_map(|f| tris(m, *f)).map(|t| area(&t)).sum()
}

/// A face's corners, edges and paint to the last bit: what tells one that a cut left alone.
fn bits(m: &Mesh, f: u32) -> (Vec<u64>, &[u8]) {
    (m.shape.pos.view().iter_of(m.corners(f)).flatten().map(|x| x.to_bits()).collect(), m.attr(f))
}

fn edge_ends(e: &[u8; 48]) -> [Vec3; 2] {
    let n = |i: usize| f64::from_be_bytes(std::array::from_fn(|k| e[8 * i + k]));
    [[n(0), n(1), n(2)], [n(3), n(4), n(5)]]
}

fn edge_bytes(e: &[Vec3; 2]) -> [u8; 48] {
    let mut out = [0; 48];
    e.iter().flatten().enumerate().for_each(|(i, x)| out[8 * i..8 * i + 8].copy_from_slice(&x.to_be_bytes()));
    out
}

/// Triangle sides (`3 * local_tri + side`) of stored face `f` that shared a manifold edge with another stored face in
/// the same explicit n-gon group before a cut.
pub(super) fn joined_sides(m: &Arc<Mesh>, f: u32) -> Vec<u32> {
    if m.groups.is_none() {
        return vec![];
    }
    let v = welded_view(m);
    let across = &faces_of(v).across;
    let mut out = vec![];
    for (local_t, t) in m.tris(f).enumerate() {
        let g = v.m.tris[t as usize].group;
        if g == NO_GROUP {
            continue;
        }
        for k in 0..3 {
            if let Some((j, _)) = across.at(t, k) {
                let o = &v.m.tris[j as usize];
                if o.group == g && o.face != f {
                    out.push(local_t as u32 * 3 + k as u32);
                }
            }
        }
    }
    out
}

/// Re-joins restored `Whole` faces with adjacent coplanar, `same_paint` faces across their recorded interior group edges
/// (or across any shared manifold edge for legacy `Whole` records when the pre-close mesh had groups). Never merges across
/// exterior edges when recorded interior-edge info is present.
pub(super) fn rejoin_restored(mesh: Arc<Mesh>, had_groups: bool, restored: &[(u32, &Whole)]) -> Arc<Mesh> {
    let needs_work = restored.iter().any(|(_, w)| match &w.joined {
        Some(sides) => !sides.is_empty(),
        None => had_groups,
    });
    if !needs_work {
        return mesh;
    }
    let v = welded_view(&mesh);
    let faces = faces_of(v);
    let mut candidates: Vec<(u32, (u32, usize), u32, (u32, usize), bool)> = vec![];
    for &(f, w) in restored {
        let range = mesh.tris(f);
        match &w.joined {
            Some(sides) => {
                for &side in sides {
                    let i = range.start + side / 3;
                    let k = (side % 3) as usize;
                    if i >= range.end {
                        continue;
                    }
                    let Some((j, l)) = faces.across.at(i, k) else { continue };
                    let other = v.m.tris[j as usize].face;
                    if other != f {
                        candidates.push((f, (i, k), other, (j, l), true));
                    }
                }
            }
            None if had_groups => {
                for i in range {
                    for k in 0..3 {
                        let Some((j, l)) = faces.across.at(i, k) else { continue };
                        let other = v.m.tris[j as usize].face;
                        if other != f {
                            candidates.push((f, (i, k), other, (j, l), false));
                        }
                    }
                }
            }
            None => {}
        }
    }
    if candidates.is_empty() {
        return mesh;
    }
    let n_faces = mesh.faces() as usize;
    let mut parent: Vec<u32> = (0..n_faces as u32).map(|f| mesh.group_of(f)).collect();
    let mut members: Vec<Vec<u32>> = vec![vec![]; n_faces];
    for f in 0..n_faces as u32 {
        members[parent[f as usize] as usize].push(f);
    }
    let find = |parent: &mut [u32], mut x: u32| -> u32 {
        while parent[x as usize] != x {
            parent[x as usize] = parent[parent[x as usize] as usize];
            x = parent[x as usize];
        }
        x
    };
    let mut walk = Walk::new(&v.m, &faces.across);
    let mut changed = false;
    for (f_a, s_a, f_b, s_b, allow_four) in candidates {
        let ra = find(&mut parent, f_a);
        let rb = find(&mut parent, f_b);
        if ra == rb || !same_paint(&v.m, s_a, s_b) {
            continue;
        }
        let mut tris: Vec<u32> = Vec::new();
        for &f in members[ra as usize].iter().chain(&members[rb as usize]) {
            tris.extend(mesh.tris(f));
        }
        let ours: HashSet<u32> = tris.iter().copied().collect();
        let (loops, plane) = walk.outline(&tris, &|j| ours.contains(&j));
        let four = allow_four && tris.len() == 2 && matches!(&loops[..], [l] if l.len() == 4);
        let flat = plane.off <= FACE_FLAT_FT && tris.iter().all(|i| dot(&twice_area(&v.m, *i), &plane.n) >= -rounding(&v.m, *i));
        if !(four || flat) {
            continue;
        }
        let (keep, drop) = if ra < rb { (ra, rb) } else { (rb, ra) };
        parent[drop as usize] = keep;
        let moved = std::mem::take(&mut members[drop as usize]);
        members[keep as usize].extend(moved);
        changed = true;
    }
    if !changed {
        return mesh;
    }
    let mut c = Columns::of(&mesh);
    c.set_groups((0..n_faces as u32).map(|f| (f, find(&mut parent, f))));
    c.finish(Some(&mesh))
}

/// Cuts an opening out of a mesh where it lies within `range` along its axis, and what closes it again. None when nothing is there.
pub(super) fn cut_hole(m: &Arc<Mesh>, part: PartId, o: &Opening, range: &Vec2) -> Result<Option<(Arc<Mesh>, CutMade)>, SohError> {
    let Some((faces, rim, lined)) = cut_part_faces(m, o, range)? else { return Ok(None) };
    let inv = invert_affine(&o.at)?;
    let left: HashSet<(Vec<u64>, &[u8])> = (0..faces.faces()).map(|f| bits(&faces, f)).collect();
    let mut whole: Vec<Whole> = vec![];
    for f in (0..m.faces()).filter(|f| !left.contains(&bits(m, *f))) {
        let corners: Vec<MeshCorner> = m.corners(f).map(|c| corner_of(m, c)).collect();
        whole.push(Whole {
            nth: f,
            corners: corners.iter().map(|c| apply_point(&inv, &c.pos)).collect(),
            edges: m.face_edges(f).iter().map(|e| edge_ends(e).map(|p| apply_point(&inv, &p))).collect(),
            left: 0.0,
            looks: Some(Looks { attr: m.attr(f).to_vec(), corners: corners.iter().map(|c| (apply_vector(&inv, &c.normal), c.uv, c.extra.clone())).collect() }),
            joined: Some(joined_sides(m, f)),
        });
    }
    let flats: Vec<Flat> = whole.iter().map(|w| Flat::new(&w.corners.iter().map(|p| apply_point(&o.at, p)).collect::<Vec<_>>())).collect();
    for (w, mine) in whole.iter_mut().zip(pieces(&faces, &flats, &inv, &rim)) {
        w.left = area_of(&faces, &mine);
    }
    let mut cut = CutMade { part, at: o.at, rim: straight_corners(&rim), range: *range, lined, whole, more: None };
    // What doesn't close to what it was is closed by its rim alone.
    if !closed(&faces, &cut)?.is_some_and(|x| x.faces() == m.faces() && x.corners_len() == m.corners_len()) {
        cut.whole.clear();
    }
    Ok(Some((faces, cut)))
}

/// A mesh with a hole closed to the very faces it went through. None when what is left of them isn't as the cut left it.
pub(super) fn closed(m: &Arc<Mesh>, cut: &CutMade) -> Result<Option<Arc<Mesh>>, SohError> {
    if cut.whole.is_empty() {
        return Ok(None);
    }
    let inv = invert_affine(&cut.at)?;
    let rim: Vec<Vec2> = cut.rim.iter().map(|c| c.at).collect();
    let axis = [cut.at[2], cut.at[6], cut.at[10]];
    let steep = |t: &[Vec3; 3]| dot(&tri_normal(t), &axis).abs() < STEEP;
    let is_lining = |f: u32| {
        let on = |p: &Vec3| {
            let q = apply_point(&inv, p);
            q[2] > cut.range[0] - 1.0 && q[2] < cut.range[1] + 1.0 && on_rim(&rim, &[q[0], q[1]])
        };
        cut.lined && tris(m, f).all(|t| steep(&t) && t.iter().all(on))
    };
    let flats: Vec<Flat> = cut.whole.iter().map(|w| Flat::new(&w.corners.iter().map(|p| apply_point(&cut.at, p)).collect::<Vec<_>>())).collect();
    let mine = pieces(m, &flats, &inv, &rim);
    for (w, l) in cut.whole.iter().zip(&mine) {
        let as_left = (area_of(m, l) - w.left).abs() <= 1e-6 * w.left.max(1.0);
        if !as_left || l.windows(2).any(|f| m.attr(f[0]) != m.attr(f[1])) || (l.is_empty() && w.looks.is_none()) {
            return Ok(None);
        }
    }
    let taken: HashSet<u32> = mine.iter().flatten().copied().collect();
    if covered(m, &taken, &inv, &rim) {
        return Ok(None);
    }
    let rest: Vec<u32> = (0..m.faces()).filter(|f| !taken.contains(f) && !is_lining(*f)).collect();
    // Each face back in its own place in the list. One with pieces left stands where they do; one with none, where it was.
    let mut order: Vec<(u32, u32, usize)> = cut.whole.iter().zip(&mine).enumerate().map(|(i, (_, l))| (l.first().copied().unwrap_or(u32::MAX), 0, i)).collect();
    let gone: Vec<usize> = order.iter().filter(|x| x.0 == u32::MAX).map(|x| x.2).collect();
    order.retain(|x| x.0 != u32::MAX);
    order.extend(rest.iter().map(|f| (*f, 1, *f as usize)));
    order.sort_unstable();
    for i in gone {
        order.insert((cut.whole[i].nth as usize).min(order.len()), (0, 0, i));
    }
    let mut out = MeshBuilder::new(m.corners_len() / 3, order.len());
    let mut restored: Vec<(u32, &Whole)> = vec![];
    for (_, kept, i) in order {
        if kept == 1 {
            out.copy_face(m, i as u32);
            continue;
        }
        let (w, l) = (&cut.whole[i], &mine[i]);
        // The pieces say how it looks when they have been painted since.
        let known = w.looks.as_ref().filter(|x| l.is_empty() || as_it_looked(m, l, w, x, &cut.at));
        for (k, p) in w.corners.iter().enumerate() {
            let at = apply_point(&cut.at, p);
            let c = match known {
                Some(x) => looked(w, x, k, &cut.at),
                None => corner_on(m, l, &at),
            };
            out.corner(c.pos, c.normal, c.uv, &c.extra);
        }
        let n = w.corners.len() / 3;
        let edges: Vec<[u8; 48]> = w.edges.iter().map(|e| edge_bytes(&e.map(|p| apply_point(&cut.at, &p)))).collect();
        let attr = l.first().map_or_else(|| w.looks.as_ref().map_or(&[0][..], |x| &x.attr), |f| m.attr(*f));
        let f = out.face(n.min(3) as u8, attr, &edges, None);
        // It stands where its pieces stood, all of them in this one face.
        for (k, p) in l.iter().enumerate() {
            out.pieces_in(if k == 0 { f..f + 1 } else { f + 1..f + 1 }, m, *p);
        }
        restored.push((f, w));
    }
    Ok(Some(rejoin_restored(out.finish(Some(m)), m.groups.is_some(), &restored)))
}

/// A corner of a face as it was before the cut, in the ship.
fn looked(w: &Whole, x: &Looks, k: usize, at: &Mat4) -> MeshCorner {
    let (normal, uv, extra) = x.corners[k].clone();
    MeshCorner { pos: apply_point(at, &w.corners[k]), normal: apply_vector(at, &normal), uv, extra }
}

/// Whether the pieces of a face still look as the cut left them: each corner of theirs has the texture place and normal the face had there. Its
/// triangles may each lay the texture their own way (a ball's do), so where a piece has lost a corner, its own triangle can't always tell.
fn as_it_looked(m: &Mesh, pieces: &[u32], w: &Whole, x: &Looks, at: &Mat4) -> bool {
    const SAME: f64 = 1e-3;
    let tris: Vec<([MeshCorner; 3], Flat)> = (0..w.corners.len() / 3)
        .map(|t| [0, 1, 2].map(|k| looked(w, x, 3 * t + k, at)))
        .map(|k| { let f = Flat::new(&[k[0].pos, k[1].pos, k[2].pos]); (k, f) })
        .collect();
    pieces.iter().flat_map(|f| m.corners(*f)).all(|c| {
        let c = corner_of(m, c);
        tris.iter().filter(|(_, flat)| flat.holds_seen(&c.pos, None, Some(&[at[2], at[6], at[10]]))).any(|(k, _)| {
            let was = field_corner(k, &c.pos);
            let near = |a: f64, b: f64| (a - b).abs() <= SAME * b.abs().max(1.0);
            (0..2).all(|i| near(c.uv[i], was.uv[i])) && (0..3).all(|i| near(c.normal[i], was.normal[i])) && k.iter().any(|k| k.extra == c.extra)
        })
    })
}

/// The middle of each side of a rim, so far outside it; inside it below 0.
fn beside_rim(rim: &[Vec2], out_ft: f64) -> Vec<Vec2> {
    let by = if crate::vec3::area_twice(rim) < 0.0 { -out_ft } else { out_ft };
    let n = rim.len();
    let sides = (0..n).map(|i| (&rim[i], &rim[(i + 1) % n]));
    sides.filter_map(|(a, b)| super::plan::way(a, b).map(|d| [(a[0] + b[0]) / 2.0 + d[1] * by, (a[1] + b[1]) / 2.0 - d[0] * by])).collect()
}

/// Whether a hole has something in it: a place just inside the middle of one of its sides lies on a piece of the faces it went through.
fn covered(m: &Mesh, taken: &HashSet<u32>, inv: &Mat4, rim: &[Vec2]) -> bool {
    let places = beside_rim(rim, -0.01);
    taken.iter().flat_map(|f| tris(m, *f)).any(|t| {
        let q = t.map(|p| apply_point(inv, &p));
        let side = |i: usize, p: &Vec2| (q[(i + 1) % 3][0] - q[i][0]) * (p[1] - q[i][1]) - (q[(i + 1) % 3][1] - q[i][1]) * (p[0] - q[i][0]);
        places.iter().any(|p| (0..3).all(|i| side(i, p) > 1e-9) || (0..3).all(|i| side(i, p) < -1e-9))
    })
}

/// A face's corner as one of its pieces still has it, to the last bit; else worked out from the piece's triangle it is nearest.
pub(super) fn corner_on(m: &Mesh, pieces: &[u32], p: &Vec3) -> MeshCorner {
    if let Some(c) = pieces.iter().flat_map(|f| m.corners(*f)).find(|c| length(&sub(m.shape.pos.view().at(*c), p)) < NEAR_FT) {
        return corner_of(m, c);
    }
    let far = |t: &[Vec3; 3]| length(&sub(&middle(t), p));
    let all = pieces.iter().flat_map(|f| m.tris(*f).map(|t| 3 * t));
    let at = |c: u32| [0, 1, 2].map(|k| *m.shape.pos.view().at(c + k));
    // A sliver says little of the plane it is in.
    let best = all.min_by(|a, b| (area(&at(*a)) < 1e-3).cmp(&(area(&at(*b)) < 1e-3)).then(far(&at(*a)).total_cmp(&far(&at(*b)))));
    let c = best.unwrap_or(0);
    let k = [0, 1, 2].map(|i| corner_of(m, c + i));
    let mut out = field_corner(&k, p);
    out.normal = unit_div_over(&out.normal, length(&out.normal), 1e-9).unwrap_or(k[0].normal);
    out
}

/// A mesh with the pieces of some faces joined to those faces again, after its hole was closed by its rim alone.
fn put_together(m: &Arc<Mesh>, cut: &CutMade) -> Result<Arc<Mesh>, SohError> {
    // As if the pieces covered each face: with nothing left to close, they are taken when they do.
    let whole = |w: &Whole| Whole { left: w.corners.as_chunks::<3>().0.iter().map(area).sum(), looks: None, ..w.clone() };
    let mut now = m.clone();
    for w in &cut.whole {
        let one = CutMade { whole: vec![whole(w)], rim: vec![], lined: false, ..cut.clone() };
        if let Some(x) = closed(&now, &one)? {
            now = x;
        }
    }
    Ok(now)
}

/// A hole closed: to its very faces, or by its rim where they have changed since. None when the hole itself has.
pub(super) fn closed_or_healed(m: &Arc<Mesh>, cut: &CutMade) -> Result<Option<Arc<Mesh>>, SohError> {
    if let Some(x) = closed(m, cut)? {
        return Ok(Some(x));
    }
    if widened(m, cut)? {
        return Ok(None);
    }
    match healed(m, &Opening { at: cut.at, outline: cut.rim.clone() }, cut.lined)? {
        Some(x) => put_together(&x, cut).map(Some),
        None => Ok(None),
    }
}

/// Whether some of the wall beside a hole has gone since it was cut: just outside the middle of a side, where one of the faces it went through
/// was, there is no face now.
fn widened(m: &Mesh, cut: &CutMade) -> Result<bool, SohError> {
    let inv = invert_affine(&cut.at)?;
    let rim: Vec<Vec2> = cut.rim.iter().map(|c| c.at).collect();
    let places = beside_rim(&rim, 0.01);
    let over = |t: &[Vec3; 3], p: &Vec2| {
        let side = |i: usize| (t[(i + 1) % 3][0] - t[i][0]) * (p[1] - t[i][1]) - (t[(i + 1) % 3][1] - t[i][1]) * (p[0] - t[i][0]);
        (0..3).all(|i| side(i) > 1e-9) || (0..3).all(|i| side(i) < -1e-9)
    };
    let was: Vec<Vec2> = places.into_iter().filter(|p| cut.whole.iter().any(|w| w.corners.as_chunks::<3>().0.iter().any(|t| over(t, p)))).collect();
    if was.is_empty() {
        return Ok(false);
    }
    let near = |t: &[Vec3; 3]| t.iter().any(|q| q[2] > cut.range[0] - 1.0) && t.iter().any(|q| q[2] < cut.range[1] + 1.0);
    let now: Vec<[Vec3; 3]> = (0..m.faces()).flat_map(|f| tris(m, f)).map(|t| t.map(|p| apply_point(&inv, &p))).filter(near).collect();
    Ok(was.iter().any(|p| !now.iter().any(|t| over(t, p))))
}

/// Whether a hole can be closed where it is said to be.
pub(super) fn hole_is_there(w: &Work, cut: &CutMade) -> Result<bool, SohError> {
    let Some(m) = w.design().parts.held(cut.part).and_then(|p| list_mesh(p)) else { return Ok(false) };
    Ok(closed_or_healed(m, cut)?.is_some())
}

/// Whether every hole of a link can be closed: where it was cut, or where the link is now, since a hull part that is moved takes both along.
pub(super) fn link_closes(w: &Work, l: &Arc<RoomLink>) -> Result<bool, SohError> {
    let now = link_frame(&w.rooms(), l);
    for c in &made_of(l).cuts {
        if !hole_is_there(w, c)? && !now.map_or(Ok(false), |at| hole_is_there(w, &CutMade { at, ..c.clone() }))? {
            return Ok(false);
        }
    }
    Ok(true)
}

// ------------------------------------------------------------------ the holes of a part

/// A hole with the link it is of, and that link's outline.
#[derive(Clone)]
pub(super) struct Hole {
    pub link: Text,
    outline: Vec<crate::companion::Corner>,
    pub cut: CutMade,
}

/// The holes in a part, in the order of the links, which is the order they are cut in.
pub(super) fn holes_in(w: &Work, part: PartId) -> Result<Vec<Hole>, SohError> {
    let e = w.rooms();
    let mut out = vec![];
    for (key, l) in e.links.iter() {
        for mut cut in made_of(l).cuts.into_iter().filter(|c| c.part == part) {
            // The whole ship may have moved since, the hole with it. Along its axis a hole can be closed by its rim from either place, so its very faces are asked first.
            if let Some(now) = link_frame(&e, l).filter(|now| !super::links::as_cut(now, &cut.at)) {
                let there = CutMade { at: now, ..cut.clone() };
                let exact = |c: &CutMade| w.design().parts.held(part).and_then(|p| list_mesh(p)).map_or(Ok(None), |m| closed(m, c)).map(|x| x.is_some());
                if !exact(&cut)? && (exact(&there)? || !hole_is_there(w, &cut)? && hole_is_there(w, &there)?) {
                    cut = there;
                }
            }
            // A way that is wider at the hull than at the room is cut there as it was.
            let outline = if super::outer::outer_set(l).is_some() { cut.rim.clone() } else { l.outline.clone() };
            out.push(Hole { link: key.clone(), outline, cut });
        }
    }
    Ok(out)
}

fn flats_of(c: &CutMade) -> Vec<Flat> {
    c.whole.iter().map(|w| Flat::new(&w.corners.iter().map(|p| apply_point(&c.at, p)).collect::<Vec<_>>())).collect()
}

/// Whether some triangle of one lies on the other.
fn touch(a: &[Flat], b: &[Flat]) -> bool {
    let on = |a: &[Flat], b: &[Flat]| a.iter().flat_map(|f| &f.tris).any(|(t, n)| b.iter().any(|g| g.holds(&middle(t), n)));
    on(a, b) || on(b, a)
}

/// The holes that share faces with some first ones, or with one that does, in their order.
fn sharing(all: &[Hole], mut first: Vec<bool>) -> Vec<Hole> {
    let flats: Vec<Vec<Flat>> = all.iter().map(|h| flats_of(&h.cut)).collect();
    let mut todo: Vec<usize> = (0..all.len()).filter(|i| first[*i]).collect();
    while let Some(i) = todo.pop() {
        for j in 0..all.len() {
            if !first[j] && touch(&flats[i], &flats[j]) {
                first[j] = true;
                todo.push(j);
            }
        }
    }
    all.iter().zip(first).filter(|x| x.1).map(|x| x.0.clone()).collect()
}

/// A mesh with some holes closed to their very faces, the last first. None when one of them isn't as it was cut.
fn all_closed(m: &Arc<Mesh>, holes: &[Hole]) -> Result<Option<Arc<Mesh>>, SohError> {
    let mut now = m.clone();
    for h in holes.iter().rev() {
        match closed(&now, &h.cut)? {
            Some(x) => now = x,
            None => return Ok(None),
        }
    }
    Ok(Some(now))
}

/// Cuts holes one after another. What each remembers now; None for one with nothing left to cut, or that can't be cut there.
fn all_cut(m: &Arc<Mesh>, holes: &[Hole]) -> (Arc<Mesh>, Vec<Option<CutMade>>) {
    let mut now = m.clone();
    let cuts = holes.iter().map(|h| {
        let (x, cut) = cut_hole(&now, h.cut.part, &Opening { at: h.cut.at, outline: h.outline.clone() }, &h.cut.range).ok()??;
        now = x;
        Some(cut)
    });
    let cuts = cuts.collect();
    (now, cuts)
}

fn remember(w: &mut Work, part: PartId, holes: &[Hole], cuts: Vec<Option<CutMade>>) -> Result<(), SohError> {
    for (h, cut) in holes.iter().zip(cuts) {
        change_made(w, &h.link, |m| {
            m.cuts.retain(|c| c.part != part);
            m.cuts.extend(cut);
        })?;
    }
    Ok(())
}

/// Cuts a link's opening in a part that isn't Drydock's, where it lies within `range` along its axis. False when nothing was there to cut.
pub(super) fn open(w: &mut Work, key: &Text, part: PartId, o: &Opening, range: &Vec2) -> Result<bool, SohError> {
    let Some(m) = w.design().parts.held(part).and_then(|p| list_mesh(p)).cloned() else { return Ok(false) };
    let all: Vec<Hole> = holes_in(w, part)?.into_iter().filter(|h| h.link != *key).collect();
    let falls: Vec<Flat> = facets(&m, &invert_affine(&o.at)?, &o.straight(), range).iter().map(|f| Flat::new(&tris(&m, f.face).flatten().collect::<Vec<_>>())).collect();
    let first = all.iter().map(|h| touch(&falls, &flats_of(&h.cut))).collect();
    let mut holes = sharing(&all, first);
    if let (false, Some(whole)) = (holes.is_empty(), all_closed(&m, &holes)?) {
        let e = w.rooms();
        let place = |k: &Text| e.links.iter().position(|(x, _)| x == k);
        let mine = Hole { link: key.clone(), outline: o.outline.clone(), cut: CutMade { part, at: o.at, rim: vec![], range: *range, lined: false, whole: vec![], more: None } };
        let at = holes.iter().position(|h| place(&h.link) > place(key)).unwrap_or(holes.len());
        holes.insert(at, mine);
        let (now, cuts) = all_cut(&whole, &holes);
        if cuts.iter().all(Option::is_some) {
            end_link_for_hole(w, part)?;
            w.replace_faces(part, &now)?;
            remember(w, part, &holes, cuts)?;
            return Ok(true);
        }
    }
    let Some((now, cut)) = cut_hole(&m, part, o, range)? else { return Ok(false) };
    end_link_for_hole(w, part)?;
    w.replace_faces(part, &now)?;
    change_made(w, key, |m| m.cuts.push(cut))?;
    Ok(true)
}

/// Closes a link's hole in a part. False when the hole is no longer as it was cut, and nothing is done.
pub(super) fn close(w: &mut Work, key: &Text, part: PartId) -> Result<bool, SohError> {
    let Some(m) = w.design().parts.held(part).and_then(|p| list_mesh(p)).cloned() else { return Ok(false) };
    let all = holes_in(w, part)?;
    let Some(mine) = all.iter().find(|h| h.link == *key).cloned() else { return Ok(false) };
    let mut holes = sharing(&all, all.iter().map(|h| h.link == *key).collect());
    let mut now = None;
    if let Some(whole) = all_closed(&m, &holes)? {
        holes.retain(|h| h.link != *key);
        let (x, cuts) = all_cut(&whole, &holes);
        if cuts.iter().all(Option::is_some) {
            remember(w, part, &holes, cuts)?;
            now = Some(x);
        }
    }
    let now = match now {
        Some(x) => Some(x),
        None => closed_or_healed(&m, &mine.cut)?,
    };
    let Some(now) = now else { return Ok(false) };
    w.replace_faces(part, &now)?;
    change_made(w, key, |m| m.cuts.retain(|c| c.part != part))?;
    Ok(true)
}

/// Whether a link's hole in a part closes to the very faces it went through, from the place it was cut at.
pub(super) fn closes_as_cut(w: &Work, key: &Text, part: PartId) -> Result<bool, SohError> {
    let Some(m) = w.design().parts.held(part).and_then(|p| list_mesh(p)) else { return Ok(false) };
    let mut all = vec![];
    for (k, l) in w.rooms().links.iter() {
        all.extend(made_of(l).cuts.into_iter().filter(|c| c.part == part).map(|cut| Hole { link: k.clone(), outline: vec![], cut }));
    }
    let first = all.iter().map(|h| h.link == *key).collect();
    Ok(all_closed(m, &sharing(&all, first))?.is_some())
}

/// A part's faces with every hole Drydock keeps in it closed, the part itself left as it is: what a room's walls are cut to, and what lining
/// is made from. A hole that isn't as it was cut stays open. For a tracked canopy window whose glass is not hand-edited, returns its cutter solid.
pub(super) fn part_whole(w: &Work, part: PartId) -> Result<Option<Arc<Mesh>>, SohError> {
    if let Some(src) = super::canopy::restore_canopy_source_mesh(w, part) {
        return Ok(Some(src));
    }
    let Some(m) = w.design().parts.held(part).and_then(|p| list_mesh(p)) else { return Ok(None) };
    let mut now = m.clone();
    for h in holes_in(w, part)?.iter().rev() {
        now = closed_or_healed(&now, &h.cut)?.unwrap_or(now);
    }
    now = super::canopy::heal_all_canopy_cuts_in(w, part, &now);
    now = super::room_hull::heal_all_room_cuts_in(w, part, &now);
    Ok(Some(now))
}

/// Read-only helper returning a Hull part's closed solid with link holes and canopy cuts healed (keeping room cuts intact).
pub(super) fn hull_closed_before_canopies(w: &Work, part: PartId) -> Result<Option<Arc<Mesh>>, SohError> {
    let Some(m) = w.design().parts.held(part).and_then(|p| list_mesh(p)) else { return Ok(None) };
    let mut now = m.clone();
    for h in holes_in(w, part)?.iter().rev() {
        now = closed_or_healed(&now, &h.cut)?.unwrap_or(now);
    }
    now = super::canopy::heal_all_canopy_cuts_in(w, part, &now);
    if now.faces() == 0
        || !crate::geometry::voids::open_edges(&now).is_empty()
        || crate::build::hull::kernel::signed_volume(&now) <= 0.0
    {
        return Ok(None);
    }
    Ok(Some(now))
}

/// A part's closed solid as it was before windows and doors opened it, for those who look at whole hulls: joins, volumes, sections. None where no such
/// hole is kept in it, and where it isn't closed even so: its own faces are all there is then. What rooms cut into it stays cut. While the part and its
/// holes stay the same this gives the same mesh, so what is kept by the mesh's `rev` holds.
pub(crate) fn hull_before_windows(s: &State, part: PartId) -> Result<Option<Arc<Mesh>>, SohError> {
    static CLOSED: super::kept::MeshKept<Option<Arc<Mesh>>> = super::kept::MeshKept::new(200);
    let Some(m) = s.design().parts.held(part).and_then(|p| list_mesh(p)) else { return Ok(None) };
    let Some(e) = s.companion().rooms.as_ref() else { return Ok(None) };
    let linked = e.links.values().any(|l| made_of(l).cuts.iter().any(|c| c.part == part));
    if !linked && !super::canopy::has_canopy_cuts_in(s, part) {
        return Ok(None);
    }
    let w = Work::reading(s)?;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for x in holes_in(&w, part)? {
        std::hash::Hash::hash(&format!("{:?}{:?}{:?}", x.cut.at, x.cut.rim, x.cut.range), &mut h);
    }
    std::hash::Hash::hash(&super::canopy::cuts_print(e, part), &mut h);
    CLOSED.get_or(m, std::hash::Hasher::finish(&h), || hull_closed_before_canopies(&w, part))
}

/// `part_whole`, kept for the next one who asks: many joints ask it of one hull. The part's own faces where no hole is kept in it.
pub(super) fn whole_kept(w: &Work, part: PartId) -> Result<Option<Arc<Mesh>>, SohError> {
    static WHOLE: super::kept::MeshKept<Option<Arc<Mesh>>> = super::kept::MeshKept::new(200);
    let Some(m) = w.design().parts.held(part).and_then(|p| list_mesh(p)) else { return Ok(None) };
    let holes = holes_in(w, part)?;
    let st = w.state();
    let has_other = super::canopy::has_canopy_cuts_in(&st, part)
        || super::room_hull::has_room_cuts_in(&st, part)
        || super::canopy::is_canopy_window(&st, part);
    if holes.is_empty() && !has_other {
        return Ok(Some(m.clone()));
    }
    if has_other {
        return part_whole(w, part);
    }
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for x in &holes {
        std::hash::Hash::hash(&format!("{:?}{:?}{:?}", x.cut.at, x.cut.rim, x.cut.range), &mut h);
    }
    WHOLE.get_or(m, std::hash::Hasher::finish(&h), || part_whole(w, part))
}

/// `whole_kept` for the space of a room in a hull part, with the holes closed as well that aren't as Drydock cut them any more, since the wall beside them was shaped: each straight across from its rim
/// as that is now. A hull is no less closed for a hallway that comes in through it. What the user opened stays open.
pub(super) fn whole_for_rooms(w: &Work, part: PartId) -> Result<Option<Arc<Mesh>>, SohError> {
    static CLOSED: super::kept::MeshKept<Arc<Mesh>> = super::kept::MeshKept::new(200);
    let Some(m) = whole_kept(w, part)? else { return Ok(None) };
    if !has_link_holes(&w.state(), part) {
        return Ok(Some(m));
    }
    let holes = holes_in(w, part)?;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for x in &holes {
        std::hash::Hash::hash(&format!("{:?}{:?}", x.cut.at, x.cut.rim), &mut h);
    }
    let whole = m.clone();
    CLOSED
        .get_or(&m, std::hash::Hasher::finish(&h), || {
            let (mut now, mut lost) = (w.design().parts.held(part).and_then(|p| list_mesh(p)).unwrap_or(&whole).clone(), vec![]);
            for x in holes.iter().rev() {
                match closed_or_healed(&now, &x.cut)? {
                    Some(x) => now = x,
                    None => lost.push(Opening { at: x.cut.at, outline: x.cut.rim.clone() }.middle()),
                }
            }
            // A rim that can't be closed leaves the part as it is, which the room then says: no step in Model is refused for it.
            Ok(capped(&whole, &lost).unwrap_or(whole))
        })
        .map(Some)
}

/// A mesh with the opening nearest each of some places closed straight across from its rim. As it is where there is none.
fn capped(m: &Arc<Mesh>, places: &[Vec3]) -> Result<Arc<Mesh>, SohError> {
    if places.is_empty() {
        return Ok(m.clone());
    }
    let hm = to_mesh(m);
    let sides = || hm.tris.iter().flat_map(|t| (0..3).map(move |k| (t.v[k], t.v[(k + 1) % 3]))).filter(|(a, b)| a != b);
    let used: HashSet<(u32, u32)> = sides().collect();
    let next: BTreeMap<u32, u32> = sides().filter(|(a, b)| !used.contains(&(*b, *a))).collect();
    // Once round each opening, as its faces go round.
    let mut rims: Vec<Vec<Vec3>> = vec![];
    let mut done: HashSet<u32> = HashSet::new();
    for from in next.keys() {
        let (mut at, mut rim) = (*from, vec![]);
        while let Some(to) = next.get(&at).filter(|_| done.insert(at)) {
            rim.push(hm.pos[at as usize]);
            at = *to;
        }
        if at == *from && rim.len() > 2 {
            rims.push(rim);
        }
    }
    let far = |rim: &[Vec3], p: &Vec3| length(&sub(&std::array::from_fn(|k| rim.iter().map(|q| q[k]).sum::<f64>() / rim.len() as f64), p));
    let mut polys: Vec<Vec<Vec3>> = vec![];
    for p in places {
        let Some(i) = (0..rims.len()).min_by(|a, b| far(&rims[*a], p).total_cmp(&far(&rims[*b], p))) else { break };
        let rim = rims.swap_remove(i);
        polys.extend(across(&rim)?);
    }
    if polys.is_empty() {
        return Ok(m.clone());
    }
    let caps = faces_from_polygons(&polys, Some("the wall as it is without its holes"))?;
    // They face the way the wall beside them does: whichever way leaves the fewest open edges.
    let with = |caps: &Arc<Mesh>| {
        let mut b = MeshBuilder::new(0, 0);
        for x in [m, caps] {
            b.copy_faces(x, 0..x.faces());
        }
        b.finish(None)
    };
    let (one, other) = (with(&caps), with(&reverse_facing(&caps)));
    Ok(if open_edges(&one).len() <= open_edges(&other).len() { one } else { other })
}

/// The triangles that fill a rim, seen along the way it faces.
fn across(rim: &[Vec3]) -> Result<Vec<Vec<Vec3>>, SohError> {
    // Corners nearer each other than an open edge is asked about have no face between them.
    let mut kept: Vec<Vec3> = vec![];
    for p in rim {
        if kept.last().is_none_or(|q| length(&sub(p, q)) > COLLINEAR_TOL_FT) {
            kept.push(*p);
        }
    }
    while kept.len() > 3 && length(&sub(&kept[0], &kept[kept.len() - 1])) <= COLLINEAR_TOL_FT {
        kept.pop();
    }
    let rim = &kept[..];
    let n = newell(rim);
    let Some(n) = unit_div_over(&n, length(&n), 1e-9) else { return Ok(vec![]) };
    let [x, y] = plane_axes(&n);
    let flat: Vec<Vec2> = rim.iter().map(|p| [dot(p, &x), dot(p, &y)]).collect();
    let k = flat.len() as u32;
    let sides: Vec<[u32; 2]> = (0..k).map(|i| [i, (i + 1) % k]).collect();
    let cut = triangulate(&flat, &sides, "can't close the hole")?;
    let inside = |t: &[u32; 3]| { let [a, b, c] = t.map(|i| flat[i as usize]); inside2(&[(a[0] + b[0] + c[0]) / 3.0, (a[1] + b[1] + c[1]) / 3.0], &flat) };
    Ok(cut.tris.iter().filter(|t| t.iter().all(|i| *i < k) && inside(t)).map(|t| t.iter().map(|i| rim[*i as usize]).collect()).collect())
}

/// Closes every link hole Drydock keeps in a part that is still as it was cut, and gives the links they are of.
pub(super) fn close_link_holes(w: &mut Work, part: PartId) -> Result<Vec<Text>, SohError> {
    let Some(m) = w.design().parts.held(part).and_then(|p| list_mesh(p)).cloned() else { return Ok(vec![]) };
    let (mut now, mut done) = (m, vec![]);
    for h in holes_in(w, part)?.iter().rev() {
        if let Some(x) = closed_or_healed(&now, &h.cut)? {
            now = x;
            done.push(h.link.clone());
        }
    }
    if !done.is_empty() {
        w.replace_faces(part, &now)?;
        for key in &done {
            change_made(w, key, |m| m.cuts.retain(|c| c.part != part))?;
        }
    }
    Ok(done)
}

/// Closes every hole (link holes, canopy cutouts, then room hull cutouts) Drydock keeps in a part.
fn close_all(w: &mut Work, part: PartId) -> Result<(Vec<Text>, bool), SohError> {
    let links = close_link_holes(w, part)?;
    let canopy_cut = super::canopy::close_canopy_cuts_in(w, part)?;
    let room_cut = super::room_hull::close_room_cuts_in(w, part)?;
    Ok((links, canopy_cut || room_cut))
}

// ------------------------------------------------------------------ the user's own cuts

/// Runs a hull tool that needs its parts closed with the holes Drydock keeps in them closed, and cuts them again after it. None when there are
/// none in these parts: the tool then runs as it always has.
pub(crate) fn with_walls_whole<'a>(before: &State, parts: &[PartId], tool: impl FnOnce(&State) -> Result<Made<'static>, SohError>) -> Result<Option<Made<'a>>, SohError> {
    with_walls_whole_then(before, parts, |s| Ok((tool(s)?, ())), |c, ()| Ok(c))
}

/// Whether Drydock keeps the hole of a door, a window or a hallway in a part.
pub(crate) fn has_link_holes(s: &State, part: PartId) -> bool {
    s.companion().rooms.as_ref().is_some_and(|e| e.links.values().any(|l| made_of(l).cuts.iter().any(|c| c.part == part)))
}

/// Whether Drydock keeps a link hole, canopy cutout, room hull cutout, or projected canopy cutter in a part.
pub(crate) fn has_holes(s: &State, part: PartId) -> bool {
    has_link_holes(s, part)
        || super::room_hull::has_room_cuts_in(s, part)
        || super::canopy::has_canopy_cuts_in(s, part)
        || super::canopy::is_canopy_window(s, part)
}

/// A part's faces with every hole Drydock keeps in it closed (`part_whole`), for one who has no work in hand. None for a part without a list of faces.
pub(crate) fn whole_of(s: &State, part: PartId) -> Result<Option<Arc<Mesh>>, SohError> {
    if !has_holes(s, part) {
        return Ok(s.design().parts.held(part).and_then(|p| list_mesh(p)).cloned());
    }
    part_whole(&Work::reading(s)?, part)
}

/// `with_walls_whole` for a tool that keeps something in the companion: `then` gets what the tool gives beside its faces, once the holes are cut again.
pub(crate) fn with_walls_whole_then<'a, T>(
    before: &State,
    parts: &[PartId],
    tool: impl FnOnce(&State) -> Result<(Made<'static>, T), SohError>,
    then: impl FnOnce(Arc<Companion>, T) -> Result<Arc<Companion>, SohError>,
) -> Result<Option<Made<'a>>, SohError> {
    let any_hull = parts.iter().any(|p| before.design().parts.held(*p).is_some_and(|x| x.ty == crate::format::part_types::HULL));
    let any_cut = (super::room_hull::any_cut_rooms(before) || super::canopy::any_canopies(before)) && any_hull;
    let edited_canopies: Vec<PartId> = parts.iter().copied().filter(|p| super::canopy::is_canopy_window(before, *p)).collect();
    if !any_cut && edited_canopies.is_empty() && !parts.iter().any(|p| has_holes(before, *p)) {
        return Ok(None);
    }
    let mut w = Work::begin(before)?;
    let mut keys: Vec<Text> = vec![];
    let mut had_room_cut = false;
    for part in parts {
        let (links, rc) = close_all(&mut w, *part)?;
        keys.extend(links);
        had_room_cut |= rc;
    }
    let mut canopy_hulls = super::canopy::hulls_affected_by_canopies(&w, &edited_canopies);
    let mut canopy_rooms = super::canopy::rooms_near_canopies(&w, &edited_canopies);
    canopy_rooms.extend(super::canopy::rooms_with_shafts(&Work::reading(before)?, parts));
    if keys.is_empty() && !had_room_cut && !any_cut && edited_canopies.is_empty() {
        return Ok(None);
    }
    let (mut had_shape, mut worn) = (vec![], vec![]);
    for &win in &edited_canopies {
        worn.extend(before.design().parts.held(win).and_then(|p| list_mesh(p)).map(|m| (win, m.clone())));
        had_shape.push(super::canopy::restore_canopy_source_in(&mut w, win)?);
    }
    let whole = w.state();
    let (made, kept) = tool(&whole)?;
    w.after_tool(made)?;
    // What the tool made of a window is what it cuts with from here on: `then` puts its sections down only after that.
    for (&win, had) in edited_canopies.iter().zip(had_shape) {
        super::canopy::take_new_shape(&mut w, win, had)?;
    }
    if !edited_canopies.is_empty() {
        for h in super::canopy::hulls_affected_by_canopies(&w, &edited_canopies) {
            if !canopy_hulls.contains(&h) {
                canopy_hulls.push(h);
            }
        }
        for r in super::canopy::rooms_near_canopies(&w, &edited_canopies) {
            if !canopy_rooms.contains(&r) {
                canopy_rooms.push(r);
            }
        }
    }
    let mut sync_parts: Vec<PartId> = vec![];
    if had_room_cut || any_cut {
        sync_parts.extend_from_slice(parts);
    }
    for h in canopy_hulls {
        if !sync_parts.contains(&h) {
            sync_parts.push(h);
        }
    }
    if !sync_parts.is_empty() {
        let extra_links = super::room_hull::sync_hull_parts(&mut w, &sync_parts, &[])?;
        for k in extra_links {
            if !keys.contains(&k) {
                keys.push(k);
            }
        }
    }
    if !edited_canopies.is_empty() {
        super::canopy::project_affected_canopies(&mut w, &edited_canopies, true, &worn)?;
    }
    canopy_rooms.extend(super::canopy::rooms_with_shafts(&w, &sync_parts));
    canopy_rooms.sort_by_key(|k| k.to_string());
    canopy_rooms.dedup();
    canopy_rooms.retain(|k| w.rooms().rooms.get(k).is_some());
    if !canopy_rooms.is_empty() {
        remake(&mut w, &Remake { rooms: canopy_rooms.clone(), quiet: canopy_rooms, ..Remake::default() })?;
    }
    if !keys.is_empty() {
        cut_again(&mut w, keys)?;
    }
    w.finish_with(before, |c| then(c, kept)).map(Some)
}

/// Scales an opening's 2D outline around its center `(cx, cy)` by `(sx, sy)`. Straightens bulged corners when scaled anisotropically.
fn scale_outline_corners(corners: &[Corner], sx: f64, sy: f64) -> Vec<Corner> {
    let (pts, _) = straight_outline(corners, ROUND_OPENING_FT);
    let (min_x, max_x) = pts.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), p| (a.min(p[0]), b.max(p[0])));
    let (min_y, max_y) = pts.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), p| (a.min(p[1]), b.max(p[1])));
    let (cx, cy) = ((min_x + max_x) / 2.0, (min_y + max_y) / 2.0);
    let scale_pt = |p: Vec2| [cx + (p[0] - cx) * sx, cy + (p[1] - cy) * sy];
    if (sx - sy).abs() < 1e-6 || !corners.iter().any(|c| c.bulge.is_some()) {
        corners.iter().map(|c| Corner { at: scale_pt(c.at), bulge: c.bulge }).collect()
    } else {
        pts.into_iter().map(|p| Corner { at: scale_pt(p), bulge: None }).collect()
    }
}

/// When `ids` are solely unedited lining/glass parts of a single Window or Opening link and `m` translates or scales in the wall plane,
/// updates the link's outline and position via `SetRoomLink` so the wall aperture, hull cut, lining, and glass stay in sync.
fn transform_opening_link<'a>(before: &'a State, ids: &[PartId], m: &Mat4) -> Result<Option<Made<'a>>, SohError> {
    if ids.is_empty() {
        return Ok(None);
    }
    let Some(e) = before.companion().rooms.as_ref() else { return Ok(None) };
    let found = e.links.iter().find(|(_, l)| {
        matches!(l.kind, RoomLinkKind::Window | RoomLinkKind::Opening)
            && l.gap.is_none()
            && !l.planned
            && ids.iter().all(|id| l.parts.iter().any(|p| p.part == Some(*id) && p.job == OwnedJob::Lining && !p.users))
    });
    let Some((key, l)) = found else { return Ok(None) };
    let Some(key_str) = key.as_str() else { return Ok(None) };
    let states = owned_states(before.design(), before.companion(), key_str)?;
    if !ids.iter().all(|id| states.iter().any(|s| s.part == Some(*id) && s.state == OwnedState::Follows)) {
        return Ok(None);
    }
    let Some(at) = link_frame(e, l) else { return Ok(None) };
    let inv_at = invert_affine(&at)?;
    let local = multiply(&inv_at, &multiply(m, &at));
    // Only handle transforms aligned to the opening's wall plane (translation and positive axis-aligned scaling).
    if !(local[0] > 1e-6 && local[5] > 1e-6)
        || local[1].abs() > 1e-3
        || local[4].abs() > 1e-3
        || local[8].abs() > 1e-3
        || local[9].abs() > 1e-3
    {
        return Ok(None);
    }
    let (pts, _) = straight_outline(&l.outline, ROUND_OPENING_FT);
    let (min_x, max_x) = pts.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), p| (a.min(p[0]), b.max(p[0])));
    let (min_y, max_y) = pts.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), p| (a.min(p[1]), b.max(p[1])));
    let (old_w, old_h) = ((max_x - min_x).max(1e-6), (max_y - min_y).max(1e-6));
    let (old_cx, old_cy) = ((min_x + max_x) / 2.0, (min_y + max_y) / 2.0);
    let moved_center = apply_point(&local, &[old_cx, old_cy, 0.0]);
    let (du, dv) = (moved_center[0] - old_cx, moved_center[1] - old_cy);
    let (sx_raw, sy_raw) = (local[0], local[5]);
    if (sx_raw - 1.0).abs() < 1e-6 && (sy_raw - 1.0).abs() < 1e-6 && du.abs() < 1e-6 && dv.abs() < 1e-6 {
        return Ok(None);
    }
    let sx = (old_w * sx_raw).max(0.5) / old_w;
    let sy = (old_h * sy_raw).max(0.5) / old_h;
    let scaled = (sx - 1.0).abs() > 1e-6 || (sy - 1.0).abs() > 1e-6;
    let shifted = du.abs() > 1e-6 || dv.abs() > 1e-6;
    let new_at = shifted.then(|| multiply(&at, &translation(&[du, dv, 0.0])));
    let new_outline = scaled.then(|| Outline(scale_outline_corners(&l.outline, sx, sy)));
    let new_outer = if scaled {
        outer_set(l).map(|o| Outline(scale_outline_corners(&o.0, sx, sy)))
    } else {
        None
    };
    let mut w = Work::begin(before)?;
    SetRoomLink { link: key.clone(), patch: LinkPatch { at: new_at, outline: new_outline, outer: new_outer, ..LinkPatch::default() } }.on(&mut w)?;
    Ok(Some(w.finish(before)))
}

/// Moves parts of the ship as the Model tools do, with what is joined to rooms moved whole following (follow.rs `after_transform`). None when
/// nothing followed: the parts moved and no more.
///
/// A wall that goes from under a door that stays, or a door from out of a wall, leaves the hole in the wrong place, and once the wall was made
/// larger or mirrored nothing can tell where in it the hole is. So such holes are closed before the move and cut again after it, where their doors are.
pub(crate) fn moved_with_holes<'a>(before: &'a State, ids: &[PartId], m: &Mat4) -> Result<Option<Made<'a>>, SohError> {
    if let Some(made) = transform_opening_link(before, ids, m)? {
        return Ok(Some(made));
    }
    let mut w = Work::begin(before)?;
    w.move_parts(ids, m)?;
    let laid = lay_mirrored(&mut w, before, ids, m)?;
    let followed = after_transform(&mut w, before, ids, m)? || laid;
    let before_rooms = before.companion().rooms.clone().unwrap_or_default();
    let astray = holes_astray(&before_rooms, &w.rooms(), ids, m);
    let mut hull_sync = super::room_hull::moved_hull_parts_needing_sync(&before_rooms, &w.rooms(), w.design(), ids, m);
    let moved_canopies: Vec<PartId> = ids.iter().copied().filter(|id| super::canopy::is_canopy_window(before, *id)).collect();
    for h in super::canopy::moved_hull_parts_needing_sync(&before_rooms, w.companion(), w.design(), ids) {
        if !hull_sync.contains(&h) {
            hull_sync.push(h);
        }
    }
    let mut canopy_rooms = super::canopy::rooms_near_canopies(&Work::reading(before)?, &moved_canopies);
    if !moved_canopies.is_empty() {
        for h in super::canopy::hulls_affected_by_canopies(&Work::reading(before)?, &moved_canopies) {
            if !hull_sync.contains(&h) {
                hull_sync.push(h);
            }
        }
        for h in super::canopy::hulls_affected_by_canopies(&w, &moved_canopies) {
            if !hull_sync.contains(&h) {
                hull_sync.push(h);
            }
        }
        for r in super::canopy::rooms_near_canopies(&w, &moved_canopies) {
            if !canopy_rooms.contains(&r) {
                canopy_rooms.push(r);
            }
        }
    }
    canopy_rooms.extend(super::canopy::rooms_with_shafts(&Work::reading(before)?, &hull_sync));
    if astray.is_empty() && hull_sync.is_empty() && canopy_rooms.is_empty() && moved_canopies.is_empty() {
        return Ok(followed.then(|| w.finish(before)));
    }
    let mut w = Work::begin(before)?;
    let mut recut_links = astray;
    for &part in &hull_sync {
        for k in close_link_holes(&mut w, part)? {
            if !recut_links.contains(&k) {
                recut_links.push(k);
            }
        }
        let _ = super::canopy::close_canopy_cuts_in(&mut w, part)?;
        let _ = super::room_hull::close_room_cuts_in(&mut w, part)?;
    }
    for key in &recut_links {
        heal_cuts(&mut w, key)?;
    }
    let mut worn = vec![];
    for &win in &moved_canopies {
        if let Some(pane) = before.design().parts.held(win).and_then(|p| list_mesh(p)) {
            worn.push((win, crate::model::transform::transform_faces(pane, m)?));
        }
        let _ = super::canopy::restore_canopy_source_in(&mut w, win)?;
    }
    let start = w.state();
    w.move_parts(ids, m)?;
    lay_mirrored(&mut w, &start, ids, m)?;
    after_transform(&mut w, &start, ids, m)?;
    if !moved_canopies.is_empty() {
        for h in super::canopy::hulls_affected_by_canopies(&w, &moved_canopies) {
            if !hull_sync.contains(&h) {
                hull_sync.push(h);
            }
        }
        for r in super::canopy::rooms_near_canopies(&w, &moved_canopies) {
            if !canopy_rooms.contains(&r) {
                canopy_rooms.push(r);
            }
        }
    }
    if !hull_sync.is_empty() {
        for k in super::room_hull::sync_hull_parts(&mut w, &hull_sync, &[])? {
            if !recut_links.contains(&k) {
                recut_links.push(k);
            }
        }
    }
    if !moved_canopies.is_empty() {
        super::canopy::project_affected_canopies(&mut w, &moved_canopies, true, &worn)?;
    }
    canopy_rooms.extend(super::canopy::rooms_with_shafts(&w, &hull_sync));
    canopy_rooms.sort_by_key(|k| k.to_string());
    canopy_rooms.dedup();
    canopy_rooms.retain(|k| w.rooms().rooms.get(k).is_some());
    if !canopy_rooms.is_empty() {
        remake(&mut w, &Remake { rooms: canopy_rooms.clone(), quiet: canopy_rooms, ..Remake::default() })?;
    }
    if !recut_links.is_empty() {
        cut_again(&mut w, recut_links)?;
    }
    Ok(Some(w.finish(before)))
}

/// Lays the plain walls of rooms that were just mirrored whole as Drydock does (mirrored.rs). Whether there were any.
pub(super) fn lay_mirrored(w: &mut Work, start: &State, ids: &[PartId], m: &Mat4) -> Result<bool, SohError> {
    let Some(laid) = super::mirrored::walls_laid_again(start, w.design(), ids, m)? else { return Ok(false) };
    let c = laid.record(w.companion());
    w.change_companion(|x| *x = (*c).clone());
    w.after(laid.design, &ChangeEvent::nothing())?;
    Ok(true)
}

/// The links with a hole in one of some moved parts that didn't go the way the part did.
fn holes_astray(before: &Arc<RoomsEntry>, now: &Arc<RoomsEntry>, ids: &[PartId], m: &Mat4) -> Vec<Text> {
    let column = |f: &Mat4, k: usize| -> Vec3 { [f[k], f[4 + k], f[8 + k]] };
    let went = |was: &Mat4, is: &Mat4| {
        let at = apply_point(m, &column(was, 3));
        let turned = |k: usize| {
            let v = column(was, k);
            let v: Vec3 = std::array::from_fn(|i| m[4 * i] * v[0] + m[4 * i + 1] * v[1] + m[4 * i + 2] * v[2]);
            unit_div_over(&v, length(&v), 1e-12).is_some_and(|v| length(&sub(&v, &column(is, k))) < 1e-6)
        };
        length(&sub(&at, &column(is, 3))) < 1e-6 && (0..3).all(turned)
    };
    // A part of another size has its hole in that size too, of no use to a door that kept its own.
    let kept_size = |key: &Text, l: &RoomLink| !no_scale(m) && now.links.get(key).is_some_and(|n| n.outline == l.outline);
    let gone = |key: &Text, l: &RoomLink| {
        let is = now.links.get(key).and_then(|l| link_frame(now, l));
        made_of(l).cuts.iter().filter(|c| ids.contains(&c.part)).any(|c| kept_size(key, l) || !is.is_some_and(|is| went(&c.at, &is)))
    };
    before.links.iter().filter(|(k, l)| gone(k, l)).map(|(k, _)| k.clone()).collect()
}

/// The face of a mesh that one of another is, or is a piece of.
pub(crate) fn same_face(old: &Mesh, f: u32, new: &Mesh) -> Option<u32> {
    let t = (f < old.faces()).then(|| tris(old, f).next())??;
    let (at, n) = (middle(&t), tri_normal(&t));
    (0..new.faces()).find(|g| Flat::new(&tris(new, *g).flatten().collect::<Vec<_>>()).holds(&at, &n))
}

/// Cuts the holes of some links again in walls that changed. A joint whose opening can't be cut there any more becomes a gap.
pub(super) fn cut_again(w: &mut Work, keys: Vec<Text>) -> Result<(), SohError> {
    // In the order of the links, as they were.
    let keys: Vec<Text> = w.rooms().links.iter().map(|x| x.0).filter(|k| keys.contains(k)).cloned().collect();
    for key in &keys {
        let l = w.link(key)?;
        if l.gap.is_some() {
            continue;
        }
        if let Some((part, why, at)) = cant_cut(w, key)? {
            let names: Vec<String> = rooms_of(&l).iter().map(|r| room_name(w, r)).collect();
            let what = match l.kind {
                RoomLinkKind::Door => "door",
                RoomLinkKind::Window => "window",
                RoomLinkKind::Entrance => "entrance",
                _ => "opening",
            };
            let of = if names.len() > 1 { format!("The {what} between {}", names.join(" and ")) } else { format!("The {what} of {}", names.join("")) };
            w.set_link(key, RoomLink { gap: Some(Gap { why: GapReason::ThroughHull, at }), ..(*l).clone() });
            w.note(format!("{of} can't be cut again in part {part} after this change, so its two sides aren't joined there any more: {}. {} The place is kept as a gap; Join tries it again.", gap_words(GapReason::ThroughHull), said(&why)));
        }
    }
    let was = w.rooms();
    remake(w, &Remake { links: keys.clone(), ..Remake::default() })?;
    wall_notes(w, &keys, &was)
}

/// A refusal's reason as a sentence of its own.
fn said(why: &str) -> String {
    let why = why.trim_end_matches(" Nothing was changed.").trim_end_matches('.');
    let mut c = why.chars();
    c.next().map_or_else(String::new, |f| format!("{}{}.", f.to_uppercase(), c.as_str()))
}
