// SPDX-License-Identifier: MIT
//! A part's section as its sides, to ask distances of, and the outline round some areas of a map (interior/plan.rs).

use crate::geometry::section::slice::SectionPart;
use crate::geometry::section::TOUCH_FT;
use crate::interior::plan::{PlanArea, PlanMap};
use crate::js::jsmath::{atan2, hypot2};
use crate::js::jsnum::{js_max, js_min};
use crate::vec3::{area_twice, clamp01, cross2, Vec2};
use std::collections::BTreeMap;
use std::f64::consts::TAU;
use std::ops::Range;

/// Sides that follow one another share a box, this many of them.
const RUN: usize = 16;
/// How near the deepest place found is to the deepest there is.
const DEPTH_TOL_FT: f64 = 0.005;
/// The most places looked at for the deepest one.
const MOST_LOOKS: usize = 20_000;
/// Two surfaces face each other at a place when the way back is no shorter than this share of the way there: up to 18 degrees from parallel.
const FACING: f64 = 0.95;
/// Between its corners a side is looked at every foot, at the most so many times.
const MOST_ON_SIDE: f64 = 40.0;

type Rect = [Vec2; 2];
type Side = [Vec2; 2];

/// Two places, one on each of two outlines, and how far apart they are, or how deep the first lies in the other's part.
#[derive(Clone, Copy, Debug)]
pub(super) struct Near {
    pub ft: f64,
    pub here: Vec2,
    pub there: Vec2,
}

impl Near {
    fn of(here: Vec2, there: Vec2) -> Near {
        Near { ft: apart(&here, &there), here, there }
    }

    /// The same seen from the other outline.
    pub fn turned(self) -> Near {
        Near { ft: self.ft, here: self.there, there: self.here }
    }
}

pub(super) struct Flat {
    sides: Vec<Side>,
    runs: Vec<(Rect, Range<usize>)>,
    pub rect: Rect,
    /// Whether the sides close round something: what is inside is the part.
    pub filled: bool,
}

pub(super) fn apart(a: &Vec2, b: &Vec2) -> f64 {
    hypot2(b[0] - a[0], b[1] - a[1])
}

/// The point a share `t` of the way from `a` to `b`.
fn on_way([a, b]: &Side, t: f64) -> Vec2 {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

/// The point of a side nearest to `p`.
fn foot(p: &Vec2, s: &Side) -> Vec2 {
    let way = [s[1][0] - s[0][0], s[1][1] - s[0][1]];
    let l2 = way[0] * way[0] + way[1] * way[1];
    if l2 > 0.0 { on_way(s, clamp01(((p[0] - s[0][0]) * way[0] + (p[1] - s[0][1]) * way[1]) / l2)) } else { s[0] }
}

fn rect_of<'a>(points: impl Iterator<Item = &'a Vec2>) -> Rect {
    points.fold([[f64::INFINITY; 2], [f64::NEG_INFINITY; 2]], |[lo, hi], p| [[js_min(lo[0], p[0]), js_min(lo[1], p[1])], [js_max(hi[0], p[0]), js_max(hi[1], p[1])]])
}

/// How far two boxes are apart; 0 for two that meet.
pub(super) fn rect_gap(a: &Rect, b: &Rect) -> f64 {
    let off = |k: usize| js_max(0.0, js_max(b[0][k] - a[1][k], a[0][k] - b[1][k]));
    hypot2(off(0), off(1))
}

/// Where two sides cross, each through the other.
fn crossing(a: &Side, b: &Side) -> Option<Vec2> {
    let side_of = |s: &Side, p: &Vec2| cross2(&[s[1][0] - s[0][0], s[1][1] - s[0][1]], &[p[0] - s[0][0], p[1] - s[0][1]]);
    let (a0, a1, b0, b1) = (side_of(b, &a[0]), side_of(b, &a[1]), side_of(a, &b[0]), side_of(a, &b[1]));
    ((a0 > 0.0) != (a1 > 0.0) && (b0 > 0.0) != (b1 > 0.0) && a0 != a1).then(|| on_way(a, a0 / (a0 - a1)))
}

