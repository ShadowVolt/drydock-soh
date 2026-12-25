// SPDX-License-Identifier: MIT AND Apache-2.0 WITH LLVM-exception AND BSD-3-Clause
// Portions follow V8's Math.hypot (src/builtins/math.tq): Copyright 2014, the V8 project authors, as V8's LICENSE
// file states it. All rights reserved. Used under V8's BSD-3-Clause license (js/LICENSE.V8.txt; see NOTICE item 12).
//! JavaScript's transcendental `Math` functions and `**`, correctly rounded: each returns the double nearest the
//! exact result (ties to even), so the answer is the same on every engine, platform and build. ECMAScript lets an
//! engine return any nearby value; V8's answers differ between versions and between Node and Electron by an ulp now
//! and then, so the port takes the one answer every correct implementation shares, which is what
//! this gives.
//!
//! Every transcendental the crate uses goes through this file (the plan's float rules): Rust's own `f64::sin`,
//! `powf` and the rest call the platform's libm, whose last bits vary.
//!
//! Where each function comes from (see the modules for the details and the notices):
//!
//! - sin, cos, tan, asin, acos, exp, log, log2, log10, cbrt, pow: LLVM libc (Apache-2.0 WITH LLVM-exception), its
//!   paths for a target without a fused multiply-add, so wasm32 and the host compute the same operations.
//! - atan2: CORE-MATH (MIT), with its fused multiply-adds done in software (`fp::fused_mul_add`). atan(x) is
//!   atan2(x, 1), which is exact: the quotient x / 1 needs no rounding, so a correctly rounded atan2 gives a
//!   correctly rounded atan.
//! - hypot: V8's builtin (src/builtins/math.tq, MathHypot; BSD-3-Clause, see the header and NOTICE), which both of the app's engines use: the largest magnitude
//!   scales every term, and the squares are summed in argument order with Kahan's compensation.
//!
//! JavaScript's special cases are ECMAScript's (sec-math), which differ from C's in a few places: `pow(1, Infinity)`,
//! `pow(-1, Infinity)` and `pow(1, NaN)` are NaN in JavaScript and 1 in C. Every NaN result is the canonical quiet NaN.

// The ports keep their originals' shapes (bound checks as written, late initialization, constants with every printed
// digit) so each line can be held against its source.
#![allow(clippy::manual_range_contains, clippy::needless_late_init, clippy::let_and_return, clippy::int_plus_one, clippy::excessive_precision, clippy::wrong_self_convention, clippy::unreadable_literal, clippy::approx_constant)]

mod asin;
mod atan2;
mod cbrt;
mod exp;
mod fp;
mod log;
mod pow;
mod sincos;

pub use asin::{acos, asin};
pub use atan2::atan2;
pub use cbrt::cbrt;
pub use exp::exp;
pub use log::{log, log10, log2};
pub use pow::pow;
pub use sincos::{cos, sin, tan};

/// x * 2^n, rounded once (at a subnormal result).
pub fn scalbn(x: f64, n: i32) -> f64 {
    fp::scalbn(x, n)
}

/// `Math.atan(x)`, correctly rounded: atan2(x, 1), whose quotient x / 1 is exact.
pub fn atan(x: f64) -> f64 {
    atan2(x, 1.0)
}

/// The functions `by_id` numbers, in its order: the harness's patch and
/// tools/js-rules/electron-check.mjs name them by these numbers.
#[cfg(feature = "harness")]
pub const BY_ID: [&str; 13] = ["sin", "cos", "tan", "asin", "acos", "atan", "atan2", "exp", "log", "log2", "log10", "cbrt", "pow"];

/// One of the 13 by its number in BY_ID (x and y as atan2(x, y) and pow(x, y) take them); NaN for another number.
#[cfg(feature = "harness")]
pub fn by_id(id: u32, x: f64, y: f64) -> f64 {
    match id {
        0 => sin(x),
        1 => cos(x),
        2 => tan(x),
        3 => asin(x),
        4 => acos(x),
        5 => atan(x),
        6 => atan2(x, y),
        7 => exp(x),
        8 => log(x),
        9 => log2(x),
        10 => log10(x),
        11 => cbrt(x),
        12 => pow(x, y),
        _ => f64::NAN,
    }
}

