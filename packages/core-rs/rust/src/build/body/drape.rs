// SPDX-License-Identifier: MIT
//! Panel lines and lettering on a body whose skin was bent under them (make.rs `remade`). The follow of all hulls (build/hull/overlay_follow.rs) moves their corners and
//! no more, so a long strip across a ring that is pulled out would go straight through the hull. Here such a strip is parted where the skin bends, before it goes along.
//!
//! - **Only what needs it:** a part that follows with its own corners alone is left to the follow, to the bit.
//! - **It keeps** its height over the skin, its texture and its paint. The points of a network of lines, which are drawn again later, go the same way.
//! - **A part that lies on others too** is left to the follow as a whole.

use super::lies::Lies;
use super::skin::Skin;
use super::went::Moves;
use crate::build::hull::kernel::{bary_corner, corner_of, Corner};
use crate::build::hull::overlay_follow::{attach_overlays, AttachOverlaysO};
use crate::companion::surface_sheets::{lines_of, SheetMove, SheetWent};
use crate::companion::Companion;
use crate::format::design::Design;
use crate::format::parts::PartId;
use crate::geometry::rasterise::part_faces;
use crate::mesh::{Mesh, MeshBuilder};
use crate::vec3::{add_scaled, distance, dot, length, lerp, mid, scale, sub, Vec3};
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

/// Lines lie this near to their hull.
const NEAR_FT: f64 = 0.05;
/// A strip's edge may leave the skin by this much where that bends, up or down: under a third of the height that lines are laid at, 6 mm.
const OFF_FT: f64 = 0.006;
/// So many times is an edge halved at most.
const ROUNDS: usize = 9;
/// And no part gets more triangles than this by it.
const MOST: usize = 60_000;

/// Where what lies over the old skin goes, with the way its light turns.
struct Over<'a> {
    moves: &'a Moves<'a>,
    now: &'a Skin,
    lies: Lies,
}

impl Over<'_> {
    /// The new place of one over the skin and the normal there; None where it is over none.
    fn at(&self, p: &Vec3) -> Option<(Vec3, Vec3)> {
        let (on, foot) = self.moves.foot(p, NEAR_FT)?;
        let there = self.lies.near(&foot, None, 1.0)?;
        let h = self.moves.height(p, &on, NEAR_FT)?;
        Some((if foot == on.at && !self.moves.is_older() { *p } else { add_scaled(&there.at, &there.normal, h) }, self.light(there.tri, &there.at)))
    }

    fn light(&self, tri: u32, p: &Vec3) -> Vec3 {
        let m = &self.now.faces;
        let w = super::lies::weights(&m.shape.pos.view().tri(tri).map(|q| *q), p);
        let n: Vec3 = std::array::from_fn(|k| (0..3u32).map(|j| w[j as usize] * m.nrm.view().at(tri * 3 + j)[k]).sum());
        let l = length(&n);
        if l > 1e-9 { scale(&n, 1.0 / l) } else { n }
    }
}

type Key = [[u64; 3]; 2];
type Three = [Corner; 3];

fn key(a: &Vec3, b: &Vec3) -> (Key, bool) {
    let bits = |p: &Vec3| p.map(|x| (x + 0.0).to_bits());
    let (x, y) = (bits(a), bits(b));
    if x <= y { ([x, y], false) } else { ([y, x], true) }
}

/// Each edge once: whether the skin bends under it, so that it has to be halved.
struct Edges<'a> {
    over: &'a Over<'a>,
    bends: HashMap<Key, bool>,
}

impl Edges<'_> {
    fn bends(&mut self, a: &Vec3, b: &Vec3) -> bool {
        let (k, turned) = key(a, b);
        let (a, b) = if turned { (b, a) } else { (a, b) };
        *self.bends.entry(k).or_insert_with(|| {
            let (Some(p), Some(q)) = (self.over.at(a), self.over.at(b)) else { return false };
            distance(a, b) > 0.05 && [0.25, 0.5, 0.75].iter().any(|t| self.over.at(&lerp(a, b, *t)).is_some_and(|m| dot(&sub(&m.0, &lerp(&p.0, &q.0, *t)), &m.1).abs() > OFF_FT))
        })
    }
}

/// The corner in the middle of an edge, the same from both sides of it.
fn halfway(a: &Corner, b: &Corner) -> Corner {
    let turned = key(&a.pos, &b.pos).1;
    let half = bary_corner(&[a.clone(), b.clone(), b.clone()], &[0.5, 0.5, 0.0]);
    Corner { pos: if turned { mid(&b.pos, &a.pos) } else { mid(&a.pos, &b.pos) }, ..half }
}

