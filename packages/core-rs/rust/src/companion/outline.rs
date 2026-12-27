// SPDX-License-Identifier: MIT
//! An outline: corners, each sharp or round, that a form's sections are drawn with.
//! The app draws with the same points (packages/app/src/renderer/drawing/outline-model.ts), number for number; both have the same test cases. Feet.
//!
//! A half is what lies at u >= 0, from the bottom up; the other half is its mirror image across u = 0. Its first and last corner may stand
//! on the middle or off it: off it, a level side joins the corner to its image.

use super::rec::Text;
use super::types::Extra;
use crate::js::jsmath::hypot2;
use crate::vec3::Vec2;

/// The key of the stretch from the middle to a half's first corner. No corner may have it for an id.
pub const FROM_MIDDLE: &str = "middle";
/// How many points a round corner is.
pub const ROUND_POINTS: usize = 5;
/// Nearer to the middle than this is on it.
const ON_FT: f64 = 1e-6;
/// Neighbors nearer than a millimeter are one corner to the eye, and a face between them is none.
const SHORT_FT: f64 = 0.001 / 0.3048;
/// A corner that turns less than about 2.5 degrees is a straight line, whatever its radius.
const STRAIGHT_RAD: f64 = 1.549;

#[derive(Clone, PartialEq, Debug)]
pub struct OutlineCorner {
    pub id: Text,
    pub at: Vec2,
    /// 0 for a sharp one.
    pub radius: f64,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Outline {
    pub corners: Vec<OutlineCorner>,
    /// The last corner leads back to the first. A half closes over the middle.
    pub closed: bool,
    pub half: bool,
    pub extra: Extra,
}

/// Why nothing can be made of an outline.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WhyNot {
    /// Its line crosses or touches itself.
    Crosses,
    /// Two neighbors are in one place, or too few corners are left.
    Short,
}

fn mirror(p: &Vec2) -> Vec2 {
    [0.0 - p[0], p[1]]
}
fn on_middle(p: &Vec2) -> bool {
    p[0] <= ON_FT
}
fn far(a: &Vec2, b: &Vec2) -> f64 {
    hypot2(b[0] - a[0], b[1] - a[1])
}

/// The side to a neighbor: where it leads, how long it is, and which corner stands there.
#[derive(Clone, Copy)]
struct Side {
    to: Vec2,
    long: f64,
    with: usize,
}
struct Bend {
    before: Side,
    after: Side,
    /// The tangent of half the angle between its sides: a radius over how much of each side it takes.
    tan: f64,
}

impl Outline {
    /// What lies on either side of corner `i`; None at the end of a line, and where nothing turns.
    fn bend(&self, i: usize) -> Option<Bend> {
        let (n, at) = (self.corners.len(), self.corners[i].at);
        let side = |k: usize, image: bool| {
            let to = if image { mirror(&self.corners[k].at) } else { self.corners[k].at };
            Side { to, long: far(&at, &to), with: k }
        };
        // Past a half's end comes its image: of the corner itself, or of its other neighbor when it stands on the middle.
        let past = |inward: usize, round: usize| match (self.closed && n >= 2, self.half) {
            (false, _) => None,
            (_, true) => Some(if on_middle(&at) { side(inward, true) } else { side(i, true) }),
            (_, false) => Some(side(round, false)),
        };
        let before = if i > 0 { side(i - 1, false) } else { past(1, n - 1)? };
        let after = if i + 1 < n { side(i + 1, false) } else { past(n.checked_sub(2)?, 0)? };
        if before.long < ON_FT || after.long < ON_FT {
            return None;
        }
        let cos = ((before.to[0] - at[0]) * (after.to[0] - at[0]) + (before.to[1] - at[1]) * (after.to[1] - at[1])) / (before.long * after.long);
        let angle = cos.clamp(-1.0, 1.0).acos() / 2.0;
        (ON_FT..=STRAIGHT_RAD).contains(&angle).then(|| Bend { before, after, tan: angle.tan() })
    }

