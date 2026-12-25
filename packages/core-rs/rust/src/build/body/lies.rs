// SPDX-License-Identifier: MIT
//! Where a place lies on some faces: the triangle of them that is nearest to it. make.rs asks it which area a stored face is of and where a place on the old skin
//! was, cutters.rs which cutter a wall was cut by.

use super::skin::Skin;
use crate::build::hull::kernel::{closest_on_tri, Tri, TriGrid};
use crate::mesh::Mesh;
use crate::vec3::{add, cross, distance, dot, length, scale, sub, unit_div_over, Vec3};

/// This near to some faces a face lies on them, and two surfaces no further apart than this are one.
pub(super) const SAME_FT: f64 = 0.005;

/// Some faces, asked for the nearest of them. Triangles without an area aren't among them.
pub(super) struct Lies {
    tris: Vec<Tri>,
    /// The way each faces, out of the hull.
    normals: Vec<Vec3>,
    /// The mesh's triangle and its stored face.
    from: Vec<[u32; 2]>,
    grid: TriGrid,
    /// The length of the box round them all.
    long: f64,
}

/// The nearest place on them.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct On {
    /// The mesh's triangle.
    pub tri: u32,
    /// Its stored face.
    pub face: u32,
    pub at: Vec3,
    /// How far that is.
    pub off: f64,
    /// The way the triangle faces, out of the hull.
    pub normal: Vec3,
}

/// The way a triangle faces, out of the hull: the game's go round clockwise. None for one without an area.
pub(super) fn out_of([a, b, c]: &Tri) -> Option<Vec3> {
    let n = cross(&sub(c, a), &sub(b, a));
    unit_div_over(&n, length(&n), 1e-12)
}

impl Lies {
    pub fn on(m: &Mesh) -> Lies {
        let (mut tris, mut normals, mut from): (Vec<Tri>, Vec<Vec3>, Vec<[u32; 2]>) = (vec![], vec![], vec![]);
        for f in 0..m.faces() {
            for t in m.tris(f) {
                let tri = m.shape.pos.view().tri(t).map(|p| *p);
                if let Some(n) = out_of(&tri) {
                    tris.push(tri);
                    normals.push(n);
                    from.push([t, f]);
                }
            }
        }
        let long = crate::vec3::box_of(tris.iter().flatten()).map_or(0.0, |b| distance(&b.min, &b.max));
        Lies { grid: TriGrid::new(&tris), tris, normals, from, long }
    }

    /// The nearest place to `p`, no further from it than `up_to`. `facing`: only on triangles that look that way, within 25 degrees. Of several as near the
    /// first.
    pub fn near(&self, p: &Vec3, facing: Option<&Vec3>, up_to: f64) -> Option<On> {
        const COS: f64 = 0.906;
        let most = up_to.min(self.long + self.gap(p));
        let mut reach = (self.long * 1e-3).max(1e-4).min(most);
        loop {
            let mut best: Option<(f64, u32, Vec3)> = None;
            for i in self.grid.near(&p.map(|x| x - reach), &p.map(|x| x + reach)) {
                if facing.is_some_and(|n| dot(n, &self.normals[i as usize]) < COS) {
                    continue;
                }
                let at = closest_on_tri(p, &self.tris[i as usize]);
                let off = distance(p, &at);
                if off <= reach && best.is_none_or(|b| off < b.0) {
                    best = Some((off, i, at));
                }
            }
            if let Some((off, i, at)) = best {
                let [tri, face] = self.from[i as usize];
                return Some(On { tri, face, at, off, normal: self.normals[i as usize] });
            }
            if reach >= most {
                return None;
            }
            reach = (reach * 4.0).min(most);
        }
    }

    /// The nearest place whose triangle looks along `n` or the other way: along `n` first where it lies on one, else, with a larger `reach`, whichever is nearer.
    pub fn near_either(&self, p: &Vec3, n: &Vec3, reach: f64) -> Option<On> {
        let back = scale(n, -1.0);
        let on = self.near(p, Some(n), SAME_FT).or_else(|| self.near(p, Some(&back), SAME_FT));
        if on.is_some() || reach <= SAME_FT {
            return on;
        }
        [n, &back].into_iter().filter_map(|n| self.near(p, Some(n), reach)).min_by(|a, b| a.off.total_cmp(&b.off))
    }

