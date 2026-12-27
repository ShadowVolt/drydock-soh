// SPDX-License-Identifier: MIT
//! Closed solids of flat faces, as walked parts are made of: cut by a plane and closed again, their flat areas joined and cut anew
//! into few faces, and given as a part's mesh. Faces share their corners by number, so a cut closes by construction: the
//! new corners on an edge are one for both its faces, and the cap runs along what they leave open.
//!
//! build/hull/slice.rs cuts what people model, and refuses slivers and carries paint. This has neither to do, and cuts a torus
//! into 576 patches in the time that one takes for a few.

use crate::build::cdt::triangulate;
use crate::build::hull::kernel::plane_axes;
use crate::build::shapes::{collapsed, faces_from_polygons, is_good_quad};
use crate::format::errors::SohError;
use crate::geometry::normals::Welder;
use crate::mesh::Mesh;
use crate::model::mat4::{apply_point, apply_vector, Mat4};
use crate::vec3::{add_scaled, area_twice, cross, dot, length, lerp, newell, sub, unit_div_over, Vec2, Vec3};
use std::collections::HashMap;
use std::sync::Arc;

/// A corner this close to a cutting plane is on it.
const ON_PLANE_FT: f64 = 1e-6;
/// Edges shorter than this are closed up: the game's own shortest is a tenth of a thousandth of a foot.
const SHORT_FT: f64 = 5e-4;
/// A corner this close to the line between its neighbors is on a straight run.
const STRAIGHT_FT: f64 = 1e-5;
/// A triangle thinner than this is left out; the corner in its middle lies on its neighbor's edge.
const THIN_FT: f64 = 1e-7;

/// One flat face: its corners counterclockwise seen from outside, bulging nowhere inward, and the flat area it is a piece of.
#[derive(Clone, Debug)]
pub(super) struct Flat {
    pub ring: Vec<u32>,
    pub n: Vec3,
    pub of: u32,
}

#[derive(Clone, Default, Debug)]
pub(super) struct Solid {
    pub at: Vec<Vec3>,
    pub faces: Vec<Flat>,
    /// The number the next flat area takes.
    next: u32,
}

/// Puts a solid together from polygons.
#[derive(Default)]
pub(super) struct Build {
    weld: Welder,
    faces: Vec<Flat>,
}

impl Build {
    /// A flat polygon that bulges at every corner, counterclockwise from outside. One with no area is left out.
    pub fn add(&mut self, points: &[Vec3]) {
        let mut ring: Vec<u32> = Vec::with_capacity(points.len());
        for p in points {
            let i = self.weld.id(p);
            if ring.last() != Some(&i) {
                ring.push(i);
            }
        }
        while ring.len() > 1 && ring.first() == ring.last() {
            ring.pop();
        }
        if ring.len() < 3 {
            return;
        }
        let at: Vec<Vec3> = ring.iter().map(|i| self.weld.at(*i)).collect();
        let n = newell(&at);
        if let Some(n) = unit_div_over(&n, length(&n), 1e-12) {
            self.faces.push(Flat { ring, n, of: 0 });
        }
    }

    /// A flat outline that may turn inward at some corners, counterclockwise from outside.
    pub fn add_outline(&mut self, points: &[Vec3]) -> Result<(), SohError> {
        let n = newell(points);
        let Some(n) = unit_div_over(&n, length(&n), 1e-12) else { return Ok(()) };
        for f in fill(points, &[(0..points.len() as u32).collect()], &n, 0)? {
            self.add(&f.ring.iter().map(|i| points[*i as usize]).collect::<Vec<_>>());
        }
        Ok(())
    }

    /// Four corners that may not lie in one plane: two triangles then.
    pub fn add_bent(&mut self, q: &[Vec3; 4]) {
        let n = newell(q);
        let flat = unit_div_over(&n, length(&n), 1e-12).is_none_or(|n| q.iter().all(|p| dot(&sub(p, &q[0]), &n).abs() < 1e-7));
        if flat {
            self.add(q);
        } else {
            self.add(&[q[0], q[1], q[2]]);
            self.add(&[q[0], q[2], q[3]]);
        }
    }