    /// How much of its sides each corner's rounding takes. Two that want more of a side than it has share it by what they want.
    fn cuts(&self) -> Vec<f64> {
        let bends: Vec<Option<Bend>> = (0..self.corners.len()).map(|i| self.bend(i)).collect();
        let want: Vec<f64> = self.corners.iter().zip(&bends).map(|(c, b)| b.as_ref().filter(|_| c.radius > 0.0).map_or(0.0, |b| c.radius / b.tan)).collect();
        let cut = |(w, b): (&f64, &Option<Bend>)| match b {
            Some(b) if *w > 0.0 => {
                let share = |s: &Side| (s.long / (w + want[s.with])).min(1.0);
                w * share(&b.before).min(share(&b.after))
            }
            _ => 0.0,
        };
        want.iter().zip(&bends).map(cut).collect()
    }

    /// The arc in place of corner `i`, from its side before to the one after.
    fn arc(&self, i: usize, cut: f64) -> [Vec2; ROUND_POINTS] {
        let at = self.corners[i].at;
        let Some(b) = Some(cut).filter(|c| *c > 0.0).and_then(|_| self.bend(i)) else { return [at; ROUND_POINTS] };
        let way = |s: &Side| -> Vec2 { [(s.to[0] - at[0]) / s.long, (s.to[1] - at[1]) / s.long] };
        let (p, q) = (way(&b.before), way(&b.after));
        let (from, to) = ([at[0] + p[0] * cut, at[1] + p[1] * cut], [at[0] + q[0] * cut, at[1] + q[1] * cut]);
        let (r, half) = (cut * b.tan, b.tan.atan());
        let mid = [p[0] + q[0], p[1] + q[1]];
        let out = r / half.sin() / hypot2(mid[0], mid[1]);
        let center = [at[0] + mid[0] * out, at[1] + mid[1] * out];
        // It turns as the outline does, by what is left of a half turn.
        let turn = (std::f64::consts::PI - 2.0 * half) * if q[0] * p[1] - q[1] * p[0] > 0.0 { 1.0 } else { -1.0 };
        let spoke = [from[0] - center[0], from[1] - center[1]];
        std::array::from_fn(|k| {
            if k == 0 {
                return from;
            }
            if k == ROUND_POINTS - 1 {
                return to;
            }
            let (s, c) = (turn * k as f64 / (ROUND_POINTS - 1) as f64).sin_cos();
            [center[0] + spoke[0] * c - spoke[1] * s, center[1] + spoke[0] * s + spoke[1] * c]
        })
    }

    /// The points it is made of, each with its corner's place in the list: one a sharp corner, five a round one; of one that stands on a half's
    /// middle only those of this half. A radius that its sides have no room for is as large as they have. `round`: corners that get their five
    /// points all the same, in one place when they are sharp, as every section of a form has as many.
    pub fn points(&self, round: &dyn Fn(&Text) -> bool) -> Vec<(Vec2, usize)> {
        let (cuts, last, middle) = (self.cuts(), self.corners.len().saturating_sub(1), (ROUND_POINTS - 1) / 2);
        let mut out = vec![];
        for (i, c) in self.corners.iter().enumerate() {
            if cuts[i] == 0.0 && !round(&c.id) {
                out.push((c.at, i));
                continue;
            }
            let all = self.arc(i, cuts[i]);
            let mine = match self.half && self.closed && on_middle(&c.at) {
                true if i == 0 => &all[middle..],
                true if i == last => &all[..=middle],
                _ => &all[..],
            };
            out.extend(mine.iter().map(|p| (if self.half { [p[0].max(0.0), p[1]] } else { *p }, i)));
        }
        out
    }

    /// The way round all of it: a half with its image, which has the same corners.
    pub fn round(&self, round: &dyn Fn(&Text) -> bool) -> Vec<(Vec2, usize)> {
        let mut own = self.points(round);
        if self.half {
            let last = own.len().saturating_sub(1);
            let image: Vec<(Vec2, usize)> = own.iter().enumerate().filter(|(i, p)| !((*i == 0 || *i == last) && on_middle(&p.0))).map(|(_, p)| (mirror(&p.0), p.1)).collect();
            own.extend(image.into_iter().rev());
        }
        own
    }

