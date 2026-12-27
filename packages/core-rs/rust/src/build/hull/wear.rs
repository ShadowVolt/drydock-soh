// SPDX-License-Identifier: MIT
//! What old triangles wear, read by their places for new ones: paint and texture a triangle, and a place in the picture, an effect and a glow a corner.
//!
//! **Each new triangle reads from the old one under its own middle,** and never one triangle for a whole face: the two halves of a four-sided face may each have a place
//! of their own in the picture, or a paint of their own. A corner off that old triangle is read from the one it lies on where the picture runs on to that without a
//! break. Else the picture goes on from the first as it lies there. A mirror line is a break too, as down the middle of a hull whose sides are alike: read on both
//! sides of it, a face over the line would have one place in the picture at both its ends.
//!
//! **A break stays where it was or goes:** two triangles of one new face read from two sides of it only where the edge between them lies on it (`settled`). Else they go
//! by one of the two, as a new face over a mirror line does, or the break would run along a diagonal where there never was one.

use super::kernel::{closest_on_tri, corner_of, Corner, Tri};
use super::recut::{same_picture, Union};
use crate::geometry::normals::Welder;
use crate::mesh::{Mesh, MeshBuilder};
use crate::vec3::{add, distance, scale, Vec3};
use std::cell::OnceCell;
use std::collections::HashMap;

/// A place no further from a triangle than this is on it.
const ON_FT: f64 = 1e-4;
/// Two triangles are as near to a place where they differ by no more than this.
const AS_NEAR_FT: f64 = 1e-9;
/// A triangle that covers no more of a picture than this, twice, shows none of it.
const NO_PICTURE: f64 = 1e-12;

/// Some triangles of a mesh, all with an area, to be read from. They are named by their places in the list.
pub(crate) struct Wear<'a> {
    m: &'a Mesh,
    tris: Vec<u32>,
    at: Vec<Tri>,
    /// For each, the piece it is of: the picture runs on over the edges inside of one, and is the same way round on both sides.
    pieces: OnceCell<Vec<u32>>,
}

pub(crate) fn middle(of: &[Vec3]) -> Vec3 {
    scale(&of.iter().fold([0.0; 3], |s, p| add(&s, p)), 1.0 / of.len() as f64)
}

/// The stored face that a triangle of a mesh is of.
pub(crate) fn face_of(m: &Mesh, tri: u32) -> u32 {
    m.shape.topo.start.partition_point(|s| *s <= tri) as u32 - 1
}

impl<'a> Wear<'a> {
    pub fn of(m: &'a Mesh, tris: Vec<u32>) -> Wear<'a> {
        let at = tris.iter().map(|t| m.shape.pos.view().tri(*t).map(|p| *p)).collect();
        Wear { m, tris, at, pieces: OnceCell::new() }
    }

    /// The mesh's number of one of them.
    pub fn tri(&self, i: usize) -> u32 {
        self.tris[i]
    }

    pub fn at(&self, i: usize) -> &Tri {
        &self.at[i]
    }

    pub fn corners(&self, i: usize) -> [Corner; 3] {
        [0, 1, 2].map(|k| corner_of(self.m, self.tris[i] * 3 + k))
    }

    pub fn attr(&self, i: usize) -> &'a [u8] {
        self.m.attr(face_of(self.m, self.tris[i]))
    }

    fn off(&self, i: usize, p: &Vec3) -> f64 {
        distance(p, &closest_on_tri(p, &self.at[i]))
    }

    /// The one nearest to a place; the triangle `first` of the mesh where no other is nearer.
    pub fn under(&self, p: &Vec3, first: Option<u32>) -> Option<usize> {
        let mut best: Option<(f64, usize)> = None;
        for i in 0..self.tris.len() {
            let off = self.off(i, p);
            if best.is_none_or(|(b, _)| off < b - AS_NEAR_FT || (off <= b + AS_NEAR_FT && Some(self.tris[i]) == first)) {
                best = Some((off, i));
            }
        }
        best.map(|x| x.1)
    }

