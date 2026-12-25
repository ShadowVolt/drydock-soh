// SPDX-License-Identifier: MIT
//! The curve of a line: a cubic through its two points. A line is straight, has handles of its own, or finds them by the rules here.
//!
//! - **Where it runs on** at an end, it leaves along the mean of the two directions, each weighed by how much the line bends at the far end of the other stretch
//!   (Akima's rule), so that a straight run before a bend stays straight. Where it runs on into a straight one, it leaves along that, and where into one with handles
//!   of its own, against the handle there: so a line that is held keeps its neighbors smooth.
//! - **Where all lines at a point are soft and none runs on,** it leaves in the plane square to the mean of the areas' normals, each counted by the angle it has there: so
//!   parting an area doesn't tip it. Where two of three run on into each other, that plane is turned to hold their direction, and the third leaves in it.
//! - **Else it has nothing to run on into,** and its handle points halfway to the other end's handle.
//! - **A handle's length** is `l / (3 cos²(a/2))`, `a` the angle between direction and chord and `cos²` no less than 0.5, times `min(1, sqrt(next / l))`, `next` the
//!   length of the line it runs on into.
//! - **Handles found along the chord** make the straight line itself, at an even pace: an area between two such lines is exactly straight across.
//!
//! All of it is reckoned where the curves are made (`Net::made_at`, `made_way`), and given in the body's coordinates (`Net::out`).

use super::net::Net;
use crate::companion::body::BodyLine;
use crate::js::jsmath::atan2;
use crate::vec3::{add, add_scaled, cross, distance, dot, length, lerp, newell, scale, sub, unit_recip_or_zero as unit, unit_recip_over, Vec3};

/// The least share of a bend that counts for how a line leaves its point, in radians: with no bend at either far end both directions count alike.
const LEAST_BEND: f64 = 1e-4;
/// How much the bend at the point itself counts beside those at the far ends.
const OWN_BEND: f64 = 0.05;
/// A handle this near to the chord, in radians, lies on it.
const ON_CHORD: f64 = 1e-9;

// ------------------------------------------------------------------ a cubic

/// The place at `t`.
pub fn at(c: &[Vec3; 4], t: f64) -> Vec3 {
    let w = weights(t);
    std::array::from_fn(|k| w[0] * c[0][k] + w[1] * c[1][k] + w[2] * c[2][k] + w[3] * c[3][k])
}

/// The way it goes at `t`: how far the place moves for one of `t`.
pub fn way(c: &[Vec3; 4], t: f64) -> Vec3 {
    let w = slopes(t);
    std::array::from_fn(|k| w[0] * c[0][k] + w[1] * c[1][k] + w[2] * c[2][k] + w[3] * c[3][k])
}

/// The two curves it parts into at `t`: exactly the same line.
pub fn cut(c: &[Vec3; 4], t: f64) -> [[Vec3; 4]; 2] {
    let (a, b, d) = (lerp(&c[0], &c[1], t), lerp(&c[1], &c[2], t), lerp(&c[2], &c[3], t));
    let (e, f) = (lerp(&a, &b, t), lerp(&b, &d, t));
    let m = lerp(&e, &f, t);
    [[c[0], a, e, m], [m, f, d, c[3]]]
}

/// The same line from its other end.
pub fn turned([a, b, c, d]: [Vec3; 4]) -> [Vec3; 4] {
    [d, c, b, a]
}

/// How much a curve turns from end to end, in radians: a bend one way and back counts twice.
pub fn bend(c: &[Vec3; 4]) -> f64 {
    let least = 1e-9 * (distance(&c[0], &c[1]) + distance(&c[1], &c[2]) + distance(&c[2], &c[3]));
    let mut last: Option<Vec3> = None;
    let mut sum = 0.0;
    for leg in [sub(&c[1], &c[0]), sub(&c[2], &c[1]), sub(&c[3], &c[2])].into_iter().filter(|l| length(l) > least) {
        sum += last.map_or(0.0, |l| angle(&l, &leg));
        last = Some(leg);
    }
    sum
}