    /// Why nothing can be made of it, or None. A form may have neighbors in one place, so it heeds `Crosses` alone.
    pub fn why_not(&self) -> Option<WhyNot> {
        let sharp = Outline { corners: self.corners.iter().map(|c| OutlineCorner { radius: 0.0, ..c.clone() }).collect(), ..self.clone() };
        let all: Vec<Vec2> = sharp.round(&|_| false).into_iter().map(|p| p.0).collect();
        let mut line: Vec<Vec2> = all.iter().enumerate().filter(|(i, p)| *i == 0 || far(&all[i - 1], p) > SHORT_FT).map(|(_, p)| *p).collect();
        while self.closed && line.len() > 1 && far(&line[0], &line[line.len() - 1]) <= SHORT_FT {
            line.pop();
        }
        let n = line.len();
        let sides = if self.closed { n } else { n.saturating_sub(1) };
        for i in 0..sides {
            let (a, b) = (&line[i], &line[(i + 1) % n]);
            // The next side may not go back over this one.
            if n > 2 && (self.closed || i + 2 < n) {
                let c = &line[(i + 2) % n];
                if turn(a, b, c).abs() <= ON_FT * far(a, b) && (c[0] - b[0]) * (b[0] - a[0]) + (c[1] - b[1]) * (b[1] - a[1]) < 0.0 {
                    return Some(WhyNot::Crosses);
                }
            }
            for k in i + 2..sides {
                if !(self.closed && (k + 1) % n == i) && meet(a, b, &line[k], &line[(k + 1) % n]) {
                    return Some(WhyNot::Crosses);
                }
            }
        }
        (n < all.len() || n < if self.closed { 3 } else { 2 }).then_some(WhyNot::Short)
    }
}

/// Twice the area of a triangle, over 0 where it turns left.
fn turn(a: &Vec2, b: &Vec2, c: &Vec2) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

/// Whether two sides have a place in common, their ends included.
fn meet(a: &Vec2, b: &Vec2, c: &Vec2, d: &Vec2) -> bool {
    let between = |p: &Vec2, q: &Vec2, x: &Vec2| (0..2).all(|k| p[k].min(q[k]) - ON_FT <= x[k] && x[k] <= p[k].max(q[k]) + ON_FT);
    let zero = |t: f64, p: &Vec2, q: &Vec2| t.abs() <= ON_FT * far(p, q);
    let (t1, t2, t3, t4) = (turn(a, b, c), turn(a, b, d), turn(c, d, a), turn(c, d, b));
    if zero(t1, a, b) && between(a, b, c) || zero(t2, a, b) && between(a, b, d) || zero(t3, c, d) && between(c, d, a) || zero(t4, c, d) && between(c, d, b) {
        return true;
    }
    // Both on one line, one after the other: which side the rounding puts them on says nothing.
    if zero(t1, a, b) && zero(t2, a, b) || zero(t3, c, d) && zero(t4, c, d) {
        return false;
    }
    (t1 > 0.0) != (t2 > 0.0) && (t3 > 0.0) != (t4 > 0.0)
}

// ------------------------------------------------------------------ the text

#[cfg(test)]
mod tests {
    use super::*;

    /// Corners c1, c2, ... at (u, v) with a radius.
    fn drawn(half: bool, at: &[(f64, f64, f64)]) -> Outline {
        let corners = at.iter().enumerate().map(|(i, (u, v, radius))| OutlineCorner { id: Text::from(format!("c{}", i + 1)), at: [*u, *v], radius: *radius }).collect();
        Outline { corners, closed: true, half, extra: None }
    }
    fn near(a: &[Vec2], b: &[(f64, f64)]) {
        assert_eq!(a.len(), b.len(), "{a:?}");
        assert!(a.iter().zip(b).all(|(p, q)| (p[0] - q.0).abs() < 1e-9 && (p[1] - q.1).abs() < 1e-9), "{a:?} isn't {b:?}");
    }
    const SHARP: &dyn Fn(&Text) -> bool = &|_| false;

    // The same cases, with the same numbers, as packages/app/test/outline-model.test.ts.
    #[test]
    fn a_round_corner_is_five_points_and_touches_both_sides() {
        let o = drawn(false, &[(0.0, 0.0, 0.0), (4.0, 0.0, 1.0), (4.0, 4.0, 0.0), (0.0, 4.0, 0.0)]);
        let all: Vec<Vec2> = o.points(SHARP).iter().map(|p| p.0).collect();
        let (s, c) = (std::f64::consts::FRAC_PI_8.sin(), std::f64::consts::FRAC_PI_8.cos());
        let h = std::f64::consts::FRAC_1_SQRT_2;
        near(&all, &[(0.0, 0.0), (3.0, 0.0), (3.0 + s, 1.0 - c), (3.0 + h, 1.0 - h), (3.0 + c, 1.0 - s), (4.0, 1.0), (4.0, 4.0), (0.0, 4.0)]);
    }

