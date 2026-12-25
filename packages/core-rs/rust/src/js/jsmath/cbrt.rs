// SPDX-License-Identifier: MIT AND Apache-2.0 WITH LLVM-exception
//! `Math.cbrt`, correctly rounded.
//!
//! Ported from LLVM libc (Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions; see
//! https://llvm.org/LICENSE.txt and LICENSE.LLVM.txt beside this file), at llvm-project fe26c128:
//! src/__support/math/cbrt.h, the path for a target without a fused multiply-add. Its algorithm follows Sibidanov and
//! Zimmermann, "Correctly rounded cubic root evaluation in double precision" (CORE-MATH): a polynomial guess for
//! a^(-1/3), Newton steps in double-double with Ziv's tests, and a 128-bit step that also catches exact cubes.

use super::fp::*;

fn initial_approximation(x: f64) -> f64 {
    const COEFFS: [f64; 8] = [
        h!("0x1.bc52aedead5c6p1"),
        h!("-0x1.b52bfebf110b3p2"),
        h!("0x1.1d8d71d53d126p3"),
        h!("-0x1.de2db9e81cf87p2"),
        h!("0x1.0154ca06153bdp2"),
        h!("-0x1.5973c66ee6da7p0"),
        h!("0x1.07bf6ac832552p-2"),
        h!("-0x1.5e53d9ce41cb8p-6"),
    ];
    let x_sq = x * x;
    let c0 = madd(x, COEFFS[1], COEFFS[0]);
    let c1 = madd(x, COEFFS[3], COEFFS[2]);
    let c2 = madd(x, COEFFS[5], COEFFS[4]);
    let c3 = madd(x, COEFFS[7], COEFFS[6]);
    let x_4 = x_sq * x_sq;
    let d0 = madd(x_sq, c1, c0);
    let d1 = madd(x_sq, c3, c2);
    madd(x_4, d1, d0)
}

/// x^3 * a^2 - 1.
fn get_error(x_3: DD, a_sq: DD) -> f64 {
    let x_3_a_sq = quick_mult(a_sq, x_3);
    (x_3_a_sq.hi - 1.0) + x_3_a_sq.lo
}

/// `Math.cbrt(x)`, correctly rounded.
pub fn cbrt(mut x: f64) -> f64 {
    let x_abs = x.to_bits() & 0x7fff_ffff_ffff_ffff;
    let mut exp_bias_correction: u32 = 682;
    if x_abs < 0x0010_0000_0000_0000 || x_abs >= 0x7ff0_0000_0000_0000 {
        if x.is_nan() {
            return f64::NAN;
        }
        if x == 0.0 || x_abs >= 0x7ff0_0000_0000_0000 {
            return x + x;
        }
        x *= h!("0x1.0p60");
        exp_bias_correction -= 20;
    }
    let xu = x.to_bits();
    let x_e = ((xu >> 52) & 0x7ff) as u32;
    let out_e = x_e / 3 + exp_bias_correction;
    let shift_e = x_e % 3;
    let x_r = fb((xu & ((1u64 << 52) - 1)) | (1023u64 << 52));
    let mut a_bits = xu & 0x800f_ffff_ffff_ffff;
    a_bits |= ((shift_e + 1023) as u64) << 52;
    let a = fb(a_bits);
    let p = initial_approximation(x_r);
    const EXP2_M2_OVER_3: [f64; 3] = [1.0, h!("0x1.428a2f98d728bp-1"), h!("0x1.965fea53d6e3dp-2")];
    let x0 = EXP2_M2_OVER_3[shift_e as usize] * p;
    let a_sq = exact_mult(a, a);
    let x0_sq = exact_mult(x0, x0);
    let x0_3 = quick_mult_d(x0, x0_sq);
    let h0 = get_error(x0_3, a_sq);
    const REL_ERROR: f64 = h!("0x1.0p-51");
    let err_coeffs: [f64; 3] = [h!("-0x1.5555555555555p-2") - REL_ERROR, h!("0x1.c71c71c71c71cp-3"), h!("-0x1.61f9add3c0ca4p-3")];
    let e0 = madd(h0, madd(h0, err_coeffs[2], err_coeffs[1]), err_coeffs[0]);
    let x0_h0 = x0 * h0;
    let x1_dd = dd(x0_h0 * e0, x0);
    let r1 = quick_mult_d(a, x1_dd);
    let update_exponent = |r: f64| -> f64 {
        let r_m = r.to_bits().wrapping_sub(0x3ff0_0000_0000_0000);
        fb(r_m.wrapping_add((out_e as u64) << 52))
    };
    let r1_lower = r1.hi + r1.lo;
    let r1_upper = r1.hi + madd(x0_h0, 2.0 * REL_ERROR * a, r1.lo);
    if r1_upper == r1_lower {
        return update_exponent(r1_lower);
    }
    let x1 = x1_dd.hi + (e0 + REL_ERROR) * x0_h0;
    let x1_sq = exact_mult(x1, x1);
    let x1_3 = quick_mult_d(x1, x1_sq);
    let h1 = get_error(x1_3, a_sq);
    let e1 = h1 * (x1 * h!("-0x1.5555555555555p-2"));
    let x2 = exact_add(x1, e1);
    let r2 = quick_mult_d(a, x2);
    let r2_upper = r2.hi + madd(a, h!("0x1.0p-102"), r2.lo);
    let r2_lower = r2.hi + submul(r2.lo, a, h!("0x1.0p-102"));
    if r2_upper == r2_lower {
        return update_exponent(r2_upper);
    }
    let x2_f128 = f_add(F128::from_f64(x2.hi), F128::from_f64(x2.lo));
    let x2_3 = f_mul(&f_mul(&x2_f128, &x2_f128), &x2_f128);
    let a_f128 = F128::from_f64(a);
    let a_sq_f128 = f_mul(&a_f128, &a_f128);
    let x2_3_a_sq = f_mul(&x2_3, &a_sq_f128);
    let h2_f128 = f_add(x2_3_a_sq, F128::from_f64(-1.0));
    let h2 = h2_f128.to_f64();
    let t2 = f_add(F128::from_f64(1.0), F128::from_f64(h2 * h!("-0x1.5555555555555p-2")));
    let x3 = f_mul(&x2_f128, &t2);
    let mut r3 = f_mul(&a_f128, &x3);
    let rounding_bits = r3.m & 0x0000_0000_0000_03ff_ffff_ffff_ffff_ffff;
    let mut result = r3.to_f64();
    // Within a few units of a double or a midpoint: the true root is exactly there (an exact cube, or a midpoint
    // that no cube root of a double reaches), so the low bits are cleared before rounding.
    if rounding_bits < 0xf || rounding_bits >= 0x0000_0000_0000_03ff_ffff_ffff_ffff_fff0 {
        r3.m &= 0xffff_ffff_ffff_ffff_ffff_ffff_ffff_fff0;
        if rounding_bits >= 0x0000_0000_0000_03ff_ffff_ffff_ffff_fff0 {
            let tmp = F128::c(r3.neg, r3.exp - 123, 0x8000_0000_0000_0000_0000_0000_0000_0000);
            let r4 = f_add(r3, tmp);
            result = r4.to_f64();
        } else {
            result = r3.to_f64();
        }
    }
    update_exponent(result)
}
