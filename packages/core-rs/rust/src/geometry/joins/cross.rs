// SPDX-License-Identifier: MIT
//! The lines where the surfaces of two solids cross. They needn't be fit for a cut: this finds them where two surfaces only
//! touch or graze, too, and never refuses (build/hull/contacts.rs is the exact one, for the boolean).
//!
//! Each pair of triangles that cross gives a piece, and all run the same way: with the second solid's surface facing up, the first solid lies on
//! the right. So the pieces join end to end by their ends alone. A corner that lies on the other surface counts as
//! inside it: a box that stands on a deck has the outline of its foot, and one let into it flush has none.

use crate::geometry::joins::solid::Solid;
use crate::geometry::voids::FuzzyWeld;
use crate::vec3::{cross, distance, dot, length, lerp, sub, Vec3};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

/// A corner within this of the other surface lies on it.
const ON_FT: f64 = 1e-7;
/// The sine of the least angle between two triangles that cross.
const LEVEL: f64 = 1e-6;

/// A line where two surfaces cross.
#[derive(Clone, Debug)]
pub struct CrossLine {
    /// In order; of a closed line the first is not said again at the end.
    pub points: Vec<Vec3>,
    pub closed: bool,
}

/// A piece of a line, with the triangle of each solid that it lies on.
#[derive(Clone, Copy)]
pub(super) struct Piece {
    pub a: Vec3,
    pub b: Vec3,
    pub on: [u32; 2],
}

/// A line as its pieces, one after the other.
pub(super) struct Crossing {
    pub pieces: Vec<Piece>,
    pub closed: bool,
    /// How far along the line each piece begins, and at the end the line's length.
    pub at: Vec<f64>,
}

impl Crossing {
    fn new(pieces: Vec<Piece>, closed: bool) -> Crossing {
        let mut at = vec![0.0];
        let mut so_far = 0.0;
        for p in &pieces {
            so_far += distance(&p.a, &p.b);
            at.push(so_far);
        }
        Crossing { pieces, closed, at }
    }

    pub fn length(&self) -> f64 {
        self.at.last().copied().unwrap_or(0.0)
    }

    /// The point so many feet along; past the end of a closed line it goes on from the start.
    pub fn point(&self, ft: f64) -> Vec3 {
        let whole = self.length();
        let ft = if self.closed && ft > whole { ft - whole } else { ft };
        let k = self.at.partition_point(|x| *x <= ft).clamp(1, self.pieces.len()) - 1;
        let (p, wide) = (&self.pieces[k], self.at[k + 1] - self.at[k]);
        lerp(&p.a, &p.b, if wide > 0.0 { crate::vec3::clamp01((ft - self.at[k]) / wide) } else { 0.0 })
    }

    /// Each piece with the one after it.
    pub fn bends(&self) -> impl Iterator<Item = (usize, &Piece, &Piece)> {
        let n = self.pieces.len();
        (0..if self.closed { n } else { n.saturating_sub(1) }).map(move |k| (k, &self.pieces[k], &self.pieces[(k + 1) % n]))
    }
}

/// The two in the order of their numbers, so that an answer about them doesn't hang on which was named first.
pub(super) fn ordered<'a>(a: &'a Solid, b: &'a Solid) -> (&'a Solid, &'a Solid) {
    if b.part < a.part { (b, a) } else { (a, b) }
}