    /// The solid, turned outside out if its faces were given facing in.
    pub fn done(self) -> Solid {
        let at = (0..self.weld.count() as u32).map(|i| self.weld.at(i)).collect();
        let mut s = Solid { at, faces: self.faces, next: 0 };
        s.conform();
        if s.volume() < 0.0 {
            for f in &mut s.faces {
                f.ring.reverse();
                f.n = f.n.map(|x| 0.0 - x);
            }
        }
        s.group();
        s
    }
}

type Edge = (u32, u32);

fn edges(ring: &[u32]) -> impl Iterator<Item = Edge> + '_ {
    (0..ring.len()).map(|i| (ring[i], ring[(i + 1) % ring.len()]))
}

fn find(uf: &mut [u32], mut x: u32) -> u32 {
    while uf[x as usize] != x {
        uf[x as usize] = uf[uf[x as usize] as usize];
        x = uf[x as usize];
    }
    x
}

fn join(uf: &mut [u32], a: u32, b: u32) {
    let (a, b) = (find(uf, a), find(uf, b));
    uf[a.max(b) as usize] = a.min(b);
}

impl Solid {
    /// A part's mesh.
    pub fn of_mesh(m: &Mesh) -> Solid {
        let mut b = Build::default();
        let pos = m.shape.pos.view();
        for f in 0..m.faces() {
            let tris: Vec<[Vec3; 3]> = pos.tris_of(m.tris(f)).map(|t| t.map(|p| *p)).collect();
            // A quad is stored as (a, d, c), (c, b, a), clockwise from outside.
            if let [[a, d, c], [c2, b2, a2]] = &tris[..] {
                if m.kind(f) == 2 && a == a2 && c == c2 {
                    b.add_bent(&[*a, *b2, *c, *d]);
                    continue;
                }
            }
            tris.iter().for_each(|[a, b2, c]| b.add(&[*c, *b2, *a]));
        }
        b.done()
    }

    /// The solid turned and moved whole.
    pub fn moved(&self, m: &Mat4) -> Solid {
        let turn = |n: &Vec3| apply_vector(m, n);
        Solid { at: self.at.iter().map(|p| apply_point(m, p)).collect(), faces: self.faces.iter().map(|f| Flat { n: turn(&f.n), ..f.clone() }).collect(), next: self.next }
    }

    pub fn is_empty(&self) -> bool {
        self.faces.is_empty()
    }

    pub fn volume(&self) -> f64 {
        let Some(o) = self.faces.first().map(|f| self.at[f.ring[0] as usize]) else { return 0.0 };
        let mut v = 0.0;
        for f in &self.faces {
            let a = sub(&self.at[f.ring[0] as usize], &o);
            for k in 1..f.ring.len() - 1 {
                let (b, c) = (sub(&self.at[f.ring[k] as usize], &o), sub(&self.at[f.ring[k + 1] as usize], &o));
                v += dot(&a, &cross(&b, &c));
            }
        }
        v / 6.0
    }

