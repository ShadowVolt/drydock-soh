// SPDX-License-Identifier: MIT
//! An area as a surface to measure and draw on: how far a place on it is from one of its lines, the line beside another at an even distance, where two of those meet, and
//! the cubic through some places. Inset and bevel are made of these.
//!
//! - **Distances are measured on the skin.** From a line to a place it is the arc over the straight way between them, by how far the skin leans at both ends: exact on a plane
//!   and on a cylinder, and off by the third power of the bend elsewhere.
//! - **A flat area is measured in its plane,** whatever its outline; any other by its patch. One that bends and has no patch is refused.
//! - **Places are in the body's coordinates,** `u` and `v` those of patch.rs, or feet in the plane (`skin::FaceOf`).

pub(super) use super::super::cubic::{part, Cubic};
pub(super) use super::super::curve::{angle, at, plain, turned};
use super::super::cubic::{fitted, nearest};
use super::super::curve::way as slope;
use super::super::net::Net;
use super::super::patch::{AreaKind, Surfaces};
use super::super::skin::Surface;
use crate::build::hull::frames::point_text;
use crate::format::errors::SohError;
use crate::js::jsmath::{asin, sin};
use crate::vec3::{add, add_scaled, clamp01, cross, distance, dot, length, lerp, newell, scale, sub, unit_recip_or_zero as unit, Vec2, Vec3};
use std::collections::HashMap;

/// Steps in which a way over a bent area is walked.
const WALK_STEPS: usize = 8;
/// Two lines that turn less than this at a corner meet at no place that could be reckoned from their distances: 10 degrees.
const STRAIGHT_ON: f64 = 0.174_532_925_199_432_95;

// ------------------------------------------------------------------ cubics

/// The way a cubic goes at `t`, a unit long. A handle of no length leaves it to the next.
pub(super) fn way(c: &Cubic, t: f64) -> Vec3 {
    let d = slope(c, t);
    if length(&d) > 1e-9 { unit(&d) } else { unit(&sub(&at(c, (t + 1e-3).min(1.0)), &at(c, (t - 1e-3).max(0.0)))) }
}

/// Whether a cubic is the straight line between its ends, at an even pace.
pub(super) fn is_level(c: &Cubic) -> bool {
    let s = plain(c[0], c[3]);
    let off = distance(&c[1], &s[1]).max(distance(&c[2], &s[2]));
    off <= 1e-7 * distance(&c[0], &c[3]) + 1e-9
}

/// A cubic whose ends moved by `a` and `b`: what lies between goes along evenly. Moved alike it is the same curve.
pub(super) fn carried(c: &Cubic, a: &Vec3, b: &Vec3) -> Cubic {
    std::array::from_fn(|k| add(&c[k], &lerp(a, b, k as f64 / 3.0)))
}

/// The cubic a share of the way from one to another.
pub(super) fn lerp_cubic(a: &Cubic, b: &Cubic, t: f64) -> Cubic {
    std::array::from_fn(|k| lerp(&a[k], &b[k], t))
}

/// The cubic from `a` to `b` that comes nearest to the places between, which are given in order, and how far it stays off the worst of them.
pub(super) fn through(a: &Vec3, b: &Vec3, between: &[Vec3]) -> (Cubic, f64) {
    let mut far = vec![0.0];
    for (i, p) in between.iter().chain([b]).enumerate() {
        far.push(far[i] + distance(p, if i == 0 { a } else { &between[i - 1] }));
    }
    let whole = far[between.len() + 1];
    let mut shares: Vec<f64> = far[1..=between.len()].iter().map(|x| x / whole).collect();
    let (mut c, mut off) = (plain(*a, *b), f64::INFINITY);
    // First by the lengths between the places, then by where each came to lie.
    for _ in 0..6 {
        let next = fitted(a, b, &shares.iter().copied().zip(between.iter().copied()).collect::<Vec<_>>());
        let now: Vec<f64> = between.iter().map(|p| nearest(&next, p)).collect();
        let worst = between.iter().zip(&now).fold(0.0, |w: f64, (p, t)| w.max(distance(p, &at(&next, *t))));
        if !(worst < off) {
            break;
        }
        let done = off - worst < 1e-10;
        (c, off, shares) = (next, worst, now);
        if done {
            break;
        }
    }
    (c, off)
}

