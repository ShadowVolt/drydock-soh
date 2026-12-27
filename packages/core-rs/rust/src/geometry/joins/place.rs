// SPDX-License-Identifier: MIT
//! Where to look at a join from: a place on it, how much of it to show, and a way to it from either side.

use crate::build::hull::frames::point_text;
use crate::format::errors::SohError;
use crate::geometry::joins::cross::{cross_lines, CrossLine};
use crate::geometry::joins::faults::{faults_between, hatching, same_plane, JoinFault, JoinFaultKind};
use crate::geometry::joins::solid::Solid;
use crate::geometry::section::apart::{apart, lies_inside, nearest};
use crate::geometry::section::TOUCH_FT;
use crate::geometry::walls::{in_box, point_tri_distance, skin_of_faces, skin_segment_hits, Skin};
use crate::js::jsmath::{cos, sin};
use crate::js::jsnum::{js_max, js_min, to_fixed};
use crate::vec3::{add, add_scaled, box_of, clamp, clamp01, cross, distance, dot, length, lerp, mid, scale, sub, unit_across, unit_recip_or_zero, unit_recip_over, Bounds, Vec3};
use std::cell::Cell;
use std::f64::consts::PI;

/// A join as close pictures show it.
#[derive(Clone, Debug)]
pub struct JoinPlace {
    /// Near the point asked for, else on the worst fault, else the middle of the longest line where the two cross, else a place where they touch or
    /// come nearest that can be seen.
    pub at: Vec3,
    /// How many feet of the ship a picture should show, from its bottom to its top.
    pub show_ft: f64,
    /// Of length 1, from the place out to an eye: one for each side the place can be seen from past the other parts of the ship. One or two.
    pub from: Vec<Vec3>,
    /// Round every line where the two cross.
    pub box_: Bounds,
    /// How far the two are apart there; 0 where they meet.
    pub gap_ft: f64,
    /// Lines over the faces of the two that lie in one plane, to draw in the pictures.
    pub marks: Vec<Vec<Vec3>>,
}

/// The least and the most a picture of a fault shows.
const SHOWN_FT: [f64; 2] = [8.0, 100.0];
/// What it shows of a join with nothing wrong.
const ROUND_FT: f64 = 20.0;
/// Of a strip in one plane a picture shows no more than this many times its width, or the strip is a hairline.
const STRIP_WIDTHS: f64 = 100.0;
/// Two with a wider gap don't meet; a narrower one is a seam to look at. A picture shows this many times the gap, and no less than `LEAST_FT`.
const SEAM_FT: f64 = 1.0;
const SEAM_WIDTHS: f64 = 60.0;
const LEAST_FT: f64 = 3.0;
/// A place this far from the one asked for is still that one: places are said in tenths of a foot.
const ASKED_FT: f64 = 0.5;

/// The place of the join of `a` and `b`, near `near` when given. `hiders`: what of the ship may stand in the way (drawn.rs). Refused when the two
/// don't come near each other: "parts 12 and 14 don't meet; they are 3.2 ft apart at the nearest, at (x, y, z)".
pub fn join_place(a: &Solid, b: &Solid, near: Option<&Vec3>, hiders: &[Skin]) -> Result<JoinPlace, SohError> {
    let mut all = hiders.to_vec();
    all.extend([a, b].iter().filter_map(|s| skin_of_faces(&s.mesh)));
    let lines = cross_lines(a, b);
    let faults = if a.closed && b.closed { faults_between(a, b) } else { same_plane(a, b) };
    let fault = match near {
        None => faults.first(),
        Some(p) => {
            let mut there: Vec<&JoinFault> = faults.iter().filter(|f| in_box(f.box_, p, Some(ASKED_FT))).collect();
            there.sort_by(|x, y| distance(&x.at, p).total_cmp(&distance(&y.at, p)));
            there.first().copied()
        }
    };
    let on_line = |p: &Vec3| lines.iter().filter_map(|l| l.nearest(p)).fold(None, |best: Option<Vec3>, q| best.filter(|x| distance(x, p) <= distance(&q, p)).or(Some(q)));
    let at = match (near, fault) {
        // Along a long fault the place asked for, where both parts are.
        (Some(p), Some(f)) if distance(&f.at, p) > ASKED_FT => {
            let (x, y) = (nearest(a, p).at, nearest(b, p).at);
            Some(if distance(&x, &y) <= 0.1 && distance(&x, p) <= ASKED_FT { x } else { f.at })
        }
        (_, Some(f)) => Some(f.at),
        (Some(p), None) => on_line(p),
        (None, None) => lines.first().and_then(CrossLine::middle),
    };
    let (at, gap_ft) = match at {
        Some(p) => (p, 0.0),
        None => touching(a, b, near, &all)?,
    };
    let show_ft = match fault {
        Some(f) => {
            let long = 2.0 * js_max(f.size_ft[0], f.size_ft[2]);
            clamp(if f.kind == JoinFaultKind::SamePlane { js_min(long, STRIP_WIDTHS * f.size_ft[1]) } else { long }, SHOWN_FT[0], SHOWN_FT[1])
        }
        None if gap_ft > 0.0 => clamp(SEAM_WIDTHS * gap_ft, LEAST_FT, ROUND_FT),
        None => ROUND_FT,
    };
    let box_ = box_of(lines.iter().flat_map(|l| &l.points)).unwrap_or(Bounds { min: at, max: at });
    let marks = if faults.iter().any(|f| f.kind == JoinFaultKind::SamePlane) { hatching(a, b, show_ft / 40.0) } else { vec![] };
    Ok(JoinPlace { at, show_ft, from: sides(a, b, &at, gap_ft, &all), box_, gap_ft, marks })
}