    /// The corners some face has.
    pub fn corners(&self) -> impl Iterator<Item = &Vec3> + '_ {
        self.faces.iter().flat_map(|f| f.ring.iter().map(|i| &self.at[*i as usize]))
    }

    /// Puts a corner that lies on another face's edge into that edge, so every edge has its two faces.
    fn conform(&mut self) {
        let mut seen: HashMap<Edge, i32> = HashMap::new();
        for f in &self.faces {
            edges(&f.ring).for_each(|e| *seen.entry(e).or_default() += 1);
        }
        let open = |e: &Edge| seen.get(e).copied().unwrap_or(0) > seen.get(&(e.1, e.0)).copied().unwrap_or(0);
        let mut loose: Vec<u32> = seen.keys().filter(|e| open(e)).flat_map(|e| [e.0, e.1]).collect();
        loose.sort_unstable();
        loose.dedup();
        if loose.is_empty() {
            return;
        }
        for f in &mut self.faces {
            if !edges(&f.ring).any(|e| open(&e)) {
                continue;
            }
            let mut ring = Vec::with_capacity(f.ring.len() + 2);
            for e in edges(&f.ring) {
                ring.push(e.0);
                if !open(&e) {
                    continue;
                }
                let (a, b) = (self.at[e.0 as usize], self.at[e.1 as usize]);
                let d = sub(&b, &a);
                let l2 = dot(&d, &d);
                let mut on: Vec<(f64, u32)> = vec![];
                for i in loose.iter().filter(|i| **i != e.0 && **i != e.1) {
                    let p = sub(&self.at[*i as usize], &a);
                    let t = dot(&p, &d) / l2;
                    if t > 0.0 && t < 1.0 && length(&add_scaled(&p, &d, -t)) <= STRAIGHT_FT {
                        on.push((t, *i));
                    }
                }
                on.sort_by(|x, y| x.0.total_cmp(&y.0));
                ring.extend(on.into_iter().map(|x| x.1));
            }
            f.ring = ring;
        }
    }

    /// Numbers the flat areas: faces joined edge to edge in one plane have one number.
    fn group(&mut self) {
        let mut uf: Vec<u32> = (0..self.faces.len() as u32).collect();
        let mut by: HashMap<Edge, u32> = HashMap::new();
        for (i, f) in self.faces.iter().enumerate() {
            edges(&f.ring).for_each(|e| _ = by.insert(e, i as u32));
        }
        for (i, f) in self.faces.iter().enumerate() {
            let a = &self.at[f.ring[0] as usize];
            for e in edges(&f.ring) {
                let Some(j) = by.get(&(e.1, e.0)) else { continue };
                let g = &self.faces[*j as usize];
                if dot(&f.n, &g.n) > 1.0 - 1e-9 && g.ring.iter().all(|p| dot(&sub(&self.at[*p as usize], a), &f.n).abs() < STRAIGHT_FT) {
                    join(&mut uf, i as u32, *j);
                }
            }
        }
        for i in 0..self.faces.len() {
            self.faces[i].of = find(&mut uf, i as u32);
        }
        self.next = self.faces.len() as u32;
    }

    /// What of the solid lies where n·x is `d` at most, closed along the cut.
    pub fn clip(&self, n: &Vec3, d: f64) -> Result<Solid, SohError> {
        let off: Vec<f64> = self.at.iter().map(|p| dot(p, n) - d).collect();
        let side: Vec<i8> = off.iter().map(|s| if *s > ON_PLANE_FT { 1 } else if *s < -ON_PLANE_FT { -1 } else { 0 }).collect();
        let used = || self.faces.iter().flat_map(|f| f.ring.iter().map(|i| side[*i as usize]));
        if !used().any(|s| s > 0) {
            return Ok(self.clone());
        }
        let mut out = Solid { next: self.next + 1, ..Solid::default() };
        if !used().any(|s| s < 0) {
            return Ok(out);
        }
        let mut new_of = vec![u32::MAX; self.at.len()];
        let mut on: Vec<bool> = vec![];
        let mut cuts: HashMap<Edge, u32> = HashMap::new();
        let mut open: HashMap<Edge, i32> = HashMap::new();
        for f in &self.faces {
            let whole = f.ring.iter().all(|i| side[*i as usize] == 0) && dot(&f.n, n) > 0.0;
            if !whole && f.ring.iter().all(|i| side[*i as usize] >= 0) {
                continue;
            }
            let mut ring = Vec::with_capacity(f.ring.len() + 2);
            for (a, b) in edges(&f.ring) {
                let (sa, sb) = (side[a as usize], side[b as usize]);
                if sa <= 0 {
                    if new_of[a as usize] == u32::MAX {
                        new_of[a as usize] = out.at.len() as u32;
                        out.at.push(self.at[a as usize]);
                        on.push(sa == 0);
                    }
                    ring.push(new_of[a as usize]);
                }
                if sa * sb < 0 {
                    let e = (a.min(b), a.max(b));
                    ring.push(*cuts.entry(e).or_insert_with(|| {
                        let (p, q) = (off[e.0 as usize], off[e.1 as usize]);
                        out.at.push(lerp(&self.at[e.0 as usize], &self.at[e.1 as usize], p / (p - q)));
                        on.push(true);
                        out.at.len() as u32 - 1
                    }));
                }
            }
            if ring.len() < 3 {
                continue;
            }
            for (a, b) in edges(&ring).filter(|(a, b)| on[*a as usize] && on[*b as usize]) {
                *open.entry((a, b)).or_default() += 1;
            }
            out.faces.push(Flat { ring, n: f.n, of: f.of });
        }
        let mut rim: Vec<Edge> = vec![];
        for (&(a, b), &k) in &open {
            for _ in 0..k - open.get(&(b, a)).copied().unwrap_or(0) {
                rim.push((b, a));
            }
        }
        // In an order of its own, whatever the table's was.
        rim.sort_unstable();
        let cap = fill(&out.at, &loops_of(&out.at, &rim, n), n, self.next)?;
        out.faces.extend(cap);
        Ok(out)
    }

    /// Where the plane n·x = `d` cuts it: closed outlines, each with the solid on its left as one looks against `n`, so a hole in it runs the other way round.
    pub fn section(&self, n: &Vec3, d: f64) -> Result<Vec<Vec<Vec3>>, SohError> {
        // The cap that closes a clip has a flat area of its own.
        let c = self.clip(n, d)?;
        let cap: Vec<Edge> = c.faces.iter().filter(|f| f.of == self.next).flat_map(|f| edges(&f.ring).collect::<Vec<_>>()).collect();
        let all: std::collections::HashSet<Edge> = cap.iter().copied().collect();
        let rim: Vec<Edge> = cap.into_iter().filter(|e| !all.contains(&(e.1, e.0))).collect();
        let bare = |l: Vec<u32>| -> Vec<Vec3> {
            let k = l.len();
            let at = |i: usize| &c.at[l[i % k] as usize];
            (0..k).filter(|i| !straight(at(i + k - 1), at(*i), at(i + 1))).map(|i| *at(i)).collect()
        };
        Ok(loops_of(&c.at, &rim, n).into_iter().map(bare).filter(|l| l.len() >= 3).collect())
    }

    /// The same solid with its short edges closed, every flat area joined, corners on straight runs taken out, and each area cut into
    /// three- and four-sided faces.
    pub fn tidy(&self) -> Result<Solid, SohError> {
        let mut uf: Vec<u32> = (0..self.at.len() as u32).collect();
        for f in &self.faces {
            for (a, b) in edges(&f.ring) {
                if length(&sub(&self.at[a as usize], &self.at[b as usize])) < SHORT_FT {
                    join(&mut uf, a, b);
                }
            }
        }
        let mut faces: Vec<Flat> = Vec::with_capacity(self.faces.len());
        for f in &self.faces {
            let mut ring: Vec<u32> = f.ring.iter().map(|i| find(&mut uf, *i)).collect();
            ring.dedup();
            while ring.len() > 1 && ring.first() == ring.last() {
                ring.pop();
            }
            if ring.len() >= 3 {
                faces.push(Flat { ring, n: f.n, of: f.of });
            }
        }
        // The flat areas: one number, joined edge to edge.
        let mut by: HashMap<Edge, u32> = HashMap::new();
        for (i, f) in faces.iter().enumerate() {
            edges(&f.ring).for_each(|e| _ = by.insert(e, i as u32));
        }
        let mut uf: Vec<u32> = (0..faces.len() as u32).collect();
        for (i, f) in faces.iter().enumerate() {
            for e in edges(&f.ring) {
                if let Some(j) = by.get(&(e.1, e.0)).filter(|j| faces[**j as usize].of == f.of) {
                    join(&mut uf, i as u32, *j);
                }
            }
        }
        let area: Vec<u32> = (0..faces.len() as u32).map(|i| find(&mut uf, i)).collect();
        let mut rims: Vec<(u32, Vec<Edge>)> = vec![];
        let mut place: HashMap<u32, usize> = HashMap::new();
        // How each corner is passed: straight by every area that has it on its border, or not.
        let mut keep = vec![false; self.at.len()];
        for (i, f) in faces.iter().enumerate() {
            let k = *place.entry(area[i]).or_insert_with(|| {
                rims.push((area[i], vec![]));
                rims.len() - 1
            });
            let border = |e: &Edge| by.get(&(e.1, e.0)).is_none_or(|j| area[*j as usize] != area[i]);
            rims[k].1.extend(edges(&f.ring).filter(border));
        }
        let mut rings: Vec<Vec<Vec<u32>>> = vec![];
        for (a, rim) in &rims {
            let l = loops_of(&self.at, rim, &faces[*a as usize].n);
            for ring in &l {
                for i in 0..ring.len() {
                    let [p, q, r] = [ring[(i + ring.len() - 1) % ring.len()], ring[i], ring[(i + 1) % ring.len()]].map(|v| &self.at[v as usize]);
                    if !straight(p, q, r) {
                        keep[ring[i] as usize] = true;
                    }
                }
            }
            rings.push(l);
        }
        let mut out = Solid { at: self.at.clone(), faces: vec![], next: self.next };
        for ((a, _), l) in rims.iter().zip(rings) {
            let f = &faces[*a as usize];
            let l: Vec<Vec<u32>> = l.into_iter().map(|r| r.into_iter().filter(|v| keep[*v as usize]).collect::<Vec<u32>>()).filter(|r| r.len() >= 3).collect();
            out.faces.extend(paired(&self.at, fill(&self.at, &l, &f.n, f.of)?, &f.n));
        }
        Ok(out)
    }

    /// The solid's pieces that share no corner, in the order of their first faces.
    pub fn separate(&self) -> Vec<Solid> {
        let mut uf: Vec<u32> = (0..self.at.len() as u32).collect();
        for f in &self.faces {
            f.ring.iter().for_each(|i| join(&mut uf, f.ring[0], *i));
        }
        let mut out: Vec<Solid> = vec![];
        let mut place: HashMap<u32, usize> = HashMap::new();
        for f in &self.faces {
            let root = find(&mut uf, f.ring[0]);
            let k = *place.entry(root).or_insert_with(|| {
                out.push(Solid { at: self.at.clone(), faces: vec![], next: self.next });
                out.len() - 1
            });
            out[k].faces.push(f.clone());
        }
        out
    }

    /// A place `out` feet out from the middle of one of its faces' largest triangles.
    pub fn middle_of(&self, f: &Flat, out: f64) -> Vec3 {
        let at = |k: usize| &self.at[f.ring[k] as usize];
        let size = |k: usize| length(&cross(&sub(at(k), at(0)), &sub(at(k + 1), at(0))));
        let k = (2..f.ring.len() - 1).fold(1, |b, k| if size(k) > size(b) { k } else { b });
        let c = std::array::from_fn(|x| (at(0)[x] + at(k)[x] + at(k + 1)[x]) / 3.0);
        add_scaled(&c, &f.n, out)
    }

    /// Whether a point is inside, by the solid angle of the faces round it: over half is in.
    pub fn holds(&self, p: &Vec3) -> bool {
        let mut s = 0.0;
        for f in &self.faces {
            let q: Vec<Vec3> = f.ring.iter().map(|i| sub(&self.at[*i as usize], p)).collect();
            for k in 1..q.len() - 1 {
                let (a, b, c) = (&q[0], &q[k], &q[k + 1]);
                let (la, lb, lc) = (length(a), length(b), length(c));
                let den = la * lb * lc + dot(a, b) * lc + dot(a, c) * lb + dot(b, c) * la;
                s += 2.0 * crate::js::jsmath::atan2(dot(a, &cross(b, c)), den);
            }
        }
        s.abs() > 2.0 * std::f64::consts::PI
    }

    /// The faces of a part. The solid is tidied first.
    pub fn mesh(&self, what: &str) -> Result<Arc<Mesh>, SohError> {
        let t = self.tidy()?;
        let polys: Vec<Vec<Vec3>> = t.faces.iter().map(|f| f.ring.iter().map(|i| t.at[*i as usize]).collect()).collect();
        faces_from_polygons(&polys, Some(what))
    }
}

