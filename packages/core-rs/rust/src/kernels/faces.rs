// SPDX-License-Identifier: MIT
//! The faces of the snapped pieces, found by a sweep from left to right. Between two neighboring x where pieces start or
//! end, the pieces crossing that strip are in a fixed order from bottom to top (they never cross), and each gap
//! between two of them is part of one face. Gaps of neighboring strips join where the line between the strips is open
//! between them (not a piece's point, and not on an upright piece). A union-find over the gaps gives the faces: no
//! point location and no hole assignment, as a face's holes are joined to it by the same unions. Each face's winding
//! number for every input outline follows from the face below it: crossing a piece upward adds that piece's winding.

use crate::kernels::exact::{y2_at_half, y_at, Frac, Pt};
use alloc::vec;
use alloc::vec::Vec;
use core::cmp::Ordering;

/// A piece of the arrangement, a < b, and its windings: `contrib[c0..c1]` holds (outline, winding) pairs.
pub struct Edge {
    pub a: Pt,
    pub b: Pt,
    pub c0: u32,
    pub c1: u32,
}

/// What the sweep found: for each edge the face on each side, and each face's windings.
pub struct Faces {
    /// Per edge: the face left of a -> b, and the face right of it. For a non-upright edge, left is above.
    pub left: Vec<u32>,
    pub right: Vec<u32>,
    /// The number of faces; face 0 is the unbounded one.
    pub count: u32,
    /// Per face: its windings, `wind[w0[f]..w0[f + 1]]`, (outline, winding) with winding != 0, sorted by outline.
    pub w0: Vec<u32>,
    pub wind: Vec<(u32, i32)>,
}

fn find(uf: &mut [u32], mut x: u32) -> u32 {
    while uf[x as usize] != x {
        let p = uf[uf[x as usize] as usize];
        uf[x as usize] = p;
        x = p;
    }
    x
}

fn union(uf: &mut [u32], a: u32, b: u32) {
    let (ra, rb) = (find(uf, a), find(uf, b));
    if ra != rb {
        // The smaller root wins, so face 0 (the unbounded face) stays its own root.
        if ra < rb {
            uf[rb as usize] = ra;
        } else {
            uf[ra as usize] = rb;
        }
    }
}

const NONE: u32 = u32::MAX;

