// SPDX-License-Identifier: MIT
//! Iterated snap rounding (Halperin and Packer, "Iterated snap rounding", CGTA 23(2), 2002), over Hobby's snap rounding
//! (Hobby, "Practical segment intersection with finite precision output", CGTA 13(4), 1999; Guibas and Marimont,
//! "Rounding arrangements dynamically", IJCGA 8(2), 1998).
//!
//! Every input corner is a grid point. A cell is "hot" when it holds an input corner or the crossing of two input edges.
//! Each edge is replaced by the path through the centers of the hot cells it meets, in the order it meets them. Then,
//! again and again until nothing changes, each piece of a path that meets a hot cell other than its two ends' is bent
//! through that cell's center too. What comes out: every corner on the grid, pieces that meet only at shared ends (no
//! crossing, no corner on another piece's middle), and no piece entering the cell of a corner it doesn't end at, so no
//! face is thinner than half a grid step at any of its corners.

use crate::kernels::exact::{cell_entry, cross_properly, entry_cmp, floor_div, round_crossing, Frac, Pt};
use alloc::vec::Vec;

/// A piece of an outline, a < b, with how it adds to one input outline's winding: +1 when the outline runs a -> b and
/// the outline is counterclockwise (or -1 for each reversal).
#[derive(Clone, Copy)]
pub struct Piece {
    pub a: Pt,
    pub b: Pt,
    pub poly: u32,
    pub w: i32,
}

/// A spatial index of square cells (side `size`, a power of two), each item listed in every cell it may reach.
struct Grid {
    shift: u32,
    entries: Vec<(u64, u32)>,
}

#[inline]
fn key(cx: i64, cy: i64) -> u64 {
    (((cx + (1 << 31)) as u64) << 32) | ((cy + (1 << 31)) as u64 & 0xffff_ffff)
}

impl Grid {
    fn new(shift: u32) -> Grid {
        Grid { shift, entries: Vec::new() }
    }

    /// Calls `f` with each cell the segment a-b (a <= b) may reach within one grid step: every grid cell holding a point
    /// within one step of the segment (in each axis) is visited, once.
    fn cells_of(&self, a: Pt, b: Pt, mut f: impl FnMut(u64)) {
        let s = self.shift;
        let (x0, x1) = (a.x.min(b.x), a.x.max(b.x));
        let cx0 = (x0 - 1) >> s;
        let cx1 = (x1 + 1) >> s;
        for cx in cx0..=cx1 {
            // The segment over this column's x span widened by one step, clamped to the segment.
            let lo = ((cx << s) - 1).max(x0);
            let hi = ((cx + 1) << s).min(x1);
            let (ylo, yhi) = if a.x == b.x {
                (a.y.min(b.y), a.y.max(b.y))
            } else {
                let ya = y_floor(a, b, lo);
                let yb = y_floor(a, b, hi);
                (ya.min(yb), ya.max(yb) + 1)
            };
            let cy0 = (ylo - 1) >> s;
            let cy1 = (yhi + 1) >> s;
            for cy in cy0..=cy1 {
                f(key(cx, cy));
            }
        }
    }

    fn sort(&mut self) {
        self.entries.sort_unstable();
    }

    /// The items listed in the cell.
    fn items(&self, k: u64) -> &[(u64, u32)] {
        let lo = self.entries.partition_point(|e| e.0 < k);
        let hi = lo + self.entries[lo..].partition_point(|e| e.0 == k);
        &self.entries[lo..hi]
    }
}

/// floor of y on the line a-b (a.x != b.x) at x.
#[inline]
fn y_floor(a: Pt, b: Pt, x: i64) -> i64 {
    let (a, b) = if a.x < b.x { (a, b) } else { (b, a) };
    let dx = (b.x - a.x) as i128;
    floor_div(a.y as i128 * dx + (x - a.x) as i128 * (b.y - a.y) as i128, dx) as i64
}

/// The grid's cell side, a power of two, from the extent and count: about one item per cell along a row.
fn pick_shift(lo: Pt, hi: Pt, n: usize) -> u32 {
    let extent = ((hi.x - lo.x).max(hi.y - lo.y) + 1) as u64;
    let mut root = 1u64;
    while root * root < n.max(1) as u64 {
        root += 1;
    }
    let target = (extent / root).max(16);
    let mut s = 4;
    while (1u64 << s) < target && s < 40 {
        s += 1;
    }
    s
}

