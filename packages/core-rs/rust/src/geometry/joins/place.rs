// SPDX-License-Identifier: MIT
//! Where to look at a join from: a place on it, how much of it to show, and a way to it from either side.

use crate::build::hull::frames::point_text;
use crate::format::errors::SohError;
use crate::geometry::joins::cross::{cross_lines, CrossLine};
use crate::geometry::joins::faults::faults_between;
use crate::geometry::joins::solid::Solid;
use crate::geometry::section::apart::apart;
use crate::geometry::walls::{point_tri_distance, skin_segment_hits};
use crate::js::jsmath::{cos, sin};
use crate::js::jsnum::{js_max, js_min, to_fixed};
use crate::vec3::{add, add_scaled, box_of, clamp, clamp01, cross, distance, dot, length, lerp, scale, sub, unit_across, unit_recip_or_zero, unit_recip_over, Bounds, Vec3};
use std::f64::consts::PI;

/// A join as two close pictures show it.
#[derive(Clone, Debug)]
pub struct JoinPlace {
    /// On a line where the two cross: the point nearest the one asked for, else on the worst fault, else the middle of the longest line.
    pub at: Vec3,
    /// How many feet of the ship a picture should show, from its bottom to its top.
    pub show_ft: f64,
    /// Of length 1, from the place out to an eye, one for each side: from both the place can be seen past the other parts of the ship.
    pub from: [Vec3; 2],
    /// Round every line where the two cross.
    pub box_: Bounds,
}

/// The least and the most a picture of a join shows.
const SHOWN_FT: [f64; 2] = [8.0, 100.0];
/// What it shows round a place that was asked for, and of a join with nothing wrong.
const ROUND_FT: f64 = 20.0;
/// Two that come this near each other touch.
const TOUCH_FT: f64 = 0.01;

/// The place of the join of `a` and `b`, near `near` when given. `all`: the ship's solids, which may stand in the way. Refused when the two
/// don't meet: "parts 12 and 14 don't meet; they are 3.2 ft apart at the nearest, at (x, y, z)".
pub fn join_place(a: &Solid, b: &Solid, near: Option<&Vec3>, all: &[Solid]) -> Result<JoinPlace, SohError> {
    let lines = cross_lines(a, b);
    let fault = if near.is_none() { faults_between(a, b).into_iter().next() } else { None };
    let on_line = |p: &Vec3| lines.iter().filter_map(|l| l.nearest(p)).fold(None, |best: Option<Vec3>, q| best.filter(|x| distance(x, p) <= distance(&q, p)).or(Some(q)));
    let at = match (near, &fault, lines.first()) {
        (Some(p), _, Some(_)) => on_line(p),
        // What is wrong may have no line: faces in one plane.
        (None, Some(f), _) => Some(f.at),
        (None, None, Some(l)) => l.middle(),
        (_, _, None) => None,
    };
    let at = match at {
        Some(p) => p,
        None => touching(a, b)?,
    };
    let show_ft = fault.map_or(ROUND_FT, |f| clamp(2.0 * js_max(f.size_ft[0], f.size_ft[2]), SHOWN_FT[0], SHOWN_FT[1]));
    let mut solids: Vec<&Solid> = all.iter().filter(|s| s.part != a.part && s.part != b.part).collect();
    solids.extend([a, b]);
    let box_ = box_of(lines.iter().flat_map(|l| &l.points)).unwrap_or(Bounds { min: at, max: at });
    Ok(JoinPlace { at, show_ft, from: sides(a, b, &at, show_ft, &solids), box_ })
}

/// Where two that don't cross touch each other.
fn touching(a: &Solid, b: &Solid) -> Result<Vec3, SohError> {
    let nearest = apart(a, b, &[])?;
    let Some(x) = nearest.first() else { return Err(SohError::new(format!("parts {} and {} don't meet", a.part, b.part))) };
    if x.ft > TOUCH_FT {
        let ft = to_fixed(x.ft, if x.ft < 1.0 { 2 } else { 1 });
        return Err(SohError::new(format!("parts {} and {} don't meet; they are {ft} ft apart at the nearest, at {}", a.part, b.part, point_text(&x.at))));
    }
    if x.ft < -TOUCH_FT {
        let (inner, outer) = if a.holds(&b.tri(0)[0]) { (b, a) } else { (a, b) };
        return Err(SohError::new(format!("part {} lies wholly inside part {}, so there is no join to see", inner.part, outer.part)));
    }
    Ok(x.at)
}

impl CrossLine {
    fn sides(&self) -> impl Iterator<Item = (&Vec3, &Vec3)> {
        let round = self.points.last().zip(self.points.first()).filter(|_| self.closed);
        self.points.iter().zip(self.points.iter().skip(1)).chain(round)
    }