/// The arc from `a` to `b` that leaves each end the way given there, both toward what lies between.
pub(super) fn arc(a: &Vec3, b: &Vec3, from_a: &Vec3, from_b: &Vec3) -> Cubic {
    let l = distance(a, b);
    let chord = unit(&sub(b, a));
    let handle = |w: &Vec3, c: &Vec3| {
        // cos² of half the angle between the way and the straight line.
        let half = (0.5 * (1.0 + dot(w, c))).max(0.5);
        scale(w, l / (3.0 * half))
    };
    [*a, add(a, &handle(from_a, &chord)), add(b, &handle(from_b, &scale(&chord, -1.0))), *b]
}

// ------------------------------------------------------------------ an area

enum Form {
    Plane { o: Vec3, x: Vec3, y: Vec3, n: Vec3 },
    Patch([[Vec3; 4]; 4]),
    /// A patch with a side of several lines, whose own shape the skin adds.
    Skin(Surface),
}

pub(super) struct Sheet {
    form: Form,
    /// For each of its lines: its curve as the ring goes, and where its two ends are, as `u` and `v`.
    lines: HashMap<u32, (Cubic, [Vec2; 2])>,
}

/// A place's nearest on a line: where it is along the line (under 0 or over 1 past its ends, where it goes on straight), and how far away, on the skin: positive on the
/// area's side.
#[derive(Clone, Copy, Debug)]
pub(super) struct Foot {
    pub t: f64,
    pub far: f64,
}

/// A line of an area as its ring goes.
pub(super) fn as_ring_goes(all: &Surfaces, area: u32, line: u32) -> Cubic {
    let ends = all.net.line_by(line).map_or([0; 2], |l| l.ends);
    all.curve(line, if all.net.goes_along(area, line) { ends[0] } else { ends[1] })
}

/// The way an area faces as a whole: its area vector, twice its area long. It is the same for every surface with its rim.
pub(super) fn facing(all: &Surfaces, area: u32) -> Vec3 {
    let mut round = vec![];
    for l in all.net.lines_of(area) {
        let c = as_ring_goes(all, area, l);
        let steps = if is_level(&c) { 1 } else { 8 };
        round.extend((0..steps).map(|k| at(&c, k as f64 / steps as f64)));
    }
    newell(&round)
}