/// `Math.hypot(...xs)`, as V8's builtin: Infinity when any term is infinite, else NaN when any is NaN, else 0 when
/// every term is 0, else the square root of the sum of (|x| / max)^2 in argument order, Kahan-compensated, times max.
pub fn hypot(xs: &[f64]) -> f64 {
    if xs.is_empty() {
        return 0.0;
    }
    let mut nan = false;
    let mut max = 0.0f64;
    for &x in xs {
        if x.is_nan() {
            nan = true;
        } else {
            let a = x.abs();
            if a > max {
                max = a;
            }
        }
    }
    if max == f64::INFINITY {
        return f64::INFINITY;
    }
    if nan {
        return f64::NAN;
    }
    if max == 0.0 {
        return 0.0;
    }
    let mut sum = 0.0f64;
    let mut compensation = 0.0f64;
    for &x in xs {
        let n = x.abs() / max;
        let summand = n * n - compensation;
        let preliminary = sum + summand;
        compensation = (preliminary - sum) - summand;
        sum = preliminary;
    }
    sum.sqrt() * max
}

/// `Math.hypot(a, b)`.
pub fn hypot2(a: f64, b: f64) -> f64 {
    hypot(&[a, b])
}

/// `Math.hypot(a, b, c)`.
pub fn hypot3(a: f64, b: f64, c: f64) -> f64 {
    hypot(&[a, b, c])
}

#[cfg(test)]
mod vectors;

#[cfg(test)]
mod tests {
    use super::*;

    fn call(id: u8, x: f64, y: f64) -> f64 {
        let f: [fn(f64, f64) -> f64; 13] = [
            |x, _| sin(x),
            |x, _| cos(x),
            |x, _| tan(x),
            |x, _| asin(x),
            |x, _| acos(x),
            |x, _| atan(x),
            atan2,
            |x, _| exp(x),
            |x, _| log(x),
            |x, _| log2(x),
            |x, _| log10(x),
            |x, _| cbrt(x),
            pow,
        ];
        f[id as usize](x, y)
    }

    const NAMES: [&str; 13] = ["sin", "cos", "tan", "asin", "acos", "atan", "atan2", "exp", "log", "log2", "log10", "cbrt", "pow"];

    /// Every known answer (the edge list, CORE-MATH's hard cases, seeded inputs), correctly rounded.
    #[test]
    fn known_answers() {
        let mut bad = Vec::new();
        for &(id, x, y, want) in vectors::VECTORS {
            let got = call(id, f64::from_bits(x), f64::from_bits(y));
            let ok = got.to_bits() == want || (got.is_nan() && f64::from_bits(want).is_nan());
            if !ok && bad.len() < 10 {
                bad.push(format!("{}({:e}, {:e}): want {:e}, got {:e}", NAMES[id as usize], f64::from_bits(x), f64::from_bits(y), f64::from_bits(want), got));
            }
        }
        assert!(bad.is_empty(), "{bad:#?}");
        assert!(vectors::VECTORS.len() > 2000);
    }

    /// V8's Math.hypot on its edge cases, with the answers Node 23 gives (V8's builtin, which Electron shares).
    #[test]
    fn hypot_follows_v8() {
        // Infinity wins over NaN, in either order.
        assert_eq!(hypot(&[f64::NAN, f64::INFINITY]), f64::INFINITY);
        assert_eq!(hypot(&[f64::NEG_INFINITY, f64::NAN]), f64::INFINITY);
        assert!(hypot(&[1.0, f64::NAN]).is_nan());
        // No terms, all zeros and -0: +0.
        assert_eq!(hypot(&[]).to_bits(), 0);
        assert_eq!(hypot(&[0.0, 0.0, 0.0]).to_bits(), 0);
        assert_eq!(hypot(&[-0.0]).to_bits(), 0);
        assert_eq!(hypot(&[-0.0, -0.0]).to_bits(), 0);
        // Scaled by the largest term: no overflow or underflow on the way.
        assert_eq!(hypot2(3.0, 4.0), 5.0);
        assert_eq!(hypot2(1e300, 1e300), 1.4142135623730952e300);
        assert_eq!(hypot2(5e-324, 5e-324), 5e-324);
        // Kahan's compensation: each of these is an ulp off without it (V8's answers).
        assert_eq!(hypot3(4.554088264496107, 0.0005561461386066611, 1.037060935067507), 4.670676140898958);
        assert_eq!(hypot3(-4.289364348766098, 0.0003653390288191564, 1.7714015449264093), 4.64074456130758);
        assert_eq!(hypot3(-3.6466778435961706, 0.0005285482679161002, 2.1751720612753056), 4.246131541826178);
    }