    /// The point of the line nearest to another.
    fn nearest(&self, p: &Vec3) -> Option<Vec3> {
        let on = |(a, b): (&Vec3, &Vec3)| {
            let along = sub(b, a);
            let whole = dot(&along, &along);
            lerp(a, b, if whole > 0.0 { clamp01(dot(&sub(p, a), &along) / whole) } else { 0.0 })
        };
        self.sides().map(on).fold(None, |best: Option<Vec3>, q| best.filter(|x| distance(x, p) <= distance(&q, p)).or(Some(q)))
    }

    /// The point halfway along it.
    fn middle(&self) -> Option<Vec3> {
        let mut left = self.sides().map(|(a, b)| distance(a, b)).sum::<f64>() / 2.0;
        for (a, b) in self.sides() {
            let long = distance(a, b);
            if long > 0.0 && long >= left {
                return Some(lerp(a, b, left / long));
            }
            left -= long;
        }
        self.points.first().copied()
    }
}

/// How many ways out of a place are tried.
const WAYS: usize = 200;
/// How far from the place a way begins: past the faces it lies on.
const CLEAR_FT: f64 = 0.02;

/// Whether nothing of `all` lies on the way from a place out to `reach` feet, or to beyond the ship.
fn is_open(at: &Vec3, way: &Vec3, all: &[&Solid], reach: f64) -> bool {
    let (from, to) = (add_scaled(at, way, CLEAR_FT), add_scaled(at, way, reach));
    all.iter().all(|s| {
        let mut met = false;
        skin_segment_hits(&s.skin, &from, &to, true, |_, _| met = true);
        !met
    })
}

/// The ways out of a place, as unit vectors all round it, on which nothing of `all` lies within `reach` feet; None: out of the ship.
pub(super) fn open_ways(at: &Vec3, all: &[&Solid], reach: Option<f64>) -> Vec<Vec3> {
    let reach = reach.unwrap_or_else(|| beyond(at, all));
    // On a spiral from one pole of a ball to the other.
    let way = |i: usize| {
        let z = 1.0 - (2 * i + 1) as f64 / WAYS as f64;
        let (r, turn) = ((1.0 - z * z).sqrt(), i as f64 * PI * (3.0 - 5f64.sqrt()));
        [r * cos(turn), r * sin(turn), z]
    };
    (0..WAYS).map(way).filter(|w| is_open(at, w, all, reach)).collect()
}

/// Further than anything of `all` is from a place.
fn beyond(at: &Vec3, all: &[&Solid]) -> f64 {
    all.iter().map(|s| distance(at, &s.box_.min) + distance(&s.box_.min, &s.box_.max)).fold(0.0, js_max) + 1.0
}

/// Which way a solid's surface looks at the place nearest to a point on it.
fn looks(s: &Solid, at: &Vec3) -> Vec3 {
    let mut best = (f64::INFINITY, [0.0; 3]);
    s.near(Bounds { min: *at, max: *at }, 0.1, |i| {
        let [a, b, c] = s.tri(i);
        let off = point_tri_distance(at, &a, &b, &c);
        if off < best.0 - 1e-6 {
            best = (off, s.outward(i));
        }
    });
    best.1
}

/// Two ways to look at a place: both surfaces show, from one end of the line and from the other, or as near to that as the parts round it let one.
fn sides(a: &Solid, b: &Solid, at: &Vec3, show_ft: f64, all: &[&Solid]) -> [Vec3; 2] {
    let (n, m) = (looks(a, at), looks(b, at));
    let both = add(&n, &m);
    let out = unit_recip_over(&both, length(&both), 1e-3).unwrap_or(if length(&n) > 0.0 { n } else { [0.0, 0.0, 1.0] });
    let line = cross(&n, &m);
    let along = unit_recip_over(&line, length(&line), 1e-3).unwrap_or_else(|| unit_across(&out));
    let wanted = [1.0, -1.0].map(|s| unit_recip_or_zero(&add(&out, &scale(&along, s))));
    let far = beyond(at, all);
    let mut ways = open_ways(at, all, Some(far));
    // Shut in: what can be seen from within the picture's own size.
    let mut reach = far;
    if ways.is_empty() {
        reach = js_min(show_ft, far);
        ways = open_ways(at, all, Some(reach));
    }
    let best = |want: &Vec3, but: Option<Vec3>| {
        if is_open(at, want, all, reach) {
            return Some(*want);
        }
        // Not the same picture twice, where there is another.
        let other = |w: &&Vec3| but.is_none_or(|x| dot(&x, w) < 0.8);
        let of = |ways: &mut dyn Iterator<Item = &Vec3>| ways.fold(None, |best: Option<Vec3>, w| best.filter(|x| dot(x, want) >= dot(w, want)).or(Some(*w)));
        of(&mut ways.iter().filter(other)).or_else(|| of(&mut ways.iter()))
    };
    let first = best(&wanted[0], None);
    let second = best(&wanted[1], first);
    [first.unwrap_or(wanted[0]), second.unwrap_or(wanted[1])]
}