impl Sheet {
    pub fn of(all: &Surfaces, area: u32) -> Result<Sheet, SohError> {
        let net = all.net;
        let ring = net.area(area).map_or(&[][..], |a| &a.ring);
        let sides = net.sides(area);
        let mut lines = HashMap::new();
        let form = match all.kind(area) {
            AreaKind::Flat => {
                let (o, n) = (net.at(ring[0]), unit(&facing(all, area)));
                let along = sub(&net.at(ring[1]), &o);
                let x = unit(&add_scaled(&along, &n, -dot(&along, &n)));
                Form::Plane { o, x, y: cross(&n, &x), n }
            }
            // The one with three sides that has a patch is straight to a tip.
            kind if sides.len() == 4 || (sides.len() == 3 && kind == AreaKind::OneWay) => {
                match all.patch(area).filter(|_| sides.len() == 3 || sides.iter().all(|s| s.len() == 1)) {
                    Some(p) => Form::Patch(p.at.map(|row| row.map(|q| net.out(&q)))),
                    None => Form::Skin(all.one(area)?),
                }
            }
            _ => return Err(SohError::new(format!("the face at {} bends and hasn't four sides; knife it into four-sided ones first", point_text(&middle(net, area))))),
        };
        let mut out = Sheet { form, lines: HashMap::new() };
        // The corner of the patch at which each side begins. One to a tip has its bent side first, and none at the tip.
        const CORNERS: [Vec2; 5] = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0], [0.0, 0.0]];
        let first = if sides.len() == 3 { (0..3).find(|k| sides[*k].iter().any(|l| !is_level(&as_ring_goes(all, area, *l)))).unwrap_or(0) } else { 0 };
        for (k, side) in sides.iter().enumerate() {
            let k = (k + sides.len() - first) % sides.len();
            let k = if sides.len() == 3 && k == 2 { 3 } else { k };
            let shares = net.shares(side);
            for (j, l) in side.iter().enumerate() {
                let c = as_ring_goes(all, area, *l);
                let ends = match out.form {
                    Form::Plane { .. } => [c[0], c[3]].map(|p| out.place(&p, None)),
                    _ => [shares[j], shares[j + 1]].map(|s| mix(&CORNERS[k], &CORNERS[k + 1], s)),
                };
                lines.insert(*l, (c, ends));
            }
        }
        out.lines = lines;
        Ok(out)
    }

    pub fn is_flat(&self) -> bool {
        matches!(self.form, Form::Plane { .. })
    }

    /// The place at `uv` with its two slopes.
    fn look(&self, uv: &Vec2) -> [Vec3; 3] {
        match &self.form {
            Form::Plane { o, x, y, .. } => [add_scaled(&add_scaled(o, x, uv[0]), y, uv[1]), *x, *y],
            Form::Patch(p) => {
                let rows: [Cubic; 4] = std::array::from_fn(|r| p[r]);
                let across: Cubic = std::array::from_fn(|r| at(&rows[r], uv[0]));
                let slopes: Cubic = std::array::from_fn(|r| slope(&rows[r], uv[0]));
                [at(&across, uv[1]), at(&slopes, uv[1]), slope(&across, uv[1])]
            }
            Form::Skin(on_skin) => {
                const H: f64 = 1e-4;
                let on = uv.map(clamp01);
                let spot = |q: Vec2| on_skin.spot(q).at;
                let along = |k: usize| {
                    let (mut lo, mut hi) = (on, on);
                    (lo[k], hi[k]) = ((on[k] - H).max(0.0), (on[k] + H).min(1.0));
                    scale(&sub(&spot(hi), &spot(lo)), 1.0 / (hi[k] - lo[k]))
                };
                let (du, dv) = (along(0), along(1));
                // Past the rim it goes on straight.
                let s = add_scaled(&add_scaled(&spot(on), &du, uv[0] - on[0]), &dv, uv[1] - on[1]);
                [s, du, dv]
            }
        }
    }

    pub fn spot(&self, uv: &Vec2) -> Vec3 {
        self.look(uv)[0]
    }

    pub fn normal(&self, uv: &Vec2) -> Vec3 {
        if let Form::Plane { n, .. } = &self.form {
            return *n;
        }
        let [_, du, dv] = self.look(uv);
        let n = cross(&du, &dv);
        if length(&n) > 1e-9 * (dot(&du, &du) + dot(&dv, &dv)) {
            return unit(&n);
        }
        // A side of no length: a little inside of it.
        let [_, du, dv] = self.look(&uv.map(|x| 0.99 * x + 0.005));
        unit(&cross(&du, &dv))
    }

    /// The `u` and `v` on this area nearest to a place, from a first guess.
    pub fn place(&self, p: &Vec3, guess: Option<Vec2>) -> Vec2 {
        if let Form::Plane { o, x, y, .. } = &self.form {
            let d = sub(p, o);
            return [dot(&d, x), dot(&d, y)];
        }
        const LOOKS: usize = 7;
        let mut uv = guess.unwrap_or_else(|| {
            let all = (0..LOOKS * LOOKS).map(|k| [(k % LOOKS) as f64, (k / LOOKS) as f64].map(|x| x / (LOOKS - 1) as f64));
            all.map(|q| (distance(&self.spot(&q), p), q)).fold((f64::INFINITY, [0.5; 2]), |best, x| if x.0 < best.0 { x } else { best }).1
        });
        for _ in 0..24 {
            let [s, du, dv] = self.look(&uv);
            let Some(by) = solved(&du, &dv, &sub(p, &s)) else { break };
            let next: Vec2 = std::array::from_fn(|k| (uv[k] + by[k].clamp(-0.4, 0.4)).clamp(-9.0, 10.0));
            let moved = (next[0] - uv[0]).abs() + (next[1] - uv[1]).abs();
            uv = next;
            if moved < 1e-13 {
                break;
            }
        }
        uv
    }

    /// Whether a place is on the area and not past its rim. In a plane that is for the outline to say.
    pub fn holds(&self, uv: &Vec2) -> bool {
        self.is_flat() || uv.iter().all(|x| (-1e-3..=1.0 + 1e-3).contains(x))
    }

    pub fn line(&self, line: u32) -> &Cubic {
        &self.lines[&line].0
    }

    /// The `u` and `v` of a place on one of its lines.
    pub fn rim(&self, line: u32, t: f64) -> Vec2 {
        let (c, ends) = &self.lines[&line];
        if self.is_flat() { self.place(&at(c, t), None) } else { mix(&ends[0], &ends[1], t) }
    }

    /// The way from one of its lines into it, square to the line, on the skin.
    pub fn inward(&self, line: u32, t: f64) -> Vec3 {
        unit(&cross(&self.normal(&self.rim(line, t)), &way(self.line(line), t)))
    }

    /// `len` over the skin from a place, setting out along `dir` and turning neither way.
    pub fn walk(&self, from: &Vec2, dir: &Vec3, len: f64) -> Vec2 {
        if let Form::Plane { x, y, .. } = &self.form {
            return [from[0] + len * dot(dir, x), from[1] + len * dot(dir, y)];
        }
        let (mut uv, mut dir, h) = (*from, *dir, len / WALK_STEPS as f64);
        let step = |uv: &Vec2, dir: &Vec3, h: f64| -> Option<(Vec2, Vec3)> {
            let [_, du, dv] = self.look(uv);
            let n = self.normal(uv);
            let d = unit(&add_scaled(dir, &n, -dot(dir, &n)));
            let by = solved(&du, &dv, &scale(&d, h))?;
            Some(([uv[0] + by[0], uv[1] + by[1]], d))
        };
        for _ in 0..WALK_STEPS {
            let Some((half, d)) = step(&uv, &dir, h / 2.0) else { return [f64::NAN; 2] };
            let Some((whole, d)) = step(&half, &d, h) else { return [f64::NAN; 2] };
            // The step taken from the start with the slopes of its middle.
            uv = [uv[0] + whole[0] - half[0], uv[1] + whole[1] - half[1]];
            dir = d;
        }
        uv
    }

    /// The place `w` inside of a line, square to it at `t`.
    pub fn beside(&self, line: u32, t: f64, w: f64) -> Vec2 {
        self.walk(&self.rim(line, t), &self.inward(line, t), w)
    }

    /// Where a place lies from one of its lines. `n`: the way the skin faces at the place.
    pub fn foot(&self, line: u32, p: &Vec3, n: &Vec3) -> Foot {
        let c = self.line(line);
        let mut t = nearest(c, p);
        // Past an end the line goes on straight.
        for end in [0.0, 1.0] {
            if t == end {
                let d = slope(c, end);
                let past = dot(&sub(p, &at(c, end)), &d) / dot(&d, &d);
                if past.is_finite() && (if end == 0.0 { past < 0.0 } else { past > 0.0 }) {
                    t = end + past;
                }
            }
        }
        let on = clamp01(t);
        let foot = add_scaled(&at(c, on), &slope(c, on), t - on);
        let to = sub(p, &foot);
        let l = length(&to);
        if !(l > 0.0) {
            return Foot { t, far: 0.0 };
        }
        let there = self.normal(&self.rim(line, on));
        let side = if dot(&to, &cross(&there, &way(c, on))) < 0.0 { -1.0 } else { 1.0 };
        // The arc over the straight way: half the angle it turns is how far the skin leans from that way at its ends.
        let lean = (asin((-dot(&to, &there) / l).clamp(-1.0, 1.0)) + asin((dot(&to, n) / l).clamp(-1.0, 1.0))) / 2.0;
        let over = if lean.abs() < 1e-4 { 1.0 } else { lean / sin(lean) };
        Foot { t, far: side * l * over }
    }

    /// Where a line of this area that ends at a point comes to lie `w` away from another at that point: the share of the way from the point on. None where it never does.
    pub fn crossing(&self, cut: u32, along: u32, begins: bool, w: f64) -> Option<f64> {
        const LOOKS: usize = 32;
        let far = |s: f64| {
            let t = if begins { s } else { 1.0 - s };
            self.foot(cut, &at(self.line(along), t), &self.normal(&self.rim(along, t))).far
        };
        let mut hi = (1..=LOOKS).map(|k| k as f64 / LOOKS as f64).find(|s| far(*s) >= w)?;
        let mut lo = hi - 1.0 / LOOKS as f64;
        for _ in 0..48 {
            let half = (lo + hi) / 2.0;
            if far(half) >= w { hi = half } else { lo = half }
        }
        Some(hi)
    }
}

