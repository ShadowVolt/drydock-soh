// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! 4x4 affine matrices: 16 numbers, row-major; a point p maps to M·[x, y, z, 1]. Units are feet.
//!
//! Numbers are f64; `cos`, `sin` and `hypot` are JavaScript's (js::jsmath).

// The translation keeps the original's comparisons as written: `!(len > 0)` is not `len <= 0` for NaN.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::js::jsmath;
use crate::wire::SohError;

/// format/binary.ts's Vec3.
pub type Vec3 = [f64; 3];
/// `readonly number[]` of 16.
pub type Mat4 = [f64; 16];

pub fn identity() -> Mat4 {
    [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]
}

pub fn translation(v: &Vec3) -> Mat4 {
    [1.0, 0.0, 0.0, v[0], 0.0, 1.0, 0.0, v[1], 0.0, 0.0, 1.0, v[2], 0.0, 0.0, 0.0, 1.0]
}

pub fn scaling(s: &Vec3) -> Mat4 {
    [s[0], 0.0, 0.0, 0.0, 0.0, s[1], 0.0, 0.0, 0.0, 0.0, s[2], 0.0, 0.0, 0.0, 0.0, 1.0]
}

/// `Number.isInteger`.
fn is_integer(x: f64) -> bool {
    x.is_finite() && x.trunc() == x
}

/// Cosine and sine of an angle in degrees; quarter turns are exact.
pub fn cos_sin(degrees: f64) -> [f64; 2] {
    let q = degrees / 90.0;
    if is_integer(q) {
        let k = ((q % 4.0) + 4.0) % 4.0;
        return [[1.0, 0.0], [0.0, 1.0], [-1.0, 0.0], [0.0, -1.0]][k as usize];
    }
    let a = (degrees * std::f64::consts::PI) / 180.0;
    [jsmath::cos(a), jsmath::sin(a)]
}

/// Right-handed rotation by `degrees` about `axis` (any non-zero length).
pub fn rotation(axis: &Vec3, degrees: f64) -> Result<Mat4, SohError> {
    let len = jsmath::hypot3(axis[0], axis[1], axis[2]);
    if !(len > 0.0) || !len.is_finite() {
        return Err(SohError::new("a rotation needs an axis that is not zero length"));
    }
    let [x, y, z] = [axis[0] / len, axis[1] / len, axis[2] / len];
    let [c, s] = cos_sin(degrees);
    let t = 1.0 - c;
    Ok([
        t * x * x + c, t * x * y - s * z, t * x * z + s * y, 0.0,
        t * x * y + s * z, t * y * y + c, t * y * z - s * x, 0.0,
        t * x * z - s * y, t * y * z + s * x, t * z * z + c, 0.0,
        0.0, 0.0, 0.0, 1.0,
    ])
}

/// a·b: applies `b` first, then `a`.
pub fn multiply(a: &Mat4, b: &Mat4) -> Mat4 {
    let mut out = [0.0; 16];
    for i in 0..4 {
        for j in 0..4 {
            let mut s = 0.0;
            for k in 0..4 {
                s += a[i * 4 + k] * b[k * 4 + j];
            }
            out[i * 4 + j] = s;
        }
    }
    out
}

/// One row of M·[x, y, z, w]. Zero coefficients are skipped, so a coordinate the matrix doesn't touch comes back bit
/// for bit (identity keeps -0 too).
fn row(m: &Mat4, i: usize, x: f64, y: f64, z: f64, w: f64) -> f64 {
    let mut s: Option<f64> = None;
    let terms = [[m[i * 4], x], [m[i * 4 + 1], y], [m[i * 4 + 2], z], [m[i * 4 + 3], w]];
    for [c, v] in terms {
        if c == 0.0 {
            continue;
        }
        let term = if c == 1.0 { v } else { c * v };
        s = Some(match s {
            None => term,
            Some(s) => s + term,
        });
    }
    s.unwrap_or(0.0)
}

