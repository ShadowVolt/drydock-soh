// SPDX-License-Identifier: MIT
//! A body's points, lines and areas with their neighbors, for reading (`Net`), and what everything built on it goes by: where a line runs on, what a side of an
//! area is, which areas a ring crosses, what lies on the other side of a body that is kept alike, and the body as it is in the ship.
//!
//! - **Runs on.** At a point marked corner nothing does. Of exactly two hard lines at a point each runs on into the other. One hard line among four and the
//!   line across run on into each other, so that an edge fades out into a smooth skin without a pinch, and the two beside it don't, so that the skin there stays flat. Else a soft line runs on only where no hard line is: of two lines into the other, of four into the one with which it shares no area, of three into another if the two are within 10 degrees of
//!   straight, by their own handles where they have some.
//! - **A line on an open rim counts as hard,** as it has one area beside it.
//! - **A side of an area** is a line, or several: two neighbors are one side where the first runs on into the second, or where the corner between them opens to 170
//!   degrees or more, but for an area of four points where no line runs on or all are straight, which has four sides at any angle. An area all of whose lines run on, as the end of a cylinder, has one side and no corner.
//! - **The tools work in the ship's coordinates.** `placed` works a body's frame into its points, and `unplaced` takes it out again. What a tool didn't touch
//!   comes back bit for bit.
//! - **The curves are made in the body's own frame** all the same: `made_at` and its like give what the rules look at, `out` leads back.

use crate::build::hull::frames::point_text;
use crate::build::hull::symmetry::Symmetry;
use crate::companion::body::{BodyArea, BodyDrawing, BodyLine, BodyPoint, MOST_AREAS, MOST_STEPS};
use crate::format::errors::SohError;
use crate::geometry::rasterise::{fuzzy_eq, FUZZ};
use crate::model::mat4::{apply_point, determinant3, identity, invert_affine, Mat4};
use crate::vec3::{cross, distance, dot, length, newell, sub, unit_recip_or_zero as unit, Vec3};
use std::collections::{HashMap, HashSet};

/// cos 10°: what turns less than 10 degrees runs on, and is no corner.
const COS_STRAIGHT: f64 = 0.984_807_753_012_208;
/// A point is the mirror image of another within this.
const IMAGE_FT: f64 = 0.005;
/// A ring that comes this near to the end of a line, as a share of the line, goes through the point there.
const AT_END: f64 = 1e-6;

/// A body with its neighbors. Its maps are only for looking up: what goes over all of them goes by the lists, whose order is the record's.
pub struct Net<'a> {
    pub body: &'a BodyDrawing,
    points: HashMap<u32, usize>,
    lines: HashMap<u32, usize>,
    areas: HashMap<u32, usize>,
    /// Lines by their ends, the lower first.
    between: HashMap<[u32; 2], usize>,
    at_point: Vec<Vec<u32>>,
    beside: Vec<Vec<u32>>,
    /// The line that each runs on into, at its first end and at its second.
    on: Vec<[Option<u32>; 2]>,
    /// The points where the curves are made.
    made: Vec<Vec3>,
    /// From there to the body's coordinates, and back.
    ways: Option<[Mat4; 2]>,
}

/// A place on a line: the share of the way from its first end to its second.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct OnLine {
    pub line: u32,
    pub at: f64,
}

/// An area that a ring crosses, from one side to the side across from it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Crossed {
    pub area: u32,
    pub enter: OnLine,
    pub leave: OnLine,
}

/// Whether a ring closed on itself. Else it runs from its first area's `enter` to its last one's `leave`.
pub fn closes(ring: &[Crossed]) -> bool {
    ring.first().zip(ring.last()).is_some_and(|(a, z)| a.enter.line == z.leave.line && (a.enter.at - z.leave.at).abs() < AT_END)
}

fn no<T>(why: String) -> Result<T, SohError> {
    Err(SohError::new(why))
}

pub(super) fn pair(a: u32, b: u32) -> [u32; 2] {
    [a.min(b), a.max(b)]
}

/// `v` under the upper 3x3 of `m`: a way, not a place, and as long as it comes out.
pub fn way_by(m: &Mat4, v: &Vec3) -> Vec3 {
    std::array::from_fn(|r| m[4 * r] * v[0] + m[4 * r + 1] * v[1] + m[4 * r + 2] * v[2])
}