    /// Every triangle no further from `p` than `up_to`, in the mesh's order, each with its nearest place.
    pub fn all_near(&self, p: &Vec3, up_to: f64) -> Vec<On> {
        let one = |i: u32| {
            let at = closest_on_tri(p, &self.tris[i as usize]);
            let (off, [tri, face]) = (distance(p, &at), self.from[i as usize]);
            (off <= up_to).then_some(On { tri, face, at, off, normal: self.normals[i as usize] })
        };
        self.grid.near(&p.map(|x| x - up_to), &p.map(|x| x + up_to)).into_iter().filter_map(one).collect()
    }

    /// How far a place is from the first corner, which with the box's length is as far as any can be.
    fn gap(&self, p: &Vec3) -> f64 {
        self.tris.first().map_or(0.0, |t| distance(p, &t[0]))
    }
}

/// The middle of a stored face's largest triangle and the way that faces: what it is known by. None for a face without an area.
pub(super) fn middle_of(m: &Mesh, face: u32) -> Option<(Vec3, Vec3)> {
    let size = |[a, b, c]: &Tri| length(&cross(&sub(b, a), &sub(c, a)));
    let tris = m.shape.pos.view().tris_of(m.tris(face)).map(|t| t.map(|p| *p));
    let most = tris.max_by(|a, b| size(a).total_cmp(&size(b)))?;
    Some((scale(&add(&add(&most[0], &most[1]), &most[2]), 1.0 / 3.0), out_of(&most)?))
}

/// How much of each corner of a triangle a place in its plane has; of one beside it too. All of the first where it has no area.
pub(super) fn weights([a, b, c]: &Tri, p: &Vec3) -> Vec3 {
    let (e, g, d) = (sub(b, a), sub(c, a), sub(p, a));
    let (ee, eg, gg, de, dg) = (dot(&e, &e), dot(&e, &g), dot(&g, &g), dot(&d, &e), dot(&d, &g));
    let det = ee * gg - eg * eg;
    if det <= 1e-12 * ee * gg {
        return [1.0, 0.0, 0.0];
    }
    let (y, z) = ((gg * de - eg * dg) / det, (ee * dg - eg * de) / det);
    [1.0 - y - z, y, z]
}

/// Which corner of a stored face of three or four corners (`FaceOf::uv`, counterclockwise from outside) each of the mesh's corners of it is: the game's
/// triangles go round clockwise (build/hull/kernel.rs `put_polys`).
pub(super) fn corner_order(kind: u8) -> &'static [usize] {
    if kind == 2 { &[0, 3, 2, 2, 1, 0] } else { &[0, 2, 1] }
}

/// Where a place on a skin is by its area and its two numbers, `on` a place on that skin's faces.
pub(super) fn uv_at(skin: &Skin, on: &On) -> (u32, [f64; 2]) {
    let of = &skin.of[on.face as usize];
    let k = 3 * (on.tri - skin.faces.tris(on.face).start) as usize;
    let order = corner_order(skin.faces.kind(on.face));
    let tri = skin.faces.shape.pos.view().tri(on.tri).map(|p| *p);
    let w = weights(&tri, &on.at);
    let uv = [0, 1, 2].map(|j| of.uv[order[(k + j).min(order.len() - 1)]]);
    (of.area, std::array::from_fn(|i| (0..3).map(|j| w[j] * uv[j][i]).sum()))
}

// ------------------------------------------------------------------ whether two are one surface

/// Whether a face of `m` lies on the faces `own`.
pub(crate) fn faces_meet(own: &Mesh, m: &Mesh) -> bool {
    let on = Lies::on(own);
    (0..m.faces()).any(|f| middle_of(m, f).is_some_and(|(p, n)| on.near(&p, Some(&n), SAME_FT).is_some()))
}

