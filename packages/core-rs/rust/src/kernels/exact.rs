// SPDX-License-Identifier: MIT
//! Exact integer predicates. Coordinates are grid steps (thousandths of a foot), at most 2^30 in size, so a difference
//! fits 31 bits and every product below fits an i128 with room to spare. No floating point anywhere.

use core::cmp::Ordering;

/// A grid point. Ordered by x, then y (the sweep's order).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Pt {
    pub x: i64,
    pub y: i64,
}

/// Twice the signed area of the triangle a, b, c: positive when c is left of a->b.
#[inline]
pub fn orient(a: Pt, b: Pt, c: Pt) -> i128 {
    (b.x - a.x) as i128 * (c.y - a.y) as i128 - (b.y - a.y) as i128 * (c.x - a.x) as i128
}

/// A fraction n/d with d > 0.
#[derive(Clone, Copy, Debug)]
pub struct Frac {
    pub n: i128,
    pub d: i128,
}

impl Frac {
    #[inline]
    pub fn int(v: i64) -> Frac {
        Frac { n: v as i128, d: 1 }
    }
    #[inline]
    pub fn cmp(self, o: Frac) -> Ordering {
        (self.n * o.d).cmp(&(o.n * self.d))
    }
}

/// floor(n / d) for d > 0.
#[inline]
pub fn floor_div(n: i128, d: i128) -> i128 {
    n.div_euclid(d)
}

/// The grid point whose cell holds the crossing of the segments p1-p2 and p3-p4, which cross properly. A cell is
/// [g - 1/2, g + 1/2) on each axis, so a point is rounded half up: g = floor(v + 1/2).
pub fn round_crossing(p1: Pt, p2: Pt, p3: Pt, p4: Pt) -> Pt {
    let d1 = orient(p3, p4, p1);
    let d2 = orient(p3, p4, p2);
    let (mut num_t, mut den) = (d1, d1 - d2);
    if den < 0 {
        num_t = -num_t;
        den = -den;
    }
    // v = p1 + (p2 - p1) * num_t / den; rounded: floor((2 * (p1 * den + dp * num_t) + den) / (2 * den)).
    let rx = floor_div(2 * (p1.x as i128 * den + (p2.x - p1.x) as i128 * num_t) + den, 2 * den);
    let ry = floor_div(2 * (p1.y as i128 * den + (p2.y - p1.y) as i128 * num_t) + den, 2 * den);
    Pt { x: rx as i64, y: ry as i64 }
}

/// Whether the segments cross at one point inside both (not at an end of either, and not along a shared line).
#[inline]
pub fn cross_properly(p1: Pt, p2: Pt, p3: Pt, p4: Pt) -> bool {
    let d1 = orient(p3, p4, p1).signum();
    let d2 = orient(p3, p4, p2).signum();
    let d3 = orient(p1, p2, p3).signum();
    let d4 = orient(p1, p2, p4).signum();
    d1 * d2 < 0 && d3 * d4 < 0
}

/// A bound on the segment's parameter t: the fraction, and whether it is open (t may not equal it).
#[derive(Clone, Copy)]
struct Bound {
    v: Frac,
    open: bool,
}

/// Where the segment p->q first meets the cell of the grid point h, as a parameter t in [0, 1] along it, or None when it
/// misses. The cell is half open, [h - 1/2, h + 1/2) on each axis (the rounding rule above), so every point of the plane
/// is in exactly one cell and a segment through a cell's corner meets one cell there, not four. Exact: worked in
/// doubled coordinates, where the cell is [2h - 1, 2h + 1).
pub fn cell_entry(p: Pt, q: Pt, h: Pt) -> Option<(Frac, bool)> {
    let mut lo = Bound { v: Frac::int(0), open: false };
    let mut hi = Bound { v: Frac::int(1), open: false };
    for axis in 0..2 {
        let (pc, qc, hc) = if axis == 0 { (p.x, q.x, h.x) } else { (p.y, q.y, h.y) };
        let (pc, d) = (2 * pc as i128, 2 * (qc - pc) as i128);
        let (l, r) = (2 * hc as i128 - 1, 2 * hc as i128 + 1);
        if d == 0 {
            if !(l <= pc && pc < r) {
                return None;
            }
            continue;
        }
        // l <= pc + t d < r.
        let (b_lo, b_hi) = if d > 0 {
            (Bound { v: Frac { n: l - pc, d }, open: false }, Bound { v: Frac { n: r - pc, d }, open: true })
        } else {
            (Bound { v: Frac { n: pc - r, d: -d }, open: true }, Bound { v: Frac { n: pc - l, d: -d }, open: false })
        };
        match b_lo.v.cmp(lo.v) {
            Ordering::Greater => lo = b_lo,
            Ordering::Equal => lo.open |= b_lo.open,
            Ordering::Less => {}
        }
        match b_hi.v.cmp(hi.v) {
            Ordering::Less => hi = b_hi,
            Ordering::Equal => hi.open |= b_hi.open,
            Ordering::Greater => {}
        }
    }
    match lo.v.cmp(hi.v) {
        Ordering::Less => Some((lo.v, lo.open)),
        Ordering::Equal if !lo.open && !hi.open => Some((lo.v, lo.open)),
        _ => None,
    }
}

/// Orders two entries along a segment: by the parameter, a closed entry before an open one at the same value.
#[inline]
pub fn entry_cmp(a: (Frac, bool), b: (Frac, bool)) -> Ordering {
    a.0.cmp(b.0).then((a.1 as u8).cmp(&(b.1 as u8)))
}

/// y of the non-vertical segment a->b (a.x < b.x) at x, as a fraction.
#[inline]
pub fn y_at(a: Pt, b: Pt, x: i64) -> Frac {
    let dx = (b.x - a.x) as i128;
    Frac { n: a.y as i128 * dx + (x - a.x) as i128 * (b.y - a.y) as i128, d: dx }
}

/// 2y of the non-vertical segment a->b at x = x2 / 2, as a fraction (the middle of a strip of the sweep).
#[inline]
pub fn y2_at_half(a: Pt, b: Pt, x2: i64) -> Frac {
    let dx = (b.x - a.x) as i128;
    Frac { n: 2 * a.y as i128 * dx + (x2 - 2 * a.x) as i128 * (b.y - a.y) as i128, d: dx }
}