/// The first two points in one place, by their ids.
fn first_double(points: &[BodyPoint]) -> Option<[u32; 2]> {
    let cell = |x: f64| (x / (4.0 * FUZZ)).floor() as i64;
    let mut there: HashMap<[i64; 3], Vec<usize>> = HashMap::with_capacity(points.len());
    for (i, p) in points.iter().enumerate() {
        let (lo, hi) = (p.at.map(|x| cell(x - FUZZ)), p.at.map(|x| cell(x + FUZZ)));
        for x in lo[0]..=hi[0] {
            for y in lo[1]..=hi[1] {
                for z in lo[2]..=hi[2] {
                    if let Some(j) = there.get(&[x, y, z]).and_then(|l| l.iter().find(|j| fuzzy_eq(&points[**j].at, &p.at))) {
                        return Some([points[*j].id, p.id]);
                    }
                }
            }
        }
        there.entry(p.at.map(cell)).or_default().push(i);
    }
    None
}

impl<'a> Net<'a> {
    /// The net of a body, or why it can't be one.
    pub fn of(b: &'a BodyDrawing) -> Result<Net<'a>, SohError> {
        if b.areas.is_empty() {
            return no("it has no faces".to_owned());
        }
        if b.areas.len() > MOST_AREAS {
            return no(format!("a body has at most {MOST_AREAS} faces, not {}", b.areas.len()));
        }
        let mut seen = HashSet::new();
        let all = b.points.iter().map(|p| p.id).chain(b.lines.iter().map(|l| l.id)).chain(b.areas.iter().map(|a| a.id)).chain(b.steps.iter().map(|s| s.id));
        for id in all {
            if !seen.insert(id) {
                return no(format!("the id {id} is given twice"));
            }
            if id == 0 || id >= b.next {
                return no(format!("the id {id} isn't one of those given so far, which are 1 to {}", b.next.saturating_sub(1)));
            }
        }
        if let Some(p) = b.points.iter().find(|p| !p.at.iter().all(|x| x.is_finite())) {
            return no(format!("the place of point {} isn't three numbers", p.id));
        }
        if let Some([p, q]) = first_double(&b.points) {
            let at = b.points.iter().find(|x| x.id == p).map_or([0.0; 3], |x| apply_point(&b.frame, &x.at));
            // By where they are: nobody sees the ids.
            return no(format!("two of its points ({p} and {q}) are in one place, at {}", point_text(&at)));
        }
        let points: HashMap<u32, usize> = b.points.iter().enumerate().map(|(i, p)| (p.id, i)).collect();
        let mut at_point: Vec<Vec<u32>> = vec![vec![]; b.points.len()];
        let mut between = HashMap::with_capacity(b.lines.len());
        for (i, l) in b.lines.iter().enumerate() {
            for p in l.ends {
                match points.get(&p) {
                    Some(k) => at_point[*k].push(l.id),
                    None => return no(format!("edge {} ends at point {p}, and there is no such point", l.id)),
                }
            }
            if l.ends[0] == l.ends[1] {
                return no(format!("edge {} ends where it begins, at point {}", l.id, l.ends[0]));
            }
            if let Some(j) = between.insert(pair(l.ends[0], l.ends[1]), i) {
                let other: &BodyLine = &b.lines[j];
                return no(format!("edges {} and {} have the same two points", other.id, l.id));
            }
            if !l.handles.iter().flatten().flatten().all(|x| x.is_finite()) {
                return no(format!("the handles of edge {} aren't numbers", l.id));
            }
            if l.steps.is_some_and(|n| n == 0 || n > MOST_STEPS) {
                return no(format!("edge {} can have 1 to {MOST_STEPS} steps", l.id));
            }
        }
        let mut beside: Vec<Vec<u32>> = vec![vec![]; b.lines.len()];
        let mut ways_round: Vec<[bool; 2]> = vec![[false; 2]; b.lines.len()];
        for a in &b.areas {
            let n = a.ring.len();
            if n < 3 {
                return no(format!("face {} has {n} points, and it takes three", a.id));
            }
            let mut ring = a.ring.clone();
            ring.sort_unstable();
            if let Some(w) = ring.windows(2).find(|w| w[0] == w[1]) {
                return no(format!("face {} goes through point {} twice", a.id, w[0]));
            }
            if let Some(p) = a.ring.iter().find(|p| !points.contains_key(p)) {
                return no(format!("face {} goes through point {p}, and there is no such point", a.id));
            }
            if !a.inner.iter().flatten().flatten().all(|x| x.is_finite()) {
                return no(format!("the inner points of face {} aren't numbers", a.id));
            }
            for k in 0..n {
                let (p, q) = (a.ring[k], a.ring[(k + 1) % n]);
                let Some(i) = between.get(&pair(p, q)).copied() else { return no(format!("face {} goes from point {p} to point {q}, and there is no edge between them", a.id)) };
                if beside[i].len() == 2 {
                    return no(format!("edge {} has three faces beside it: {}, {} and {}", b.lines[i].id, beside[i][0], beside[i][1], a.id));
                }
                let way = usize::from(b.lines[i].ends[0] != p);
                if ways_round[i][way] {
                    return no(format!("faces {} and {} lie on edge {} back to front", beside[i][0], a.id, b.lines[i].id));
                }
                ways_round[i][way] = true;
                beside[i].push(a.id);
            }
        }
        if let Some(i) = beside.iter().position(Vec::is_empty) {
            return no(format!("edge {} has no face beside it", b.lines[i].id));
        }
        if let Some(i) = at_point.iter().position(Vec::is_empty) {
            return no(format!("point {} has no edge", b.points[i].id));
        }
        let ways = b.shaped.map(|m| Ok::<_, SohError>([m, invert_affine(&m)?])).transpose()?;
        let made = b.points.iter().map(|p| ways.as_ref().map_or(p.at, |w| apply_point(&w[1], &p.at))).collect();
        let lines = b.lines.iter().enumerate().map(|(i, l)| (l.id, i)).collect();
        let areas = b.areas.iter().enumerate().map(|(i, a)| (a.id, i)).collect();
        let mut net = Net { body: b, points, lines, areas, between, at_point, beside, on: vec![], made, ways };
        net.on = b.lines.iter().map(|l| l.ends.map(|p| net.found_on(l, p))).collect();
        Ok(net)
    }

    // -------------------------------------------------------------- by id

    pub fn point(&self, id: u32) -> Option<&'a BodyPoint> {
        self.points.get(&id).map(|i| &self.body.points[*i])
    }

