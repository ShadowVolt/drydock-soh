// SPDX-License-Identifier: MIT
//! Flat paths of straight and curved stretches, and a frame's axes (from build/deck-frames.ts): what a corridor's legs, a down toward a curve and
//! the drawings of rooms are worked out with.

use crate::companion::Corner;
use crate::format::errors::SohError;
use crate::model::mat4::Mat4;
use crate::js::jsmath::{atan, atan2, cos, hypot, sin};
use crate::js::jsnum::{js_max, js_min, js_sign};
use crate::planned::Makers;
use crate::vec3::{dot, length_hypot, scale, sub, unit_div_hypot, Vec2, Vec3};

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// One stretch of a flat path: its start, its start direction (unit), its signed curvature (0 straight, over 0 turning left), its length and where it starts along the path.
#[derive(Clone)]
pub struct PathStep {
    pub p: Vec2,
    pub t: Vec2,
    pub k: f64,
    pub len: f64,
    pub at: f64,
}

use std::f64::consts::PI;

fn unit(a: &Vec3) -> Vec3 {
    if length_hypot(a) > 0.0 { unit_div_hypot(a) } else { [0.0; 3] }
}

/// `x` made square to the unit `z`, then unit.
pub(crate) fn square_to(x: &Vec3, z: &Vec3) -> Vec3 {
    unit(&sub(x, &scale(z, dot(x, z))))
}

/// A frame from its origin and three unit axes (columns).
pub(crate) fn frame_of(o: &Vec3, x: &Vec3, y: &Vec3, z: &Vec3) -> Mat4 {
    [x[0], y[0], z[0], o[0], x[1], y[1], z[1], o[1], x[2], y[2], z[2], o[2], 0.0, 0.0, 0.0, 1.0]
}

pub(crate) fn col(m: &Mat4, c: usize) -> Vec3 {
    [m[c], m[4 + c], m[8 + c]]
}

/// An angle put in (-π, π].
pub(crate) fn wrap_angle(a: f64) -> f64 {
    let x = a % (2.0 * PI);
    if x <= -PI {
        x + 2.0 * PI
    } else if x > PI {
        x - 2.0 * PI
    } else {
        x
    }
}

// ------------------------------------------------------------------ flat paths of straight and curved stretches

fn rot2(v: Vec2, a: f64) -> Vec2 {
    let (c, s) = (cos(a), sin(a));
    [v[0] * c - v[1] * s, v[0] * s + v[1] * c]
}

/// The stretches of a flat path of corners (each with the bulge, tan(angle/4), of the arc to the next corner, a positive bulge turning left), closed back to its first corner when `closed`. A stretch of no length is left out. (`scale` turns a corner's two numbers into feet; [1, 1] when left out.)
pub fn path_steps(path: &[Corner], closed: bool, scale: Option<&Vec2>) -> Vec<PathStep> {
    let k = scale.copied().unwrap_or([1.0, 1.0]);
    let (n, mut at) = (path.len(), 0.0);
    let mut steps = vec![];
    for i in 0..if closed { n } else { n.saturating_sub(1) } {
        let (a, b) = (&path[i], &path[(i + 1) % n]);
        let p = [a.at[0] * k[0], a.at[1] * k[1]];
        let d = [b.at[0] * k[0] - p[0], b.at[1] * k[1] - p[1]];
        let c = hypot(&d);
        if c.is_nan() || c <= 1e-12 {
            continue;
        }
        let chord = [d[0] / c, d[1] / c];
        let theta = 4.0 * atan(a.bulge.unwrap_or(0.0));
        let step = if theta.abs() < 1e-12 {
            PathStep { p, t: chord, k: 0.0, len: c, at }
        } else {
            let r = c / (2.0 * sin(theta.abs() / 2.0));
            PathStep { p, t: rot2(chord, -theta / 2.0), k: js_sign(theta) / r, len: r * theta.abs(), at }
        };
        at += step.len;
        steps.push(step);
    }
    steps
}

/// The path's whole length.
pub fn path_length(steps: &[PathStep]) -> f64 {
    steps.last().map_or(0.0, |s| s.at + s.len)
}

