// SPDX-License-Identifier: MIT
//! What the faces of a body wear when they are made again: the paint and the texture of the area each is on, or was a piece of (make.rs `remade`).
//!
//! - **A face in its old place** keeps every byte: its texture, paint, glow and trailers.
//! - **Another face** takes its attributes from the triangle that lay where its middle was, and its texture by the places its corners had there.
//! - **The default tiles,** where they still lie at their own size or as the skin of a new body has them, are laid anew at that size instead of being stretched
//!   (build/tiles_kept.rs is the rule for parts without a net). Across a smooth edge they go on from the face beside it as if the two were unfolded, so they
//!   go on from the areas that nobody touched and a bent area has no seams in it.
//! - **A wall that a tool built** goes on in the texture of the area it was pulled from, folded over the edge between them.

use super::lies::{out_of, weights, Lies};
use super::skin::Skin;
use crate::build::fresh_look::TILE_FT;
use crate::build::hull::kernel::{bary_corner, corner_of, closest_on_tri, Corner};
use crate::geometry::normals::Welder;
use crate::js::jsnum::fround;
use crate::mesh::{Mesh, MeshBuilder};
use crate::vec3::{add, cross, distance, dot, length, scale, sub, Vec2, Vec3};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;

type Tri = [Vec3; 3];

/// How a flat face's texture lies: uv = uv0 + ((p - p0)·gu, (p - p0)·gv).
#[derive(Clone, Copy)]
struct Lie {
    n: Vec3,
    p0: Vec3,
    uv0: Vec2,
    gu: Vec3,
    gv: Vec3,
}

impl Lie {
    /// The default tiles at exactly their size and square, upright as they are here.
    fn tile(self) -> Lie {
        let l = length(&self.gv);
        if l <= 1e-9 {
            return self;
        }
        let gv = scale(&self.gv, 1.0 / (l * TILE_FT));
        let side = cross(&self.n, &gv);
        Lie { gu: if dot(&side, &self.gu) < 0.0 { scale(&side, -1.0) } else { side }, gv, ..self }
    }

    fn of(t: &Tri, uv: [Vec2; 3]) -> Option<Lie> {
        let n = out_of(t)?;
        let (e, g) = (sub(&t[1], &t[0]), sub(&t[2], &t[0]));
        let (ee, eg, gg) = (dot(&e, &e), dot(&e, &g), dot(&g, &g));
        let det = ee * gg - eg * eg;
        let way = |k: usize| {
            let (a, b) = (uv[1][k] - uv[0][k], uv[2][k] - uv[0][k]);
            add(&scale(&e, (a * gg - b * eg) / det), &scale(&g, (b * ee - a * eg) / det))
        };
        Some(Lie { n, p0: t[0], uv0: uv[0], gu: way(0), gv: way(1) })
    }

    /// By a stored face's largest triangle.
    fn of_face(m: &Mesh, f: u32) -> Option<Lie> {
        let size = |t: &u32| {
            let [a, b, c] = m.shape.pos.view().tri(*t);
            length(&cross(&sub(b, a), &sub(c, a)))
        };
        let t = m.tris(f).max_by(|a, b| size(a).total_cmp(&size(b)))?;
        Lie::of(&m.shape.pos.view().tri(t).map(|p| *p), [0, 1, 2].map(|k| m.uv.at(t * 3 + k)))
    }

    fn at(&self, p: &Vec3) -> Vec2 {
        let e = sub(p, &self.p0);
        [self.uv0[0] + dot(&e, &self.gu), self.uv0[1] + dot(&e, &self.gv)]
    }

    /// The same texture on a face that looks along `n`, turned there the shortest way, with what lay at `from` at `to`.
    fn on(&self, n: &Vec3, from: &Vec3, to: &Vec3) -> Lie {
        let (w, c) = (cross(&self.n, n), dot(&self.n, n));
        let turned = |v: &Vec3| {
            if c < -0.999_999 {
                // Folded right back: about the direction that is up in the texture.
                return if dot(v, &self.gv).abs() > dot(v, &self.gu).abs() { *v } else { scale(v, -1.0) };
            }
            let x = cross(&w, v);
            add(&add(v, &x), &scale(&cross(&w, &x), 1.0 / (1.0 + c)))
        };
        Lie { n: *n, p0: *to, uv0: self.at(from), gu: turned(&self.gu), gv: turned(&self.gv) }
    }
}