/// A triangle parted along those of its edges that are to be halved.
fn parted([a, b, c]: &Three, edges: &mut Edges<'_>, out: &mut Vec<Three>) -> bool {
    let cut = [edges.bends(&a.pos, &b.pos), edges.bends(&b.pos, &c.pos), edges.bends(&c.pos, &a.pos)];
    let mut put = |x: &Corner, y: &Corner, z: &Corner| out.push([x.clone(), y.clone(), z.clone()]);
    match cut {
        [false, false, false] => {
            put(a, b, c);
            return false;
        }
        [true, true, true] => {
            let (p, q, r) = (halfway(a, b), halfway(b, c), halfway(c, a));
            put(a, &p, &r);
            put(&p, b, &q);
            put(&r, &q, c);
            put(&p, &q, &r);
        }
        _ => {
            // Turned so that the first edge is cut, and the third isn't.
            let k = (0..3).find(|k| cut[*k] && !cut[(k + 2) % 3]).unwrap_or(0);
            let all = [a, b, c];
            let (a, b, c) = (all[k], all[(k + 1) % 3], all[(k + 2) % 3]);
            let p = halfway(a, b);
            if cut[(k + 1) % 3] {
                let q = halfway(b, c);
                put(&p, b, &q);
                put(a, &p, &q);
                put(a, &q, c);
            } else {
                put(a, &p, c);
                put(&p, b, c);
            }
        }
    }
    true
}

/// `m` with its faces parted where the skin bends and put on the new one. None where nothing has to be parted, or it isn't all over this skin.
fn draped(m: &Arc<Mesh>, over: &Over<'_>) -> Option<Arc<Mesh>> {
    if !m.shape.pos.view().iter().all(|p| over.at(p).is_some()) {
        return None;
    }
    let mut edges = Edges { over, bends: HashMap::new() };
    let mut out = MeshBuilder::new(m.corners_len() / 3, m.faces() as usize);
    let (mut any, mut count) = (false, 0);
    for f in 0..m.faces() {
        let mut tris: Vec<Three> = m.tris(f).map(|t| [0, 1, 2].map(|k| corner_of(m, t * 3 + k))).collect();
        let mut face = false;
        for _ in 0..ROUNDS {
            let mut next = Vec::with_capacity(tris.len());
            let more = tris.iter().fold(false, |any, t| parted(t, &mut edges, &mut next) || any);
            tris = next;
            face |= more;
            if !more {
                break;
            }
        }
        any |= face;
        count += tris.len();
        if count > MOST {
            return None;
        }
        let (first, mut corners) = (out.faces(), 0);
        for c in tris.iter().flatten() {
            let (at, n) = over.at(&c.pos)?;
            // What looks inward, as the back of a sheet does, goes on doing so.
            let on = over.moves.foot(&c.pos, NEAR_FT)?.0;
            out.corner(at, if dot(&c.normal, &on.normal) < 0.0 { scale(&n, -1.0) } else { n }, c.uv, &c.extra);
            corners += 1;
            if face && corners % 3 == 0 {
                out.face(1, m.attr(f), &[], None);
            }
        }
        if !face {
            out.face(m.kind(f), m.attr(f), m.face_edges(f), None);
            out.as_in(m, f);
            continue;
        }
        out.pieces_in(first..out.faces(), m, f);
    }
    any.then(|| out.finish(None))
}

/// The lines on part `part` that have to be parted, each with its new faces, and where the points of their networks went. `d`: the ship before the change.
pub(super) fn lines_draped(d: &Arc<Design>, c: &Arc<Companion>, part: PartId, moves: &Moves, now: &Skin) -> (Vec<(PartId, Arc<Mesh>)>, Vec<SheetMove>) {
    let on: BTreeSet<PartId> = attach_overlays(d, c, &[part], None, &AttachOverlaysO::default()).iter().map(|a| a.overlay).collect();
    if on.is_empty() {
        return (vec![], vec![]);
    }
    let over = Over { moves, now, lies: Lies::on(&now.faces) };
    let (mut faces, mut sheets) = (vec![], vec![]);
    for id in on {
        let Some(m) = d.parts.held(id).and_then(|p| part_faces(p)).and_then(|m| draped(m, &over)) else { continue };
        faces.push((id, m));
        if let Some(l) = lines_of(c, id) {
            let to = (0..).zip(&l.points).filter_map(|(i, p)| Some((i, over.at(p)?.0))).collect();
            sheets.push(SheetMove { part: id, how: SheetWent::Points(to) });
        }
    }
    (faces, sheets)
}