    pub fn line_by(&self, id: u32) -> Option<&'a BodyLine> {
        self.lines.get(&id).map(|i| &self.body.lines[*i])
    }

    pub fn area(&self, id: u32) -> Option<&'a BodyArea> {
        self.areas.get(&id).map(|i| &self.body.areas[*i])
    }

    /// The line between two points.
    pub fn line(&self, a: u32, b: u32) -> Option<&'a BodyLine> {
        self.between.get(&pair(a, b)).map(|i| &self.body.lines[*i])
    }

    /// Where a point of the net is.
    pub fn at(&self, point: u32) -> Vec3 {
        self.point(point).map_or([f64::NAN; 3], |p| p.at)
    }

    /// The lines at a point, in the record's order.
    pub fn lines_at(&self, point: u32) -> &[u32] {
        self.points.get(&point).map_or(&[], |i| &self.at_point[*i])
    }

    /// The areas beside a line: one or two.
    pub fn beside(&self, line: u32) -> &[u32] {
        self.lines.get(&line).map_or(&[], |i| &self.beside[*i])
    }

    /// The areas at a point, each once.
    pub fn areas_at(&self, point: u32) -> Vec<u32> {
        let mut out = vec![];
        for a in self.lines_at(point).iter().flat_map(|l| self.beside(*l)) {
            if !out.contains(a) {
                out.push(*a);
            }
        }
        out
    }

    /// The lines round an area, the first from its ring's first point to its second.
    pub fn lines_of(&self, area: u32) -> Vec<u32> {
        let Some(a) = self.area(area) else { return vec![] };
        let n = a.ring.len();
        (0..n).filter_map(|k| self.line(a.ring[k], a.ring[(k + 1) % n])).map(|l| l.id).collect()
    }

    /// Whether an area's ring goes along a line from the line's first end to its second.
    pub fn goes_along(&self, area: u32, line: u32) -> bool {
        let (Some(a), Some(l)) = (self.area(area), self.line_by(line)) else { return false };
        let n = a.ring.len();
        (0..n).any(|k| a.ring[k] == l.ends[0] && a.ring[(k + 1) % n] == l.ends[1])
    }

    /// Whether a line is hard, by its word or as part of an open rim.
    pub fn is_hard(&self, line: u32) -> bool {
        self.line_by(line).is_some_and(|l| l.hard) || self.beside(line).len() < 2
    }

    // -------------------------------------------------------------- where the curves are made

    /// Where a point is in the frame in which the curves are made.
    pub fn made_at(&self, point: u32) -> Vec3 {
        self.points.get(&point).map_or([f64::NAN; 3], |i| self.made[*i])
    }

    /// A way of the record's (a handle, an inner point's) in that frame.
    pub fn made_way(&self, v: &Vec3) -> Vec3 {
        self.ways.as_ref().map_or(*v, |w| way_by(&w[1], v))
    }

    /// A place in that frame, in the body's coordinates.
    pub fn out(&self, p: &Vec3) -> Vec3 {
        self.ways.as_ref().map_or(*p, |w| apply_point(&w[0], p))
    }

    /// A way in that frame, in the body's coordinates.
    pub fn out_way(&self, v: &Vec3) -> Vec3 {
        self.ways.as_ref().map_or(*v, |w| way_by(&w[0], v))
    }

    // -------------------------------------------------------------- how lines run on, and what a side is

    /// The line that a line runs on into at one of its ends.
    pub fn runs_on(&self, line: u32, at: u32) -> Option<u32> {
        let i = *self.lines.get(&line)?;
        let end = self.body.lines[i].ends.iter().position(|p| *p == at)?;
        self.on[i][end]
    }

    fn found_on(&self, l: &BodyLine, at: u32) -> Option<u32> {
        if self.point(at)?.corner {
            return None;
        }
        let all = self.lines_at(at);
        let hard: Vec<u32> = all.iter().copied().filter(|x| self.is_hard(*x)).collect();
        let other = |two: &[u32]| if two.len() == 2 { two.iter().copied().find(|x| *x != l.id) } else { None };
        // A hard line that ends among three soft ones fades out there: it and the line across run on into each other. The two others don't, or the flat skin beside the
        // hard line would swell.
        if hard.len() > 1 || (hard.len() == 1 && all.len() != 4) {
            return other(&hard).filter(|_| hard.contains(&l.id));
        }
        match all.len() {
            2 => other(all),
            3 => {
                // The straightest two of them: by the handle that a line has here in the record, as the two halves of a bent line have where a third one ends on it, else by the
                // straight way. Never by the curve that the rules make, as those ask this.
                let way = |x: u32| {
                    let Some(x) = self.line_by(x) else { return [0.0; 3] };
                    let end = usize::from(x.ends[0] != at);
                    let own = x.handles.filter(|_| !x.straight).map_or([0.0; 3], |h| unit(&self.made_way(&h[end])));
                    if own != [0.0; 3] { own } else { unit(&sub(&self.made_at(x.ends[1 - end]), &self.made_at(at))) }
                };
                let turn = |two: &[u32; 2]| -dot(&way(two[0]), &way(two[1]));
                let mut best = [all[0], all[1]];
                for two in [[all[0], all[2]], [all[1], all[2]]] {
                    if turn(&two) > turn(&best) {
                        best = two;
                    }
                }
                other(&best).filter(|_| best.contains(&l.id) && turn(&best) >= COS_STRAIGHT)
            }
            4 => {
                let mine = self.beside(l.id);
                let mut across = all.iter().copied().filter(|x| *x != l.id && !self.beside(*x).iter().any(|a| mine.contains(a)));
                let one = across.next().filter(|_| across.next().is_none())?;
                (hard.is_empty() || hard[0] == l.id || hard[0] == one).then_some(one)
            }
            _ => None,
        }
    }

    /// Whether an area has a corner at the `k`th point of its ring: `n` is the way it faces.
    fn has_corner(&self, ring: &[u32], lines: &[u32], k: usize, n: &Vec3) -> bool {
        let len = ring.len();
        let (before, p, after) = (ring[(k + len - 1) % len], ring[k], ring[(k + 1) % len]);
        if self.runs_on(lines[(k + len - 1) % len], p) == Some(lines[k]) {
            return false;
        }
        let (a, b) = (unit(&sub(&self.made_at(p), &self.made_at(before))), unit(&sub(&self.made_at(after), &self.made_at(p))));
        // It opens wider the less the ring turns there; a turn the other way opens it past 180 degrees.
        dot(&a, &b) < COS_STRAIGHT && dot(&cross(&a, &b), n) > 0.0
    }

    /// An area's sides, each with the point it begins at. An area without a corner is one side, from its ring's first point on.
    fn parted(&self, area: u32) -> Vec<(u32, Vec<u32>)> {
        let Some(a) = self.area(area) else { return vec![] };
        let lines = self.lines_of(area);
        let len = a.ring.len();
        // The way the ring itself faces: in a mirrored frame that is inward, and its corners turn with it.
        let n = newell(&a.ring.iter().map(|p| self.made_at(*p)).collect::<Vec<_>>());
        // Four points between which no line runs on are four corners, however wide one opens: with fewer the area would have to be parted. Straight lines have no bend to
        // run on with, as those round a loose panel, two hard ones at each point.
        let straight = |l: &u32| self.line_by(*l).is_some_and(|l| l.straight);
        let four = len == 4 && (lines.iter().all(straight) || (0..4).all(|k| self.runs_on(lines[(k + 3) % 4], a.ring[k]) != Some(lines[k])));
        let corner: Vec<bool> = (0..len).map(|k| four || self.has_corner(&a.ring, &lines, k, &n)).collect();
        let Some(first) = corner.iter().position(|c| *c) else { return vec![(a.ring[0], lines)] };
        let mut out: Vec<(u32, Vec<u32>)> = vec![];
        for k in (0..len).map(|i| (first + i) % len) {
            match out.last_mut() {
                Some(side) if !corner[k] => side.1.push(lines[k]),
                _ => out.push((a.ring[k], vec![lines[k]])),
            }
        }
        out
    }

    /// An area's sides in the order of its ring, each of one line or more.
    pub fn sides(&self, area: u32) -> Vec<Vec<u32>> {
        self.parted(area).into_iter().map(|x| x.1).collect()
    }

    /// Where each of an area's sides begins.
    pub fn corners(&self, area: u32) -> Vec<u32> {
        self.parted(area).into_iter().map(|x| x.0).collect()
    }

    /// Where each line of a side begins along it, and 1 for its end: by the straight lengths between the points. The skin and the rings both go by this.
    pub fn shares(&self, side: &[u32]) -> Vec<f64> {
        let far = |l: &u32| self.line_by(*l).map_or(0.0, |l| distance(&self.made_at(l.ends[0]), &self.made_at(l.ends[1])));
        let whole: f64 = side.iter().map(far).sum();
        let mut at = 0.0;
        let mut out = vec![0.0];
        for (i, l) in side.iter().enumerate() {
            at += far(l);
            out.push(if i + 1 == side.len() { 1.0 } else { at / whole });
        }
        out
    }

    /// A line with those it runs on into, both ways: what a loop pick takes. They come in order from one end to the other; where they close, from the line given on.
    pub fn run_of(&self, line: u32) -> Vec<u32> {
        let Some(l) = self.line_by(line) else { return vec![] };
        let mut seen = HashSet::from([line]);
        let mut way = |from: u32| {
            let (mut now, mut at, mut out) = (line, from, vec![]);
            while let Some(next) = self.runs_on(now, at).filter(|n| seen.insert(*n)).and_then(|n| self.line_by(n)) {
                out.push(next.id);
                (now, at) = (next.id, if next.ends[0] == at { next.ends[1] } else { next.ends[0] });
            }
            out
        };
        let (on, mut all) = (way(l.ends[1]), way(l.ends[0]));
        all.reverse();
        all.push(line);
        all.extend(on);
        all
    }

    // -------------------------------------------------------------- rings

    /// The areas that a ring through a line crosses, `at` the share of the way from the line's first end to its second: into an area by one side, out by the
    /// side across from it, at the same share of both. It ends at an area without four sides, at an open rim, at a point that is there already, and at itself.
    /// The areas come in the order it goes through them, from one end of the ring to the other; a ring that closes begins at the line given.
    pub fn ring_from(&self, line: u32, at: f64) -> Vec<Crossed> {
        let from = OnLine { line, at };
        let beside = self.beside(line);
        let mut seen = HashSet::new();
        let mut out = beside.first().map_or(vec![], |a| self.walked(from, *a, &mut seen));
        if closes(&out) {
            return out;
        }
        let back = beside.get(1).map_or(vec![], |a| self.walked(from, *a, &mut seen));
        let mut all: Vec<Crossed> = back.into_iter().rev().map(|c| Crossed { enter: c.leave, leave: c.enter, ..c }).collect();
        all.append(&mut out);
        all
    }

    fn walked(&self, from: OnLine, area: u32, seen: &mut HashSet<u32>) -> Vec<Crossed> {
        let (mut enter, mut area) = (from, area);
        let mut out = vec![];
        while !seen.contains(&area) {
            let Some(leave) = self.across(area, enter) else { break };
            seen.insert(area);
            out.push(Crossed { area, enter, leave });
            if leave.line == from.line || leave.at <= 0.0 || leave.at >= 1.0 {
                break;
            }
            let Some(next) = self.beside(leave.line).iter().copied().find(|a| *a != area) else { break };
            (enter, area) = (leave, next);
        }
        out
    }

    /// Where a ring that comes into an area leaves it. None for an area without four sides.
    fn across(&self, area: u32, enter: OnLine) -> Option<OnLine> {
        let sides = self.sides(area);
        if sides.len() != 4 {
            return None;
        }
        let k = sides.iter().position(|s| s.contains(&enter.line))?;
        let (from, to) = (&sides[k], &sides[(k + 2) % 4]);
        let i = from.iter().position(|l| *l == enter.line)?;
        // A place on a line as the ring goes, and back.
        let turned = |line: u32, t: f64| if self.goes_along(area, line) { t } else { 1.0 - t };
        let shares = self.shares(from);
        let along = shares[i] + turned(enter.line, enter.at) * (shares[i + 1] - shares[i]);
        // The side across runs the other way.
        let (shares, along) = (self.shares(to), 1.0 - along);
        let j = (0..to.len()).find(|j| along < shares[j + 1]).unwrap_or(to.len() - 1);
        let t = (along - shares[j]) / (shares[j + 1] - shares[j]);
        let t = if t < AT_END { 0.0 } else if t > 1.0 - AT_END { 1.0 } else { t };
        Some(OnLine { line: to[j], at: turned(to[j], t) })
    }
}