/// Whether `q` lies on the way from `p` to `r`.
fn straight(p: &Vec3, q: &Vec3, r: &Vec3) -> bool {
    let (d, e) = (sub(r, p), sub(q, p));
    let l = length(&d);
    if l < 1e-9 {
        return false;
    }
    let t = dot(&d, &e) / (l * l);
    t > 0.0 && t < 1.0 && length(&add_scaled(&e, &d, -t)) < STRAIGHT_FT
}

/// Closed loops along some edges, their area on the left seen against `n`. Where loops touch at a corner each is kept to itself.
pub(super) fn loops_of(at: &[Vec3], rim: &[Edge], n: &Vec3) -> Vec<Vec<u32>> {
    let mut from: HashMap<u32, Vec<usize>> = HashMap::new();
    for (i, e) in rim.iter().enumerate() {
        from.entry(e.0).or_default().push(i);
    }
    let mut done = vec![false; rim.len()];
    let mut out = vec![];
    for s in 0..rim.len() {
        let (mut ring, mut e) = (vec![], s);
        while !done[e] {
            done[e] = true;
            let (a, b) = rim[e];
            ring.push(a);
            let next: Vec<usize> = from.get(&b).into_iter().flatten().copied().filter(|i| !done[*i]).collect();
            let Some(first) = next.first() else { break };
            e = *first;
            if next.len() > 1 {
                let way = sub(&at[b as usize], &at[a as usize]);
                let turn = |i: &usize| {
                    let on = sub(&at[rim[*i].1 as usize], &at[b as usize]);
                    crate::js::jsmath::atan2(dot(&cross(&way, &on), n), dot(&way, &on))
                };
                e = next.iter().copied().max_by(|x, y| turn(x).total_cmp(&turn(y))).unwrap_or(e);
            }
        }
        if ring.len() >= 3 {
            out.push(ring);
        }
    }
    out
}