    /// `each`: which of them each triangle of a new face reads from by itself, its corners in the places `was`. What they read from in the end: two beside each other go
    /// by one where the picture breaks off between what they read from, but not along the edge between them. Paint is each one's own.
    pub fn settled(&self, was: &[Vec3], mut each: Vec<usize>) -> Vec<usize> {
        if each.iter().all(|i| *i == each[0]) {
            return each;
        }
        let piece = self.pieces();
        let on = |i: usize, p: &Vec3| (0..self.tris.len()).any(|k| piece[k] == piece[i] && self.off(k, p) <= ON_FT);
        let mut places = Welder::new();
        let ids: Vec<u32> = was.iter().map(|p| places.id(p)).collect();
        let mut by_edge: HashMap<[u32; 2], (usize, usize)> = HashMap::new();
        let mut up = Union::new(each.len());
        for c in 0..3 * each.len() {
            let (t, d) = (c / 3, if c % 3 == 2 { c - 2 } else { c + 1 });
            let Some((s, _)) = by_edge.insert([ids[c].min(ids[d]), ids[c].max(ids[d])], (t, c)) else { continue };
            let (i, j) = (each[s], each[t]);
            if piece[i] != piece[j] && self.attr(i) == self.attr(j) && ![was[c], middle(&[was[c], was[d]]), was[d]].iter().all(|p| on(i, p) && on(j, p)) {
                up.join(s as u32, t as u32);
            }
        }
        let (group, many) = up.numbers();
        if many < each.len() {
            for g in 0..many as u32 {
                let of: Vec<usize> = (0..each.len()).filter(|t| group[*t] == g).collect();
                let mid = middle(&of.iter().flat_map(|t| &was[3 * t..3 * t + 3]).copied().collect::<Vec<_>>());
                // The one nearest to the middle of them all, the first in the list of two as near.
                let mut from: Vec<usize> = of.iter().map(|t| each[*t]).collect();
                from.sort_unstable();
                let one = from.into_iter().reduce(|a, b| if self.off(b, &mid) < self.off(a, &mid) - AS_NEAR_FT { b } else { a });
                if let Some(one) = one {
                    of.into_iter().for_each(|t| each[t] = one);
                }
            }
        }
        each
    }

    /// Which of them a corner at `p` is read from, in a new triangle that reads from `i`. `uv`: the place in the picture that one of them has at `p`.
    pub fn reader(&self, i: usize, p: &Vec3, uv: impl Fn(usize) -> [f64; 2]) -> usize {
        let own = self.off(i, p);
        if own <= ON_FT {
            return i;
        }
        let piece = self.pieces();
        let beside: Vec<(f64, usize)> = (0..self.tris.len()).filter(|k| piece[*k] == piece[i]).map(|k| (self.off(k, p), k)).collect();
        let least = beside.iter().fold(own, |a, b| a.min(b.0));
        if own <= least + ON_FT {
            return i;
        }
        // Where a picture ends that goes all the way round, both of its ends are at `p`: the one that `i` runs on to.
        let from = uv(i);
        let apart = |k: usize| {
            let [u, v] = uv(k);
            (u - from[0]).abs() + (v - from[1]).abs()
        };
        let near = beside.into_iter().filter(|x| x.0 <= least + ON_FT).map(|x| (apart(x.1), x.1));
        near.min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1))).map_or(i, |x| x.1)
    }

    /// Whether a border of paint or a break in the picture runs between two of them.
    pub fn is_parted(&self) -> bool {
        self.pieces().iter().any(|p| *p != 0) || (1..self.tris.len()).any(|i| self.attr(i) != self.attr(0))
    }

    fn pieces(&self) -> &[u32] {
        self.pieces.get_or_init(|| {
            let mut places = Welder::new();
            let ids: Vec<[u32; 3]> = self.at.iter().map(|t| [0, 1, 2].map(|k| places.id(&t[k]))).collect();
            let mut by_side: HashMap<[u32; 2], (usize, usize)> = HashMap::new();
            for (i, t) in ids.iter().enumerate() {
                by_side.extend((0..3).map(|k| ([t[k], t[(k + 1) % 3]], (i, k))));
            }
            let corner = |i: usize, k: usize| corner_of(self.m, self.tris[i] * 3 + (k % 3) as u32);
            // Which way round the picture lies: 0 where all of a triangle shows a line or a point of it.
            let round = |i: usize| {
                let [a, b, c] = [0, 1, 2].map(|k| self.m.uv.at(self.tris[i] * 3 + k));
                let twice = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
                if twice.abs() <= NO_PICTURE { 0 } else if twice > 0.0 { 1 } else { -1 }
            };
            let round: Vec<i8> = (0..ids.len()).map(round).collect();
            let mut up = Union::new(ids.len());
            for (i, t) in ids.iter().enumerate() {
                for k in 0..3 {
                    let Some((j, l)) = by_side.get(&[t[(k + 1) % 3], t[k]]).copied().filter(|x| i < x.0) else { continue };
                    if round[i] == round[j] && same_picture(&corner(i, k), &corner(j, l + 1)) && same_picture(&corner(i, k + 1), &corner(j, l)) {
                        up.join(i as u32, j as u32);
                    }
                }
            }
            up.numbers().0
        })
    }
}