/// The nearest places of two sides, and how far they run alongside each other: of two that do, the middle of where they do.
fn sides_near(a: &Side, b: &Side) -> (Near, f64) {
    if let Some(p) = crossing(a, b) {
        return (Near { ft: 0.0, here: p, there: p }, 0.0);
    }
    let all = [Near::of(a[0], foot(&a[0], b)), Near::of(a[1], foot(&a[1], b)), Near::of(foot(&b[0], a), b[0]), Near::of(foot(&b[1], a), b[1])];
    let least = all.iter().fold(f64::INFINITY, |m, n| js_min(m, n.ft));
    let (mut here, mut there, mut n, mut along) = ([0.0; 2], [0.0; 2], 0.0, 0.0);
    let first = all.iter().find(|x| x.ft <= least + 1e-6).map_or(a[0], |x| x.here);
    for x in all.iter().filter(|x| x.ft <= least + 1e-6) {
        for k in 0..2 {
            here[k] += x.here[k];
            there[k] += x.there[k];
        }
        along = js_max(along, apart(&first, &x.here));
        n += 1.0;
    }
    (Near { ft: least, here: here.map(|x| x / n), there: there.map(|x| x / n) }, along)
}

impl Flat {
    pub fn of(part: &SectionPart) -> Flat {
        let mut sides = vec![];
        for l in &part.loops {
            let p = l.corners();
            sides.extend(p.windows(2).map(|w| [w[0], w[1]]));
            if let (true, Some(first), Some(last)) = (l.closed, p.first(), p.last()) {
                sides.push([*last, *first]);
            }
        }
        let runs: Vec<(Rect, Range<usize>)> = (0..sides.len()).step_by(RUN).map(|i| i..(i + RUN).min(sides.len())).map(|r| (rect_of(sides[r.clone()].iter().flatten()), r)).collect();
        let rect = rect_of(sides.iter().flatten());
        Flat { sides, runs, rect, filled: part.loops.iter().any(|l| l.closed) }
    }

    /// Whether a point is inside; one on the outline may be either.
    pub fn holds(&self, p: &Vec2) -> bool {
        let mut inside = false;
        if self.filled && rect_gap(&[*p, *p], &self.rect) == 0.0 {
            for [a, b] in &self.sides {
                if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0] {
                    inside = !inside;
                }
            }
        }
        inside
    }

    /// The nearest place on the outline, and the side it is on.
    fn nearest(&self, p: &Vec2) -> (Near, Side) {
        let mut best = (Near { ft: f64::INFINITY, here: *p, there: *p }, [*p; 2]);
        for (rect, run) in &self.runs {
            if rect_gap(&[*p, *p], rect) >= best.0.ft {
                continue;
            }
            for s in &self.sides[run.clone()] {
                let n = Near::of(*p, foot(p, s));
                if n.ft < best.0.ft {
                    best = (n, *s);
                }
            }
        }
        best
    }

    /// The nearest places of the two outlines, `here` on this one: of several as near, where the two run alongside each other the farthest.
    pub fn nearest_to(&self, o: &Flat) -> Near {
        let mut pairs: Vec<(f64, &Range<usize>, &Range<usize>)> = self.runs.iter().flat_map(|(a, i)| o.runs.iter().map(move |(b, j)| (rect_gap(a, b), i, j))).collect();
        pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut best = Near { ft: f64::INFINITY, here: [0.0; 2], there: [0.0; 2] };
        let mut most = 0.0;
        for (least, i, j) in pairs {
            if least > best.ft + 1e-9 {
                break;
            }
            for a in &self.sides[i.clone()] {
                for b in &o.sides[j.clone()] {
                    let (n, along) = sides_near(a, b);
                    if n.ft < best.ft - 1e-9 || n.ft <= best.ft + 1e-9 && along > most + 1e-6 {
                        (best, most) = (n, along);
                    }
                }
            }
        }
        best
    }

    /// The place on this outline that lies deepest inside `o`, square to `o`'s outline, to 0.005 ft; None for one that nowhere lies deeper than a touch.
    ///
    /// How deep a point lies changes no faster than the point moves, and is no more than the way to any one side. So a piece of the outline is
    /// halved only as long as it could hold a deeper place than the best.
    pub fn deepest_in(&self, o: &Flat) -> Option<Near> {
        if !o.filled {
            return None;
        }
        let mut best: Option<Near> = None;
        let mut look = |p: &Vec2| {
            let (n, side) = o.nearest(p);
            let ft = if o.holds(p) { n.ft } else { -n.ft };
            if ft > best.map_or(TOUCH_FT, |b| b.ft) {
                best = Some(n);
            }
            (ft, side, best.map_or(TOUCH_FT, |b| b.ft))
        };
        let mut todo: Vec<Side> = self.sides.iter().filter(|s| rect_gap(&rect_of(s.iter()), &o.rect) == 0.0).copied().collect();
        // The deepest place is often a corner.
        todo.iter().flatten().for_each(|p| {
            look(p);
        });
        let mut looks = 0;
        while let Some(s) = todo.pop().filter(|_| looks < MOST_LOOKS) {
            looks += 1;
            let mid = on_way(&s, 0.5);
            let (ft, side, deepest) = look(&mid);
            let far = s.iter().fold(0.0, |m, e| js_max(m, apart(e, &foot(e, &side))));
            if js_min(ft + apart(&s[0], &mid), far) > deepest + DEPTH_TOL_FT {
                todo.extend([[s[0], mid], [mid, s[1]]]);
            }
        }
        best
    }

    /// Whether the way from a place on this outline goes on out of the part, and not back into it.
    pub fn is_ahead(&self, n: &Near) -> bool {
        n.ft > 2.0 * TOUCH_FT && !self.holds(&on_way(&[n.here, n.there], TOUCH_FT / n.ft))
    }

    /// Where the two outlines face each other and stand farthest apart, nearer than `up_to`; `free` says whether nothing else is between.
    pub fn widest_to(&self, o: &Flat, up_to: f64, free: impl Fn(&Near) -> bool) -> Option<Near> {
        let mut all: Vec<Near> = vec![];
        for (x, y, turn) in [(self, o, false), (o, self, true)] {
            for s in x.sides.iter().filter(|s| rect_gap(&rect_of(s.iter()), &y.rect) < up_to) {
                let steps = js_min(js_max(apart(&s[0], &s[1]).ceil(), 1.0), MOST_ON_SIDE);
                for i in 0..=steps as u32 {
                    let (n, _) = y.nearest(&on_way(s, f64::from(i) / steps));
                    if n.ft > TOUCH_FT && n.ft < up_to && !y.holds(&n.here) && x.nearest(&n.there).0.ft >= FACING * n.ft {
                        all.push(if turn { n.turned() } else { n });
                    }
                }
            }
        }
        all.sort_by(|a, b| b.ft.total_cmp(&a.ft));
        all.into_iter().find(free)
    }

    /// Whether the way between two places goes through this part, or crosses its line. A way along its surface doesn't.
    pub fn lies_between(&self, n: &Near) -> bool {
        let whole = [n.here, n.there];
        if rect_gap(&rect_of(whole.iter()), &self.rect) > 0.0 {
            return false;
        }
        let trim = js_min(TOUCH_FT / n.ft, 0.4);
        let way = [on_way(&whole, trim), on_way(&whole, 1.0 - trim)];
        let mid = on_way(&whole, 0.5);
        (self.holds(&mid) && self.nearest(&mid).0.ft > js_min(TOUCH_FT, n.ft / 4.0)) || self.sides.iter().any(|s| crossing(&way, s).is_some())
    }
}