/// The area inside some loops as faces that bulge at every corner.
pub(super) fn fill(at: &[Vec3], loops: &[Vec<u32>], n: &Vec3, of: u32) -> Result<Vec<Flat>, SohError> {
    let [x, y] = plane_axes(n);
    let flat = |i: &u32| -> Vec2 { [dot(&at[*i as usize], &x), dot(&at[*i as usize], &y)] };
    if let [ring] = loops {
        let p: Vec<Vec2> = ring.iter().map(flat).collect();
        let bulges = (0..p.len()).all(|i| {
            let (a, b, c) = (&p[i], &p[(i + 1) % p.len()], &p[(i + 2) % p.len()]);
            (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0]) >= -1e-9
        });
        // One turn in all: a star bulges at each corner too.
        if bulges && area_twice(&p) > 0.0 && p.len() <= 12 {
            return Ok(vec![Flat { ring: ring.clone(), n: *n, of }]);
        }
    }
    let mut ids: Vec<u32> = vec![];
    let mut place: HashMap<u32, u32> = HashMap::new();
    let mut segments = vec![];
    for ring in loops {
        let k: Vec<u32> = ring
            .iter()
            .map(|i| {
                *place.entry(*i).or_insert_with(|| {
                    ids.push(*i);
                    ids.len() as u32 - 1
                })
            })
            .collect();
        segments.extend(edges(&k).map(|(a, b)| [a, b]));
    }
    if ids.len() < 3 {
        return Ok(vec![]);
    }
    let points: Vec<Vec2> = ids.iter().map(flat).collect();
    let t = triangulate(&points, &segments, "the walkable space")?;
    let mut out = vec![];
    for t in t.tris {
        let c = t.map(|i| points[i as usize]);
        let mid = [(c[0][0] + c[1][0] + c[2][0]) / 3.0, (c[0][1] + c[1][1] + c[2][1]) / 3.0];
        let longest = (0..3).map(|k| crate::js::jsmath::hypot2(c[k][0] - c[(k + 1) % 3][0], c[k][1] - c[(k + 1) % 3][1])).fold(0.0, f64::max);
        if area_twice(&c) > THIN_FT * longest && inside(&mid, &points, &segments) {
            out.push(Flat { ring: t.map(|i| ids[i as usize]).to_vec(), n: *n, of });
        }
    }
    Ok(out)
}