/// Of the places where two that don't cross come nearest: how many are tried for one that can be seen.
const PLACES: usize = 40;
/// The most triangles of a part whose edges are looked at for such places.
const EDGES_OF: usize = 1500;

/// Where two that don't cross touch each other or nearly do, and how far they are apart there.
fn touching(a: &Solid, b: &Solid, near: Option<&Vec3>, all: &[Skin]) -> Result<(Vec3, f64), SohError> {
    for (inner, outer) in [(b, a), (a, b)] {
        if lies_inside(inner, outer) {
            return Err(SohError::new(format!("part {} lies wholly inside part {}, so there is no join to see", inner.part, outer.part)));
        }
    }
    let least = apart(a, b, &[])?;
    let Some(x) = least.first() else { return Err(SohError::new(format!("parts {} and {} don't meet", a.part, b.part))) };
    if x.ft > SEAM_FT {
        return Err(SohError::new(format!("parts {} and {} don't meet; they are {} ft apart at the nearest, at {}", a.part, b.part, to_fixed(x.ft, 1), point_text(&x.at))));
    }
    // As good as the nearest: along a seam it is a little wider here and there.
    let within = js_max(x.ft, 0.0) * 1.2 + 2.0 * TOUCH_FT;
    let mut found: Vec<(Vec3, f64)> = vec![];
    if let Some(p) = near {
        // To and fro between the two from the place asked for.
        let (mut p, mut q) = (*p, *p);
        for _ in 0..12 {
            p = nearest(a, &q).at;
            q = nearest(b, &p).at;
        }
        found.extend(Some((mid(&p, &q), distance(&p, &q))).filter(|f| f.1 <= within));
    }
    for (x, y) in [(a, b), (b, a)] {
        let mut tris = vec![];
        x.near(y.box_, within, |i| tris.push(i));
        for i in tris.iter().step_by(tris.len() / EDGES_OF + 1) {
            let t = x.tri(*i);
            for p in t.into_iter().chain((0..3).map(|k| mid(&t[k], &t[(k + 1) % 3]))) {
                let n = nearest(y, &p);
                let at = mid(&p, &n.at);
                if n.ft <= within && !found.iter().any(|f| distance(&f.0, &at) < 0.05) {
                    found.push((at, n.ft));
                }
            }
        }
    }
    if let Some(p) = near {
        found.sort_by(|f, g| distance(&f.0, p).total_cmp(&distance(&g.0, p)));
    }
    let step = if near.is_some() { 1 } else { found.len() / PLACES + 1 };
    // Of places as open the upper ones: from above one sees more.
    let (low, high) = found.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), f| (js_min(lo, f.0[2]), js_max(hi, f.0[2])));
    let mut best: Option<(f64, (Vec3, f64))> = None;
    for f in found.iter().step_by(step).take(PLACES) {
        let open = open_ways(&f.0, all, WAYS).len();
        let worth = open as f64 + if high > low { 0.1 * WAYS as f64 * (f.0[2] - low) / (high - low) } else { 0.0 };
        if best.is_none_or(|b| worth > b.0) {
            best = Some((worth, *f));
        }
        // Asked for a place, the nearest that can be seen at all.
        if near.is_some() && open > 1 {
            break;
        }
    }
    let (at, ft) = best.map_or((x.at, js_max(x.ft, 0.0)), |b| b.1);
    Ok((at, if ft > TOUCH_FT { ft } else { 0.0 }))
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

/// How many ways out of a place are tried, and how many for a picture of one that is shut in on all of these: up a gap of 2 by 6 ft and 30 deep goes one in a thousand.
const WAYS: usize = 200;
const FINE_WAYS: usize = 8000;
/// How far from the place a way begins: past the faces it lies on.
const CLEAR_FT: f64 = 0.02;
/// Two pictures whose ways make less than about 25 degrees (its cosine) are the same one twice.
const SAME_VIEW: f64 = 0.9;