// ------------------------------------------------------------------ what is picked, on one side and on both

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Picked {
    pub points: Vec<u32>,
    pub lines: Vec<u32>,
    pub areas: Vec<u32>,
}

impl Picked {
    pub fn is_empty(&self) -> bool {
        self.points.is_empty() && self.lines.is_empty() && self.areas.is_empty()
    }
}

/// The points of a net by where they are, for their mirror images.
struct Images<'n> {
    net: &'n Net<'n>,
    plane: &'n Symmetry,
    cells: HashMap<[i64; 3], Vec<u32>>,
}

impl<'n> Images<'n> {
    fn cell(x: f64) -> i64 {
        (x / (4.0 * IMAGE_FT)).floor() as i64
    }

    fn of(net: &'n Net<'n>, plane: &'n Symmetry) -> Images<'n> {
        let mut cells: HashMap<[i64; 3], Vec<u32>> = HashMap::new();
        net.body.points.iter().for_each(|p| cells.entry(p.at.map(Images::cell)).or_default().push(p.id));
        Images { net, plane, cells }
    }

    fn point(&self, id: u32) -> Option<u32> {
        let mut p = self.net.point(id)?.at;
        p[self.plane.k] = 2.0 * self.plane.at - p[self.plane.k];
        let (lo, hi) = (p.map(|x| Images::cell(x - IMAGE_FT)), p.map(|x| Images::cell(x + IMAGE_FT)));
        let mut best: Option<(f64, u32)> = None;
        for x in lo[0]..=hi[0] {
            for y in lo[1]..=hi[1] {
                for z in lo[2]..=hi[2] {
                    for q in self.cells.get(&[x, y, z]).into_iter().flatten() {
                        let far = distance(&p, &self.net.at(*q));
                        if far <= IMAGE_FT && best.is_none_or(|b| (far, *q) < b) {
                            best = Some((far, *q));
                        }
                    }
                }
            }
        }
        best.map(|b| b.1)
    }

    fn line(&self, id: u32) -> Option<u32> {
        let [a, b] = self.net.line_by(id)?.ends;
        self.net.line(self.point(a)?, self.point(b)?).map(|l| l.id)
    }

    fn area(&self, id: u32) -> Option<u32> {
        let sorted = |mut l: Vec<u32>| {
            l.sort_unstable();
            l
        };
        let ring = self.net.area(id)?.ring.iter().map(|p| self.point(*p)).collect::<Option<Vec<_>>>()?;
        let line = self.net.line(ring[0], ring[1])?.id;
        let there = sorted(ring);
        self.net.beside(line).iter().copied().find(|a| self.net.area(*a).is_some_and(|a| sorted(a.ring.clone()) == there))
    }

    fn all(&self, x: &Picked) -> [Vec<(u32, Option<u32>)>; 3] {
        let of = |l: &[u32], f: &dyn Fn(u32) -> Option<u32>| l.iter().map(|id| (*id, f(*id))).collect();
        [of(&x.points, &|id| self.point(id)), of(&x.lines, &|id| self.line(id)), of(&x.areas, &|id| self.area(id))]
    }

    /// How far a point, a line or an area lies on the side that is kept, by its middle.
    fn kept(&self, points: &[u32]) -> f64 {
        points.iter().map(|p| self.plane.sgn * (self.net.at(*p)[self.plane.k] - self.plane.at)).sum()
    }
}

/// The mirror image of a pick, in its order, without what has none.
pub fn mirrored(net: &Net, pick: &Picked, plane: &Symmetry) -> Picked {
    let [points, lines, areas] = Images::of(net, plane).all(pick).map(|l| l.into_iter().filter_map(|x| x.1).collect());
    Picked { points, lines, areas }
}

/// What a tool works on. Without symmetry it is all in `own`.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Pick {
    /// What was picked. Of something picked on both sides, what lies on the side that is kept: its image goes the mirrored way.
    pub own: Picked,
    /// The mirror image of `own`, in its order, without what has none.
    pub image: Picked,
    /// What is its own mirror image: a point on the plane, a line in it or straight across it, an area across it.
    pub middle: Picked,
    /// The mirror, on a body that is kept alike on both sides.
    pub across: Option<Mat4>,
}