    /// Special values as ECMAScript gives them, and the canonical NaN.
    #[test]
    fn special_values() {
        let nan = f64::NAN.to_bits();
        for id in 0..13u8 {
            assert_eq!(call(id, f64::NAN, 1.5).to_bits(), nan, "{}(NaN)", NAMES[id as usize]);
        }
        assert_eq!(sin(-0.0).to_bits(), (-0.0f64).to_bits());
        assert_eq!(tan(-0.0).to_bits(), (-0.0f64).to_bits());
        assert_eq!(cos(-0.0), 1.0);
        assert_eq!(sin(f64::INFINITY).to_bits(), nan);
        assert_eq!(asin(1.5).to_bits(), nan);
        assert_eq!(acos(-1.0), std::f64::consts::PI);
        assert_eq!(acos(1.0).to_bits(), 0);
        assert_eq!(atan(f64::INFINITY), std::f64::consts::FRAC_PI_2);
        assert_eq!(atan2(0.0, -0.0), std::f64::consts::PI);
        assert_eq!(atan2(-0.0, 0.0).to_bits(), (-0.0f64).to_bits());
        assert_eq!(atan2(f64::INFINITY, f64::NEG_INFINITY), 3.0 * std::f64::consts::FRAC_PI_4);
        assert_eq!(exp(f64::NEG_INFINITY), 0.0);
        assert_eq!(exp(710.0), f64::INFINITY);
        assert_eq!(exp(-746.0), 0.0);
        assert_eq!(log(0.0), f64::NEG_INFINITY);
        assert_eq!(log(-0.0), f64::NEG_INFINITY);
        assert_eq!(log(-1.0).to_bits(), nan);
        assert_eq!(log2(f64::from_bits(1)), -1074.0); // 2^-1074, the smallest subnormal (not 2f64.powi(-1074): 0 on wasm32 and Linux)
        assert_eq!(log2(f64::from_bits(2)), -1073.0);
        assert_eq!(log2(-f64::from_bits(1)).to_bits(), nan);
        assert_eq!(log10(1e22), 22.0);
        assert_eq!(cbrt(-27.0), -3.0);
        assert_eq!(cbrt(-0.0).to_bits(), (-0.0f64).to_bits());
        // ECMAScript's pow differs from C's here.
        assert_eq!(pow(1.0, f64::INFINITY).to_bits(), nan);
        assert_eq!(pow(-1.0, f64::NEG_INFINITY).to_bits(), nan);
        assert_eq!(pow(1.0, f64::NAN).to_bits(), nan);
        assert_eq!(pow(f64::NAN, 0.0), 1.0);
        assert_eq!(pow(f64::NAN, -0.0), 1.0);
        assert_eq!(pow(-0.0, -3.0), f64::NEG_INFINITY);
        assert_eq!(pow(-8.0, 1.0 / 3.0).to_bits(), nan);
        // An exact midpoint: 94906267^2 = 2^53 + 2^28.5... has 54 bits and ties to even.
        assert_eq!(pow(94906267.0, 2.0), 9007199515875288.0);
        assert_eq!(pow(0.5, -0.5), std::f64::consts::SQRT_2);
    }

    /// A few of CORE-MATH's hardest cases by name: results within 2^-100 of a rounding point.
    #[test]
    fn hard_cases() {
        // sin: 0x1.005023d32fee5p+1, the first of CORE-MATH's list.
        let x = fp::hf("0x1.005023d32fee5p+1");
        let want = vectors::VECTORS.iter().find(|v| v.0 == 0 && v.1 == x.to_bits());
        if let Some(&(_, _, _, w)) = want {
            assert_eq!(sin(x).to_bits(), w);
        }
        // exp at the overflow boundary.
        assert_eq!(exp(fp::hf("0x1.62e42fefa39efp+9")), fp::hf("0x1.fffffffffff2ap+1023"));
        assert_eq!(exp(fp::hf("0x1.62e42fefa39fp+9")), f64::INFINITY);
    }
}