/// The hot cells (sorted, each once) of the input pieces: their ends and their crossings rounded to the grid.
fn hot_cells(segs: &[Piece], shift: u32) -> Vec<Pt> {
    let mut hot: Vec<Pt> = Vec::with_capacity(segs.len() * 2);
    for s in segs {
        hot.push(s.a);
        hot.push(s.b);
    }
    let mut g = Grid::new(shift);
    for (i, s) in segs.iter().enumerate() {
        let mut cells = Vec::new();
        g.cells_of(s.a, s.b, |k| cells.push(k));
        for k in cells {
            g.entries.push((k, i as u32));
        }
    }
    g.sort();
    let e = &g.entries;
    let mut i = 0;
    while i < e.len() {
        let mut j = i;
        while j < e.len() && e[j].0 == e[i].0 {
            j += 1;
        }
        for p in i..j {
            let s = segs[e[p].1 as usize];
            for q in p + 1..j {
                let t = segs[e[q].1 as usize];
                if s.a.x.max(s.b.x) < t.a.x.min(t.b.x) || t.a.x.max(t.b.x) < s.a.x.min(s.b.x) {
                    continue;
                }
                if s.a.y.max(s.b.y) < t.a.y.min(t.b.y) || t.a.y.max(t.b.y) < s.a.y.min(s.b.y) {
                    continue;
                }
                if cross_properly(s.a, s.b, t.a, t.b) {
                    hot.push(round_crossing(s.a, s.b, t.a, t.b));
                }
            }
        }
        i = j;
    }
    hot.sort_unstable();
    hot.dedup();
    hot
}

/// The hot cells' index: each cell's center listed in the one grid cell holding it.
fn hot_index(hot: &[Pt], shift: u32) -> Grid {
    let mut g = Grid::new(shift);
    for (i, h) in hot.iter().enumerate() {
        g.entries.push((key(h.x >> shift, h.y >> shift), i as u32));
    }
    g.sort();
    g
}

/// The hot cells the segment p-q meets, other than those of its own ends, with where it enters each, in order along
/// p -> q.
fn hits(g: &Grid, hot: &[Pt], p: Pt, q: Pt, out: &mut Vec<((Frac, bool), Pt)>) {
    out.clear();
    let (x0, x1, y0, y1) = (p.x.min(q.x), p.x.max(q.x), p.y.min(q.y), p.y.max(q.y));
    g.cells_of(p, q, |k| {
        for &(_, i) in g.items(k) {
            let h = hot[i as usize];
            if h == p || h == q || h.x < x0 || h.x > x1 || h.y < y0 || h.y > y1 {
                continue;
            }
            if let Some(t) = cell_entry(p, q, h) {
                out.push((t, h));
            }
        }
    });
    out.sort_unstable_by(|a, b| entry_cmp(a.0, b.0));
}

/// The index's cell side (as a shift) for the pieces (not empty): from their extent and count.
fn shift_for(segs: &[Piece]) -> u32 {
    let mut lo = segs[0].a;
    let mut hi = segs[0].a;
    for s in segs {
        for p in [s.a, s.b] {
            lo.x = lo.x.min(p.x);
            lo.y = lo.y.min(p.y);
            hi.x = hi.x.max(p.x);
            hi.y = hi.y.max(p.y);
        }
    }
    pick_shift(lo, hi, segs.len())
}

