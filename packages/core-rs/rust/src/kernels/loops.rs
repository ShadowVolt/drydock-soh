// SPDX-License-Identifier: MIT
//! Boundary loops of a labeling of the faces (each face's own label, or its region's). Each edge is two half-edges;
//! a half-edge's face is the one on its left. A label's boundary is every half-edge with that label on its left and
//! another on its right; from each, the walk turns at its head to the first boundary half-edge clockwise from the way
//! back, which keeps the label on the left (the usual rule for faces of a plane graph). A walk that passes a corner
//! twice (a hole touching the outline, or a bay closed at one corner) is cut there into simple loops. Counterclockwise
//! loops are outlines, clockwise loops holes; each label has exactly one outline, as its faces are joined by edges.

use crate::kernels::exact::Pt;
use crate::kernels::faces::Edge;
use alloc::vec;
use alloc::vec::Vec;
use core::cmp::Ordering;

pub const NO_LABEL: u32 = u32::MAX;

/// The corners and the half-edges around each, counterclockwise.
pub struct Graph {
    pub verts: Vec<Pt>,
    /// Half-edge h: edge h / 2, from a to b when h is even. Its origin corner.
    origin: Vec<u32>,
    /// Per corner, its outgoing half-edges counterclockwise: `around[start[v]..start[v + 1]]`.
    start: Vec<u32>,
    around: Vec<u32>,
    /// Each half-edge's place in its origin's list.
    place: Vec<u32>,
}

#[inline]
fn half(dx: i64, dy: i64) -> u8 {
    if dy > 0 || (dy == 0 && dx > 0) {
        0
    } else {
        1
    }
}

/// Orders directions counterclockwise from +x.
fn angle_cmp(d1: (i64, i64), d2: (i64, i64)) -> Ordering {
    let (h1, h2) = (half(d1.0, d1.1), half(d2.0, d2.1));
    if h1 != h2 {
        return h1.cmp(&h2);
    }
    let c = d1.0 as i128 * d2.1 as i128 - d1.1 as i128 * d2.0 as i128;
    0.cmp(&c)
}

impl Graph {
    pub fn new(edges: &[Edge]) -> Graph {
        let mut verts: Vec<Pt> = Vec::with_capacity(edges.len() * 2);
        for e in edges {
            verts.push(e.a);
            verts.push(e.b);
        }
        verts.sort_unstable();
        verts.dedup();
        let id = |p: Pt| verts.binary_search(&p).unwrap() as u32;
        let nh = edges.len() * 2;
        let mut origin = vec![0u32; nh];
        for (i, e) in edges.iter().enumerate() {
            origin[2 * i] = id(e.a);
            origin[2 * i + 1] = id(e.b);
        }
        let dir = |h: usize| -> (i64, i64) {
            let e = &edges[h / 2];
            let (dx, dy) = (e.b.x - e.a.x, e.b.y - e.a.y);
            if h.is_multiple_of(2) {
                (dx, dy)
            } else {
                (-dx, -dy)
            }
        };
        let mut around: Vec<u32> = (0..nh as u32).collect();
        around.sort_unstable_by(|&g, &h| {
            origin[g as usize].cmp(&origin[h as usize]).then_with(|| angle_cmp(dir(g as usize), dir(h as usize)))
        });
        let mut start = vec![0u32; verts.len() + 1];
        for &h in &around {
            start[origin[h as usize] as usize + 1] += 1;
        }
        for v in 0..verts.len() {
            start[v + 1] += start[v];
        }
        let mut place = vec![0u32; nh];
        for (p, &h) in around.iter().enumerate() {
            place[h as usize] = p as u32;
        }
        Graph { verts, origin, start, around, place }
    }

    /// Every label's loops: (label, corner indices of one simple loop, in order). `left[h]` is the label on the left
    /// of half-edge h (NO_LABEL for faces not output).
    pub fn loops(&self, left: &[u32]) -> Vec<(u32, Vec<u32>)> {
        let nh = self.origin.len();
        let right = |h: usize| left[h ^ 1];
        let boundary = |h: usize| left[h] != left[h ^ 1];
        let mut seen = vec![false; nh];
        let mut mark = vec![u32::MAX; self.verts.len()];
        let mut out = Vec::new();
        let mut stack: Vec<u32> = Vec::new();
        for h0 in 0..nh {
            if seen[h0] || left[h0] == NO_LABEL || !boundary(h0) {
                continue;
            }
            let label = left[h0];
            stack.clear();
            let mut h = h0;
            loop {
                seen[h] = true;
                let v = self.origin[h];
                if mark[v as usize] != u32::MAX {
                    // Back at a corner of this walk: the part since it is a loop of its own.
                    let at = mark[v as usize] as usize;
                    let part: Vec<u32> = stack[at..].to_vec();
                    for &w in &stack[at + 1..] {
                        mark[w as usize] = u32::MAX;
                    }
                    stack.truncate(at + 1);
                    out.push((label, part));
                } else {
                    mark[v as usize] = stack.len() as u32;
                    stack.push(v);
                }
                // The next half-edge: at the head, clockwise from the way back, the first on a boundary.
                let back = h ^ 1;
                let w = self.origin[back] as usize;
                let (s0, s1) = (self.start[w] as usize, self.start[w + 1] as usize);
                let deg = s1 - s0;
                let mut p = self.place[back] as usize - s0;
                let next = loop {
                    p = (p + deg - 1) % deg;
                    let g = self.around[s0 + p] as usize;
                    if boundary(g) {
                        break g;
                    }
                };
                debug_assert!(left[next] == label && right(next) != label);
                h = next;
                if h == h0 {
                    break;
                }
            }
            for &w in &stack {
                mark[w as usize] = u32::MAX;
            }
            out.push((label, stack.clone()));
        }
        out
    }
}

/// Twice the signed area of a loop.
pub fn area2(verts: &[Pt], lp: &[u32]) -> i128 {
    let mut s: i128 = 0;
    for i in 0..lp.len() {
        let p = verts[lp[i] as usize];
        let q = verts[lp[(i + 1) % lp.len()] as usize];
        s += p.x as i128 * q.y as i128 - q.x as i128 * p.y as i128;
    }
    s
}