impl Pick {
    pub fn of(net: &Net, picked: Picked, alike: Option<&Symmetry>) -> Pick {
        let Some(plane) = alike else { return Pick { own: picked, ..Pick::default() } };
        let images = Images::of(net, plane);
        let mut out = Pick { across: Some(mirror_of(plane)), ..Pick::default() };
        let ring = |k: usize, id: u32| match k {
            0 => vec![id],
            1 => net.line_by(id).map_or(vec![], |l| l.ends.to_vec()),
            _ => net.area(id).map_or(vec![], |a| a.ring.clone()),
        };
        for (k, l) in images.all(&picked).into_iter().enumerate() {
            let here: HashSet<u32> = l.iter().map(|x| x.0).collect();
            let [own, image, middle] = match k {
                0 => [&mut out.own.points, &mut out.image.points, &mut out.middle.points],
                1 => [&mut out.own.lines, &mut out.image.lines, &mut out.middle.lines],
                _ => [&mut out.own.areas, &mut out.image.areas, &mut out.middle.areas],
            };
            for (id, there) in l {
                match there {
                    Some(there) if there == id => middle.push(id),
                    // Its image is picked too, and lies on the side that is kept.
                    Some(there) if here.contains(&there) && images.kept(&ring(k, id)) < images.kept(&ring(k, there)) => {}
                    Some(there) => {
                        own.push(id);
                        image.push(there);
                    }
                    None => own.push(id),
                }
            }
        }
        out
    }

