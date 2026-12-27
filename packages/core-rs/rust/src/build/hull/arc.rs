// SPDX-License-Identifier: MIT
//! The round section the bevel's strip and the fillet's strip are built from (build/hull/arc.ts): a cubic Bezier from one
//! point to another, leaving and arriving along given directions, with the handle length that makes it the circular arc of
//! that chord and turn (two cubics, meeting at the arc's middle, past a turn of 120 degrees).

#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::format::errors::SohError;
use crate::js::jsmath;
use crate::js::jsnum::{js_max, js_min, to_js_string};
use crate::planned::Makers;
use crate::vec3::{add, dot, length, scale, sub, Vec3};
use std::f64::consts::PI;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// `a` made unit length, with -0 made 0.
fn unit(a: &Vec3) -> Vec3 {
    let l = length(a);
    a.map(|x| x / l + 0.0)
}

type Cubic = [Vec3; 4];

/// The unit directions at the arc's ends; refused when one is zero.
fn ends(d_a: &Vec3, d_b: &Vec3, what: &str) -> Result<[Vec3; 2], SohError> {
    let (la, lb) = (length(d_a), length(d_b));
    if !(la > 0.0) || !(lb > 0.0) {
        return Err(SohError::new(format!("{what}: an arc needs a direction at each end, got a zero one")));
    }
    Ok([scale(d_a, 1.0 / la), scale(d_b, 1.0 / lb)])
}

/// The cubic from pA leaving along dA to pB arriving against dB (so dB points from pB back along the curve, as dA points from pA along it). Each handle is (4/3) tan(phi/4) d / (2 sin(phi/2)) long, phi the angle the curve turns (between dA and -dB) and d the chord: for a chord and turn that fit a circle (the two directions making equal angles with the chord) that is the standard four-thirds rule for the circle's radius, so the cubic keeps within 0.03 % of the circular arc on a quarter turn. With no turn the handles are a third of the chord (the limit).
fn cubic_of(p_a: &Vec3, d_a: &Vec3, p_b: &Vec3, d_b: &Vec3, what: &str) -> Result<Cubic, SohError> {
    let [ua, ub] = ends(d_a, d_b, what)?;
    let d = length(&sub(p_b, p_a));
    let phi = turn_of(&ua, &ub);
    let h = if phi < 1e-9 { d / 3.0 } else { ((4.0 / 3.0) * jsmath::tan(phi / 4.0) * d) / (2.0 * jsmath::sin(phi / 2.0)) };
    Ok([*p_a, add(p_a, &scale(&ua, h)), add(p_b, &scale(&ub, h)), *p_b])
}

/// The angle a curve leaving along unit ua and arriving against unit ub turns through.
fn turn_of(ua: &Vec3, ub: &Vec3) -> f64 {
    jsmath::acos(js_max(-1.0, js_min(1.0, -dot(ua, ub))))
}

/// A turn past this is drawn as two cubics, each half of it: one cubic drifts from the circle by 0.15 % at 120 degrees and 1.3 % at 170..
const SPLIT_TURN: f64 = (120.0 * PI) / 180.0;

/// The arc as one cubic, or for a turn past SPLIT_TURN as two, meeting at the arc's middle: the point the circle of that chord and turn reaches halfway, where it runs along the chord. Each half turns half as far, so the whole keeps within 0.03 % of the circle up to a half turn.
fn pieces_of(p_a: &Vec3, d_a: &Vec3, p_b: &Vec3, d_b: &Vec3, what: &str) -> Result<Vec<Cubic>, SohError> {
    let [ua, ub] = ends(d_a, d_b, what)?;
    let phi = turn_of(&ua, &ub);
    let chord = sub(p_b, p_a);
    let d = length(&chord);
    if !(phi > SPLIT_TURN) || !(d > 0.0) {
        return Ok(vec![cubic_of(p_a, d_a, p_b, d_b, what)?]);
    }
    let cu = scale(&chord, 1.0 / d);
    let off = sub(&ua, &scale(&cu, dot(&ua, &cu)));
    let lo = length(&off);
    if !(lo > 0.0) {
        return Ok(vec![cubic_of(p_a, d_a, p_b, d_b, what)?]);
    }
    // The circle's radius is d / (2 sin(phi/2)); its middle stands r (1 - cos(phi/2)) off the chord's, the way dA leaves.
    let sag = (d / (2.0 * jsmath::sin(phi / 2.0))) * (1.0 - jsmath::cos(phi / 2.0));
    let m = add(&scale(&add(p_a, p_b), 0.5), &scale(&off, sag / lo));
    Ok(vec![cubic_of(p_a, d_a, &m, &scale(&cu, -1.0), what)?, cubic_of(&m, &cu, p_b, d_b, what)?])
}