/// Whether nothing of `all` lies on the way from a place out to `reach` feet. `last`: what stood in the way the time before, which is likely to again.
fn is_open(at: &Vec3, way: &Vec3, all: &[Skin], reach: f64, last: &Cell<usize>) -> bool {
    let (from, to) = (add_scaled(at, way, CLEAR_FT), add_scaled(at, way, reach));
    let shut = |s: &Skin| {
        let mut met = false;
        skin_segment_hits(s, &from, &to, true, |_, _| met = true);
        met
    };
    if all.get(last.get()).is_some_and(shut) {
        return false;
    }
    match all.iter().position(shut) {
        Some(i) => {
            last.set(i);
            false
        }
        None => true,
    }
}

/// The ways out of a place, as unit vectors all round it, on which nothing of `all` lies out to beyond the ship; the first `most` of them.
pub(super) fn open_ways(at: &Vec3, all: &[Skin], most: usize) -> Vec<Vec3> {
    open_ways_of(WAYS, at, all, most)
}

/// The same, of so many that are tried.
fn open_ways_of(tried: usize, at: &Vec3, all: &[Skin], most: usize) -> Vec<Vec3> {
    let reach = beyond(at, all);
    // On a spiral from one pole of a ball to the other.
    let way = |i: usize| {
        let z = 1.0 - (2 * i + 1) as f64 / tried as f64;
        let (r, turn) = ((1.0 - z * z).sqrt(), i as f64 * PI * (3.0 - 5f64.sqrt()));
        [r * cos(turn), r * sin(turn), z]
    };
    let last = Cell::new(0);
    (0..tried).map(way).filter(|w| is_open(at, w, all, reach, &last)).take(most).collect()
}

/// Further than anything of `all` is from a place.
fn beyond(at: &Vec3, all: &[Skin]) -> f64 {
    let far = |s: &Skin| {
        let (min, max) = ([s.node[0], s.node[1], s.node[2]], [s.node[3], s.node[4], s.node[5]]);
        distance(at, &min) + distance(&min, &max)
    };
    all.iter().map(far).fold(0.0, js_max) + 1.0
}

/// Which way a solid's surface looks at the place nearest to a point no farther than `reach` from it.
fn looks(s: &Solid, at: &Vec3, reach: f64) -> Vec3 {
    let mut best = (f64::INFINITY, [0.0; 3]);
    s.near(Bounds { min: *at, max: *at }, reach, |i| {
        let [a, b, c] = s.tri(i);
        let off = point_tri_distance(at, &a, &b, &c);
        if off < best.0 - 1e-6 {
            best = (off, s.outward(i));
        }
    });
    best.1
}

/// Two ways to look at a place: both surfaces show, from one end of the line and from the other, or as near to that as the parts round it let one. One
/// alone where a second would show the same.
fn sides(a: &Solid, b: &Solid, at: &Vec3, gap_ft: f64, all: &[Skin]) -> Vec<Vec3> {
    let (n, m) = (looks(a, at, gap_ft + 0.1), looks(b, at, gap_ft + 0.1));
    let both = add(&n, &m);
    let out = unit_recip_over(&both, length(&both), 1e-3).unwrap_or(if length(&n) > 0.0 { n } else { [0.0, 0.0, 1.0] });
    let line = cross(&n, &m);
    let along = unit_recip_over(&line, length(&line), 1e-3).unwrap_or_else(|| unit_across(&out));
    let wanted = [1.0, -1.0].map(|s| unit_recip_or_zero(&add(&out, &scale(&along, s))));
    let (far, last) = (beyond(at, all), Cell::new(0));
    let mut ways = open_ways(at, all, WAYS);
    if ways.is_empty() {
        ways = open_ways_of(FINE_WAYS, at, all, FINE_WAYS);
    }
    if ways.is_empty() {
        return wanted.to_vec();
    }
    let best = |of: &dyn Fn(&Vec3) -> f64| ways.iter().fold(ways[0], |best, w| if of(w) > of(&best) { *w } else { best });
    let toward = |want: &Vec3| if is_open(at, want, all, far, &last) { *want } else { best(&|w| dot(w, want)) };
    let first = toward(&wanted[0]);
    let mut second = toward(&wanted[1]);
    if dot(&first, &second) >= SAME_VIEW {
        // As far round as it goes.
        second = best(&|w| -dot(w, &first));
    }
    if dot(&first, &second) < SAME_VIEW { vec![first, second] } else { vec![first] }
}