/// M·[x, y, z, 1] (affine: the bottom row is ignored).
pub fn apply_point(m: &Mat4, p: &Vec3) -> Vec3 {
    [row(m, 0, p[0], p[1], p[2], 1.0), row(m, 1, p[0], p[1], p[2], 1.0), row(m, 2, p[0], p[1], p[2], 1.0)]
}

/// Determinant of the upper-left 3×3.
pub fn determinant3(m: &Mat4) -> f64 {
    let [a, b, c, _, d, e, f, _, g, h, i, ..] = *m;
    a * (e * i - f * h) - b * (d * i - f * g) + c * (d * h - e * g)
}

/// The inverse of an affine `m` (its bottom row taken as 0, 0, 0, 1): invert_affine(m)·m is the identity, within
/// rounding. Refused, as apply_direction refuses, when the upper 3×3's determinant is 0 (the transform flattens) or not
/// finite.
pub fn invert_affine(m: &Mat4) -> Result<Mat4, SohError> {
    let det = determinant3(m);
    if det == 0.0 {
        return Err(SohError::new("this transform flattens the part (a scale of zero), so it has no inverse"));
    }
    if !det.is_finite() {
        return Err(SohError::new("this transform's scale is too large (its determinant overflows a double)"));
    }
    let [a, b, c, tx, d, e, f, ty, g, h, i, tz, ..] = *m;
    let r = [
        e * i - f * h, c * h - b * i, b * f - c * e,
        f * g - d * i, a * i - c * g, c * d - a * f,
        d * h - e * g, b * g - a * h, a * e - b * d,
    ]
    .map(|x| x / det);
    let t = |k: usize| -> f64 { -(r[k] * tx + r[k + 1] * ty + r[k + 2] * tz) };
    Ok([r[0], r[1], r[2], t(0), r[3], r[4], r[5], t(3), r[6], r[7], r[8], t(6), 0.0, 0.0, 0.0, 1.0])
}

/// A surface normal or other direction under M: the inverse-transpose of the upper 3×3 times d, normalized.
/// Translation has no effect.
pub fn apply_direction(m: &Mat4, d: &Vec3) -> Result<Vec3, SohError> {
    Ok(DirectionMap::new(m)?.at(d))
}

/// A direction stored in a part (a ladder's facing, a void's gravity "up", a beacon's rotation axis) under M, as the
/// game moves it: the upper 3×3 times v, then made unit length (AuMatrix4x4::ProjectVector then AuPoint::Unit).
/// Translation has no effect. A zero result becomes [1, 0, 0], as Unit does.
pub fn apply_vector(m: &Mat4, v: &Vec3) -> Vec3 {
    let n: Vec3 = [row(m, 0, v[0], v[1], v[2], 0.0), row(m, 1, v[0], v[1], v[2], 0.0), row(m, 2, v[0], v[1], v[2], 0.0)];
    let len = jsmath::hypot3(n[0], n[1], n[2]);
    if len == 0.0 {
        return [1.0, 0.0, 0.0];
    }
    [n[0] / len, n[1] / len, n[2] / len]
}

// ------------------------------------------------------------------ many values under one matrix

/// `apply_point` for many points: the matrix's rows looked at once. Bit for bit the same.
pub struct PointMap {
    rows: [PointRow; 3],
}

#[derive(Clone, Copy)]
struct PointRow {
    c: [f64; 3],
    /// A coefficient that is 0, whose term is left out: -0 stands for it, which changes no sum.
    skip: [bool; 3],
    shift: f64,
    /// Every coefficient is 0: the sum of nothing is 0.
    none: bool,
}

impl PointRow {
    #[inline(always)]
    fn at(&self, p: &Vec3) -> f64 {
        let term = |k: usize| if self.skip[k] { -0.0 } else { self.c[k] * p[k] };
        let s = term(0) + term(1) + term(2) + self.shift;
        if self.none { 0.0 } else { s }
    }
}

