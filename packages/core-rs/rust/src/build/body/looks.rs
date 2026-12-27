// SPDX-License-Identifier: MIT
//! What the faces of a body wear when they are made again: the paint and the texture of the area each is on, or was a piece of (make.rs `remade`).
//!
//! - **A face in its old place** keeps every byte: its texture, paint, glow and trailers. An area that is where it was keeps the stored faces it has, however the rules
//!   would part it into triangles today: each of them may have a place of its own in the picture, or a paint of its own. So does a level one whose points moved, where
//!   a border of paint or a break in the picture runs inside it.
//! - **Another face** takes its attributes from the triangle that lay where its middle was, and its texture by the places its corners had there, each of its own
//!   triangles by itself (build/hull/wear.rs).
//! - **The default tiles,** where they still lie at their own size or as the skin of a new body has them, are laid anew at that size instead of being stretched
//!   (build/tiles_kept.rs is the rule for parts without a net). Across a smooth edge they go on from the face beside it as if the two were unfolded, so they
//!   go on from the areas that nobody touched and a bent area has no seams in it. A face none of whose corners moved keeps them as they lie, also where the rest of its
//!   area moved, and the others go on from it.
//! - **The light** of an area nobody touched stays as it is stored, on every face of it and round a cut in it: Shade Flat or another program may have given it one that its
//!   lines alone wouldn't. Everywhere else it is the skin's (skin.rs).
//! - **A wall that a tool built** goes on in the texture of the area it was pulled from, folded over the edge between them.