/// Snap-rounds the input pieces: the pieces out, each a < b, duplicates still apart (one per input outline's pass).
pub fn snap_round(segs: &[Piece]) -> Vec<Piece> {
    if segs.is_empty() {
        return Vec::new();
    }
    let shift = shift_for(segs);
    let hot = hot_cells(segs, shift);
    let g = hot_index(&hot, shift);

    // Hobby's pass over the input, then Halperin and Packer's passes over its pieces, as one work list: a piece that
    // meets a hot cell not its own ends' is bent through that cell's center and its parts go back on the list.
    let mut work: Vec<Piece> = segs.to_vec();
    let mut out: Vec<Piece> = Vec::with_capacity(segs.len() * 2);
    let mut found = Vec::new();
    // Halperin and Packer prove the passes end; this bound only turns a bug into a trap instead of a hang.
    let mut budget: u64 = 64 * (segs.len() as u64 + hot.len() as u64) + 1_000_000;
    while let Some(s) = work.pop() {
        budget = budget.checked_sub(1).expect("snap rounding did not settle");
        hits(&g, &hot, s.a, s.b, &mut found);
        if found.is_empty() {
            out.push(s);
            continue;
        }
        let mut prev = s.a;
        for &(_, h) in found.iter().chain(core::iter::once(&((Frac::int(1), false), s.b))) {
            let (a, b, w) = if prev < h { (prev, h, s.w) } else { (h, prev, -s.w) };
            work.push(Piece { a, b, poly: s.poly, w });
            prev = h;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn piece(poly: u32, p: (i64, i64), q: (i64, i64)) -> Piece {
        let (p, q) = (Pt { x: p.0, y: p.1 }, Pt { x: q.0, y: q.1 });
        if p < q {
            Piece { a: p, b: q, poly, w: 1 }
        } else {
            Piece { a: q, b: p, poly, w: -1 }
        }
    }

    fn tri(out: &mut Vec<Piece>, poly: u32, p: (i64, i64), q: (i64, i64), r: (i64, i64)) {
        out.extend([piece(poly, p, q), piece(poly, q, r), piece(poly, r, p)]);
    }

    /// A hot corner at (x, 0); a steep edge from (x - 1, -2k) to (x + 1, 4k), which crosses y = 0 at x - 1/3, inside
    /// the corner's cell, and is at y = k on the line through x; and 80 small triangles to the left, so the pieces
    /// number 246 and their extent is 6k: the index's cell side is then k / 2 (pick_shift: the extent over the root
    /// of the count, rounded up to a power of two).
    fn case(x: i64, k: i64) -> Vec<Piece> {
        let mut segs = Vec::new();
        tri(&mut segs, 0, (x, 0), (x - 300, 100), (x - 300, -100));
        tri(&mut segs, 1, (x - 1, -2 * k), (x + 1, 4 * k), (x + k, k / 4));
        for i in 0..80i64 {
            let (fx, fy) = (x - 4 * k + (i % 8) * (k / 4), -2 * k + 10 + (i / 8) * (6 * k / 10));
            tri(&mut segs, 2 + i as u32, (fx, fy), (fx + 3, fy), (fx, fy + 3));
        }
        segs
    }

    #[test]
    fn a_steep_edge_past_a_hot_corner_on_an_index_column_line_is_bent_through_it() {
        // The index lists an edge in every cell it may reach within one step, the column right of a column line
        // included from one step left of the line. Here the corner's index cell is right of the line, and the edge
        // reaches the corner's grid cell from left of it: an index that reached one step too little left of each
        // column would never look in that cell. The edge is a whole index cell above the corner at the line (y = k
        // there, twice the cell side), so the miss shows whatever the shift: the case is placed from the shift the
        // index picks, at several.
        let (mut seen, mut missed) = (Vec::new(), Vec::new());
        for s in [8u32, 11, 12, 14] {
            let k = 2i64 << s;
            let x = 7i64 << s;
            let segs = case(x, k);
            let shift = shift_for(&segs);
            // The corner is on a column line of the index the pieces get, and the edge a cell above it there.
            assert_eq!(x % (1 << shift), 0, "x = {x} is on a column line at shift {shift}");
            assert!(k > 1 << shift, "shift {shift}: the edge is more than a cell above the corner at the line");
            seen.push(shift);
            let out = snap_round(&segs);
            let corner = Pt { x, y: 0 };
            // The steep edge is bent through the corner.
            if !out.iter().any(|p| p.poly == 1 && (p.a == corner || p.b == corner)) {
                missed.push(shift);
            }
        }
        assert_eq!(seen, [8, 11, 12, 14]);
        assert_eq!(missed, [0u32; 0], "the shifts at which the steep edge passed the corner unbent");
    }
}