/// Puts face `f` of `new` into a mesh that is being made, each of its triangles in the paint of a triangle of `old`: as it is stored where they all wear one, else each
/// triangle by itself. `corner`: what each of its corners is, by its place among them.
pub(crate) fn put_dressed(out: &mut MeshBuilder, new: &Mesh, f: u32, old: &Mesh, from: &[u32], corner: impl Fn(usize) -> Corner) {
    let attr = |k: usize| old.attr(face_of(old, from[k]));
    let one = (1..from.len()).all(|k| attr(k) == attr(0));
    let first = out.faces();
    for k in 0..from.len() {
        for c in [0, 1, 2].map(|j| corner(3 * k + j)) {
            out.corner(c.pos, c.normal, c.uv, &c.extra);
        }
        if !one {
            out.face(1, attr(k), &[], None);
        }
    }
    if one {
        out.face(new.kind(f), if from.is_empty() { new.attr(f) } else { attr(0) }, new.face_edges(f), None);
    }
    out.pieces_in(first..out.faces(), new, f);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::hull::rings::weights;
    use crate::build::hull::kernel::bary_corner;

    /// Triangles in the plane z = 0, each its corners as [x, y, u, v].
    fn flat(tris: &[[[f64; 4]; 3]]) -> std::sync::Arc<Mesh> {
        let mut b = MeshBuilder::new(tris.len(), tris.len());
        for t in tris {
            t.iter().for_each(|[x, y, u, v]| b.corner([*x, *y, 0.0], [0.0, 0.0, 1.0], [*u, *v], &[0]));
            b.face(1, &[0], &[], None);
        }
        b.finish(None)
    }

    #[test]
    fn a_corner_is_read_over_an_even_edge_and_not_over_a_break() {
        let uv = |w: &Wear, i: usize, p: &Vec3| {
            let at = |k: usize| bary_corner(&w.corners(k), &weights(w.at(k), p)).uv;
            at(w.reader(i, p, at))
        };
        let [a, b, c, d] = [[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0]];
        let with = |p: [f64; 2], uv: [f64; 2]| [p[0], p[1], uv[0], uv[1]];
        // One picture, uneven over the edge from a to c: d has its own place in it.
        let whole = flat(&[[with(a, a), with(b, b), with(c, c)], [with(c, c), with(d, [1.0, 0.25]), with(a, a)]]);
        let w = Wear::of(&whole, vec![0, 1]);
        assert!(!w.is_parted());
        assert_eq!(uv(&w, 0, &[1.0, 0.0, 0.0]), [1.0, 0.25]);
        // The second half has a place of its own: the first one's picture goes on.
        let parted = flat(&[[with(a, a), with(b, b), with(c, c)], [with(c, [5.0, 5.0]), with(d, [5.0, 4.0]), with(a, [4.0, 4.0])]]);
        let w = Wear::of(&parted, vec![0, 1]);
        assert!(w.is_parted());
        assert_eq!((uv(&w, 0, &[1.0, 0.0, 0.0]), uv(&w, 1, &[1.0, 0.0, 0.0])), ([1.0, 0.0], [5.0, 4.0]));
        // Out to the diagonal and back again: a face over both goes on as the first one lies.
        let mirrored = flat(&[[with(a, a), with(b, b), with(c, c)], [with(c, c), with(d, b), with(a, a)]]);
        let m = Wear::of(&mirrored, vec![0, 1]);
        assert!(m.is_parted());
        assert_eq!((uv(&m, 0, &[1.0, 0.0, 0.0]), uv(&m, 1, &[1.0, 0.0, 0.0])), ([1.0, 0.0], [0.0, 1.0]));
        // Of a new face's two triangles each keeps its side where the line is between them. Parted the other way they go by one.
        let at = |p: [f64; 2]| [p[0], p[1], 0.0];
        assert_eq!(m.settled(&[a, b, c, c, d, a].map(at), vec![0, 1]), [0, 1]);
        assert_eq!(m.settled(&[a, b, d, d, b, c].map(at), vec![0, 1]), [0, 0]);
        assert_eq!((w.under(&[0.5, 0.5, 0.0], Some(1)), w.under(&[0.5, 0.5, 0.0], None), w.under(&[0.9, 0.1, 0.0], Some(0))), (Some(1), Some(0), Some(1)));
    }
}