use super::lies::{out_of, weights, Lies, SAME_FT};
use super::skin::Skin;
use crate::build::fresh_look::TILE_FT;
use crate::build::hull::fold::FACE_FLAT_FT;
use crate::build::hull::kernel::{bary_corner, corner_of, closest_on_tri, Corner, SNAP_FT};
use crate::build::hull::wear::{face_of, middle, put_dressed, Wear};
use crate::geometry::normals::Welder;
use crate::geometry::rasterise::{tri_collapsed, FUZZ};
use crate::js::jsnum::{fround, js_max, js_min};
use crate::mesh::{Mesh, MeshBuilder};
use crate::vec3::{add, cross, distance, dot, length, scale, sub, Vec2, Vec3};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;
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
    /// The area each of them is on.
    area: HashMap<u32, u32>,
    /// What they wear, by the area, each made when it is first read.
    wear: RefCell<HashMap<u32, Rc<Wear<'a>>>>,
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
        let area = on.iter().flat_map(|(a, l)| l.iter().map(|x| (x[0], *a))).collect();
        Worn { mesh, on, area, wear: RefCell::default(), tiled, first }
    }

    fn wear(&self, area: u32) -> Rc<Wear<'a>> {
        let made = || Rc::new(Wear::of(self.mesh, self.on.get(&area).map_or(vec![], |l| l.iter().map(|x| x[0]).collect())));
        self.wear.borrow_mut().entry(area).or_insert_with(made).clone()
    }

    /// Whether a border of paint or a break in the picture runs inside an area.
    pub fn is_parted(&self, area: u32) -> bool {
        self.wear(area).is_parted()
    }

    /// What the triangles of a new face wear that takes its look from the old triangle `tri`, its corners in the places `was` they had there: for each the triangle
    /// under it, on the same area, and what its corners carry, with whether each lies on an old triangle and not out past it.
    fn read(&self, tri: u32, was: &[Vec3]) -> Vec<(u32, [(Corner, bool); 3])> {
        let wear = self.area.get(&tri).map_or_else(|| Rc::new(Wear::of(self.mesh, vec![tri])), |a| self.wear(*a));
        let from = wear.settled(was, was.chunks_exact(3).filter_map(|t| wear.under(&middle(t), Some(tri))).collect());
        let look = |i: usize, p: &Vec3| bary_corner(&wear.corners(i), &weights(wear.at(i), p));
        let corner = |i: usize, p: &Vec3| {
            let from = wear.reader(i, p, |i| look(i, p).uv);
            (look(from, p), distance(p, &closest_on_tri(p, wear.at(from))) <= SAME_FT)
        };
        let one = |(at, i): (&[Vec3], usize)| (wear.tri(i), [0, 1, 2].map(|k| corner(i, &at[k])));
        was.chunks_exact(3).zip(from).map(one).collect()
    }

    /// The stored faces of an area, to be taken over whole: where they fill it just as its new faces do, only parted another way. `now`: for each corner of the area's new
    /// triangles, the place it had, the one it has and its normal. None where they don't, as where a cut or a door is in the area, or other rules made it.
    pub fn taken(&self, area: u32, now: &[[Vec3; 3]]) -> Option<Rc<[Taken]>> {
        let on = self.on.get(&area)?;
        let mut faces: Vec<u32> = on.iter().map(|x| x[1]).collect();
        faces.sort_unstable();
        faces.dedup();
        if faces.iter().map(|f| self.mesh.tris(*f).len()).sum::<usize>() != on.len() {
            return None;
        }
        let moved = now.iter().any(|[was, is, _]| was != is);
        if moved && faces.iter().any(|f| self.tiled.contains(f)) {
            return None;
        }
        // Each place with the light it has: two where the halves of a side are folded so far that each is lit by itself.
        let mut seen: HashMap<[u64; 3], usize> = HashMap::new();
        let mut places: Vec<([Vec3; 2], Vec<Vec3>)> = vec![];
        for [was, is, light] in now {
            let k = *seen.entry(key(is)).or_insert(places.len());
            if k == places.len() {
                places.push(([*was, *is], vec![]));
            }
            if !places[k].1.contains(light) {
                places[k].1.push(*light);
            }
        }
        let mut met = vec![false; places.len()];
        let mut place = |p: &Vec3| {
            let near = places.iter().enumerate().map(|(k, x)| (distance(&x.0[0], p), k)).min_by(|a, b| a.0.total_cmp(&b.0)).filter(|x| x.0 <= 2.0 * FUZZ)?;
            met[near.1] = true;
            Some(near.1)
        };
        let lit = |t: &[usize]| {
            let own = out_of(&[0, 1, 2].map(|k| places[t[k]].0[1])).unwrap_or([0.0; 3]);
            [0, 1, 2].map(|k| {
                let (at, light) = &places[t[k]];
                [at[1], light.iter().copied().max_by(|a, b| dot(a, &own).total_cmp(&dot(b, &own))).unwrap_or(own)]
            })
        };
        let pos = self.mesh.shape.pos.view();
        let mut taken: Vec<Taken> = vec![];
        for f in &faces {
            let on = pos.iter_of(self.mesh.corners(*f)).map(&mut place).collect::<Option<Vec<usize>>>()?;
            taken.push(Taken { face: *f, corners: on.chunks_exact(3).flat_map(lit).collect() });
        }
        if !met.iter().all(|x| *x) {
            return None;
        }

        // The same surface: as large together, and nowhere off it.
        let twice = |[a, b, c]: &Tri| cross(&sub(b, a), &sub(c, a));
        let new: Vec<Tri> = now.chunks_exact(3).map(|t| [t[0][1], t[1][1], t[2][1]]).collect();
        let old: Vec<Tri> = taken.iter().flat_map(|t| t.corners.chunks_exact(3)).map(|t| [t[0][0], t[1][0], t[2][0]]).collect();
        let size = |l: &[Tri]| l.iter().map(|t| length(&twice(t))).sum::<f64>();
        let (is, was) = (size(&new), size(&old));
        if (is - was).abs() > 1e-6 * (1.0 + is) || old.iter().any(tri_collapsed) {
            return None;
        }
        if moved {
            // Not where one of them gets as thin as a hair by it: the rules part the area better.
            let thin = |t: &Tri| length(&twice(t)) / js_max(js_max(distance(&t[0], &t[1]), distance(&t[1], &t[2])), distance(&t[2], &t[0]));
            let before = faces.iter().flat_map(|f| pos.tris_of(self.mesh.tris(*f))).map(|t| thin(&t.map(|p| *p)));
            if old.iter().zip(before).any(|(t, before)| thin(t) < js_min(SNAP_FT, before * 0.999)) {
                return None;
            }
        }
        let out = new.iter().fold([0.0; 3], |s, t| add(&s, &twice(t)));
        let long = length(&out);
        let level = long > 0.0 && places.iter().all(|x| dot(&sub(&x.0[1], &places[0].0[1]), &out).abs() <= FACE_FLAT_FT * long);
        let on_new = |t: &Tri| {
            let p = middle(t);
            new.iter().any(|n| distance(&p, &closest_on_tri(&p, n)) <= SAME_FT)
        };
        (level || (old.len() * new.len() <= MOST_ASKED && old.iter().all(on_new))).then(|| taken.into())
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
        face_of(self.mesh, t)
    }

    /// Whether these stored faces, more than one, are one face to the user.
    fn is_one(&self, faces: &[Taken]) -> bool {
        faces.len() > 1 && self.mesh.groups.is_some() && faces.iter().all(|t| self.mesh.group_of(t.face) == self.mesh.group_of(faces[0].face))
    }

    fn lie(&self, t: u32) -> Option<Lie> {
        Lie::of(&self.tri(t), [0, 1, 2].map(|k| self.mesh.uv.at(t * 3 + k)))
    }
}