    #[test]
    fn a_radius_is_never_larger_than_its_sides_allow() {
        // Two corners that both want more than the side between them share it by what they want.
        let o = drawn(false, &[(0.0, 0.0, 0.0), (4.0, 0.0, 6.0), (4.0, 3.0, 2.0), (0.0, 3.0, 0.0)]);
        let all: Vec<Vec2> = o.points(SHARP).iter().map(|p| p.0).collect();
        // 6 + 2 of 3 ft: 2.25 and 0.75.
        assert!((all[5][1] - 2.25).abs() < 1e-9 && (all[1][0] - 1.75).abs() < 1e-9, "{all:?}");
        assert!((all[6][1] - 2.25).abs() < 1e-9 && (all[10][0] - 3.25).abs() < 1e-9, "{all:?}");
    }

    #[test]
    fn a_half_closes_over_the_middle() {
        let off = drawn(true, &[(2.0, 0.0, 0.0), (2.0, 3.0, 0.0)]);
        near(&off.round(SHARP).iter().map(|p| p.0).collect::<Vec<_>>(), &[(2.0, 0.0), (2.0, 3.0), (-2.0, 3.0), (-2.0, 0.0)]);
        let on = drawn(true, &[(0.0, 0.0, 0.0), (2.0, 1.0, 0.0), (0.0, 3.0, 0.0)]);
        near(&on.round(SHARP).iter().map(|p| p.0).collect::<Vec<_>>(), &[(0.0, 0.0), (2.0, 1.0), (0.0, 3.0), (-2.0, 1.0)]);
        // Rounded on the middle, a half has three of the five points and the whole all five.
        let keel = drawn(true, &[(0.0, 0.0, 0.5), (2.0, 1.0, 0.0), (0.0, 3.0, 0.0)]);
        assert_eq!((keel.points(SHARP).len(), keel.round(SHARP).len()), (5, 8));
        assert!(keel.points(SHARP)[0].0[0] < 1e-9 && keel.points(SHARP)[0].0[1] > 0.0);
    }

    #[test]
    fn a_corner_kept_round_has_its_five_points_in_one_place() {
        let o = drawn(true, &[(2.0, 0.0, 0.0), (2.0, 3.0, 0.0)]);
        let all = o.points(&|id| *id == *"c2");
        assert_eq!(all.iter().map(|p| p.1).collect::<Vec<_>>(), [0, 1, 1, 1, 1, 1]);
        assert!(all[1..].iter().all(|p| p.0 == [2.0, 3.0]));
    }

    #[test]
    fn crossing_and_short_ones_are_told() {
        assert_eq!(drawn(false, &[(0.0, 0.0, 0.0), (2.0, 0.0, 0.0), (2.0, 2.0, 0.0), (0.0, 2.0, 0.0)]).why_not(), None);
        assert_eq!(drawn(false, &[(0.0, 0.0, 0.0), (2.0, 2.0, 0.0), (2.0, 0.0, 0.0), (0.0, 2.0, 0.0)]).why_not(), Some(WhyNot::Crosses));
        assert_eq!(drawn(false, &[(0.0, 0.0, 0.0), (2.0, 0.0, 0.0), (2.0, 0.001, 0.0), (0.0, 2.0, 0.0)]).why_not(), Some(WhyNot::Short));
        assert_eq!(drawn(true, &[(2.0, 0.0, 0.0), (1.0, 2.0, 0.0), (3.0, 1.0, 0.0), (0.0, 1.0, 0.0)]).why_not(), Some(WhyNot::Crosses));
        // Sides in a row on one line, as a tapering hull's flank has them.
        let row = [(163.52, -33.38002754992853, 0.0), (194.18, -23.413592663807773, 0.0), (224.84, -13.44715777768702, 0.0), (255.5, -3.4807228915662666, 0.0), (0.0, 60.0, 0.0)];
        assert_eq!(drawn(false, &row).why_not(), None);
        // A side that goes back over the one before it.
        assert_eq!(drawn(false, &[(0.0, 0.0, 0.0), (3.0, 0.0, 0.0), (1.0, 0.0, 0.0), (1.0, 2.0, 0.0)]).why_not(), Some(WhyNot::Crosses));
    }
}