/// The piece two triangles share, if they cross.
fn shared(a: &Solid, i: u32, b: &Solid, j: u32) -> Option<[Vec3; 2]> {
    let (t, u, n, m) = (a.tri(i), b.tri(j), a.outward(i), b.outward(j));
    let over = |p: &Vec3, on: &Vec3, n: &Vec3| Some(dot(&sub(p, on), n)).filter(|d| d.abs() > ON_FT).unwrap_or(0.0);
    let (us, ts) = (u.map(|p| over(&p, &t[0], &n)), t.map(|p| over(&p, &u[0], &m)));
    let one_side = |d: &[f64; 3]| d.iter().all(|x| *x > 0.0) || d.iter().all(|x| *x <= 0.0);
    let way = cross(&n, &m);
    if one_side(&us) || one_side(&ts) || !(length(&way) > LEVEL) {
        return None;
    }
    // Where each triangle passes through the other's plane, in the order of the line.
    let through = |t: &[Vec3; 3], d: &[f64; 3]| -> Option<[Vec3; 2]> {
        let mut hits = (0..3).map(|k| (k, (k + 1) % 3)).filter(|(k, l)| (d[*k] > 0.0) != (d[*l] > 0.0)).map(|(k, l)| lerp(&t[k], &t[l], d[k] / (d[k] - d[l])));
        let (p, q) = (hits.next()?, hits.next()?);
        Some(if dot(&p, &way) > dot(&q, &way) { [q, p] } else { [p, q] })
    };
    let ([p0, p1], [q0, q1]) = (through(&t, &ts)?, through(&u, &us)?);
    let from = if dot(&p0, &way) > dot(&q0, &way) { p0 } else { q0 };
    let to = if dot(&p1, &way) < dot(&q1, &way) { p1 } else { q1 };
    (dot(&from, &way) < dot(&to, &way)).then_some([from, to])
}

/// The lines where two solids cross, the longest first. `on` of a piece has `a`'s triangle and then `b`'s.
pub(super) fn crossings(a: &Solid, b: &Solid) -> Vec<Crossing> {
    let mut weld = FuzzyWeld::default();
    let (mut pieces, mut ends, mut met) = (vec![], vec![], HashSet::new());
    a.pairs(b, ON_FT, |i, j| {
        if let Some([from, to]) = shared(a, i, b, j) {
            let e = [weld.id(&from), weld.id(&to)];
            if e[0] != e[1] && met.insert(e) {
                pieces.push(Piece { a: from, b: to, on: [i, j] });
                ends.push(e);
            }
        }
    });
    let mut leaving: HashMap<u32, Vec<usize>> = HashMap::new();
    ends.iter().enumerate().for_each(|(i, e)| leaving.entry(e[0]).or_default().push(i));
    let arrived: HashSet<u32> = ends.iter().map(|e| e[1]).collect();
    // A line with an end is walked from there, and only then those that run round.
    let (first, rest): (Vec<usize>, Vec<usize>) = (0..pieces.len()).partition(|i| !arrived.contains(&ends[*i][0]));
    let mut used = vec![false; pieces.len()];
    let mut out = vec![];
    for start in first.into_iter().chain(rest) {
        let (mut line, mut at) = (vec![], start);
        while !used[at] {
            used[at] = true;
            line.push(pieces[at]);
            if ends[at][1] == ends[start][0] {
                break;
            }
            let Some(next) = leaving.get(&ends[at][1]).and_then(|l| l.iter().find(|i| !used[**i])) else { break };
            at = *next;
        }
        if !line.is_empty() {
            let closed = line.len() > 2 && ends[at][1] == ends[start][0];
            out.push(Crossing::new(line, closed));
        }
    }
    out.sort_by(|x, y| y.length().partial_cmp(&x.length()).unwrap_or(Ordering::Equal));
    out
}

/// The lines where `a` and `b` cross, the longest first; none for two that don't. Parts of the two surfaces that lie in one plane
/// over each other give no line here (faults.rs finds them). The same for (b, a).
pub fn cross_lines(a: &Solid, b: &Solid) -> Vec<CrossLine> {
    let (a, b) = ordered(a, b);
    let line = |c: Crossing| {
        let mut points: Vec<Vec3> = c.pieces.iter().map(|p| p.a).collect();
        points.extend(c.pieces.last().filter(|_| !c.closed).map(|p| p.b));
        CrossLine { points, closed: c.closed }
    };
    crossings(a, b).into_iter().map(line).collect()
}