/// More pairs of an old triangle and a new one than this aren't held against each other.
const MOST_ASKED: usize = 1 << 18;

/// An old stored face that is taken over as it is, with the place and the normal that each of its corners has now.
#[derive(Clone, Debug)]
pub(super) struct Taken {
    face: u32,
    corners: Vec<[Vec3; 2]>,
}

/// Where a new face has its look from.
#[derive(Clone, Debug)]
pub(super) enum Look {
    /// It is this stored face still.
    Same(u32),
    /// The area's old stored faces stand for its new ones. The `first` of those brings them, the others nothing.
    Taken { faces: Rc<[Taken]>, first: bool },
    /// From this old triangle, its corners in the places they had there, one for each of the mesh's corners.
    Worn { tri: u32, was: Vec<Vec3> },
    /// From this old triangle, folded over: what lay at `from` lies at `to`.
    Folded { tri: u32, from: Vec3, to: Vec3 },
    /// What it wears already.
    Own,
}

/// The faces of `new` with the looks of the old ones, `looks` one for each. Their places and normals are those of `new`, but for the faces of which `untouched` says so:
/// those keep the light that lay there, as Shade Flat or another program left it. One look may bring several stored faces, so it is settled here and not on the faces that
/// come out.
pub(super) fn dressed(new: &Arc<Mesh>, old: &Worn, looks: &[Look], untouched: &dyn Fn(u32) -> bool) -> Arc<Mesh> {
    let light = |f: u32, corner: u32, new: &Vec3| if untouched(f) { *old.mesh.nrm.view().at(corner) } else { normal_of(old.mesh, corner, new) };
    let (pos, nrm) = (new.shape.pos.view(), new.nrm.view());
    let n = new.faces() as usize;
    let normal = |f: u32| new.tris(f).find_map(|t| out_of(&pos.tri(t).map(|p| *p)));
    let mut laying = Laying { own: vec![None; n], stays: vec![false; n], tile: vec![false; n], laid: vec![None; n] };
    let rests = |f: u32, was: &[Vec3]| new.corners(f).zip(was).all(|(c, w)| distance(pos.at(c), w) <= FUZZ);
    for (f, look) in (0..).zip(looks) {
        let k = f as usize;
        match look {
            Look::Same(g) if old.tiled.contains(g) => laying.laid[k] = Lie::of_face(old.mesh, *g),
            Look::Taken { faces, .. } if old.tiled.contains(&faces[0].face) => laying.laid[k] = Lie::of_face(old.mesh, faces[0].face),
            Look::Worn { tri, was } if old.tiled.contains(&old.face_of(*tri)) && rests(f, was) => laying.laid[k] = old.lie(*tri),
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
        Look::Taken { faces, .. } => old.mesh.attr(faces[0].face),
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
                    out.corner(*pos.at(c), light(f, o, nrm.at(c)), old.mesh.uv.at(o), old.mesh.trailer(o));
                }
                out.face(new.kind(f), old.mesh.attr(*g), old.mesh.face_edges(*g), None);
            }
            Look::Taken { faces, first } => {
                if !first {
                    continue;
                }
                let from = out.faces();
                for t in faces.iter() {
                    for ([p, n], o) in t.corners.iter().zip(old.mesh.corners(t.face)) {
                        out.corner(*p, light(f, o, n), old.mesh.uv.at(o), old.mesh.trailer(o));
                    }
                    out.face(old.mesh.kind(t.face), old.mesh.attr(t.face), old.mesh.face_edges(t.face), None);
                }
                if old.is_one(faces) {
                    out.one_face(from..out.faces());
                }
                continue;
            }
            Look::Worn { tri, was } => {
                let (read, rests) = (old.read(*tri, was), rests(f, was));
                let start = new.corners(f).start;
                put_dressed(&mut out, new, f, old.mesh, &read.iter().map(|x| x.0).collect::<Vec<_>>(), |n| {
                    let (c, (t, there)) = (start + n as u32, &read[n / 3]);
                    let (look, on) = &there[n % 3];
                    let lie = laid[f as usize].filter(|_| !rests && old.tiled.contains(&old.face_of(*t)));
                    let normal = Some(look.normal).filter(|w| *on && untouched(f) && distance(w, nrm.at(c)) >= SAME_LIGHT).unwrap_or(*nrm.at(c));
                    Corner { pos: *pos.at(c), normal, uv: lie.map_or(look.uv, |l| l.at(pos.at(c)).map(fround)), extra: look.extra.clone() }
                });
                continue;
            }
            Look::Folded { tri, .. } => {
                let from: [Corner; 3] = [0, 1, 2].map(|k| corner_of(old.mesh, tri * 3 + k));
                let place = old.tri(*tri);
                for c in new.corners(f) {
                    let look = bary_corner(&from, &weights(&place, pos.at(c)));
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
    if distance(was, new) < SAME_LIGHT { *was } else { *new }
}

/// Two normals no further apart than this differ by rounding alone.
const SAME_LIGHT: f64 = 1e-6;

/// The faces of `m` that are where an old one was, corner for corner, as that one was to the last byte. What was cut from an area nobody touched is cut the same again,
/// and only its texture would come out a hair beside where it was, a little more each time. `kept`: the areas nobody touched, on which it has its old light too.
pub(super) fn as_they_were(m: &Arc<Mesh>, old: &Worn, kept: &HashSet<u32>) -> Arc<Mesh> {
    let same: Vec<Look> = (0..m.faces()).map(|f| old.same(m, f).map_or(Look::Own, Look::Same)).collect();
    let on_kept = |g: u32| old.mesh.tris(g).all(|t| old.area.get(&t).is_some_and(|a| kept.contains(a)));
    let untouched = |f: u32| matches!(same[f as usize], Look::Same(g) if on_kept(g));
    let bare = Worn { mesh: old.mesh, on: HashMap::new(), area: HashMap::new(), wear: RefCell::default(), tiled: HashSet::new(), first: HashMap::new() };
    if same.iter().all(|l| matches!(l, Look::Own)) { m.clone() } else { dressed(m, &bare, &same, &untouched) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::companion::empty_companion;
    use crate::format::part_types::HULL;
    use crate::format::parts::{PartBody, PartId};
    use crate::format::view::{nums, object, text};
    use crate::geometry::rasterise::part_faces;
    use crate::model::edit::{self, Budget, Cx, Edit, State};
    use crate::model::mat4::translation;
    use crate::model::op_table::Side;
    use crate::model::testing::{design, plain};
    use crate::wire::Value;

    const PART: PartId = PartId(4);

    /// A box 8 by 4 by 4 ft of loose triangles, two a side, the front (y = 0) first. `wears`: the texture and the place in the picture of each half, by its side and which
    /// it is. The front's halves part from (8, 0, 0) to (0, 0, 4).
    fn boxed(wears: impl Fn(usize, usize, &Vec3) -> (u8, Vec2)) -> State {
        boxed_lit(wears, |_, n| n)
    }

    /// The same, with the light of each side by its own normal.
    fn boxed_lit(wears: impl Fn(usize, usize, &Vec3) -> (u8, Vec2), light: impl Fn(usize, Vec3) -> Vec3) -> State {
        let p = |x: f64, y: f64, z: f64| [x * 8.0, y * 4.0, z * 4.0];
        let sides = [
            [p(1.0, 0.0, 0.0), p(1.0, 0.0, 1.0), p(0.0, 0.0, 1.0), p(0.0, 0.0, 0.0)],
            [p(0.0, 1.0, 0.0), p(0.0, 1.0, 1.0), p(1.0, 1.0, 1.0), p(1.0, 1.0, 0.0)],
            [p(0.0, 0.0, 0.0), p(0.0, 0.0, 1.0), p(0.0, 1.0, 1.0), p(0.0, 1.0, 0.0)],
            [p(1.0, 1.0, 0.0), p(1.0, 1.0, 1.0), p(1.0, 0.0, 1.0), p(1.0, 0.0, 0.0)],
            [p(0.0, 0.0, 1.0), p(1.0, 0.0, 1.0), p(1.0, 1.0, 1.0), p(0.0, 1.0, 1.0)],
            [p(0.0, 1.0, 0.0), p(1.0, 1.0, 0.0), p(1.0, 0.0, 0.0), p(0.0, 0.0, 0.0)],
        ];
        let mut b = MeshBuilder::new(12, 12);
        for (s, [i, j, k, l]) in sides.iter().enumerate() {
            for (h, t) in [[i, k, j], [i, l, k]].iter().enumerate() {
                let n = light(s, out_of(&t.map(|p| *p)).unwrap());
                t.iter().for_each(|p| b.corner(**p, n, wears(s, h, p).1, &[0]));
                b.face(1, &[2, wears(s, h, i).0], &[], None);
            }
        }
        let d = design(vec![Arc::new(plain(4, HULL, 0x11, PartBody::List { mesh: b.finish(None), suffix: [].into() }))]);
        run(&State::new(d, empty_companion()), "setBody", vec![Value::Num(4.0), object([("fromFaces", Value::Bool(true))])])
    }

    fn run(s: &State, op: &str, args: Vec<Value>) -> State {
        let edit = Edit::read(object([("op", text(op)), ("args", Value::List(args))]), Side::Design, &mut Budget::default()).unwrap();
        edit::run(&edit, s, &mut Cx::default()).unwrap().state
    }

    fn moved(s: &State, points: &[Vec3], by: Vec3) -> State {
        let sel = object([("points", Value::List(points.iter().map(|p| nums(p)).collect()))]);
        run(s, "moveElements", vec![Value::Num(4.0), sel, nums(&translation(&by))])
    }

    /// The attributes of the triangle with these corners, whichever way round they are given, and its places in the picture; None where there is none.
    fn look(s: &State, at: [Vec3; 3]) -> Option<(Vec<u8>, [Vec2; 3])> {
        let m = part_faces(s.design().parts.held(PART)?)?;
        (0..m.faces()).flat_map(|f| m.tris(f).map(move |t| (f, t))).find_map(|(f, t)| {
            let own = m.shape.pos.view().tri(t);
            let uv: Vec<Vec2> = at.iter().filter_map(|p| (0..3).find(|k| distance(own[*k], p) < 1e-9).map(|k| m.uv.at(t * 3 + k as u32))).collect();
            Some((m.attr(f).to_vec(), uv.try_into().ok()?))
        })
    }

    const A: Vec3 = [0.0, 0.0, 0.0];
    const B: Vec3 = [8.0, 0.0, 0.0];
    const C: Vec3 = [8.0, 0.0, 4.0];
    const D: Vec3 = [0.0, 0.0, 4.0];

    #[test]
    fn the_halves_of_a_side_away_from_an_edit_keep_their_places_in_the_picture() {
        // On the front each half has its own place, many repeats from the other. On the back the two are one picture, but uneven.
        let uv = |s: usize, h: usize, p: &Vec3| match s {
            0 => [p[0] / 8.0 + 5.0 * h as f64, p[2] / 4.0],
            1 if p[0] == 8.0 && p[2] == 4.0 => [1.5, 1.25],
            _ => [p[0] / 8.0, p[2] / 4.0 + p[1]],
        };
        let s = boxed(|s, h, p| (1, uv(s, h, p)));
        for (y, side) in [(0.0, 0), (4.0, 1)] {
            // The two upper corners of the other side go up.
            let far = 4.0 - y;
            let after = moved(&s, &[[0.0, far, 4.0], [8.0, far, 4.0]], [0.0, 0.0, 1.0]);
            let at = |x: f64, z: f64| [x * 8.0, y, z * 4.0];
            let halves = if side == 0 { [[at(1.0, 0.0), at(1.0, 1.0), at(0.0, 1.0)], [at(1.0, 0.0), at(0.0, 1.0), at(0.0, 0.0)]] } else { [[at(0.0, 0.0), at(0.0, 1.0), at(1.0, 1.0)], [at(0.0, 0.0), at(1.0, 1.0), at(1.0, 0.0)]] };
            for (h, t) in halves.into_iter().enumerate() {
                assert_eq!(look(&after, t), Some((vec![2, 1], t.map(|p| uv(side, h, &p)))), "side {side}, half {h}");
            }
        }
    }

    #[test]
    fn a_border_of_paint_inside_a_side_stays_where_it_is_whatever_moves() {
        // One half of the front painted by itself, as in edit mode where the two don't pair.
        let number = |x: f64| Value::Num(x);
        let red = object([("spec", number(1.0)), ("a", number(65535.0)), ("r", number(60000.0)), ("g", number(0.0)), ("b", number(0.0)), ("pad", number(0.0))]);
        let half = object([("part", number(4.0)), ("faces", nums(&[0.0]))]);
        let s = run(&boxed(|_, _, p| (1, [p[0] / 8.0, p[2] / 4.0])), "setFinish", vec![Value::List(vec![half]), object([("paint", red), ("colorTheme", Value::Null)])]);
        let worn = |s: &State, t: [Vec3; 3]| look(s, t).map(|x| x.0.len() > 2);
        assert_eq!((worn(&s, [B, C, D]), worn(&s, [B, D, A])), (Some(true), Some(false)));
        // Another side changes.
        let after = moved(&s, &[[0.0, 4.0, 4.0], [8.0, 4.0, 4.0]], [0.0, 0.0, 1.0]);
        assert_eq!((worn(&after, [B, C, D]), worn(&after, [B, D, A])), (Some(true), Some(false)));
        // A corner on the border goes out, so that the side bends and the other way across is the short one; and then along the side, which stays level.
        for by in [[2.0, -1.0, 0.0], [2.0, 0.0, 0.0]] {
            let b = add(&B, &by);
            let after = moved(&s, &[B], by);
            assert_eq!((worn(&after, [b, C, D]), worn(&after, [b, D, A])), (Some(true), Some(false)), "{by:?}");
        }
    }

    #[test]
    fn the_half_of_a_bent_side_that_stays_keeps_its_tiles_whichever_corner_it_begins_at() {
        // Two halves of one side in default tiles that lie askew, as on a new body. The first one's far corner goes up, and the second begins at another corner now.
        let (a, b, c, d) = ([10.0, 0.0, 8.0], [0.0, 20.0, 8.0], [10.0, 20.0, 10.0], [0.0, -6.0, 8.0]);
        let up = [10.0, 20.0, 11.0];
        let uv = |p: &Vec3| if *p == a { [1.75, 0.0] } else if *p == b { [0.0, 4.0] } else if *p == d { [0.0, 0.0] } else { [1.625, 3.5] };
        let mesh = |tris: [Tri; 2]| {
            let mut m = MeshBuilder::new(2, 2);
            for t in &tris {
                t.iter().for_each(|p| m.corner(*p, [0.0, 0.0, 1.0], uv(p), &[0]));
                m.face(1, &[0], &[], None);
            }
            m.finish(None)
        };
        let (old, new) = (mesh([[a, b, c], [a, d, b]]), mesh([[a, b, up], [d, b, a]]));
        let skin = Skin { faces: old.clone(), of: vec![super::super::skin::FaceOf { area: 1, uv: [[0.0; 2]; 4] }; 2], lines: vec![] };
        let worn = Worn::of(&old, &skin, &Lies::on(&old), SAME_FT, HashSet::from([0, 1]), None);
        let looks = [Look::Worn { tri: 0, was: vec![a, b, c] }, Look::Worn { tri: 1, was: vec![d, b, a] }];
        let made = dressed(&new, &worn, &looks, &|_| false);
        assert_eq!([3, 4, 5].map(|k| made.uv.at(k)), [d, b, a].map(|p| uv(&p)));
        // The other one is laid at the tiles' size, on from a corner that both have.
        assert_ne!([0, 1, 2].map(|k| made.uv.at(k)), [a, b, c].map(|p| uv(&p)));
        assert!(made.uv.at(0) == uv(&a) || made.uv.at(1) == uv(&b));
    }

    #[test]
    fn a_side_away_from_an_edit_keeps_the_light_another_program_gave_it_with_a_cut_in_it_too() {
        // The front is lit from above, and has two stored faces where the body has one.
        const ABOVE: Vec3 = [0.0, -0.8, 0.6];
        let s = boxed_lit(|_, _, p| (1, [p[0] / 8.0, p[2] / 4.0]), |s, n| if s == 0 { ABOVE } else { n });
        let front = |s: &State| -> (usize, bool) {
            let m = part_faces(s.design().parts.held(PART).unwrap()).unwrap();
            let on: Vec<u32> = (0..m.corners_len() as u32 / 3).filter(|t| m.shape.pos.view().tri(*t).iter().all(|p| p[1].abs() < 1e-6)).collect();
            (on.len(), on.iter().flat_map(|t| m.nrm.view().tri(*t)).all(|n| distance(n, &ABOVE) < 1e-6))
        };
        let away = |s: &State| moved(s, &[[0.0, 4.0, 4.0], [8.0, 4.0, 4.0]], [0.0, 0.0, 1.0]);
        assert_eq!((front(&s), front(&away(&s))), ((2, true), (2, true)));
        let cutter = object([("shape", text("box")), ("args", Value::List(vec![nums(&[3.0, -1.0, 1.0]), nums(&[5.0, 1.0, 3.0])]))]);
        let cut = run(&s, "cutPart", vec![Value::Num(4.0), object([("shapes", Value::List(vec![cutter]))]), object([("mode", text("pocket"))])]);
        let round = front(&cut);
        assert!(round.0 > 2 && round.1);
        assert_eq!(front(&away(&cut)), round);
        // The cut goes, and the side is whole again.
        let step = crate::companion::drawings::drawing_of(cut.companion(), PART).and_then(|x| x.body()).unwrap().steps[0].id;
        assert!(front(&run(&cut, "setCutter", vec![Value::Num(4.0), Value::Num(f64::from(step)), Value::Null])).1);
        // What is moved itself is lit as it lies.
        assert!(!front(&moved(&cut, &[B], [0.0, 0.0, -1.0])).1);
    }

    #[test]
    fn the_halves_of_a_side_that_is_folded_far_are_lit_each_by_itself_and_keep_their_paint() {
        let s = boxed(|_, h, p| (1 + h as u8, [p[0] / 8.0, p[2] / 4.0]));
        let b = add(&B, &[2.0, -6.0, 0.0]);
        let after = moved(&s, &[B], [2.0, -6.0, 0.0]);
        let part = after.design().parts.held(PART).unwrap().clone();
        let m = part_faces(&part).unwrap();
        for (h, t) in [[b, C, D], [b, D, A]].into_iter().enumerate() {
            assert_eq!(look(&after, t).map(|x| x.0), Some(vec![2, 1 + h as u8]));
            let has = |i: &u32| t.iter().all(|p| m.shape.pos.view().tri(*i).iter().any(|q| distance(p, q) < 1e-9));
            let i = (0..m.corners_len() as u32 / 3).find(has).unwrap();
            let own = out_of(&m.shape.pos.view().tri(i).map(|p| *p)).unwrap();
            assert!(m.nrm.view().tri(i).iter().all(|n| dot(n, &own) > 0.999), "half {h}: {:?} on {own:?}", m.nrm.view().tri(i));
        }
    }
}
