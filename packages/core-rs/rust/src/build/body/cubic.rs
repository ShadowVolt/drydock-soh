// SPDX-License-Identifier: MIT
//! What the tools do with a line's cubic beyond curve.rs, which has places on it, its ways and its cut: a part of it, the one that fits some places best, the place nearest to
//! a point, its length and its handles.

use super::curve::{at, cut, way};
use crate::vec3::{add_scaled, distance, dot, lerp, sub, Vec3};

pub type Cubic = [Vec3; 4];

/// The four weights of a cubic at `t`.
pub fn weights(t: f64) -> [f64; 4] {
    let s = 1.0 - t;
    [s * s * s, 3.0 * t * s * s, 3.0 * t * t * s, t * t * t]
}

/// Its part from `a` to `b`, `a` less than `b`.
pub fn part(c: &Cubic, a: f64, b: f64) -> Cubic {
    let on = if a > 0.0 { cut(c, a)[1] } else { *c };
    if b < 1.0 { cut(&on, (b - a) / (1.0 - a))[0] } else { on }
}

/// The cubic between two points that comes nearest to `places`, each at its share of the way. Places of one cubic give that very one.
pub fn fitted(from: &Vec3, to: &Vec3, places: &[(f64, Vec3)]) -> Cubic {
    let (mut m, mut r) = ([0.0; 3], [[0.0; 3]; 2]);
    for (t, p) in places {
        let w = weights(*t);
        let left: Vec3 = std::array::from_fn(|k| p[k] - (w[0] + w[1]) * from[k] - (w[2] + w[3]) * to[k]);
        m[0] += w[1] * w[1];
        m[1] += w[1] * w[2];
        m[2] += w[2] * w[2];
        r[0] = add_scaled(&r[0], &left, w[1]);
        r[1] = add_scaled(&r[1], &left, w[2]);
    }
    let by = m[0] * m[2] - m[1] * m[1];
    if by.is_nan() || by <= 1e-12 {
        return [*from, lerp(from, to, 1.0 / 3.0), lerp(from, to, 2.0 / 3.0), *to];
    }
    // The handles by themselves, so that a straight one is found to the last digits.
    let a: Vec3 = std::array::from_fn(|k| (m[2] * r[0][k] - m[1] * r[1][k]) / by);
    let b: Vec3 = std::array::from_fn(|k| (m[0] * r[1][k] - m[1] * r[0][k]) / by);
    [*from, add_scaled(from, &a, 1.0), add_scaled(to, &b, 1.0), *to]
}

/// How far two cubics are from each other at most, by their control points.
pub fn apart(a: &Cubic, b: &Cubic) -> f64 {
    a.iter().zip(b).map(|(p, q)| distance(p, q)).fold(0.0, f64::max)
}

/// Its ways from the ends to their handles, as a line's record has them.
pub fn handles(c: &Cubic) -> [Vec3; 2] {
    [sub(&c[1], &c[0]), sub(&c[2], &c[3])]
}

/// The place on it nearest to `p`, as the share of the way.
pub fn nearest(c: &Cubic, p: &Vec3) -> f64 {
    const LOOKS: u32 = 32;
    let off = |t: f64| distance(&at(c, t), p);
    let first = (0..=LOOKS).map(|k| f64::from(k) / f64::from(LOOKS)).fold((f64::INFINITY, 0.0), |best, t| if off(t) < best.0 { (off(t), t) } else { best });
    let mut t = first.1;
    for _ in 0..12 {
        let (d, v) = (sub(&at(c, t), p), way(c, t));
        let by = dot(&d, &v) / dot(&v, &v);
        if !by.is_finite() || by.abs() < 1e-14 {
            break;
        }
        t = (t - by).clamp(0.0, 1.0);
    }
    if off(t) <= first.0 { t } else { first.1 }
}

/// The length of it, by short steps.
pub fn long(c: &Cubic) -> f64 {
    const STEPS: u32 = 16;
    (0..STEPS).map(|k| distance(&at(c, f64::from(k) / f64::from(STEPS)), &at(c, f64::from(k + 1) / f64::from(STEPS)))).sum()
}