/// Faces with the texture on them that is to go on as it lies, and those that are laid already.
struct Laying {
    /// How each would lie by itself; None for one that isn't laid here.
    own: Vec<Option<Lie>>,
    /// Those whose own place is the one they had.
    stays: Vec<bool>,
    /// Those with the default tiles, which keep their size.
    tile: Vec<bool>,
    /// How each lies.
    laid: Vec<Option<Lie>>,
}

impl Laying {
    /// Lays every face: from those that lie already across smooth edges to the ones beside them, then on from the next that has nothing beside it. `alike`: whether two
    /// faces wear the same.
    fn done(mut self, m: &Mesh, alike: impl Fn(u32, u32) -> bool) -> Vec<Option<Lie>> {
        if self.own.iter().all(Option::is_none) {
            return self.laid;
        }
        let beside = smooth_neighbors(m);
        let pos = m.shape.pos.view();
        let normal = |f: u32| m.tris(f).find_map(|t| out_of(&pos.tri(t).map(|p| *p)));
        let mut todo: VecDeque<u32> = (0..m.faces()).filter(|f| self.laid[*f as usize].is_some()).collect();
        let order: Vec<u32> = [true, false].iter().flat_map(|s| (0..m.faces()).filter(|f| self.stays[*f as usize] == *s)).collect();
        let mut next = order.into_iter();
        loop {
            while let Some(f) = todo.pop_front() {
                let Some(lie) = self.laid[f as usize] else { continue };
                for (g, p) in &beside[f as usize] {
                    let k = *g as usize;
                    if self.laid[k].is_none() && self.own[k].is_some() && alike(f, *g) {
                        if let Some(n) = normal(*g) {
                            let next = lie.on(&n, p, p);
                            self.laid[k] = Some(if self.tile[k] { next.tile() } else { next });
                            todo.push_back(*g);
                        }
                    }
                }
            }
            let Some(f) = next.find(|f| self.laid[*f as usize].is_none() && self.own[*f as usize].is_some()) else { return self.laid };
            self.laid[f as usize] = self.own[f as usize];
            todo.push_back(f);
        }
    }
}

/// For each stored face those beside it over an edge that isn't seen, as the light runs on over it, each with a corner of that edge.
fn smooth_neighbors(m: &Mesh) -> Vec<Vec<(u32, Vec3)>> {
    const SAME: f64 = 0.9999;
    let (pos, nrm) = (m.shape.pos.view(), m.nrm.view());
    let mut places = Welder::new();
    let ids: Vec<u32> = pos.iter().map(|p| places.id(p)).collect();
    // By an edge's points, the lower first: the faces there, each with its corners at the two.
    let mut at: HashMap<[u32; 2], Vec<(u32, [u32; 2])>> = HashMap::new();
    for f in 0..m.faces() {
        for t in m.tris(f) {
            for k in 0..3 {
                let (a, b) = (t * 3 + k, t * 3 + (k + 1) % 3);
                let (p, q) = (ids[a as usize], ids[b as usize]);
                at.entry([p.min(q), p.max(q)]).or_default().push((f, if p < q { [a, b] } else { [b, a] }));
            }
        }
    }
    let mut out: Vec<Vec<(u32, Vec3)>> = vec![vec![]; m.faces() as usize];
    let mut edges: Vec<_> = at.into_iter().filter(|x| x.1.len() == 2).collect();
    edges.sort_unstable_by_key(|x| x.0);
    for (_, l) in edges {
        let [(f, a), (g, b)] = [l[0], l[1]];
        if f != g && (0..2).all(|k| dot(nrm.at(a[k]), nrm.at(b[k])) > SAME) {
            out[f as usize].push((g, *pos.at(a[0])));
            out[g as usize].push((f, *pos.at(a[0])));
        }
    }
    out
}

// ------------------------------------------------------------------ what the old faces wore

/// The faces of a part before a change, by the areas they lie on.
pub(super) struct Worn<'a> {
    pub mesh: &'a Mesh,
    /// The triangles on each area, each with its stored face.
    on: HashMap<u32, Vec<[u32; 2]>>,
    /// The stored faces that wear the default tiles, at their own size or as the skin has them.
    tiled: HashSet<u32>,
    /// The stored faces by their first corner.
    first: HashMap<[u64; 3], Vec<u32>>,
}

fn key(p: &Vec3) -> [u64; 3] {
    p.map(|x| (x + 0.0).to_bits())
}