/// The middle of a curved stretch.
fn middle(st: &PathStep) -> Vec2 {
    [st.p[0] - st.t[1] / st.k, st.p[1] + st.t[0] / st.k]
}

/// The point and unit direction at length `l` along one stretch.
fn step_at(st: &PathStep, l: f64) -> (Vec2, Vec2) {
    if st.k == 0.0 {
        return ([st.p[0] + st.t[0] * l, st.p[1] + st.t[1] * l], st.t);
    }
    let (ck, phi) = (middle(st), st.k * l);
    let r = rot2([st.p[0] - ck[0], st.p[1] - ck[1]], phi);
    ([ck[0] + r[0], ck[1] + r[1]], rot2(st.t, phi))
}

/// The point and unit direction at length `s` along the path, held to its ends (a closed path wraps round).
pub fn path_at(steps: &[PathStep], s: f64, closed: bool) -> Result<(Vec2, Vec2), SohError> {
    if steps.is_empty() {
        return Err(SohError::new("a path needs two corners apart"));
    }
    let total = path_length(steps);
    let s = if closed && total > 0.0 { (s % total + total) % total } else { s };
    let s = js_min(js_max(s, 0.0), total);
    let st = &steps[steps.partition_point(|x| x.at <= s).max(1) - 1];
    Ok(step_at(st, js_min(s - st.at, st.len)))
}

/// The length along the path of its point nearest `q`.
pub(crate) fn nearest_on_path(steps: &[PathStep], q: &Vec2) -> Result<f64, SohError> {
    let (mut best, mut dist) = (0.0, f64::INFINITY);
    let mut consider = |s: f64| -> Result<(), SohError> {
        let p = path_at(steps, s, false)?.0;
        let d = hypot(&[q[0] - p[0], q[1] - p[1]]);
        if d < dist {
            (best, dist) = (s, d);
        }
        Ok(())
    };
    for st in steps {
        consider(st.at)?;
        consider(st.at + st.len)?;
        let l = if st.k == 0.0 {
            (q[0] - st.p[0]) * st.t[0] + (q[1] - st.p[1]) * st.t[1]
        } else {
            let ck = middle(st);
            let (a, b) = ([st.p[0] - ck[0], st.p[1] - ck[1]], [q[0] - ck[0], q[1] - ck[1]]);
            if hypot(&b) < 1e-12 {
                continue;
            }
            let mut alpha = atan2(a[0] * b[1] - a[1] * b[0], a[0] * b[0] + a[1] * b[1]);
            if st.k > 0.0 && alpha < 0.0 {
                alpha += 2.0 * PI;
            }
            if st.k < 0.0 && alpha > 0.0 {
                alpha -= 2.0 * PI;
            }
            alpha / st.k
        };
        if l > 0.0 && l < st.len {
            consider(st.at + l)?;
        }
    }
    Ok(best)
}

/// Whether the path, cut into short straight pieces, crosses itself (a closed path's ends meet, which isn't a crossing).
pub fn path_crosses_itself(steps: &[PathStep], closed: bool) -> bool {
    let Some(last) = steps.last() else { return false };
    let mut pts: Vec<Vec2> = vec![];
    for st in steps {
        let n = if st.k == 0.0 { 1.0 } else { js_max(1.0, ((st.k * st.len).abs() / (PI / 32.0)).ceil()) };
        pts.extend((0..n as usize).map(|i| step_at(st, st.len * i as f64 / n).0));
    }
    if !closed {
        pts.push(step_at(last, last.len).0);
    }
    let segs = pts.len() - usize::from(!closed);
    let seg = |i: usize| (pts[i], pts[(i + 1) % pts.len()]);
    let orient = |a: Vec2, b: Vec2, c: Vec2| (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    (0..segs).any(|i| {
        let (a, b) = seg(i);
        (i + 2..segs).filter(|j| !(closed && i == 0 && *j == segs - 1)).any(|j| {
            let (c, d) = seg(j);
            orient(a, b, c) * orient(a, b, d) < 0.0 && orient(c, d, a) * orient(c, d, b) < 0.0
        })
    })
}