    /// All of it, for a tool that does the same to both sides.
    pub fn all(&self) -> Picked {
        let of = |f: &dyn Fn(&Picked) -> &Vec<u32>| [&self.own, &self.image, &self.middle].iter().flat_map(|x| f(x)).copied().collect();
        Picked { points: of(&|x| &x.points), lines: of(&|x| &x.lines), areas: of(&|x| &x.areas) }
    }
}

/// The mirror across a plane.
pub fn mirror_of(s: &Symmetry) -> Mat4 {
    let mut m = identity();
    m[5 * s.k] = -1.0;
    m[4 * s.k + 3] = 2.0 * s.at;
    m
}

// ------------------------------------------------------------------ as it is in the ship

/// `b` with every area's ring the other way round. Its inner points stay beside their corners.
fn turned_over(b: &BodyDrawing) -> Result<BodyDrawing, SohError> {
    let mut out = b.clone();
    out.areas.iter_mut().for_each(|a| a.ring[1..].reverse());
    if b.areas.iter().all(|a| a.inner.is_none()) {
        return Ok(out);
    }
    let was = Net::of(b)?;
    let inner: Vec<Option<[Vec3; 4]>> = {
        let now = Net::of(&out)?;
        let moved = |a: &BodyArea| {
            let (inner, from, to) = (a.inner?, was.corners(a.id), now.corners(a.id));
            let at = |p: &u32| from.iter().position(|q| q == p).filter(|k| *k < 4).map(|k| inner[k]);
            to.iter().map(at).collect::<Option<Vec<_>>>()?.try_into().ok()
        };
        b.areas.iter().map(moved).collect()
    };
    out.areas.iter_mut().zip(inner).for_each(|(a, i)| a.inner = i);
    Ok(out)
}