impl<'a> Worn<'a> {
    /// `skin`, `lies`: the areas that are looked for, a body's own or a cutter's, whose walls in the part may look the other way. `tiled`: the faces that wear the default
    /// tiles at their size. `new`: the attributes of a new part's face, with which one that has the skin's own texture is one of those too. `reach`: how far off the areas
    /// the faces may lie, as those that other rules made do (`make::reach_of`).
    pub fn of(mesh: &'a Mesh, skin: &Skin, lies: &Lies, reach: f64, mut tiled: HashSet<u32>, new: Option<&[u8]>) -> Worn<'a> {
        const SAME: f64 = 1e-3;
        // Whether a triangle of the part has the texture of the skin's triangle that it lies on.
        let as_new = |t: u32, on: u32| {
            let lie = Lie::of(&skin.faces.shape.pos.view().tri(on).map(|p| *p), [0, 1, 2].map(|k| skin.faces.uv.at(on * 3 + k)));
            lie.is_some_and(|l| (0..3).all(|k| {
                let (is, want) = (mesh.uv.at(t * 3 + k), l.at(mesh.shape.pos.view().at(t * 3 + k)));
                (is[0] - want[0]).abs() <= SAME && (is[1] - want[1]).abs() <= SAME
            }))
        };
        let mut on: HashMap<u32, Vec<[u32; 2]>> = HashMap::new();
        let mut first: HashMap<[u64; 3], Vec<u32>> = HashMap::new();
        for f in 0..mesh.faces() {
            first.entry(key(mesh.shape.pos.view().at(mesh.corners(f).start))).or_default().push(f);
            let mut untouched = new.is_some_and(|new| mesh.attr(f) == new);
            for t in mesh.tris(f) {
                let tri = mesh.shape.pos.view().tri(t).map(|p| *p);
                let Some(n) = out_of(&tri) else { continue };
                let middle = scale(&add(&add(&tri[0], &tri[1]), &tri[2]), 1.0 / 3.0);
                let Some(x) = lies.near_either(&middle, &n, reach) else {
                    untouched = false;
                    continue;
                };
                untouched = untouched && as_new(t, x.tri);
                on.entry(skin.of[x.face as usize].area).or_default().push([t, f]);
            }
            if untouched {
                tiled.insert(f);
            }
        }
        Worn { mesh, on, tiled, first }
    }

    /// The triangle on an area that is nearest to a place.
    pub fn nearest(&self, area: u32, p: &Vec3) -> Option<u32> {
        self.nearest_with(area, p).map(|x| x.0)
    }

    /// The same, and how far it is.
    pub fn nearest_with(&self, area: u32, p: &Vec3) -> Option<(u32, f64)> {
        let off = |t: u32| distance(p, &closest_on_tri(p, &self.tri(t)));
        self.on.get(&area)?.iter().map(|x| (off(x[0]), x[0])).min_by(|a, b| a.0.total_cmp(&b.0)).map(|x| (x.1, x.0))
    }

    /// The stored face with the very corners of face `f` of `m`.
    pub fn same(&self, m: &Mesh, f: u32) -> Option<u32> {
        let there = self.first.get(&key(m.shape.pos.view().at(m.corners(f).start)))?;
        let mine = || m.shape.pos.view().iter_of(m.corners(f));
        there.iter().copied().find(|g| self.mesh.kind(*g) == m.kind(f) && self.mesh.corners(*g).len() == m.corners(f).len() && self.mesh.shape.pos.view().iter_of(self.mesh.corners(*g)).zip(mine()).all(|(p, q)| p == q))
    }

    /// What an old triangle wears: its attributes, and its texture at any place.
    pub fn reading(&self, t: u32) -> Option<(Vec<u8>, impl Fn(&Vec3) -> Vec2)> {
        let lie = self.lie(t)?;
        Some((self.mesh.attr(self.face_of(t)).to_vec(), move |p: &Vec3| lie.at(p)))
    }

    fn tri(&self, t: u32) -> Tri {
        self.mesh.shape.pos.view().tri(t).map(|p| *p)
    }

    fn face_of(&self, t: u32) -> u32 {
        let start = &self.mesh.shape.topo.start;
        start.partition_point(|s| *s <= t) as u32 - 1
    }

    fn lie(&self, t: u32) -> Option<Lie> {
        Lie::of(&self.tri(t), [0, 1, 2].map(|k| self.mesh.uv.at(t * 3 + k)))
    }
}

/// Where a new face has its look from.
#[derive(Clone, Debug)]
pub(super) enum Look {
    /// It is this stored face still.
    Same(u32),
    /// From this old triangle, its corners in the places they had there, one for each of the mesh's corners.
    Worn { tri: u32, was: Vec<Vec3> },
    /// From this old triangle, folded over: what lay at `from` lies at `to`.
    Folded { tri: u32, from: Vec3, to: Vec3 },
    /// What it wears already.
    Own,
}

/// The faces of `new` with the looks of the old ones, `looks` one for each. Their places and normals are those of `new`.
pub(super) fn dressed(new: &Arc<Mesh>, old: &Worn, looks: &[Look]) -> Arc<Mesh> {
    let (pos, nrm) = (new.shape.pos.view(), new.nrm.view());
    let n = new.faces() as usize;
    let normal = |f: u32| new.tris(f).find_map(|t| out_of(&pos.tri(t).map(|p| *p)));
    let mut laying = Laying { own: vec![None; n], stays: vec![false; n], tile: vec![false; n], laid: vec![None; n] };
    for (f, look) in (0..).zip(looks) {
        let k = f as usize;
        match look {
            Look::Same(g) if old.tiled.contains(g) => laying.laid[k] = Lie::of_face(old.mesh, *g),
            Look::Worn { tri, was } if old.tiled.contains(&old.face_of(*tri)) => {
                let still = new.corners(f).zip(was).find(|(c, w)| pos.at(*c) == *w).map(|x| *x.1);
                let (from, to) = still.map_or((was[0], *pos.at(new.corners(f).start)), |p| (p, p));
                laying.own[k] = old.lie(*tri).zip(normal(f)).map(|(l, n)| l.on(&n, &from, &to).tile());
                laying.tile[k] = true;
                laying.stays[k] = still.is_some();
            }
            Look::Folded { tri, from, to } => laying.own[k] = old.lie(*tri).zip(normal(f)).map(|(l, n)| l.on(&n, from, to)),
            _ => {}
        }
    }
    let attr = |f: u32| match &looks[f as usize] {
        Look::Same(g) => old.mesh.attr(*g),
        Look::Worn { tri, .. } | Look::Folded { tri, .. } => old.mesh.attr(old.face_of(*tri)),
        Look::Own => new.attr(f),
    };
    let laid = laying.done(new, |f, g| attr(f) == attr(g));
    let mut out = MeshBuilder::new(new.corners_len() / 3, n);
    for f in 0..new.faces() {
        match &looks[f as usize] {
            Look::Own => {
                out.copy_face(new, f);
                continue;
            }
            Look::Same(g) => {
                for (c, o) in new.corners(f).zip(old.mesh.corners(*g)) {
                    out.corner(*pos.at(c), normal_of(old.mesh, o, nrm.at(c)), old.mesh.uv.at(o), old.mesh.trailer(o));
                }
                out.face(new.kind(f), old.mesh.attr(*g), old.mesh.face_edges(*g), None);
            }
            Look::Worn { tri, .. } | Look::Folded { tri, .. } => {
                let from: [Corner; 3] = [0, 1, 2].map(|k| corner_of(old.mesh, tri * 3 + k));
                let place = old.tri(*tri);
                for (j, c) in new.corners(f).enumerate() {
                    let at = if let Look::Worn { was, .. } = &looks[f as usize] { was[j] } else { *pos.at(c) };
                    let look = bary_corner(&from, &weights(&place, &at));
                    let uv = laid[f as usize].map_or(look.uv, |l| l.at(pos.at(c)).map(fround));
                    out.corner(*pos.at(c), *nrm.at(c), uv, &look.extra);
                }
                out.face(new.kind(f), attr(f), new.face_edges(f), None);
            }
        }
        out.as_in(new, f);
    }
    out.finish(Some(new))
}

/// The old normal where the new one is the same but for rounding.
fn normal_of(old: &Mesh, corner: u32, new: &Vec3) -> Vec3 {
    let was = old.nrm.view().at(corner);
    if distance(was, new) < 1e-6 { *was } else { *new }
}

/// The faces of `m` that are where an old one was, corner for corner, as that one was to the last byte. What was cut from an area nobody touched is cut the same again,
/// and only its texture would come out a hair beside where it was, a little more each time.
pub(super) fn as_they_were(m: &Arc<Mesh>, old: &Worn) -> Arc<Mesh> {
    let same: Vec<Look> = (0..m.faces()).map(|f| old.same(m, f).map_or(Look::Own, Look::Same)).collect();
    let bare = Worn { mesh: old.mesh, on: HashMap::new(), tiled: HashSet::new(), first: HashMap::new() };
    if same.iter().all(|l| matches!(l, Look::Own)) { m.clone() } else { dressed(m, &bare, &same) }
}