/// Whether a place is inside the loops some segments make, by how often a line from it crosses them.
pub(super) fn inside(p: &Vec2, points: &[Vec2], segments: &[[u32; 2]]) -> bool {
    let mut k = false;
    for [a, b] in segments {
        let (a, b) = (&points[*a as usize], &points[*b as usize]);
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0] {
            k = !k;
        }
    }
    k
}

/// How thick a triangle is: its height over its longest side.
fn thick(at: &[Vec3], t: [u32; 3]) -> f64 {
    let [a, b, c] = t.map(|i| &at[i as usize]);
    let longest = [(a, b), (b, c), (c, a)].map(|(p, q)| length(&sub(q, p))).into_iter().fold(0.0, f64::max);
    if longest > 0.0 { length(&cross(&sub(b, a), &sub(c, a))) / longest } else { 0.0 }
}

/// A ring that turns inward nowhere cut into triangles, the thinnest of which is as thick as it can be.
fn thickest(at: &[Vec3], ring: &[u32]) -> Vec<[u32; 3]> {
    let n = ring.len();
    // How thick the thinnest is of what lies between two corners, and the corner that its triangle on the line between them has.
    let mut best = vec![vec![(f64::INFINITY, 0_usize); n]; n];
    for wide in 2..n {
        for i in 0..n - wide {
            let j = i + wide;
            let of = |k: usize| (thick(at, [ring[i], ring[k], ring[j]]).min(best[i][k].0).min(best[k][j].0), k);
            best[i][j] = (i + 2..j).map(of).fold(of(i + 1), |a, b| if b.0 > a.0 { b } else { a });
        }
    }
    let (mut out, mut open) = (vec![], vec![(0, n - 1)]);
    while let Some((i, j)) = open.pop() {
        if j - i > 1 {
            let k = best[i][j].1;
            out.push([ring[i], ring[k], ring[j]]);
            open.extend([(i, k), (k, j)]);
        }
    }
    out
}