pub(super) fn weights(t: f64) -> [f64; 4] {
    let s = 1.0 - t;
    [s * s * s, 3.0 * t * s * s, 3.0 * t * t * s, t * t * t]
}

pub(super) fn slopes(t: f64) -> [f64; 4] {
    let s = 1.0 - t;
    [-3.0 * s * s, 3.0 * s * s - 6.0 * t * s, 6.0 * t * s - 3.0 * t * t, 3.0 * t * t]
}

/// The straight line between two places, at an even pace.
pub(super) fn plain(a: Vec3, b: Vec3) -> [Vec3; 4] {
    [a, lerp(&a, &b, 1.0 / 3.0), lerp(&a, &b, 2.0 / 3.0), b]
}

/// Whether a cubic is the straight line between its ends, at an even pace, to a billionth of its length.
pub(super) fn is_plain(c: &[Vec3; 4]) -> bool {
    let to = plain(c[0], c[3]);
    let off = distance(&c[1], &to[1]).max(distance(&c[2], &to[2]));
    off <= 1e-9 * distance(&c[0], &c[3]) + 1e-9
}

/// The angle between two ways, 0 to π.
pub(super) fn angle(a: &Vec3, b: &Vec3) -> f64 {
    atan2(length(&cross(a, b)), dot(a, b))
}

// ------------------------------------------------------------------ the rules

/// The four control points of a line from one of its ends on. They begin and end at its points exactly.
pub fn curve(net: &Net, line: u32, from: u32) -> [Vec3; 4] {
    let Some(l) = net.line_by(line) else { return [net.at(from); 4] };
    let c = given(net, l, &made_curve(net, l));
    if l.ends[0] == from { c } else { turned(c) }
}

/// Whether a line's curve is the straight line between its points, to a billionth of its length.
pub fn is_straight(net: &Net, line: u32) -> bool {
    net.line_by(line).is_some_and(|l| l.straight || is_plain(&made_curve(net, l)))
}

/// A curve of a line's in the body's coordinates.
pub(super) fn given(net: &Net, l: &BodyLine, c: &[Vec3; 4]) -> [Vec3; 4] {
    [net.at(l.ends[0]), net.out(&c[1]), net.out(&c[2]), net.at(l.ends[1])]
}

/// The control points from a line's first end to its second, where the curves are made.
pub(super) fn made_curve(net: &Net, l: &BodyLine) -> [Vec3; 4] {
    let [a, b] = l.ends.map(|p| net.made_at(p));
    if l.straight {
        return plain(a, b);
    }
    if let Some([h, g]) = l.handles {
        return [a, add(&a, &net.made_way(&h)), add(&b, &net.made_way(&g)), b];
    }
    let halfway = |from: &Vec3, h: &Vec3, to: &Vec3| scale(&sub(&add(from, h), to), 0.5);
    let (h, g) = match (handle(net, l, l.ends[0]), handle(net, l, l.ends[1])) {
        (None, None) => return plain(a, b),
        (Some(h), Some(g)) => (h, g),
        (Some(h), None) => (h, halfway(&a, &h, &b)),
        (None, Some(g)) => (halfway(&b, &g, &a), g),
    };
    let chord = sub(&b, &a);
    let along = |h: &Vec3, chord: &Vec3| length(&cross(h, chord)) <= ON_CHORD * length(h) * length(chord) && dot(h, chord) > 0.0;
    if along(&h, &chord) && along(&g, &scale(&chord, -1.0)) {
        return plain(a, b);
    }
    [a, add(&a, &h), add(&b, &g), b]
}

fn other(l: &BodyLine, at: u32) -> u32 {
    if l.ends[0] == at { l.ends[1] } else { l.ends[0] }
}

/// The way from a point along a line to its other end.
fn chord(net: &Net, l: &BodyLine, at: u32) -> Vec3 {
    sub(&net.made_at(other(l, at)), &net.made_at(at))
}