/// A body with its frame worked into its points and ways, as the tools and the skin see it: in the ship's coordinates, its rings counterclockwise from outside.
/// One that is so already comes back as it is.
pub fn placed(b: &BodyDrawing) -> Result<BodyDrawing, SohError> {
    let m = b.frame;
    if m == identity() {
        return Ok(b.clone());
    }
    let mut out = if determinant3(&m) < 0.0 { turned_over(b)? } else { b.clone() };
    out.points.iter_mut().for_each(|p| p.at = apply_point(&m, &p.at));
    out.lines.iter_mut().for_each(|l| l.handles = l.handles.map(|h| h.map(|v| way_by(&m, &v))));
    out.areas.iter_mut().for_each(|a| a.inner = a.inner.map(|i| i.map(|v| way_by(&m, &v))));
    (out.frame, out.shaped) = (identity(), Some(m));
    Ok(out)
}

/// A body in which nothing bends yet, with the stretch of its frame worked into its points: a box that was added and then given its size. Its curves are made in its own
/// proportions from then on, and not in those of the shape it was added as. None where there is no stretch, where something bends, and where something was cut from it.
pub fn unstretched(b: &BodyDrawing) -> Result<Option<BodyDrawing>, SohError> {
    let m = b.frame;
    let long: [f64; 3] = std::array::from_fn(|c| length(&[m[c], m[4 + c], m[8 + c]]));
    let (least, most) = (long.iter().copied().fold(f64::MAX, f64::min), long.iter().copied().fold(0.0, f64::max));
    let askew = (0..3).any(|c| {
        let d = (c + 1) % 3;
        (0..3).map(|r| m[4 * r + c] * m[4 * r + d]).sum::<f64>().abs() > 1e-9 * long[c] * long[d]
    });
    if !b.steps.is_empty() || askew || !(least > 0.0) || most - least <= 1e-9 * most {
        return Ok(None);
    }
    let bends = |x: &BodyDrawing| -> Result<bool, SohError> {
        let net = Net::of(x)?;
        Ok(x.areas.iter().any(|a| a.inner.is_some()) || x.lines.iter().any(|l| !super::curve::is_straight(&net, l.id)))
    };
    let mut out = b.clone();
    for c in 0..3 {
        (0..3).for_each(|r| out.frame[4 * r + c] /= long[c]);
        out.points.iter_mut().for_each(|p| p.at[c] *= long[c]);
    }
    // Straight, and still with handles along the way: those would point elsewhere.
    out.lines.iter_mut().for_each(|l| (l.handles, l.held) = (None, false));
    Ok(if bends(b)? || bends(&out)? { None } else { Some(out) })
}