/// The piece and its own parameter at u (0 to 1 along the whole arc).
fn piece_at(pieces: &[Cubic], u: f64) -> (&Cubic, f64) {
    match pieces {
        [q] => (q, u),
        _ if u <= 0.5 => (&pieces[0], 2.0 * u),
        _ => (&pieces[1], 2.0 * u - 1.0),
    }
}

fn check_segments(segments: f64, what: &str) -> Result<usize, SohError> {
    if !(segments.is_finite() && segments.trunc() == segments && segments >= 1.0) {
        return Err(SohError::new(format!("{what}: an arc needs a whole number of segments, 1 or more, got {}", to_js_string(segments))));
    }
    Ok(segments as usize)
}

/// `segments + 1` points of the arc from pA to pB (two cubics past a turn of 120 degrees), at even steps of the curve's parameter; the first is pA and the last pB, exactly. (`what` is 'arcSection' when left out.)
pub fn arc_section(p_a: &Vec3, d_a: &Vec3, p_b: &Vec3, d_b: &Vec3, segments: f64, what: Option<&str>) -> Result<Vec<Vec3>, SohError> {
    let what = what.unwrap_or("arcSection");
    let n = check_segments(segments, what)?;
    let pieces = pieces_of(p_a, d_a, p_b, d_b, what)?;
    let mut out = Vec::with_capacity(n + 1);
    out.push(*p_a);
    for k in 1..n {
        let (q, t) = piece_at(&pieces, k as f64 / segments);
        let s = 1.0 - t;
        let (w0, w1, w2, w3) = (s * s * s, 3.0 * s * s * t, 3.0 * s * t * t, t * t * t);
        out.push([0, 1, 2].map(|i| w0 * q[0][i] + w1 * q[1][i] + w2 * q[2][i] + w3 * q[3][i]));
    }
    out.push(*p_b);
    Ok(out)
}

/// `segments + 1` points of the cubic from pA to pB with the handles hA and hB, from pA along the curve and from pB back along it, at
/// even steps of its parameter, and the unit direction it runs in at each.
pub(crate) fn section_by_handles([p_a, p_b]: &[Vec3; 2], [h_a, h_b]: &[Vec3; 2], segments: f64, what: &str) -> Result<(Vec<Vec3>, Vec<Vec3>), SohError> {
    let n = check_segments(segments, what)?;
    let q = [*p_a, add(p_a, h_a), add(p_b, h_b), *p_b];
    let mix = |w: [f64; 3], v: [&Vec3; 3]| add(&add(&scale(v[0], w[0]), &scale(v[1], w[1])), &scale(v[2], w[2]));
    let steps = [sub(&q[1], &q[0]), sub(&q[2], &q[1]), sub(&q[3], &q[2])];
    let at = |k: usize| {
        let t = k as f64 / segments;
        let s = 1.0 - t;
        let along = mix([s * s, 2.0 * s * t, t * t], [&steps[0], &steps[1], &steps[2]]);
        // From pA, by the way along each of the three sides so far.
        let off = mix([1.0 - s * s * s, t * t * (3.0 - 2.0 * t), t * t * t], [&steps[0], &steps[1], &steps[2]]);
        (if k == n { *p_b } else { add(p_a, &off) }, unit(&along))
    };
    Ok((0..=n).map(at).unzip())
}

/// The unit direction the arc runs in at each of arcSection's points, from pA towards pB: dA (made unit) at the first, -dB at the last. (`what` is 'arcSection' when left out.)
pub fn arc_tangents(p_a: &Vec3, d_a: &Vec3, p_b: &Vec3, d_b: &Vec3, segments: f64, what: Option<&str>) -> Result<Vec<Vec3>, SohError> {
    let what = what.unwrap_or("arcSection");
    let n = check_segments(segments, what)?;
    let pieces = pieces_of(p_a, d_a, p_b, d_b, what)?;
    let mut out = Vec::with_capacity(n + 1);
    out.push(unit(d_a));
    for k in 1..n {
        let (q, t) = piece_at(&pieces, k as f64 / segments);
        let s = 1.0 - t;
        let a = scale(&sub(&q[1], &q[0]), 3.0 * s * s);
        let b = scale(&sub(&q[2], &q[1]), 6.0 * s * t);
        let c = scale(&sub(&q[3], &q[2]), 3.0 * t * t);
        out.push(unit(&add(&add(&a, &b), &c)));
    }
    out.push(unit(&scale(d_b, -1.0)));
    Ok(out)
}