impl PointMap {
    pub fn new(m: &Mat4) -> PointMap {
        PointMap {
            rows: [0, 4, 8].map(|r| {
                let c = [m[r], m[r + 1], m[r + 2]];
                let skip = c.map(|c| c == 0.0);
                let shift = if m[r + 3] == 0.0 { -0.0 } else { m[r + 3] };
                PointRow { c, skip, shift, none: skip == [true; 3] && m[r + 3] == 0.0 }
            }),
        }
    }

    #[inline(always)]
    pub fn at(&self, p: &Vec3) -> Vec3 {
        [self.rows[0].at(p), self.rows[1].at(p), self.rows[2].at(p)]
    }
}

/// `apply_direction` for many directions: the inverse-transpose worked out once. Bit for bit the same.
pub struct DirectionMap {
    cof: [f64; 9],
}

impl DirectionMap {
    pub fn new(m: &Mat4) -> Result<DirectionMap, SohError> {
        let det = determinant3(m);
        if det == 0.0 {
            return Err(SohError::new("this transform flattens the part (a scale of zero), so its surfaces would have no direction"));
        }
        if !det.is_finite() {
            return Err(SohError::new("this transform's scale is too large (its determinant overflows a double)"));
        }
        let [a, b, c, _, e, f, g, _, h, i, j, ..] = *m;
        // inverse-transpose = cofactor matrix / det.
        let cof = [
            f * j - g * i, g * h - e * j, e * i - f * h,
            c * i - b * j, a * j - c * h, b * h - a * i,
            b * g - c * f, c * e - a * g, a * f - b * e,
        ]
        .map(|x| x / det);
        Ok(DirectionMap { cof })
    }