/// Faces of one flat area with three and four corners: longer ones cut, triangles joined two by two where they make a good quad.
///
/// Where three corners of an area lie in one line no triangle may have all three: the solids' cut takes nothing out of a solid with a face as thin as that, wherever the two meet. By the rule of whoever
/// makes the faces (build/shapes.rs) three such corners pass for a face by a rounding.
fn paired(at: &[Vec3], faces: Vec<Flat>, n: &Vec3) -> Vec<Flat> {
    /// A triangle this thick is taken as it comes.
    const THICK_FT: f64 = 1e-3;
    let mut tris: Vec<Flat> = vec![];
    let mut out: Vec<Flat> = vec![];
    for f in faces {
        let k = f.ring.len();
        // Fans from one corner.
        let fan = |s: usize| (1..k - 1).map(|j| [s, s + j, s + j + 1].map(|i| f.ring[i % k])).collect::<Vec<_>>();
        let good = |l: &Vec<[u32; 3]>| l.iter().all(|t| thick(at, *t) >= THICK_FT);
        let first = Some(fan(0)).filter(good);
        if k == 4 && first.is_some() && is_good_quad(&[0, 1, 2, 3].map(|i| at[f.ring[i] as usize]), n) {
            out.push(f);
            continue;
        }
        let cut = first.or_else(|| (1..k).map(fan).find(good)).unwrap_or_else(|| thickest(at, &f.ring));
        for ring in cut {
            let [a, b, c] = ring.map(|i| &at[i as usize]);
            if !collapsed(a, b, c) {
                tris.push(Flat { ring: ring.to_vec(), ..f });
            }
        }
    }
    let mut by: HashMap<Edge, usize> = HashMap::new();
    for (i, f) in tris.iter().enumerate() {
        edges(&f.ring).for_each(|e| _ = by.insert(e, i));
    }
    let mut done = vec![false; tris.len()];
    for i in 0..tris.len() {
        if done[i] {
            continue;
        }
        done[i] = true;
        let r = &tris[i].ring;
        let mut best: Option<(f64, usize, Vec<u32>)> = None;
        for k in 0..3 {
            let (a, b, c) = (r[k], r[(k + 1) % 3], r[(k + 2) % 3]);
            let Some(&j) = by.get(&(b, a)).filter(|j| !done[**j]) else { continue };
            let Some(&d) = tris[j].ring.iter().find(|v| **v != a && **v != b) else { continue };
            let q = vec![a, d, b, c];
            let long = length(&sub(&at[a as usize], &at[b as usize]));
            if is_good_quad(&[a, d, b, c].map(|v| at[v as usize]), n) && best.as_ref().is_none_or(|x| long > x.0) {
                best = Some((long, j, q));
            }
        }
        match best {
            Some((_, j, ring)) => {
                done[j] = true;
                out.push(Flat { ring, ..tris[i] });
            }
            None => out.push(tris[i].clone()),
        }
    }
    out
}