/// The handle that the rules give a line at one of its ends, or None where it has nothing to run on into there.
fn handle(net: &Net, l: &BodyLine, at: u32) -> Option<Vec3> {
    let to = leave(net, l, at)?;
    let d = chord(net, l, at);
    let far = length(&d);
    let next = net.runs_on(l.id, at).and_then(|n| net.line_by(n)).map_or(far, |n| length(&chord(net, n, at)));
    // cos²(a/2) is (1 + cos a) / 2.
    let half = ((1.0 + dot(&to, &d) / far) / 2.0).max(0.5);
    Some(scale(&to, far / (3.0 * half) * (next / far).sqrt().min(1.0)))
}

/// Which way a line leaves one of its ends, or None where it has nothing to run on into.
fn leave(net: &Net, l: &BodyLine, at: u32) -> Option<Vec3> {
    let on = chord(net, l, at);
    if let Some(next) = net.runs_on(l.id, at).and_then(|n| net.line_by(n)) {
        let come = scale(&chord(net, next, at), -1.0);
        if next.straight {
            return unit_recip_over(&come, length(&come), 0.0);
        }
        if let Some(h) = next.handles {
            let h = net.made_way(&h[usize::from(next.ends[0] != at)]);
            if let Some(h) = unit_recip_over(&h, length(&h), 1e-9 * length(&come)) {
                return Some(scale(&h, -1.0));
            }
        }
        // Lengths don't count: a short neighbor would pull a long line askew.
        let here = angle(&come, &on);
        let (before, after) = (turn(net, next, other(next, at)).unwrap_or(here), turn(net, l, other(l, at)).unwrap_or(here));
        let sum = add(&scale(&unit(&come), after + LEAST_BEND + OWN_BEND * here), &scale(&unit(&on), before + LEAST_BEND + OWN_BEND * here));
        return unit_recip_over(&sum, length(&sum), 1e-12);
    }
    if net.point(at)?.corner || net.lines_at(at).iter().any(|x| net.is_hard(*x)) {
        return None;
    }
    let mut n = unit(&net.areas_at(at).iter().fold([0.0; 3], |s, a| add_scaled(&s, &facing(net, *a), opening(net, *a, at))));
    if let Some(t) = through(net, at) {
        n = unit(&add_scaled(&n, &t, -dot(&n, &t)));
    }
    let flat = add_scaled(&on, &n, -dot(&on, &n));
    unit_recip_over(&flat, length(&flat), 1e-9 * length(&on))
}

/// The direction in which two lines run through a point where a third one ends.
fn through(net: &Net, at: u32) -> Option<Vec3> {
    let l = net.lines_at(at).iter().find(|l| net.runs_on(**l, at).is_some()).and_then(|l| net.line_by(*l))?;
    if l.straight {
        let c = chord(net, l, at);
        return unit_recip_over(&c, length(&c), 0.0);
    }
    leave(net, l, at)
}

/// How much the way along a line turns at one of its ends, by the straight ways between the points. None where it doesn't run on.
fn turn(net: &Net, l: &BodyLine, at: u32) -> Option<f64> {
    let next = net.line_by(net.runs_on(l.id, at)?)?;
    Some(angle(&scale(&chord(net, l, at), -1.0), &chord(net, next, at)))
}

/// The angle an area has at one of its points, by the straight ways to the two beside it.
fn opening(net: &Net, area: u32, at: u32) -> f64 {
    let Some((ring, k)) = net.area(area).and_then(|a| Some((&a.ring, a.ring.iter().position(|p| *p == at)?))) else { return 0.0 };
    let to = |k: usize| sub(&net.made_at(ring[k % ring.len()]), &net.made_at(at));
    angle(&to(k + 1), &to(k + ring.len() - 1))
}

/// The way an area faces by the points of its ring, where the curves are made: outward in a frame that isn't mirrored.
fn facing(net: &Net, area: u32) -> Vec3 {
    net.area(area).map_or([0.0; 3], |a| unit(&newell(&a.ring.iter().map(|p| net.made_at(*p)).collect::<Vec<_>>())))
}