/// An area's size in square feet, its holes taken off.
pub(super) fn area_of_cell(map: &PlanMap, c: &PlanArea) -> f64 {
    c.loops.iter().map(|l| area_twice(&l.iter().map(|i| map.points[*i as usize]).collect::<Vec<_>>()) / 2.0).sum()
}

/// The outlines round the areas of a map that `label` gives a number other than 0, as one: outer ones counterclockwise, holes clockwise. Each corner comes with the
/// number of the area inside, along the side that leaves it.
pub(super) fn border(map: &PlanMap, label: impl Fn(&PlanArea) -> u8) -> Vec<Vec<(u32, u8)>> {
    let mut sides: BTreeMap<(u32, u32), u8> = BTreeMap::new();
    for c in &map.cells {
        let l = label(c);
        for ring in c.loops.iter().filter(|_| l != 0) {
            for (a, b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
                // A side with such an area on both sides is inside.
                if sides.remove(&(*b, *a)).is_none() {
                    sides.insert((*a, *b), l);
                }
            }
        }
    }
    let mut out = vec![];
    while let Some((&(start, next), _)) = sides.first_key_value() {
        let (mut a, mut b) = (start, next);
        let mut ring = vec![];
        while let Some(l) = sides.remove(&(a, b)) {
            ring.push((a, l));
            if b == start {
                break;
            }
            // Where outlines meet in a corner, the first side clockwise from the way back keeps to one of them.
            let at = |i: u32| map.points[i as usize];
            let way = |to: u32| atan2(at(to)[1] - at(b)[1], at(to)[0] - at(b)[0]);
            let turn = |to: u32| {
                let t = way(a) - way(to);
                if t <= 0.0 { t + TAU } else { t }
            };
            let Some(to) = sides.range((b, 0)..=(b, u32::MAX)).map(|(k, _)| k.1).min_by(|x, y| turn(*x).total_cmp(&turn(*y))) else { break };
            (a, b) = (b, to);
        }
        out.push(ring);
    }
    out
}