pub fn sweep(edges: &[Edge], contrib: &[(u32, i32)]) -> Faces {
    let n = edges.len();
    let mut xs: Vec<i64> = Vec::with_capacity(2 * n);
    let mut verts: Vec<Pt> = Vec::with_capacity(2 * n);
    for e in edges {
        xs.push(e.a.x);
        xs.push(e.b.x);
        verts.push(e.a);
        verts.push(e.b);
    }
    xs.sort_unstable();
    xs.dedup();
    verts.sort_unstable();
    verts.dedup();

    let mut by_start: Vec<u32> = (0..n as u32).filter(|&i| edges[i as usize].a.x != edges[i as usize].b.x).collect();
    by_start.sort_unstable_by_key(|&i| edges[i as usize].a.x);
    let mut upright: Vec<u32> = (0..n as u32).filter(|&i| edges[i as usize].a.x == edges[i as usize].b.x).collect();
    upright.sort_unstable_by_key(|&i| edges[i as usize].a);

    let mut uf: Vec<u32> = vec![0];
    let new_node = |uf: &mut Vec<u32>| -> u32 {
        uf.push(uf.len() as u32);
        (uf.len() - 1) as u32
    };
    let mut left_of: Vec<u32> = vec![NONE; n];
    let mut right_of: Vec<u32> = vec![NONE; n];
    // Per edge, from the last strip it crossed: the edge above it there, and the gap's node.
    let mut above_edge: Vec<u32> = vec![NONE; n];
    let mut above_node: Vec<u32> = vec![NONE; n];

    let mut active: Vec<u32> = Vec::new();
    let mut nodes: Vec<u32> = vec![0];
    let (mut si, mut ui, mut vi) = (0usize, 0usize, 0usize);
    let mut pts: Vec<Frac> = Vec::new();
    let mut ly: Vec<Frac> = Vec::new();
    let mut ry: Vec<Frac> = Vec::new();

    for k in 0..xs.len() {
        let x = xs[k];
        // The left strip's edges and gaps.
        let left = core::mem::take(&mut active);
        let left_nodes = core::mem::take(&mut nodes);
        // The right strip's edges: those carrying on, and those starting here, in order at the strip's middle.
        let mut right: Vec<u32> = left.iter().copied().filter(|&i| edges[i as usize].b.x > x).collect();
        while si < by_start.len() && edges[by_start[si] as usize].a.x == x {
            right.push(by_start[si]);
            si += 1;
        }
        if k + 1 < xs.len() {
            let x2 = x + xs[k + 1];
            right.sort_by(|&i, &j| {
                let (ei, ej) = (&edges[i as usize], &edges[j as usize]);
                y2_at_half(ei.a, ei.b, x2).cmp(y2_at_half(ej.a, ej.b, x2))
            });
        } else {
            right.clear();
        }
        let mut right_nodes: Vec<u32> = Vec::with_capacity(right.len() + 1);
        right_nodes.push(0);
        for j in 1..right.len() {
            let (lo, hi) = (right[j - 1], right[j]);
            let carried = edges[lo as usize].a.x < x && above_edge[lo as usize] == hi;
            let node = if carried { above_node[lo as usize] } else { new_node(&mut uf) };
            right_nodes.push(node);
        }
        if !right.is_empty() {
            right_nodes.push(0);
        }
        for j in 0..right.len() {
            let e = right[j] as usize;
            above_edge[e] = if j + 1 < right.len() { right[j + 1] } else { NONE };
            above_node[e] = right_nodes[j + 1];
            if edges[e].a.x == x {
                // Non-upright: left of a -> b is above.
                left_of[e] = right_nodes[j + 1];
                right_of[e] = right_nodes[j];
            }
        }

        // The line at x: every point where an edge is, from either strip or ending here, sorted, each once.
        ly.clear();
        ly.extend(left.iter().map(|&i| y_at(edges[i as usize].a, edges[i as usize].b, x)));
        ry.clear();
        ry.extend(right.iter().map(|&i| y_at(edges[i as usize].a, edges[i as usize].b, x)));
        pts.clear();
        pts.extend_from_slice(&ly);
        pts.extend_from_slice(&ry);
        while vi < verts.len() && verts[vi].x == x {
            pts.push(Frac::int(verts[vi].y));
            vi += 1;
        }
        pts.sort_by(|a, b| a.cmp(*b));
        pts.dedup_by(|a, b| a.cmp(*b) == Ordering::Equal);
        // The upright edges on this line, bottom to top.
        let u0 = ui;
        while ui < upright.len() && edges[upright[ui] as usize].a.x == x {
            ui += 1;
        }
        let ups = &upright[u0..ui];
        for &u in ups {
            let ya = Frac::int(edges[u as usize].a.y);
            let li = ly.partition_point(|v| v.cmp(ya) != Ordering::Greater);
            let ri = ry.partition_point(|v| v.cmp(ya) != Ordering::Greater);
            // Upward a -> b: left of it is the left strip.
            left_of[u as usize] = left_nodes[li];
            right_of[u as usize] = right_nodes[ri];
        }
        // Each opening between two neighboring points joins the gap left of it to the gap right of it, unless an
        // upright edge closes it. (Below the lowest and above the highest point both sides are the unbounded face.)
        let (mut li, mut ri, mut up) = (0usize, 0usize, 0usize);
        for &at in &pts[..pts.len().saturating_sub(1)] {
            while li < ly.len() && ly[li].cmp(at) != Ordering::Greater {
                li += 1;
            }
            while ri < ry.len() && ry[ri].cmp(at) != Ordering::Greater {
                ri += 1;
            }
            while up < ups.len() && Frac::int(edges[ups[up] as usize].b.y).cmp(at) != Ordering::Greater {
                up += 1;
            }
            let closed = up < ups.len() && Frac::int(edges[ups[up] as usize].a.y).cmp(at) != Ordering::Greater;
            if !closed {
                union(&mut uf, left_nodes[li], right_nodes[ri]);
            }
        }
        active = right;
        nodes = right_nodes;
    }

    // Faces: one per union-find root, the unbounded face first.
    let mut face_of: Vec<u32> = vec![NONE; uf.len()];
    let mut count = 0u32;
    for i in 0..uf.len() as u32 {
        let r = find(&mut uf, i);
        if face_of[r as usize] == NONE {
            face_of[r as usize] = count;
            count += 1;
        }
        face_of[i as usize] = face_of[r as usize];
    }
    for i in 0..n {
        left_of[i] = face_of[left_of[i] as usize];
        right_of[i] = face_of[right_of[i] as usize];
    }

    // Windings, face by face outward from the unbounded face, across non-upright edges (every bounded face has one
    // below it, so all are reached).
    let mut adj_start = vec![0u32; count as usize + 1];
    for (i, e) in edges.iter().enumerate() {
        if e.a.x != e.b.x {
            adj_start[left_of[i] as usize + 1] += 1;
            adj_start[right_of[i] as usize + 1] += 1;
        }
    }
    for f in 0..count as usize {
        adj_start[f + 1] += adj_start[f];
    }
    let mut fill = adj_start.clone();
    let mut adj = vec![0u32; adj_start[count as usize] as usize];
    for (i, e) in edges.iter().enumerate() {
        if e.a.x != e.b.x {
            for f in [left_of[i], right_of[i]] {
                adj[fill[f as usize] as usize] = i as u32;
                fill[f as usize] += 1;
            }
        }
    }
    let mut ranges: Vec<(u32, u32)> = vec![(NONE, NONE); count as usize];
    let mut pool: Vec<(u32, i32)> = Vec::new();
    ranges[0] = (0, 0);
    let mut queue: Vec<u32> = vec![0];
    let mut qi = 0;
    let mut tmp: Vec<(u32, i32)> = Vec::new();
    while qi < queue.len() {
        let f = queue[qi];
        qi += 1;
        for &i in &adj[adj_start[f as usize] as usize..adj_start[f as usize + 1] as usize] {
            let e = &edges[i as usize];
            // From below (right side) to above (left side) adds the edge's windings.
            let (g, sign) = if right_of[i as usize] == f { (left_of[i as usize], 1) } else { (right_of[i as usize], -1) };
            if ranges[g as usize].0 != NONE {
                continue;
            }
            let (f0, f1) = ranges[f as usize];
            tmp.clear();
            let (mut p, mut q) = (f0 as usize, e.c0 as usize);
            while p < f1 as usize || q < e.c1 as usize {
                let take_p = q >= e.c1 as usize || (p < f1 as usize && pool[p].0 < contrib[q].0);
                let take_q = p >= f1 as usize || (q < e.c1 as usize && contrib[q].0 < pool[p].0);
                if take_p {
                    tmp.push(pool[p]);
                    p += 1;
                } else if take_q {
                    tmp.push((contrib[q].0, sign * contrib[q].1));
                    q += 1;
                } else {
                    let w = pool[p].1 + sign * contrib[q].1;
                    if w != 0 {
                        tmp.push((pool[p].0, w));
                    }
                    p += 1;
                    q += 1;
                }
            }
            let start = pool.len() as u32;
            pool.extend_from_slice(&tmp);
            ranges[g as usize] = (start, pool.len() as u32);
            queue.push(g);
        }
    }
    let mut w0 = Vec::with_capacity(count as usize + 1);
    let mut wind = Vec::with_capacity(pool.len());
    for &(a, b) in &ranges[..count as usize] {
        w0.push(wind.len() as u32);
        if a != NONE {
            wind.extend_from_slice(&pool[a as usize..b as usize]);
        }
    }
    w0.push(wind.len() as u32);
    Faces { left: left_of, right: right_of, count, w0, wind }
}