/// `p` as `x a + y b`, as near as it comes. None where the two go one way.
pub(super) fn solved(a: &Vec3, b: &Vec3, p: &Vec3) -> Option<Vec2> {
    let (aa, ab, bb) = (dot(a, a), dot(a, b), dot(b, b));
    let det = aa * bb - ab * ab;
    if !(det > 1e-14 * aa * bb) {
        return None;
    }
    let (pa, pb) = (dot(p, a), dot(p, b));
    Some([(bb * pa - ab * pb) / det, (aa * pb - ab * pa) / det])
}

fn mix(a: &Vec2, b: &Vec2, t: f64) -> Vec2 {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

/// The middle of an area's points, for a message.
pub(super) fn middle(net: &Net, area: u32) -> Vec3 {
    let ring = net.area(area).map_or(&[][..], |a| &a.ring);
    scale(&ring.iter().fold([0.0; 3], |s, p| add(&s, &net.at(*p))), 1.0 / ring.len().max(1) as f64)
}

/// A corner between two lines cut back by one width.
pub(super) struct Turn {
    /// The way into the corner, evenly between the two lines, and how many times the width it goes.
    pub way: Vec3,
    pub reach: f64,
    /// How far the rim turns there, in radians.
    pub turn: f64,
}

/// The corner at which `a` ends and `b` begins, each a line of the area given with it.
pub(super) fn turn_of(a: (&Sheet, u32), b: (&Sheet, u32)) -> Turn {
    let (i, j) = (a.0.inward(a.1, 1.0), b.0.inward(b.1, 0.0));
    Turn { way: unit(&add(&i, &j)), reach: 1.0 / (0.5 * (1.0 + dot(&i, &j))).max(1e-12).sqrt(), turn: angle(&i, &j) }
}

/// The place on `on` that lies `w` from both lines of a corner, which is at `from` there.
pub(super) fn cut_corner(on: &Sheet, from: &Vec2, a: (&Sheet, u32), b: (&Sheet, u32), turn: &Turn, w: f64) -> Vec2 {
    let mut uv = on.walk(from, &turn.way, w * turn.reach);
    if !uv.iter().all(|x| x.is_finite()) {
        // Out of a tip, where the skin has no two ways to go: down its middle.
        uv = [0.5, 1.0 - w * turn.reach / length(&on.look(&[0.5, 0.99])[2])];
    }
    if turn.turn < STRAIGHT_ON {
        return uv;
    }
    let off = |uv: &Vec2| {
        let (p, n) = (on.spot(uv), on.normal(uv));
        [a.0.foot(a.1, &p, &n).far - w, b.0.foot(b.1, &p, &n).far - w]
    };
    const H: f64 = 1e-5;
    for _ in 0..12 {
        let now = off(&uv);
        if !(now[0].abs().max(now[1].abs()) > 1e-10) {
            break;
        }
        let (u, v) = (off(&[uv[0] + H, uv[1]]), off(&[uv[0], uv[1] + H]));
        let m = [[(u[0] - now[0]) / H, (v[0] - now[0]) / H], [(u[1] - now[1]) / H, (v[1] - now[1]) / H]];
        let det = m[0][0] * m[1][1] - m[0][1] * m[1][0];
        let by = [(m[1][1] * now[0] - m[0][1] * now[1]) / det, (m[0][0] * now[1] - m[1][0] * now[0]) / det];
        if !by.iter().all(|x| x.is_finite()) {
            break;
        }
        uv = [uv[0] - by[0], uv[1] - by[1]];
    }
    uv
}

/// Whether an outline crosses itself or goes round the wrong way. `least`: the area it must have.
pub(super) fn tangled(round: &[Vec2], least: f64) -> bool {
    let n = round.len();
    let twice = |a: &Vec2, b: &Vec2, c: &Vec2| (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    let all: f64 = (0..n).map(|k| round[k][0] * round[(k + 1) % n][1] - round[(k + 1) % n][0] * round[k][1]).sum();
    if !(all / 2.0 > least) {
        return true;
    }
    (0..n).any(|i| {
        let (a, b) = (&round[i], &round[(i + 1) % n]);
        (i + 2..n).filter(|j| (j + 1) % n != i).any(|j| {
            let (c, d) = (&round[j], &round[(j + 1) % n]);
            (twice(a, b, c) > 0.0) != (twice(a, b, d) > 0.0) && (twice(c, d, a) > 0.0) != (twice(c, d, b) > 0.0)
        })
    })
}

/// An outline without places that are there twice in a row.
pub(super) fn clean_samples(round: &[Vec2]) -> Vec<Vec2> {
    let near = |a: &Vec2, b: &Vec2| (a[0] - b[0]).abs() + (a[1] - b[1]).abs() < 1e-9;
    let mut out: Vec<Vec2> = vec![];
    for p in round {
        if out.last().is_none_or(|q| !near(p, q)) {
            out.push(*p);
        }
    }
    while out.len() > 1 && near(&out[0], &out[out.len() - 1]) {
        out.pop();
    }
    out
}
