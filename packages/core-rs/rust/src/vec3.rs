// SPDX-License-Identifier: MIT
//! The crate's vectors and boxes, and the comparing of bytes: every small helper over them is here, once, and no other
//! file defines its own (test/one-vector-module.test.ts fails with the file and line of one that does). mat4.rs has the
//! matrices.
//!
//! **To add one.** The TypeScript core has the same few names in many files, and they are not all the same
//! calculation: some divide by the length and some multiply by 1 over it, some take `hypot` and some `sqrt`, and at zero
//! length one gives zeros, another null, another NaN. Their last bits differ, and the results are compared bit for bit.
//! So a helper goes in with a name that says what it does: `unit_div_or_zero` (each number divided by the length; zeros
//! for a vector of no length), `unit_recip_or_none`, and so on, with the order of its operations as the original has
//! it. Merge two only when they are the same calculation. ported/ says where each TypeScript one went (`helpers`).

pub use crate::model::mat4::Vec3;

/// A point or a direction in a plane, or a UV.
pub type Vec2 = [f64; 2];

/// a - b.
#[inline(always)]
pub fn sub(a: &Vec3, b: &Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// a × b.
#[inline(always)]
pub fn cross(a: &Vec3, b: &Vec3) -> Vec3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/// a · b, summed from x on.
#[inline(always)]
pub fn dot(a: &Vec3, b: &Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// A box by its corners.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Bounds {
    pub min: Vec3,
    pub max: Vec3,
}

/// A straight piece from one point to another.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Segment {
    pub a: Vec3,
    pub b: Vec3,
}

/// Where a point was and where an edit put it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Moved {
    pub from: Vec3,
    pub to: Vec3,
}

/// a + b.
#[inline(always)]
pub fn add(a: &Vec3, b: &Vec3) -> Vec3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

/// a + b k. (`along`, and `add` of three arguments; where the original multiplies k by b the product is the same.)
#[inline(always)]
pub fn add_scaled(a: &Vec3, b: &Vec3, k: f64) -> Vec3 {
    [a[0] + b[0] * k, a[1] + b[1] * k, a[2] + b[2] * k]
}

/// a k. (`mul`, `times`.)
#[inline(always)]
pub fn scale(a: &Vec3, k: f64) -> Vec3 {
    [a[0] * k, a[1] * k, a[2] * k]
}

/// `a.map(f)`, gone in its caller. The standard library's `map` of an array isn't marked for inlining, so when the crate is
/// built in more than one codegen unit it stays a call, and one more for each value. For loops that run often.
#[inline(always)]
pub fn each<T: Copy, U, const N: usize>(a: [T; N], mut f: impl FnMut(T) -> U) -> [U; N] {
    std::array::from_fn(|k| f(a[k]))
}

/// The length as the square root of the squares' sum: geometry/vec.ts `length`, also where a file imports it as `len`.
#[inline(always)]
pub fn length(a: &Vec3) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

/// The length by `Math.hypot`, which rounds otherwise in the last bit: the `len` that files define themselves.
#[inline(always)]
pub fn length_hypot(a: &Vec3) -> f64 {
    crate::js::jsmath::hypot3(a[0], a[1], a[2])
}

/// length(a - b).
#[inline(always)]
pub fn distance(a: &Vec3, b: &Vec3) -> f64 {
    length(&sub(a, b))
}

/// The square of the distance from `p` to the segment a b (AuPoint::PointOnSegment and Distance2, OpenShoresMain@063e763
/// src/lib/math/aupoint.h:1399-1418, :641-645).
pub fn distance2_to_segment(p: &Vec3, a: &Vec3, b: &Vec3) -> f64 {
    let along = sub(b, a);
    let len = length(&along);
    let near = if len == 0.0 {
        *a
    } else {
        let t = dot(&sub(p, a), &along) / len;
        if t <= 0.0 {
            *a
        } else if t >= len {
            *b
        } else {
            [0, 1, 2].map(|k| a[k] + along[k] * t / len)
        }
    };
    let off = sub(p, &near);
    dot(&off, &off)
}

/// length_hypot(a - b).
#[inline(always)]
pub fn distance_hypot(a: &Vec3, b: &Vec3) -> f64 {
    length_hypot(&sub(a, b))
}