/// Whether two meshes are one surface, the same side out: no place of either is further than SAME_FT off the other. How they are parted into triangles doesn't count, as
/// that hangs on how a cut was made, nor which way a bent side is parted into two, nor the paint, nor the light.
pub(crate) fn one_surface(a: &Mesh, b: &Mesh) -> bool {
    if a.corners_len() == b.corners_len() && a.shape.pos.view().iter().zip(b.shape.pos.view().iter()).all(|(p, q)| p == q) {
        return true;
    }
    let (x, y) = (Lies::on(a), Lies::on(b));
    if x.tris.is_empty() || y.tris.is_empty() {
        return x.tris.is_empty() && y.tris.is_empty();
    }
    // A face that is missing where nothing else has a corner shows in the size of the surface: all its edges off by SAME_FT change it by no more than this.
    let [m, n] = [&x, &y].map(Lies::size);
    (m[0] - n[0]).abs() <= SAME_FT * m[1].max(n[1]) && x.within(&y) && y.within(&x)
}

impl Lies {
    /// The surface, and the length of the triangles' edges.
    fn size(&self) -> [f64; 2] {
        self.tris.iter().fold([0.0; 2], |s, [a, b, c]| [s[0] + length(&cross(&sub(b, a), &sub(c, a))) / 2.0, s[1] + distance(a, b) + distance(b, c) + distance(c, a)])
    }

    /// Whether every corner and the middle of every triangle lies on `o`, the middles facing the same way.
    fn within(&self, o: &Lies) -> bool {
        let mut seen = std::collections::HashSet::new();
        let corners = self.tris.iter().flatten().filter(|p| seen.insert(p.map(|x| (x + 0.0).to_bits())));
        if !corners.into_iter().all(|p| o.near(p, None, SAME_FT).is_some()) {
            return false;
        }
        self.tris.iter().zip(&self.normals).all(|(t, n)| {
            let middle = scale(&add(&add(&t[0], &t[1]), &t[2]), 1.0 / 3.0);
            // A triangle too thin to have a side of its own lies on it with its corners.
            let thin = {
                let long = distance(&t[0], &t[1]).max(distance(&t[1], &t[2])).max(distance(&t[2], &t[0]));
                length(&cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0]))) <= 2.0 * SAME_FT * long
            };
            thin || o.near(&middle, Some(n), SAME_FT).is_some() || o.parts_otherwise(t)
        })
    }

    /// Whether a triangle is half of a bent side that these faces part along its other diagonal: two of them have an edge of it each and one corner more, the same.
    fn parts_otherwise(&self, t: &Tri) -> bool {
        let same = |p: &Vec3, q: &Vec3| distance(p, q) <= SAME_FT;
        let lo: Vec3 = std::array::from_fn(|k| t.iter().map(|p| p[k]).fold(f64::INFINITY, f64::min) - SAME_FT);
        let hi: Vec3 = std::array::from_fn(|k| t.iter().map(|p| p[k]).fold(f64::NEG_INFINITY, f64::max) + SAME_FT);
        // The corner that each has beside an edge of `t`.
        let mut thirds: [Vec<Vec3>; 3] = Default::default();
        for i in self.grid.near(&lo, &hi) {
            let own = &self.tris[i as usize];
            // The same side out.
            if out_of(t).is_some_and(|n| dot(&n, &self.normals[i as usize]) <= 0.0) {
                continue;
            }
            for (k, l) in thirds.iter_mut().enumerate() {
                let has = |p: &Vec3| own.iter().any(|q| same(p, q));
                if has(&t[k]) && has(&t[(k + 1) % 3]) {
                    l.extend(own.iter().filter(|q| !same(q, &t[k]) && !same(q, &t[(k + 1) % 3]) && !same(q, &t[(k + 2) % 3])));
                }
            }
        }
        (0..3).any(|k| thirds[k].iter().any(|p| thirds[(k + 1) % 3].iter().any(|q| same(p, q))))
    }
}
