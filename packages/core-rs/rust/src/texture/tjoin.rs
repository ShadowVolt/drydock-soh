// SPDX-License-Identifier: MIT
//! T-junctions: where two faces meet along part of an edge, or an edge of one runs past the corners of the other's, so
//! neither has the other's edge as its own (a panel beside two shorter ones, a wall round a door's frame). Nothing that
//! matches edges by their ends can see them.

// A comparison is written as the original has it: a NaN goes where it went.
#![allow(clippy::neg_cmp_op_on_partial_ord, clippy::needless_range_loop)]

use crate::js::jsnum::{js_max, js_min};
use crate::planned::Makers;
use crate::texture::charts::{ChartFace, Edge};
use crate::vec3::{add_scaled, cross, distance, dot, length, scale, sub, unit_recip_over, Vec3};
use std::collections::HashMap;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// Corners this far, in feet, off the line of an edge lie on it: ten times posKey's grid, so what rounding to f32 or to
/// a builder's thousandth of a foot leaves is closed. A wider gap is a gap: the two faces don't meet, no texture runs
/// over it, and no break is counted there. (At 0.02 ft Scout's part 104 would have 24 more gentle pairs, 1.5 ft in all,
/// and Normandy's part 33 two more, 32 ft: slits that wide are in those designs.)
pub const T_OFF_LINE_FT: f64 = 1e-3;
/// A stretch two faces share must be longer than this, in feet: below it they touch at a corner.
pub const T_MIN_FT: f64 = 1e-2;

/// A stretch faces `i` and `j` meet along without sharing an edge.
#[derive(Clone)]
pub struct TJoin {
    pub i: usize,
    pub j: usize,
    pub ei: Edge,
    pub ej: Edge,
    /// The stretch's two ends: where they lie along ei and along ej (0 at the edge's a, 1 at its b).
    pub ends: [TJoinEnds; 2],
    pub length: f64,
    /// The stretch's ends in space.
    pub a: Vec3,
    pub b: Vec3,
    /// One of the two edges is also another face's: the stretch is where that edge's faces meet this third.
    pub third: bool,
    /// The two lie on one side of the line and face the same way: one is laid flush on the other.
    pub flush: bool,
}

#[derive(Clone, Copy)]
pub struct TJoinEnds {
    pub i: f64,
    pub j: f64,
}

/// From the edge into its face, square to the edge.
pub fn inward(it: &ChartFace, e: &Edge) -> Vec3 {
    let (ka, kb) = e.ends();
    for (k, t) in it.keys.iter().zip(it.tris()) {
        if !k.iter().any(|x| x == ka) || !k.iter().any(|x| x == kb) {
            continue;
        }
        let Some(c) = (0..3).find(|&q| k[q] != ka && k[q] != kb) else { continue };
        let (d, w) = (sub(&e.b, &e.a), sub(t[c], &e.a));
        let p = sub(&w, &scale(&d, dot(&w, &d) / dot(&d, &d)));
        if let Some(u) = unit_recip_over(&p, length(&p), 0.0) {
            return u;
        }
    }
    [0.0; 3]
}

/// The stretches of edges only one of `items` has that overlap another such edge, but for a face laid flush on another:
/// those don't meet there. `all`: of any two edges with different ends, those that two faces or more have too, and
/// flush ones.
pub fn t_joins(items: &[ChartFace], all: bool) -> Vec<TJoin> {
    let mut uses: HashMap<&str, u32> = HashMap::new();
    for e in items.iter().flat_map(|it| &it.edges) {
        *uses.entry(&e.key).or_default() += 1;
    }
    struct Row<'a> {
        i: usize,
        e: &'a Edge,
        lo: Vec3,
        hi: Vec3,
        once: bool,
    }
    let mut rows: Vec<Row> = Vec::new();
    for (i, it) in items.iter().enumerate() {
        for e in &it.edges {
            let once = uses[e.key.as_str()] == 1;
            if !all && !once {
                continue;
            }
            let (a, b) = (&e.a, &e.b);
            rows.push(Row {
                i,
                e,
                lo: [0, 1, 2].map(|k: usize| js_min(a[k], b[k]) - T_OFF_LINE_FT),
                hi: [0, 1, 2].map(|k: usize| js_max(a[k], b[k]) + T_OFF_LINE_FT),
                once,
            });
        }
    }
    // Swept along the axis they spread furthest on.
    let (mut axis, mut spread) = (0, -1.0);
    for k in 0..3 {
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        for r in &rows {
            lo = js_min(lo, r.lo[k]);
            hi = js_max(hi, r.hi[k]);
        }
        if hi - lo > spread {
            spread = hi - lo;
            axis = k;
        }
    }
    let mut order: Vec<usize> = (0..rows.len()).collect();
    order.sort_by(|&x, &y| rows[x].lo[axis].total_cmp(&rows[y].lo[axis]).then(x.cmp(&y)));
    let mut out: Vec<(usize, usize, TJoin)> = Vec::new();
    let mut live: Vec<usize> = Vec::new();
    for q in order {
        let r = &rows[q];
        live.retain(|&p| rows[p].hi[axis] >= r.lo[axis]);
        for &p in &live {
            let s = &rows[p];
            if s.i == r.i || s.e.key == r.e.key || (0..3).any(|k| s.lo[k] > r.hi[k] || r.lo[k] > s.hi[k]) {
                continue;
            }
            let (x, y) = if p < q { (s, r) } else { (r, s) };
            if let Some(t) = meet(items, x.i, x.e, y.i, y.e, !(s.once && r.once)) {
                if all || !t.flush {
                    out.push((p.min(q), p.max(q), t));
                }
            }
        }
        live.push(q);
    }
    out.sort_by_key(|x| (x.0, x.1));
    out.into_iter().map(|x| x.2).collect()
}

fn meet(items: &[ChartFace], i: usize, ei: &Edge, j: usize, ej: &Edge, third: bool) -> Option<TJoin> {
    // Measured along the longer.
    if distance(&ej.b, &ej.a) > distance(&ei.b, &ei.a) {
        let m = meet(items, j, ej, i, ei, third)?;
        return Some(TJoin { i, j, ei: m.ej, ej: m.ei, ends: m.ends.map(|e| TJoinEnds { i: e.j, j: e.i }), ..m });
    }
    let d = sub(&ei.b, &ei.a);
    let l = length(&d);
    if !(l > T_MIN_FT) {
        return None;
    }
    let u = scale(&d, 1.0 / l);
    let at = |p: &Vec3| dot(&sub(p, &ei.a), &u);
    let off = |p: &Vec3| length(&cross(&sub(p, &ei.a), &u));
    let (s0, s1) = (at(&ej.a), at(&ej.b));
    let (lo, hi) = (js_max(0.0, js_min(s0, s1)), js_min(l, js_max(s0, s1)));
    if !(hi - lo > T_MIN_FT) || off(&ej.a) > T_OFF_LINE_FT || off(&ej.b) > T_OFF_LINE_FT {
        return None;
    }
    let flush = dot(&items[i].g.normal, &items[j].g.normal) > 0.0 && dot(&inward(&items[i], ei), &inward(&items[j], ej)) > 0.5;
    let end = |s: f64| TJoinEnds { i: s / l, j: (s - s0) / (s1 - s0) };
    let point = |s: f64| add_scaled(&ei.a, &u, s);
    Some(TJoin { i, j, ei: ei.clone(), ej: ej.clone(), ends: [end(lo), end(hi)], length: hi - lo, a: point(lo), b: point(hi), third, flush })
}