/// The point a share `t` of the way from `a` to `b`, as a + (b - a) t.
#[inline(always)]
pub fn lerp(a: &Vec3, b: &Vec3, t: f64) -> Vec3 {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

/// The same as a (1 - f) + b f, which rounds otherwise in the last bit (`lerpWeighted`, and `lerp` of slice and surface-walk).
#[inline(always)]
pub fn lerp_weighted(a: &Vec3, b: &Vec3, f: f64) -> Vec3 {
    let s = 1.0 - f;
    [a[0] * s + b[0] * f, a[1] * s + b[1] * f, a[2] * s + b[2] * f]
}

/// (a + b) / 2, which is also (a + b) 0.5.
#[inline(always)]
pub fn mid(a: &Vec3, b: &Vec3) -> Vec3 {
    [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0, (a[2] + b[2]) / 2.0]
}

/// a 0.5 + b 0.5 (subdivide.ts `midpoint`).
#[inline(always)]
pub fn mid_of_halves(a: &Vec3, b: &Vec3) -> Vec3 {
    [a[0] * 0.5 + b[0] * 0.5, a[1] * 0.5 + b[1] * 0.5, a[2] * 0.5 + b[2] * 0.5]
}

/// Each number divided by `length`; NaN for a vector of no length.
#[inline(always)]
pub fn unit_div(a: &Vec3) -> Vec3 {
    let l = length(a);
    [a[0] / l, a[1] / l, a[2] / l]
}

/// Each number divided by `length_hypot`; NaN for a vector of no length.
#[inline(always)]
pub fn unit_div_hypot(a: &Vec3) -> Vec3 {
    let l = length_hypot(a);
    [a[0] / l, a[1] / l, a[2] / l]
}

/// Each number times 1 over `length`; NaN for a vector of no length.
#[inline(always)]
pub fn unit_recip(a: &Vec3) -> Vec3 {
    scale(a, 1.0 / length(a))
}

/// Each number times 1 over `length_hypot`; NaN for a vector of no length.
#[inline(always)]
pub fn unit_recip_hypot(a: &Vec3) -> Vec3 {
    scale(a, 1.0 / length_hypot(a))
}

/// The unit vector as the game's face code has it (geometry/rasterise.ts `unit`): divided by `length`, and with 1 for x
/// where the length is 0.
#[inline(always)]
pub fn unit_div_or_x(a: &Vec3) -> Vec3 {
    let l = length(a);
    if l != 0.0 { [a[0] / l, a[1] / l, a[2] / l] } else { [1.0, a[1], a[2]] }
}

/// A unit vector where the length passes `min`: `unit_over(a, length_hypot(a), 1e-12)`. None otherwise. A file whose `unit`
/// gives zeros or null at no length calls one of these two, with the length it takes.
#[inline(always)]
pub fn unit_div_over(a: &Vec3, l: f64, min: f64) -> Option<Vec3> {
    (l > min).then(|| [a[0] / l, a[1] / l, a[2] / l])
}

/// The same with each number times 1 / l.
#[inline(always)]
pub fn unit_recip_over(a: &Vec3, l: f64, min: f64) -> Option<Vec3> {
    (l > min).then(|| scale(a, 1.0 / l))
}

/// Each number times 1 over `length`; zeros for a vector of no length (texture/charts.ts and wrap.ts `unit`).
#[inline(always)]
pub fn unit_recip_or_zero(a: &Vec3) -> Vec3 {
    unit_recip_over(a, length(a), 0.0).unwrap_or([0.0; 3])
}

/// Each number divided by `length`; the vector itself where its length is 0 (AuPoint::Unit; texture/game-projections.ts
/// `unit3`).
#[inline(always)]
pub fn unit_div_or_same(a: &Vec3) -> Vec3 {
    let l = length(a);
    if l == 0.0 { *a } else { [a[0] / l, a[1] / l, a[2] / l] }
}

/// Its mirror image, left to right.
#[inline(always)]
pub fn mirror_x(p: &Vec3) -> Vec3 {
    [-p[0], p[1], p[2]]
}

/// `a` or its opposite, the one whose largest number is above 0, so an axis found either way round is the same axis
/// (texture/charts.ts `signed`).
pub fn largest_up(a: &Vec3) -> Vec3 {
    let mut k = 0;
    for i in 1..3 {
        if a[i].abs() > a[k].abs() + 1e-6 {
            k = i;
        }
    }
    if a[k] < 0.0 { scale(a, -1.0) } else { *a }
}

/// A unit vector across `a`: the ship's axis least along it, made square to it (texture/charts.ts `across`).
pub fn unit_across(a: &Vec3) -> Vec3 {
    const AXES: [Vec3; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    let mut w = &AXES[0];
    for x in &AXES {
        if dot(x, a).abs() < dot(w, a).abs() - 1e-6 {
            w = x;
        }
    }
    unit_recip_or_zero(&sub(w, &scale(a, dot(w, a))))
}

/// `a` made square to the unit `way`, as a unit vector; any unit across `way` where `a` lies along it.
pub fn unit_square_to(a: &Vec3, way: &Vec3) -> Vec3 {
    let u = sub(a, &scale(way, dot(a, way)));
    if length(&u) > 1e-6 { unit_recip_or_zero(&u) } else { unit_across(way) }
}

/// What of `a` is level, as a unit vector; zero for one straight up.
pub fn unit_level(a: &Vec3) -> Vec3 {
    unit_recip_or_zero(&[a[0], a[1], 0.0])
}

/// The angle from `a` to `b` about the way they are square to.
pub fn angle_about(way: &Vec3, a: &Vec3, b: &Vec3) -> f64 {
    crate::js::jsmath::atan2(dot(&cross(a, b), way), dot(a, b))
}

/// The same three numbers, by `===`: -0 is 0, NaN is never the same.
#[inline(always)]
pub fn same_point(a: &Vec3, b: &Vec3) -> bool {
    a[0] == b[0] && a[1] == b[1] && a[2] == b[2]
}

/// The area vector of a polygon, twice its area long (Newell's sum, in the order the files have it).
pub fn newell(points: &[Vec3]) -> Vec3 {
    let mut n = [0.0; 3];
    for (i, a) in points.iter().enumerate() {
        let b = &points[(i + 1) % points.len()];
        n[0] += (a[1] - b[1]) * (a[2] + b[2]);
        n[1] += (a[2] - b[2]) * (a[0] + b[0]);
        n[2] += (a[0] - b[0]) * (a[1] + b[1]);
    }
    n
}

/// The box round some points, by `<` and `>` (a NaN is passed over); None for no points.
pub fn box_of<'a>(points: impl IntoIterator<Item = &'a Vec3>) -> Option<Bounds> {
    let mut points = points.into_iter();
    let first = points.next()?;
    let mut b = Bounds { min: [f64::INFINITY; 3], max: [f64::NEG_INFINITY; 3] };
    for p in std::iter::once(first).chain(points) {
        for k in 0..3 {
            if p[k] < b.min[k] {
                b.min[k] = p[k];
            }
            if p[k] > b.max[k] {
                b.max[k] = p[k];
            }
        }
    }
    Some(b)
}

/// The cross product of two vectors in a plane: a's x times b's y less a's y times b's x.
#[inline(always)]
pub fn cross2(a: &Vec2, b: &Vec2) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

/// Twice the area of a polygon in a plane, more than 0 when it runs counterclockwise. `areaOf` and `signedArea` are half.
pub fn area_twice(points: &[Vec2]) -> f64 {
    let mut s = 0.0;
    for (i, a) in points.iter().enumerate() {
        let b = &points[(i + 1) % points.len()];
        s += a[0] * b[1] - b[0] * a[1];
    }
    s
}

/// `Math.min(Math.max(x, lo), hi)`.
#[inline(always)]
pub fn clamp(x: f64, lo: f64, hi: f64) -> f64 {
    crate::js::jsnum::js_min(crate::js::jsnum::js_max(x, lo), hi)
}

/// x from 0 to 1, by `<` and `>`: a NaN stays.
#[inline(always)]
#[allow(clippy::manual_clamp)]
pub fn clamp01(x: f64) -> f64 {
    if x < 0.0 {
        0.0
    } else if x > 1.0 {
        1.0
    } else {
        x
    }
}

/// Whether two runs of bytes are equal, with no call for two of one byte (as most attribute blocks are).
#[inline(always)]
pub fn same_bytes(a: &[u8], b: &[u8]) -> bool {
    match (a, b) {
        ([x], [y]) => x == y,
        _ => a == b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_are_the_same_by_length_and_value() {
        assert!(same_bytes(&[], &[]) && same_bytes(&[1], &[1]) && same_bytes(&[1, 2], &[1, 2]));
        assert!(!same_bytes(&[1], &[2]) && !same_bytes(&[1], &[1, 1]) && !same_bytes(&[], &[0]) && !same_bytes(&[1, 2], &[1, 3]));
    }

    #[test]
    fn they_are_right_handed_and_in_order() {
        assert_eq!(cross(&[1.0, 0.0, 0.0], &[0.0, 1.0, 0.0]), [0.0, 0.0, 1.0]);
        assert_eq!(cross(&[2.0, 3.0, 5.0], &[7.0, 11.0, 13.0]), [-16.0, 9.0, 1.0]);
        assert_eq!(sub(&[5.0, 7.0, 9.0], &[1.0, 2.0, 4.0]), [4.0, 5.0, 5.0]);
        assert_eq!(dot(&[1.0, 2.0, 3.0], &[4.0, 5.0, 6.0]), 32.0);
        // From x on: the 1 is lost beside 1e16 before that goes.
        assert_eq!(dot(&[1e16, 1.0, -1e16], &[1.0, 1.0, 1.0]), 0.0);
    }
}
