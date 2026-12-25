// SPDX-License-Identifier: MIT
//! Which faces that show a sheet are one island: those joined on the ship and on the picture, where it runs on over the edge between
//! them. The guess tells a strip from pieces by them (propose.rs), and trimUse names the layings of a piece (trim_use.rs).

use super::bands::Shown;
use crate::build::hull::recut::Union;
use crate::model::index::QuickMap;
use crate::vec3::{Vec2, Vec3};

/// Points this near on the ship, each way, are one.
const SAME_FT: f64 = 1.0 / 256.0;
/// Places this near on the picture, each way, are one.
const SAME_PX: f64 = 0.5;
/// The side of the cells that points are looked up by. Much larger than SAME_FT, so nearly every point is looked for in one cell.
const CELL_FT: f64 = 1.0 / 16.0;

/// An edge of a face's outline: its ends by the points they are, on the ship in feet and on the picture as UVs.
pub(super) struct Edge {
    /// The face, by its place in the list.
    pub face: usize,
    pub points: [u32; 2],
    pub at: [Vec3; 2],
    pub uv: [Vec2; 2],
}

impl Edge {
    /// Its two points, the lesser first: the same for every face that has it.
    pub fn key(&self) -> (u32, u32) {
        let [a, b] = self.points;
        (a.min(b), a.max(b))
    }

    /// Whether the picture, of `size` px, runs on over it into the face that has `o`, the same edge.
    pub fn runs_on(&self, o: &Edge, size: Vec2) -> bool {
        let uv = if self.points[0] == o.points[0] { o.uv } else { [o.uv[1], o.uv[0]] };
        self.uv.iter().zip(uv).all(|(a, b)| (0..2).all(|k| (a[k] - b[k]).abs() * size[k] <= SAME_PX))
    }
}

/// Points of the ship by number, those nearer to each other than SAME_FT as one.
#[derive(Default)]
struct Points {
    at: Vec<Vec3>,
    /// The point last put in each cell, and for each point the one put in its cell before it, NONE for the first.
    cells: QuickMap<(i64, i64, i64), u32>,
    before: Vec<u32>,
}
const NONE: u32 = u32::MAX;

impl Points {
    fn number(&mut self, p: &Vec3) -> u32 {
        let cell = |x: f64| (x / CELL_FT).floor() as i64;
        let (lo, hi) = (p.map(|x| cell(x - SAME_FT)), p.map(|x| cell(x + SAME_FT)));
        for x in lo[0]..=hi[0] {
            for y in lo[1]..=hi[1] {
                for z in lo[2]..=hi[2] {
                    let mut i = self.cells.get(&(x, y, z)).copied().unwrap_or(NONE);
                    while i != NONE {
                        if (0..3).all(|k| (self.at[i as usize][k] - p[k]).abs() <= SAME_FT) {
                            return i;
                        }
                        i = self.before[i as usize];
                    }
                }
            }
        }
        let i = self.at.len() as u32;
        let [x, y, z] = p.map(cell);
        self.at.push(*p);
        self.before.push(self.cells.insert((x, y, z), i).unwrap_or(NONE));
        i
    }
}

/// The outline of each face, face after face: the edges of its triangles that no other triangle of it has.
pub(super) fn outlines(faces: &[Shown]) -> Vec<Edge> {
    let mut points = Points::default();
    let mut out: Vec<Edge> = Vec::with_capacity(faces.len() * 4);
    let (mut all, mut by): (Vec<Edge>, Vec<((u32, u32), usize)>) = (vec![], vec![]);
    let mut lone = vec![];
    for (face, f) in faces.iter().enumerate() {
        let pos = f.mesh.shape.pos.view();
        for (n, uvs) in f.stored.iter().zip(&f.uvs) {
            for (at, uv) in pos.tris_of(f.mesh.tris(*n)).zip(uvs.as_chunks::<3>().0) {
                let p = at.map(|p| points.number(p));
                let edge = |k: usize| {
                    let n = (k + 1) % 3;
                    Edge { face, points: [p[k], p[n]], at: [*at[k], *at[n]], uv: [uv[k], uv[n]] }
                };
                all.extend((0..3).map(edge).filter(|e| e.points[0] != e.points[1]));
            }
        }
        by.clear();
        by.extend(all.iter().enumerate().map(|(i, e)| (e.key(), i)));
        by.sort_unstable();
        lone.clear();
        lone.resize(all.len(), false);
        by.chunk_by(|a, b| a.0 == b.0).filter(|l| l.len() == 1).for_each(|l| lone[l[0].1] = true);
        out.extend(all.drain(..).zip(&lone).filter(|x| *x.1).map(|x| x.0));
    }
    out
}

/// The edges that lie on one another, for the faces that may join: those of parts without states, and those of a part in one state.
pub(super) struct Meetings {
    /// For each edge the next one there, round and back to it.
    next: Vec<u32>,
}

impl Meetings {
    /// The other edges where edge `e` is.
    pub fn others(&self, e: usize) -> impl Iterator<Item = usize> + '_ {
        let after = |i: usize| self.next[i] as usize;
        std::iter::successors(Some(after(e)), move |i| Some(after(*i))).take_while(move |i| *i != e)
    }
}