/// What a tool made of `placed(was)`, in the frame of `was` again. Points, lines and areas that are as they were have the very numbers of `was`.
pub fn unplaced(to: BodyDrawing, was: &BodyDrawing) -> Result<BodyDrawing, SohError> {
    let mut to = to;
    to.lines.iter_mut().for_each(|l| l.held &= l.handles.is_some());
    let m = was.frame;
    if m == identity() {
        return Ok(BodyDrawing { shaped: was.shaped, ..to });
    }
    let (here, back) = (placed(was)?, invert_affine(&m)?);
    let mut out = if determinant3(&m) < 0.0 { turned_over(&to)? } else { to.clone() };
    let points: HashMap<u32, usize> = here.points.iter().enumerate().map(|(i, p)| (p.id, i)).collect();
    let lines: HashMap<u32, usize> = here.lines.iter().enumerate().map(|(i, l)| (l.id, i)).collect();
    let areas: HashMap<u32, usize> = here.areas.iter().enumerate().map(|(i, a)| (a.id, i)).collect();
    for p in &mut out.points {
        p.at = match points.get(&p.id) {
            Some(i) if here.points[*i].at == p.at => was.points[*i].at,
            _ => apply_point(&back, &p.at),
        };
    }
    for l in &mut out.lines {
        l.handles = match lines.get(&l.id) {
            Some(i) if here.lines[*i].handles == l.handles => was.lines[*i].handles,
            _ => l.handles.map(|h| h.map(|v| way_by(&back, &v))),
        };
    }
    for (a, given) in out.areas.iter_mut().zip(&to.areas) {
        match areas.get(&a.id) {
            Some(i) if here.areas[*i] == *given => *a = was.areas[*i].clone(),
            _ => a.inner = a.inner.map(|i| i.map(|v| way_by(&back, &v))),
        }
    }
    (out.frame, out.shaped) = (m, None);
    Ok(out)
}