    #[inline(always)]
    pub fn at(&self, d: &Vec3) -> Vec3 {
        let cof = &self.cof;
        let n: Vec3 = [
            cof[0] * d[0] + cof[1] * d[1] + cof[2] * d[2],
            cof[3] * d[0] + cof[4] * d[1] + cof[5] * d[2],
            cof[6] * d[0] + cof[7] * d[1] + cof[8] * d[2],
        ];
        let len = jsmath::hypot3(n[0], n[1], n[2]);
        if len > 0.0 { [n[0] / len, n[1] / len, n[2] / len] } else { n }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::testing::near;

    #[test]
    fn quarter_turns_are_exact_and_negative_ones_wrap() {
        assert_eq!(cos_sin(0.0), [1.0, 0.0]);
        assert_eq!(cos_sin(90.0), [0.0, 1.0]);
        assert_eq!(cos_sin(-90.0), [0.0, -1.0]);
        assert_eq!(cos_sin(450.0), [0.0, 1.0]);
        // -0 / 90 is -0, an integer: the first quarter.
        assert_eq!(cos_sin(-0.0), [1.0, 0.0]);
        // Not a quarter turn: through cos and sin.
        assert_eq!(cos_sin(60.0), [jsmath::cos(60.0 * std::f64::consts::PI / 180.0), jsmath::sin(std::f64::consts::PI / 3.0)]);
        assert!(cos_sin(f64::NAN)[1].is_nan());
        assert!(cos_sin(f64::INFINITY)[0].is_nan());
    }

    #[test]
    fn refusals_keep_their_words() {
        assert_eq!(rotation(&[0.0, 0.0, 0.0], 30.0).unwrap_err().message, "a rotation needs an axis that is not zero length");
        assert_eq!(rotation(&[f64::INFINITY, 0.0, 0.0], 30.0).unwrap_err().kind, "SohError");
        assert_eq!(invert_affine(&scaling(&[1.0, 0.0, 1.0])).unwrap_err().message, "this transform flattens the part (a scale of zero), so it has no inverse");
        assert_eq!(apply_direction(&scaling(&[1e200, 1e200, 1e200]), &[0.0, 0.0, 1.0]).unwrap_err().message, "this transform's scale is too large (its determinant overflows a double)");
    }

    #[test]
    fn a_normal_goes_by_the_inverse_transpose_and_a_direction_by_the_matrix() {
        // The plane x + y = 0 stretched by 2 along x is x/2 + y = 0, whose normal is (1, 2, 0), not (2, 1, 0).
        let m = multiply(&translation(&[5.0, 6.0, 7.0]), &scaling(&[2.0, 1.0, 1.0]));
        let r = 1.0 / 5f64.sqrt();
        assert!(near(&apply_direction(&m, &[1.0, 1.0, 0.0]).unwrap(), &[r, 2.0 * r, 0.0]));
        assert!(near(&apply_vector(&m, &[1.0, 1.0, 0.0]), &[2.0 * r, r, 0.0]));
        // Neither moves with the translation, both come out of unit length, and a mirror turns one component over.
        assert!(near(&apply_direction(&translation(&[5.0, 6.0, 7.0]), &[0.0, 0.0, 3.0]).unwrap(), &[0.0, 0.0, 1.0]));
        assert!(near(&apply_direction(&scaling(&[-1.0, 1.0, 1.0]), &[0.6, 0.8, 0.0]).unwrap(), &[-0.6, 0.8, 0.0]));
        assert!(near(&apply_vector(&rotation(&[0.0, 0.0, 1.0], 90.0).unwrap(), &[1.0, 0.0, 0.0]), &[0.0, 1.0, 0.0]));
        assert_eq!([scaling(&[-1.0, 1.0, 1.0]), scaling(&[2.0, 3.0, 4.0]), translation(&[1.0, 2.0, 3.0])].map(|m| determinant3(&m)), [-1.0, 24.0, 1.0]);
        assert!((determinant3(&rotation(&[0.0, 1.0, 0.0], 37.0).unwrap()) - 1.0).abs() < 1e-12);
        assert!(apply_direction(&scaling(&[0.0, 1.0, 1.0]), &[1.0, 0.0, 0.0]).is_err());
    }

    #[test]
    fn rows_skip_zero_and_unit_coefficients() {
        // Identity keeps -0 (a sum 0 + -0 would give +0).
        assert_eq!(apply_point(&identity(), &[-0.0, 1.0, 2.0])[0].to_bits(), (-0.0f64).to_bits());
        // A row of zeros gives +0.
        assert_eq!(apply_vector(&scaling(&[0.0, 0.0, 0.0]), &[1.0, 2.0, 3.0]), [1.0, 0.0, 0.0]);
        assert_eq!(apply_point(&translation(&[1.0, 2.0, 3.0]), &[1.0, 1.0, 1.0]), [2.0, 3.0, 4.0]);
    }

    #[test]
    fn multiply_applies_b_first() {
        let m = multiply(&translation(&[1.0, 0.0, 0.0]), &scaling(&[2.0, 2.0, 2.0]));
        assert_eq!(apply_point(&m, &[1.0, 1.0, 1.0]), [3.0, 2.0, 2.0]);
        let inv = invert_affine(&m).unwrap();
        assert_eq!(apply_point(&inv, &[3.0, 2.0, 2.0]), [1.0, 1.0, 1.0]);
        assert_eq!(determinant3(&m), 8.0);
    }

    #[test]
    fn many_points_under_one_matrix_are_each_as_one_is() {
        let odd = [0.0, -0.0, 1.0, -1.0, 0.1, -3.7e-300, 1e300, f64::INFINITY, f64::NAN];
        let turn = [0.8660254037844386, -0.5, 0.0, 3.5, 0.5, 0.8660254037844386, 0.0, -0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 0.0, 1.0];
        let zero_row = [0.0, -0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 4.0, 1.0, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0, 1.0];
        for m in [identity(), turn, zero_row, scaling(&[-1.0, 1.0, 0.3]), translation(&[1.0, 0.0, -2.0])] {
            let map = PointMap::new(&m);
            for x in odd {
                for y in odd {
                    for z in odd {
                        let (a, b) = (map.at(&[x, y, z]), apply_point(&m, &[x, y, z]));
                        assert!((0..3).all(|k| a[k].to_bits() == b[k].to_bits() || a[k].is_nan() && b[k].is_nan()), "{m:?} {x} {y} {z}: {a:?} {b:?}");
                    }
                }
            }
        }
    }
}