pub(super) fn meetings(faces: &[Shown], edges: &[Edge]) -> Meetings {
    // By the part and its state, 0 for a part without, and the two points.
    let mut first: QuickMap<(u64, u64), u32> = QuickMap::with_capacity_and_hasher(edges.len(), Default::default());
    let mut next: Vec<u32> = (0..edges.len() as u32).collect();
    for (i, e) in edges.iter().enumerate() {
        let f = &faces[e.face];
        let ((a, b), of) = (e.key(), f.state.map_or(0, |s| (u64::from(f.part.0) << 8 | u64::from(s.0)) + 1));
        let head = *first.entry((of, u64::from(a) << 32 | u64::from(b))).or_insert(i as u32) as usize;
        next.swap(head, i);
    }
    Meetings { next }
}

/// face_islands, for who has the outlines already.
pub(super) fn islands_by(n: usize, edges: &[Edge], met: &Meetings, size: Vec2) -> Vec<usize> {
    let mut up = Union::new(n);
    for (i, a) in edges.iter().enumerate() {
        for b in met.others(i).filter(|j| *j > i).map(|j| &edges[j]) {
            if a.face != b.face && a.runs_on(b, size) {
                up.join(a.face as u32, b.face as u32);
            }
        }
    }
    up.numbers().0.into_iter().map(|x| x as usize).collect()
}

/// A number a face of `faces`: the same number is the same island, counted from 0 in the order met. `size` is the picture's, in px.
///
/// Two faces join where they share an edge: both ends equal to 1/256 ft on the ship and to half a px on the picture. A face of a part with
/// states joins faces of the same part and state alone.
pub(super) fn face_islands(faces: &[Shown], size: Vec2) -> Vec<usize> {
    let edges = outlines(faces);
    islands_by(faces.len(), &edges, &meetings(faces, &edges), size)
}

#[cfg(test)]
mod tests {
    use super::super::bands::shown_on;
    use super::super::testing::{door, quads, ship};
    use super::*;
    use crate::format::part_types::MESH;

    /// Two walls edge to edge, of two parts, on whose edge the picture runs on, and a third beside them where it starts anew.
    #[test]
    fn faces_that_meet_on_the_ship_and_on_the_picture_are_one_island() {
        let wall = |id, x: f64, u: f64| quads(id, MESH, "", &[([[x, 0.0, 0.0], [x + 4.0, 0.0, 0.0], [x + 4.0, 0.0, 4.0], [x, 0.0, 4.0]], [[u, 0.0], [u + 1.0, 0.0], [u + 1.0, 1.0], [u, 1.0]])]);
        let (d, _, _) = ship(vec![wall(1, 0.0, 0.0), wall(2, 4.0, 1.0), wall(3, 8.0, 0.0)], [64.0, 64.0]);
        let i = face_islands(&shown_on(&d, 0, "test").unwrap(), [64.0, 64.0]);
        assert!(i[0] == i[1] && i[1] != i[2]);
    }

    /// A door's panel in one place in two states, and a wall that goes on from both: neither state joins the other, nor the wall.
    #[test]
    fn a_state_joins_itself_alone() {
        let quad = |x: f64, u: f64| ([[x, 0.0, 0.0], [x + 4.0, 0.0, 0.0], [x + 4.0, 0.0, 4.0], [x, 0.0, 4.0]], [[u, 0.0], [u + 1.0, 0.0], [u + 1.0, 1.0], [u, 1.0]]);
        let (d, _, _) = ship(vec![door(1, "", 0, &[0, 10], &[quad(0.0, 0.0), quad(4.0, 1.0)]), quads(2, MESH, "", &[quad(8.0, 2.0)])], [64.0, 64.0]);
        assert_eq!(face_islands(&shown_on(&d, 0, "test").unwrap(), [64.0, 64.0]), [0, 0, 1, 1, 2]);
    }

    /// Half a px and 1/256 ft are near enough, wherever on the ship; a px isn't.
    #[test]
    fn a_hair_off_is_still_one_island() {
        let near = |ft: f64, px: f64| {
            let wall = |id, x: f64, u: f64| quads(id, MESH, "", &[([[x, 0.0, 0.0], [x + 4.0, 0.0, 0.0], [x + 4.0, 0.0, 4.0], [x, 0.0, 4.0]], [[u, 0.0], [u + 1.0, 0.0], [u + 1.0, 1.0], [u, 1.0]])]);
            let (d, _, _) = ship(vec![wall(1, 0.0625, 0.0), wall(2, 4.0625 + ft, 1.0 + px / 64.0)], [64.0, 64.0]);
            let i = face_islands(&shown_on(&d, 0, "test").unwrap(), [64.0, 64.0]);
            i[0] == i[1]
        };
        assert_eq!([near(-0.003, 0.4), near(0.003, -0.4), near(0.0, 1.0), near(0.01, 0.0)], [true, true, false, false]);
    }
}
