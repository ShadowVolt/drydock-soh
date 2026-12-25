// SPDX-License-Identifier: MIT AND Apache-2.0 WITH LLVM-exception
//! `Math.sin`, `Math.cos` and `Math.tan`, correctly rounded.
//!
//! Ported from LLVM libc (Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions; see
//! https://llvm.org/LICENSE.txt and LICENSE.LLVM.txt beside this file), at llvm-project fe26c128:
//! src/__support/math/sin.h, cos.h, tan.h, sincos_eval.h, range_reduction_double_common.h and
//! range_reduction_double_nofma.h, the paths for a target without a fused multiply-add. A fast pass in double-double
//! arithmetic with Ziv's rounding test, and a 128-bit pass when the test fails. The tables are LLVM's, printed by its
//! Sollya scripts.

use super::fp::*;

/// Inputs with |x| < 2^16 take the small range reduction.
const FAST_PASS_EXPONENT: u32 = 16;
/// The split for products with the reduced constants (no fused multiply-add).
const SPLIT: u32 = 28;
const BIAS: u32 = 1023;

/// pi/128 in 128 bits.
const PI_OVER_128_F128: F128 = F128::c(false, -133, 0xc90f_daa2_2168_c234_c4c6_628b_80dc_1cd1);
const ONE_TWENTY_EIGHT_OVER_PI_D: f64 = h!("0x1.45f306dc9c883p5");

/// k = round(x * 128/pi) and u ~ x - k * pi/128, for 2^-7 < |x| < 2^16 (error <= 2^-111).
fn range_reduction_small(x: f64, u: &mut DD) -> u32 {
    const MPI_OVER_128: [f64; 3] = [h!("-0x1.921fb544p-6"), h!("-0x1.0b4611a6p-40"), h!("-0x1.3198a2e037073p-75")];
    let prod_hi = x * ONE_TWENTY_EIGHT_OVER_PI_D;
    let kd = nearest_integer(prod_hi);
    let y_hi = madd(kd, MPI_OVER_128[0], x);
    u.hi = madd(kd, MPI_OVER_128[1], y_hi);
    let u0 = y_hi - u.hi;
    let u1 = madd(kd, MPI_OVER_128[1], u0);
    u.lo = madd(kd, MPI_OVER_128[2], u1);
    kd as i64 as u32
}

/// The large range reduction's state, kept for the accurate pass.
#[derive(Default)]
struct LargeRangeReduction {
    idx: usize,
    x_reduced: f64,
    y_hi: f64,
    y_lo: f64,
    y_mid: DD,
}

impl LargeRangeReduction {
    /// k and u ~ x mod pi/128, for |x| >= 2^16 (error < 2^-110).
    fn fast(&mut self, x: f64, u: &mut DD) -> u32 {
        let xu = x.to_bits();
        let be = ((xu >> 52) & 0x7ff) as i32;
        let x_e_m62 = be - (BIAS as i32 + 62);
        self.idx = ((x_e_m62 >> 4) + 3) as usize;
        let new_be = ((x_e_m62 & 15) + BIAS as i32 + 62) as u64;
        self.x_reduced = fb((xu & !(0x7ffu64 << 52)) | (new_be << 52));
        let xr = self.x_reduced;
        let t = &ONE_TWENTY_EIGHT_OVER_PI[self.idx];
        let x_split = split(xr);
        let ph = exact_mult_split(x_split, xr, t[0], SPLIT);
        let pm = exact_mult_split(x_split, xr, t[1], SPLIT);
        let pl = exact_mult_split(x_split, xr, t[2], SPLIT);
        let sum_hi = ph.lo + pm.hi;
        let kd = nearest_integer(sum_hi);
        self.y_hi = (ph.lo - kd) + pm.hi;
        self.y_mid = exact_add(pm.lo, pl.hi);
        self.y_lo = pl.lo;
        let y_l = madd(xr, t[3], self.y_lo);
        let mut y = exact_add(self.y_hi, self.y_mid.hi);
        y.lo += self.y_mid.lo + y_l;
        const PI_OVER_128_DD: DD = dd(h!("0x1.1a62633145c07p-60"), h!("0x1.921fb54442d18p-6"));
        *u = quick_mult_n(y, PI_OVER_128_DD, SPLIT);
        kd as i64 as u32
    }

    /// The reduced argument in 128 bits.
    fn accurate(&self) -> F128 {
        let t = &ONE_TWENTY_EIGHT_OVER_PI[self.idx];
        let y_lo_0 = F128::from_f64(self.x_reduced * t[3]);
        let y_lo_1 = f_add(F128::from_f64(self.y_lo), y_lo_0);
        let y_mid_f128 = f_add(F128::from_f64(self.y_mid.lo), y_lo_1);
        let y_hi_f128 = f_add(F128::from_f64(self.y_hi), F128::from_f64(self.y_mid.hi));
        let y = f_add(y_hi_f128, y_mid_f128);
        f_mul(&y, &PI_OVER_128_F128)
    }
}

/// The small range reduction in 128 bits.
fn range_reduction_small_f128(x: f64) -> F128 {
    let prod_hi = x * ONE_TWENTY_EIGHT_OVER_PI_D;
    let kd = nearest_integer(prod_hi);
    let mk_f128 = F128::from_f64(-kd);
    let x_f128 = F128::from_f64(x);
    let t = &ONE_TWENTY_EIGHT_OVER_PI[3];
    let p_hi = f_mul(&x_f128, &F128::from_f64(t[0]));
    let p_mid = f_mul(&x_f128, &F128::from_f64(t[1]));
    let p_lo = f_mul(&x_f128, &F128::from_f64(t[2]));
    let s_hi = f_add(p_hi, mk_f128);
    let s_lo = f_add(p_mid, p_lo);
    let y = f_add(s_hi, s_lo);
    f_mul(&y, &PI_OVER_128_F128)
}

/// sin(u) and cos(u) in double-double for |u| < 1.6 * 2^-7; returns the error bound.
fn sincos_eval(u: DD, sin_u: &mut DD, cos_u: &mut DD) -> f64 {
    let u_hi_sq = u.hi * u.hi;
    let p1 = submul(h!("0x1.1111111111111p-7"), u_hi_sq, h!("0x1.a01a01a01a01ap-13"));
    let q1 = msub(u_hi_sq, h!("0x1.5555555555555p-5"), 0.5);
    let u_hi_3 = u_hi_sq * u.hi;
    let p2 = msub(u_hi_sq, p1, h!("0x1.5555555555555p-3"));
    let q2 = madd(u_hi_sq, q1, 1.0);
    let u_lo_q2 = u.lo * q2;
    let sin_lo = madd(u_hi_3, p2, u_lo_q2);
    let u_hi_neg_half = (-0.5) * u.hi;
    let u_hi_sq_neg_half = exact_mult(u.hi, u_hi_neg_half);
    let mut v = exact_add(1.0, u_hi_sq_neg_half.hi);
    v.lo += u_hi_sq_neg_half.lo;
    let r1 = msub(u_hi_sq, h!("0x1.a01a01a01a01ap-16"), h!("0x1.6c16c16c16c17p-10"));
    let s1 = msub(u_hi_sq, h!("0x1.5555555555555p-3"), 1.0);
    let u_hi_4 = u_hi_sq * u_hi_sq;
    let u_hi_u_lo = u.hi * u.lo;
    let r2 = madd(u_hi_sq, r1, h!("0x1.5555555555555p-5"));
    let s2 = madd(u_hi_u_lo, s1, v.lo);
    let cos_lo = madd(u_hi_4, r2, s2);
    *sin_u = exact_add(u.hi, sin_lo);
    *cos_u = exact_add(v.hi, cos_lo);
    madd(u_hi_3.abs(), h!("0x1.0p-51"), h!("0x1.0p-102"))
}

/// sin(u) and cos(u) in 128 bits.
fn sincos_eval_f128(u: &F128) -> (F128, F128) {
    let u_sq = f_mul(u, u);
    let sin_u = f_mul(u, &f_poly(&u_sq, &SIN_COEFFS));
    let cos_u = f_poly(&u_sq, &COS_COEFFS);
    (sin_u, cos_u)
}

/// sin(k * pi/128) in 128 bits, from the 65-entry table.
fn get_sin_k(kk: u32) -> F128 {
    let idx = if kk & 64 != 0 { 64 - (kk & 63) } else { kk & 63 };
    let mut ans = SIN_K_PI_OVER_128_F128[idx as usize];
    if kk & 128 != 0 {
        ans.neg = true;
    }
    ans
}

fn reduced_f128(x: f64, x_e: u32, large: &LargeRangeReduction) -> F128 {
    if x_e < BIAS + FAST_PASS_EXPONENT {
        range_reduction_small_f128(x)
    } else {
        large.accurate()
    }
}

fn sin_accurate(x: f64, x_e: u32, k: u32, large: &LargeRangeReduction) -> f64 {
    let u_f128 = reduced_f128(x, x_e, large);
    let (sin_u, cos_u) = sincos_eval_f128(&u_f128);
    let sin_k_f128 = get_sin_k(k);
    let cos_k_f128 = get_sin_k(k.wrapping_add(64));
    let r = f_add(f_mul(&sin_k_f128, &cos_u), f_mul(&cos_k_f128, &sin_u));
    r.to_f64()
}

/// `Math.sin(x)`, correctly rounded.
pub fn sin(x: f64) -> f64 {
    let x_e = ((x.to_bits() >> 52) & 0x7ff) as u32;
    let mut y = DD::default();
    let k: u32;
    let mut large = LargeRangeReduction::default();
    if x_e < BIAS + FAST_PASS_EXPONENT {
        if x_e < BIAS - 4 {
            // |x| < 2^-26: sin(x) rounds to x.
            if x_e < BIAS - 26 {
                return x;
            }
            const COEFFS: [f64; 4] =
                [h!("-0x1.5555555555555p-3"), h!("0x1.111111110f491p-7"), h!("-0x1.a01a00e16af3ep-13"), h!("0x1.71c24233f1bafp-19")];
            let x_sq = x * x;
            let c0 = madd(x_sq, COEFFS[1], COEFFS[0]);
            let c1 = madd(x_sq, COEFFS[3], COEFFS[2]);
            let x4 = x_sq * x_sq;
            let x3 = x * x_sq;
            let r_lo = madd(x4, c1, c0) * x3;
            let err = madd(x_sq, h!("0x1.0p-52"), h!("0x1.0p-68"));
            let r_lo_u = madd(x, err, r_lo);
            let r_lo_l = submul(r_lo, x, err);
            let r_upper = x + r_lo_u;
            let r_lower = x + r_lo_l;
            if r_upper == r_lower {
                return r_upper;
            }
            let k = range_reduction_small(x, &mut y);
            return sin_accurate(x, x_e, k, &large);
        }
        k = range_reduction_small(x, &mut y);
    } else {
        if x_e > 2 * BIAS {
            // sin(+-Infinity) and sin(NaN) are NaN.
            return f64::NAN;
        }
        k = large.fast(x, &mut y);
    }
    let mut sin_y = DD::default();
    let mut cos_y = DD::default();
    let err = sincos_eval(y, &mut sin_y, &mut cos_y);
    let sin_k = SIN_K_PI_OVER_128[(k & 255) as usize];
    let cos_k = SIN_K_PI_OVER_128[(k.wrapping_add(64) & 255) as usize];
    let sin_k_cos_y = quick_mult(cos_y, sin_k);
    let cos_k_sin_y = quick_mult(sin_y, cos_k);
    let mut rr = exact_add(sin_k_cos_y.hi, cos_k_sin_y.hi);
    rr.lo += sin_k_cos_y.lo + cos_k_sin_y.lo;
    let rlp = rr.lo + err;
    let rlm = rr.lo - err;
    let r_upper = rr.hi + rlp;
    let r_lower = rr.hi + rlm;
    if r_upper == r_lower {
        return r_upper;
    }
    sin_accurate(x, x_e, k, &large)
}

fn cos_accurate(x: f64, x_e: u32, k: u32, large: &LargeRangeReduction) -> f64 {
    let u_f128 = reduced_f128(x, x_e, large);
    let (sin_u, cos_u) = sincos_eval_f128(&u_f128);
    let msin_k_f128 = get_sin_k(k.wrapping_add(128));
    let cos_k_f128 = get_sin_k(k.wrapping_add(64));
    let r = f_add(f_mul(&cos_k_f128, &cos_u), f_mul(&msin_k_f128, &sin_u));
    r.to_f64()
}

/// `Math.cos(x)`, correctly rounded.
pub fn cos(x: f64) -> f64 {
    let x_e = ((x.to_bits() >> 52) & 0x7ff) as u32;
    let mut y = DD::default();
    let k: u32;
    let mut large = LargeRangeReduction::default();
    if x_e < BIAS + FAST_PASS_EXPONENT {
        if x_e < BIAS - 4 {
            if x_e < BIAS - 27 {
                // cos(+-0) = 1, and for |x| < 2^-27, cos(x) rounds to 1.
                return 1.0;
            }
            const COEFFS: [f64; 4] = [h!("-0x1p-1"), h!("0x1.5555555555262p-5"), h!("-0x1.6c16c1508bff1p-10"), h!("0x1.a00ffd769159ap-16")];
            let x_sq = x * x;
            let c0 = madd(x_sq, COEFFS[1], COEFFS[0]);
            let c1 = madd(x_sq, COEFFS[3], COEFFS[2]);
            let x4 = x_sq * x_sq;
            let r_lo = madd(x4, c1, c0) * x_sq;
            let err = madd(x_sq, h!("0x1.0p-51"), h!("0x1.0p-69"));
            let r_lo_u = r_lo + err;
            let r_lo_l = r_lo - err;
            let r_upper = 1.0 + r_lo_u;
            let r_lower = 1.0 + r_lo_l;
            if r_upper == r_lower {
                return r_upper;
            }
            let k = range_reduction_small(x, &mut y);
            return cos_accurate(x, x_e, k, &large);
        }
        k = range_reduction_small(x, &mut y);
    } else {
        if x_e > 2 * BIAS {
            return f64::NAN;
        }
        k = large.fast(x, &mut y);
    }
    let mut sin_y = DD::default();
    let mut cos_y = DD::default();
    let err = sincos_eval(y, &mut sin_y, &mut cos_y);
    let msin_k = SIN_K_PI_OVER_128[(k.wrapping_add(128) & 255) as usize];
    let cos_k = SIN_K_PI_OVER_128[(k.wrapping_add(64) & 255) as usize];
    let cos_k_cos_y = quick_mult(cos_y, cos_k);
    let msin_k_sin_y = quick_mult(sin_y, msin_k);
    let mut rr = exact_add(cos_k_cos_y.hi, msin_k_sin_y.hi);
    rr.lo += msin_k_sin_y.lo + cos_k_cos_y.lo;
    let rlp = rr.lo + err;
    let rlm = rr.lo - err;
    let r_upper = rr.hi + rlp;
    let r_lower = rr.hi + rlm;
    if r_upper == r_lower {
        return r_upper;
    }
    cos_accurate(x, x_e, k, &large)
}

/// tan(y) in double-double for |y| < 1.6 * 2^-7; returns the error bound.
fn tan_eval(u: DD, result: &mut DD) -> f64 {
    let u_hi_sq = u.hi * u.hi;
    let p1 = madd(u_hi_sq, h!("0x1.664f4882c10fap-6"), h!("0x1.ba1ba1ba1ba1cp-5"));
    let p2 = madd(u_hi_sq, h!("0x1.1111111111111p-3"), h!("0x1.5555555555555p-2"));
    let q1 = madd(u_hi_sq, h!("0x1.5555555555555p-1"), 1.0);
    let u_hi_3 = u_hi_sq * u.hi;
    let u_hi_4 = u_hi_sq * u_hi_sq;
    let p3 = madd(u_hi_4, p1, p2);
    let q2 = madd(u_hi_sq, q1, 1.0);
    let tan_lo = madd(u_hi_3, p3, u.lo * q2);
    *result = exact_add(u.hi, tan_lo);
    madd(u_hi_3.abs(), h!("0x1.0p-51"), h!("0x1.0p-102"))
}

/// tan(u) in 128 bits.
fn tan_eval_f128(u: &F128) -> F128 {
    let u_sq = f_mul(u, u);
    f_mul(u, &f_poly(&u_sq, &TAN_COEFFS))
}

/// a / b in 128 bits: two Newton steps on the reciprocal from the seed q.
fn newton_raphson_div(a: &F128, mut b: F128, q: f64) -> F128 {
    let q0 = F128::from_f64(q);
    let two = F128::from_f64(2.0);
    b.neg = !b.neg;
    let q1 = f_mul(&q0, &f_add(two, f_mul(&b, &q0)));
    let q2 = f_mul(&q1, &f_add(two, f_mul(&b, &q1)));
    f_mul(a, &q2)
}

/// `Math.tan(x)`, correctly rounded.
pub fn tan(x: f64) -> f64 {
    let x_e = ((x.to_bits() >> 52) & 0x7ff) as u32;
    let mut y = DD::default();
    let k: u32;
    let mut large = LargeRangeReduction::default();
    if x_e < BIAS + FAST_PASS_EXPONENT {
        if x_e < BIAS - 7 {
            // |x| < 2^-27: tan(x) rounds to x.
            if x_e < BIAS - 27 {
                return x;
            }
            k = 0;
            y = dd(0.0, x);
        } else {
            k = range_reduction_small(x, &mut y);
        }
    } else {
        if x_e > 2 * BIAS {
            return f64::NAN;
        }
        k = large.fast(x, &mut y);
    }
    let mut tan_y = DD::default();
    let err = tan_eval(y, &mut tan_y);
    let msin_k = SIN_K_PI_OVER_128[(k.wrapping_add(128) & 255) as usize];
    let cos_k = SIN_K_PI_OVER_128[(k.wrapping_add(64) & 255) as usize];
    let cos_k_tan_y = quick_mult(tan_y, cos_k);
    let msin_k_tan_y = quick_mult(tan_y, msin_k);
    let mut num_dd = exact_add2(cos_k_tan_y.hi, -msin_k.hi);
    let mut den_dd = exact_add2(msin_k_tan_y.hi, cos_k.hi);
    num_dd.lo += cos_k_tan_y.lo - msin_k.lo;
    den_dd.lo += msin_k_tan_y.lo + cos_k.lo;
    let tan_x = div(num_dd, den_dd);
    let den_inv = ((BIAS as u64 + 1) << 53).wrapping_sub(den_dd.hi.to_bits() & (0x7ffu64 << 52));
    let tan_err = err * madd(fb(den_inv), tan_x.hi.abs(), 1.0);
    let err_higher = tan_x.lo + tan_err;
    let err_lower = tan_x.lo - tan_err;
    let tan_upper = tan_x.hi + err_higher;
    let tan_lower = tan_x.hi + err_lower;
    if tan_upper == tan_lower {
        return tan_upper;
    }
    let u_f128 = reduced_f128(x, x_e, &large);
    let tan_u = tan_eval_f128(&u_f128);
    let sin_k_f128 = get_sin_k(k);
    let cos_k_f128 = get_sin_k(k.wrapping_add(64));
    let msin_k_f128 = get_sin_k(k.wrapping_add(128));
    let num_f128 = f_add(sin_k_f128, f_mul(&cos_k_f128, &tan_u));
    let den_f128 = f_add(cos_k_f128, f_mul(&msin_k_f128, &tan_u));
    let result = newton_raphson_div(&num_f128, den_f128, 1.0 / den_dd.hi);
    result.to_f64()
}

// The tables, as LLVM prints them.
static ONE_TWENTY_EIGHT_OVER_PI: [[f64; 4]; 64] = [
    [
        h!("0x1.0000000000014p5"), h!("0x1.7cc1b727220a8p-49"), h!("0x1.4fe13abe8fa9cp-101"),
        h!("-0x1.911f924eb5336p-153"),
    ],
    [
        h!("0x1.0000000145f3p5"), h!("0x1.b727220a94fep-49"), h!("0x1.3abe8fa9a6eep-101"),
        h!("0x1.b6c52b3278872p-155"),
    ],
    [
        h!("0x1.000145f306dc8p5"), h!("0x1.c882a53f84ebp-47"), h!("-0x1.70565911f925p-101"),
        h!("0x1.4acc9e21c821p-153"),
    ],
    [
        h!("0x1.45f306dc9c884p5"), h!("-0x1.5ac07b1505c14p-47"), h!("-0x1.96447e493ad4cp-99"),
        h!("-0x1.b0ef1bef806bap-152"),
    ],
    [
        h!("-0x1.f246c6efab58p4"), h!("-0x1.ec5417056591p-49"), h!("-0x1.f924eb53361ep-101"),
        h!("0x1.c820ff28b1d5fp-153"),
    ],
    [
        h!("0x1.391054a7f09d4p4"), h!("0x1.f47d4d377036cp-48"), h!("0x1.8a5664f10e41p-100"),
        h!("0x1.fe5163abdebbcp-154"),
    ],
    [
        h!("0x1.529fc2757d1f4p2"), h!("0x1.34ddc0db62958p-50"), h!("0x1.93c439041fe5p-102"),
        h!("0x1.63abdebbc561bp-154"),
    ],
    [
        h!("-0x1.ec5417056591p-1"), h!("-0x1.f924eb53361ep-53"), h!("0x1.c820ff28b1d6p-105"),
        h!("-0x1.0a21d4f246dc9p-157"),
    ],
    [
        h!("-0x1.505c1596447e4p5"), h!("-0x1.275a99b0ef1cp-48"), h!("0x1.07f9458eaf7bp-100"),
        h!("-0x1.0ea79236e4717p-152"),
    ],
    [
        h!("-0x1.596447e493ad4p1"), h!("-0x1.9b0ef1bef806cp-52"), h!("0x1.63abdebbc561cp-106"),
        h!("-0x1.1b7238b7b645ap-159"),
    ],
    [
        h!("0x1.bb81b6c52b328p5"), h!("-0x1.de37df00d74e4p-49"), h!("0x1.5ef5de2b0db94p-101"),
        h!("-0x1.c8e2ded9169p-153"),
    ],
    [
        h!("0x1.b6c52b3278874p5"), h!("-0x1.f7c035d38a844p-47"), h!("0x1.778ac36e48dc8p-99"),
        h!("-0x1.6f6c8b47fe6dbp-152"),
    ],
    [
        h!("0x1.2b3278872084p5"), h!("-0x1.ae9c5421443a8p-50"), h!("-0x1.e48db91c5bdb4p-102"),
        h!("0x1.d2e006492eea1p-154"),
    ],
    [
        h!("-0x1.8778df7c035d4p5"), h!("0x1.d5ef5de2b0db8p-49"), h!("0x1.2371d2126e97p-101"),
        h!("0x1.924bba8274648p-160"),
    ],
    [
        h!("-0x1.bef806ba71508p4"), h!("-0x1.443a9e48db91cp-50"), h!("-0x1.6f6c8b47fe6dcp-104"),
        h!("0x1.77504e8c90e7fp-157"),
    ],
    [
        h!("-0x1.ae9c5421443a8p-2"), h!("-0x1.e48db91c5bdb4p-54"), h!("0x1.d2e006492eeap-106"),
        h!("0x1.3a32439fc3bd6p-159"),
    ],
    [
        h!("-0x1.38a84288753c8p5"), h!("-0x1.1b7238b7b645cp-47"), h!("0x1.c00c925dd413cp-99"),
        h!("-0x1.cdbc603c429c7p-151"),
    ],
    [
        h!("-0x1.0a21d4f246dc8p3"), h!("-0x1.c5bdb22d1ff9cp-50"), h!("0x1.25dd413a32438p-103"),
        h!("0x1.fc3bd63962535p-155"),
    ],
    [
        h!("-0x1.d4f246dc8e2ep3"), h!("0x1.26e9700324978p-49"), h!("-0x1.5f62e6de301e4p-102"),
        h!("0x1.eb1cb129a73efp-154"),
    ],
    [
        h!("-0x1.236e4716f6c8cp4"), h!("0x1.700324977505p-49"), h!("-0x1.736f180f10a7p-101"),
        h!("-0x1.a76b2c608bbeep-153"),
    ],
    [
        h!("0x1.b8e909374b8p4"), h!("0x1.924bba8274648p-48"), h!("0x1.cfe1deb1cb128p-102"),
        h!("0x1.a73ee88235f53p-154"),
    ],
    [
        h!("0x1.09374b801924cp4"), h!("-0x1.15f62e6de302p-50"), h!("0x1.deb1cb129a74p-102"),
        h!("-0x1.177dca0ad144cp-154"),
    ],
    [
        h!("-0x1.68ffcdb688afcp3"), h!("0x1.d1921cfe1debp-50"), h!("0x1.cb129a73ee884p-102"),
        h!("-0x1.ca0ad144bb7b1p-154"),
    ],
    [
        h!("0x1.924bba8274648p0"), h!("0x1.cfe1deb1cb128p-54"), h!("0x1.a73ee88235f54p-106"),
        h!("-0x1.144bb7b16639p-158"),
    ],
    [
        h!("-0x1.a22bec5cdbc6p5"), h!("-0x1.e214e34ed658cp-50"), h!("-0x1.177dca0ad144cp-106"),
        h!("0x1.213a671c09ad1p-160"),
    ],
    [
        h!("0x1.3a32439fc3bd8p1"), h!("-0x1.c69dacb1822fp-51"), h!("0x1.1afa975da2428p-105"),
        h!("-0x1.6638fd94ba082p-158"),
    ],
    [
        h!("-0x1.b78c0788538d4p4"), h!("0x1.29a73ee88236p-50"), h!("-0x1.5a28976f62cc8p-103"),
        h!("0x1.c09ad17df904ep-156"),
    ],
    [
        h!("0x1.fc3bd63962534p5"), h!("0x1.cfba208d7d4bcp-48"), h!("-0x1.12edec598e3f8p-100"),
        h!("0x1.ad17df904e647p-152"),
    ],
    [
        h!("-0x1.4e34ed658c118p2"), h!("0x1.046bea5d7689p-51"), h!("0x1.3a671c09ad17cp-104"),
        h!("0x1.f904e64758e61p-156"),
    ],
    [
        h!("0x1.62534e7dd1048p5"), h!("-0x1.415a28976f62cp-47"), h!("-0x1.8e3f652e8207p-100"),
        h!("0x1.3991d63983534p-154"),
    ],
    [
        h!("-0x1.63045df7282b4p4"), h!("-0x1.44bb7b16638fcp-50"), h!("-0x1.94ba081bec67p-102"),
        h!("0x1.d639835339f4ap-154"),
    ],
    [
        h!("0x1.d1046bea5d768p5"), h!("0x1.213a671c09adp-48"), h!("0x1.7df904e64759p-100"),
        h!("-0x1.9f2b3182d8defp-152"),
    ],
    [
        h!("0x1.afa975da24274p3"), h!("0x1.9c7026b45f7e4p-50"), h!("0x1.3991d63983534p-106"),
        h!("-0x1.82d8dee81d108p-160"),
    ],
    [
        h!("-0x1.a28976f62cc7p5"), h!("-0x1.fb29741037d8cp-47"), h!("-0x1.b8a719f2b3184p-100"),
        h!("0x1.272117e2ef7e5p-152"),
    ],
    [
        h!("-0x1.76f62cc71fb28p5"), h!("-0x1.741037d8cdc54p-47"), h!("0x1.cc1a99cfa4e44p-101"),
        h!("-0x1.d03a21036be27p-153"),
    ],
    [
        h!("0x1.d338e04d68bfp5"), h!("-0x1.bec66e29c67ccp-50"), h!("0x1.339f49c845f8cp-102"),
        h!("-0x1.081b5f13801dap-156"),
    ],
    [
        h!("0x1.c09ad17df905p4"), h!("-0x1.9b8a719f2b318p-48"), h!("-0x1.6c6f740e8840cp-103"),
        h!("-0x1.af89c00ed0004p-155"),
    ],
    [
        h!("0x1.68befc827323cp5"), h!("-0x1.38cf9598c16c8p-47"), h!("0x1.08bf177bf2508p-99"),
        h!("-0x1.3801da00087eap-152"),
    ],
    [
        h!("-0x1.037d8cdc538dp5"), h!("0x1.a99cfa4e422fcp-49"), h!("0x1.77bf250763ffp-103"),
        h!("0x1.2fffbc0b301fep-155"),
    ],
    [
        h!("-0x1.8cdc538cf9598p5"), h!("-0x1.82d8dee81d108p-48"), h!("-0x1.b5f13801dap-104"),
        h!("-0x1.0fd33f8086877p-157"),
    ],
    [
        h!("-0x1.4e33e566305bp3"), h!("-0x1.bdd03a21036cp-49"), h!("0x1.d8ffc4bffef04p-101"),
        h!("-0x1.33f80868773a5p-153"),
    ],
    [
        h!("-0x1.f2b3182d8dee8p4"), h!("-0x1.d1081b5f138p-52"), h!("-0x1.da00087e99fcp-104"),
        h!("-0x1.0d0ee74a5f593p-158"),
    ],
    [
        h!("-0x1.8c16c6f740e88p5"), h!("-0x1.036be27003b4p-49"), h!("-0x1.0fd33f8086878p-109"),
        h!("0x1.8b5a0a6d1f6d3p-162"),
    ],
    [
        h!("0x1.3908bf177bf24p5"), h!("0x1.0763ff12fffbcp-47"), h!("0x1.6603fbcbc462cp-104"),
        h!("0x1.6829b47db4dap-156"),
    ],
    [
        h!("0x1.7e2ef7e4a0ec8p4"), h!("-0x1.da00087e99fcp-56"), h!("-0x1.0d0ee74a5f594p-110"),
        h!("0x1.1f6d367ecf27dp-162"),
    ],
    [
        h!("-0x1.081b5f13801dcp4"), h!("0x1.fff7816603fbcp-48"), h!("0x1.788c5ad05369p-101"),
        h!("-0x1.25930261b069fp-155"),
    ],
    [
        h!("-0x1.af89c00ed0004p5"), h!("-0x1.fa67f010d0ee8p-50"), h!("0x1.6b414da3eda6cp-103"),
        h!("0x1.fb3c9f2c26dd4p-156"),
    ],
    [
        h!("-0x1.c00ed00043f4cp5"), h!("-0x1.fc04343b9d298p-48"), h!("0x1.4da3eda6cfdap-103"),
        h!("-0x1.b069ec9161738p-155"),
    ],
    [
        h!("0x1.2fffbc0b301fcp5"), h!("0x1.e5e2316b414dcp-47"), h!("-0x1.c125930261b08p-99"),
        h!("0x1.6136e9e8c7ecdp-151"),
    ],
    [
        h!("-0x1.0fd33f8086878p3"), h!("0x1.8b5a0a6d1f6d4p-50"), h!("-0x1.30261b069ec9p-103"),
        h!("-0x1.61738132c3403p-155"),
    ],
    [
        h!("-0x1.9fc04343b9d28p4"), h!("-0x1.7d64b824b2604p-48"), h!("-0x1.86c1a7b24585cp-101"),
        h!("-0x1.c09961a015d29p-154"),
    ],
    [
        h!("-0x1.0d0ee74a5f594p2"), h!("0x1.1f6d367ecf27cp-50"), h!("0x1.6136e9e8c7eccp-103"),
        h!("0x1.3cbfd45aea4f7p-155"),
    ],
    [
        h!("-0x1.dce94beb25c14p5"), h!("0x1.a6cfd9e4f9614p-47"), h!("-0x1.22c2e70265868p-100"),
        h!("-0x1.5d28ad8453814p-158"),
    ],
    [
        h!("-0x1.4beb25c12593p5"), h!("-0x1.30d834f648b0cp-50"), h!("0x1.8fd9a797fa8b4p-104"),
        h!("0x1.d49eeb1faf97cp-156"),
    ],
    [
        h!("0x1.b47db4d9fb3c8p4"), h!("0x1.f2c26dd3d18fcp-48"), h!("0x1.9a797fa8b5d48p-100"),
        h!("0x1.eeb1faf97c5edp-152"),
    ],
    [
        h!("-0x1.25930261b06ap5"), h!("0x1.36e9e8c7ecd3cp-47"), h!("0x1.7fa8b5d49eebp-100"),
        h!("0x1.faf97c5ecf41dp-152"),
    ],
    [
        h!("0x1.fb3c9f2c26dd4p4"), h!("-0x1.738132c3402bcp-51"), h!("0x1.aea4f758fd7ccp-103"),
        h!("-0x1.d0985f18c10ebp-159"),
    ],
    [
        h!("-0x1.b069ec9161738p5"), h!("-0x1.32c3402ba515cp-51"), h!("0x1.eeb1faf97c5ecp-104"),
        h!("0x1.e839cfbc52949p-157"),
    ],
    [
        h!("-0x1.ec9161738132cp5"), h!("-0x1.a015d28ad8454p-50"), h!("0x1.faf97c5ecf41cp-104"),
        h!("0x1.cfbc529497536p-157"),
    ],
    [
        h!("-0x1.61738132c3404p5"), h!("0x1.45aea4f758fd8p-47"), h!("-0x1.a0e84c2f8c608p-102"),
        h!("-0x1.d6b5b45650128p-156"),
    ],
    [
        h!("0x1.fb34f2ff516bcp3"), h!("-0x1.6c229c0a0d074p-49"), h!("-0x1.30be31821d6b4p-104"),
        h!("-0x1.b4565012813b8p-156"),
    ],
    [
        h!("0x1.3cbfd45aea4f8p5"), h!("-0x1.4e050683a130cp-48"), h!("0x1.ce7de294a4ba8p-104"),
        h!("0x1.afed7ec47e357p-156"),
    ],
    [
        h!("-0x1.5d28ad8453814p2"), h!("-0x1.a0e84c2f8c608p-54"), h!("-0x1.d6b5b45650128p-108"),
        h!("-0x1.3b81ca8bdea7fp-164"),
    ],
    [
        h!("-0x1.15b08a702834p5"), h!("-0x1.d0985f18c10ecp-47"), h!("0x1.4a4ba9afed7ecp-100"),
        h!("0x1.1f8d5d0856033p-154"),
    ],
];
static SIN_K_PI_OVER_128_F128: [F128; 65] = [
    F128::c(false, 0, 0), F128::c(false, -133, 0xc90a_afbd_1b33_efc9_c539_edcb_fda0_cf2c),
    F128::c(false, -132, 0xc8fb_2f88_6ec0_9f37_6a17_954b_2b7c_5171),
    F128::c(false, -131, 0x96a9_0496_70cf_ae65_f775_7409_4d3c_35c4),
    F128::c(false, -131, 0xc8bd_35e1_4da1_5f0e_c739_6c89_4bbf_7389),
    F128::c(false, -131, 0xfab2_72b5_4b98_71a2_7047_29ae_56d7_8a37),
    F128::c(false, -130, 0x9640_8374_7309_d113_000a_89a1_1e07_c1fe),
    F128::c(false, -130, 0xaf10_a224_59fe_32a6_3fee_f3bb_58b1_f10d),
    F128::c(false, -130, 0xc7c5_c1e3_4d30_55b2_5cc8_c00e_4fcc_d850),
    F128::c(false, -130, 0xe05c_1353_f27b_17e5_0ebc_61ad_e6ca_83cd),
    F128::c(false, -130, 0xf8cf_cbd9_0af8_d57a_4221_dc4b_a772_598d),
    F128::c(false, -129, 0x888e_9315_8fb3_bb04_9841_56f5_5334_4306),
    F128::c(false, -129, 0x94a0_3176_acf8_2d45_ae4b_a773_da6b_f754),
    F128::c(false, -129, 0xa09a_e4a0_bb30_0a19_2f89_5f44_a303_cc0b),
    F128::c(false, -129, 0xac7c_d3ad_58fe_e7f0_811f_9539_84ef_f83e),
    F128::c(false, -129, 0xb844_2987_d22c_f576_9cc3_ef36_746d_e3b8),
    F128::c(false, -129, 0xc3ef_1535_754b_168d_3122_c2a5_9efd_dc37),
    F128::c(false, -129, 0xcf7b_ca1d_476c_516d_a812_90bd_baad_62e4),
    F128::c(false, -129, 0xdae8_804f_0ae6_015b_362c_b974_182e_3030),
    F128::c(false, -129, 0xe633_74c9_8e22_f0b4_2872_ce1b_fc7a_d1cd),
    F128::c(false, -129, 0xf15a_e9c0_37b1_d8f0_6c48_e9e3_420b_0f1e),
    F128::c(false, -129, 0xfc5d_26df_c4d5_cfda_27c0_7c91_1290_b8d1),
    F128::c(false, -128, 0x839c_3cc9_17ff_6cb4_bfd7_9717_f288_0abf),
    F128::c(false, -128, 0x88f5_9aa0_da59_1421_b892_ca83_61d8_c84c),
    F128::c(false, -128, 0x8e39_d9cd_7346_4364_bba4_cfec_bff5_4867),
    F128::c(false, -128, 0x9368_2a66_e896_f544_b178_2191_1e71_c16e),
    F128::c(false, -128, 0x987f_bfe7_0b81_a708_19ce_c845_ac87_a5c6),
    F128::c(false, -128, 0x9d7f_d149_0285_c9e3_e25e_3954_9638_ae68),
    F128::c(false, -128, 0xa267_9928_48ee_b0c0_3b51_67ee_359a_234e),
    F128::c(false, -128, 0xa736_55df_1f2f_489e_149f_6e75_9934_68a3),
    F128::c(false, -128, 0xabeb_49a4_6764_fd15_1bec_da80_89c1_a94c),
    F128::c(false, -128, 0xb085_baa8_e966_f6da_e4ca_d00d_5c94_bcd2),
    F128::c(false, -128, 0xb504_f333_f9de_6484_597d_89b3_754a_be9f),
    F128::c(false, -128, 0xb968_41bf_7ffc_b21a_9de1_e3b2_2b8b_f4db),
    F128::c(false, -128, 0xbdae_f913_557d_76f0_ac85_320f_528d_6d5d),
    F128::c(false, -128, 0xc1d8_705f_fcbb_6e90_bdf0_715c_b8b2_0bd7),
    F128::c(false, -128, 0xc5e4_0358_a8ba_05a7_43da_25d9_9267_326b),
    F128::c(false, -128, 0xc9d1_124c_931f_da7a_8335_241b_e169_3225),
    F128::c(false, -128, 0xcd9f_023f_9c3a_059e_23af_31db_7179_a4aa),
    F128::c(false, -128, 0xd14d_3d02_313c_0eed_744f_ea20_e8ab_ef92),
    F128::c(false, -128, 0xd4db_3148_750d_1819_f630_e8b6_dac8_3e69),
    F128::c(false, -128, 0xd848_52c0_a80f_fcdb_24b9_fe00_6635_74a4),
    F128::c(false, -128, 0xdb94_1a28_cb71_ec87_2c19_b632_53da_43fc),
    F128::c(false, -128, 0xdebe_0563_7ca9_4cfb_4b19_aa71_fec3_ae6d),
    F128::c(false, -128, 0xe1c5_978c_05ed_8691_f4e8_a837_2f8c_5810),
    F128::c(false, -128, 0xe4aa_5909_a08f_a7b4_1227_85ae_67f5_515d),
    F128::c(false, -128, 0xe76b_d7a1_e63b_9786_1251_2952_9d48_a92f),
    F128::c(false, -128, 0xea09_a68a_6e49_cd62_15ad_45b4_a1b5_e823),
    F128::c(false, -128, 0xec83_5e79_946a_3145_7e61_0231_ac1d_6181),
    F128::c(false, -128, 0xeed8_9db6_6611_e307_86f8_c20f_b664_b01b),
    F128::c(false, -128, 0xf109_0827_b437_25fd_6712_7db3_5b28_7316),
    F128::c(false, -128, 0xf314_4762_4708_8f74_a548_6bdc_455d_56a2),
    F128::c(false, -128, 0xf4fa_0ab6_316e_d2ec_163c_5c7f_03b7_18c5),
    F128::c(false, -128, 0xf6ba_073b_424b_19e8_2c79_1f59_cc1f_fc23),
    F128::c(false, -128, 0xf853_f7dc_9186_b952_c7ad_c6b4_9888_91bb),
    F128::c(false, -128, 0xf9c7_9d63_272c_4628_4504_ae08_d19b_2980),
    F128::c(false, -128, 0xfb14_be7f_bae5_8156_2172_a361_fd2a_722f),
    F128::c(false, -128, 0xfc3b_27d3_8a5d_49ab_2567_78ff_cb5c_1769),
    F128::c(false, -128, 0xfd3a_abf8_4528_b50b_eae6_bd95_1c1d_abbe),
    F128::c(false, -128, 0xfe13_2387_0cfe_9a3d_90cd_1d95_9db6_74ef),
    F128::c(false, -128, 0xfec4_6d1e_8929_2cf0_4139_0efd_c726_e9ef),
    F128::c(false, -128, 0xff4e_6d68_0c41_d0a9_0f66_8633_f1ab_858a),
    F128::c(false, -128, 0xffb1_0f1b_cb6b_ef1d_421e_8eda_af59_453e),
    F128::c(false, -128, 0xffec_4304_2668_65d9_5657_5523_6696_1732), F128::c(false, 0, 1),
];
static SIN_K_PI_OVER_128: [DD; 256] = [
    dd(0.0, 0.0), dd(h!("0x1.f938a73db97fbp-58"), h!("0x1.92155f7a3667cp-6")),
    dd(h!("-0x1.912bd0d569a9p-61"), h!("0x1.91f65f10dd814p-5")),
    dd(h!("0x1.ccbeeeae8129ap-56"), h!("0x1.2d52092ce19f4p-4")),
    dd(h!("-0x1.e2718d26ed688p-60"), h!("0x1.917a6bc29b42cp-4")),
    dd(h!("-0x1.cbb1f71aca352p-56"), h!("0x1.f564e56a9731p-4")),
    dd(h!("-0x1.dd9ffeaecbdc4p-55"), h!("0x1.2c8106e8e613cp-3")),
    dd(h!("-0x1.ab3802218894fp-55"), h!("0x1.5e214448b3fc8p-3")),
    dd(h!("-0x1.49b466e7fe36p-55"), h!("0x1.8f8b83c69a60cp-3")),
    dd(h!("-0x1.035e2873ca432p-55"), h!("0x1.c0b826a7e4f64p-3")),
    dd(h!("-0x1.50b7bbc4768b1p-55"), h!("0x1.f19f97b215f1cp-3")),
    dd(h!("-0x1.3ed9efaa42ab3p-55"), h!("0x1.111d262b1f678p-2")),
    dd(h!("0x1.a8b5c974ee7b5p-54"), h!("0x1.294062ed59f04p-2")),
    dd(h!("0x1.4325f12be8946p-54"), h!("0x1.4135c941766p-2")),
    dd(h!("0x1.fc2047e54e614p-55"), h!("0x1.58f9a75ab1fdcp-2")),
    dd(h!("-0x1.512c678219317p-54"), h!("0x1.7088530fa45ap-2")),
    dd(h!("-0x1.2e59dba7ab4c2p-54"), h!("0x1.87de2a6aea964p-2")),
    dd(h!("-0x1.d24afdade848bp-54"), h!("0x1.9ef7943a8ed8cp-2")),
    dd(h!("0x1.5b362cb974183p-57"), h!("0x1.b5d1009e15ccp-2")),
    dd(h!("-0x1.e97af1a63c807p-54"), h!("0x1.cc66e9931c46p-2")),
    dd(h!("-0x1.c3e4edc5872f8p-55"), h!("0x1.e2b5d3806f63cp-2")),
    dd(h!("0x1.fb44f80f92225p-54"), h!("0x1.f8ba4dbf89ab8p-2")),
    dd(h!("0x1.9697faf2e2fe5p-53"), h!("0x1.073879922ffecp-1")),
    dd(h!("-0x1.7bc8eda6af93cp-53"), h!("0x1.11eb3541b4b24p-1")),
    dd(h!("0x1.b25dd267f66p-55"), h!("0x1.1c73b39ae68c8p-1")),
    dd(h!("-0x1.5769d0fbcddc3p-53"), h!("0x1.26d054cdd12ep-1")),
    dd(h!("0x1.c20673b2116b2p-54"), h!("0x1.30ff7fce17034p-1")),
    dd(h!("0x1.3c7c4bc72a92cp-53"), h!("0x1.3affa292050b8p-1")),
    dd(h!("-0x1.e7f895d302395p-53"), h!("0x1.44cf325091dd8p-1")),
    dd(h!("0x1.13c293edceb32p-53"), h!("0x1.4e6cabbe3e5e8p-1")),
    dd(h!("-0x1.75720992bfbb2p-55"), h!("0x1.57d69348cecap-1")),
    dd(h!("-0x1.24a366a5fe547p-53"), h!("0x1.610b7551d2cep-1")),
    dd(h!("0x1.21165f626cdd5p-54"), h!("0x1.6a09e667f3bccp-1")),
    dd(h!("-0x1.bcac43c389ba9p-53"), h!("0x1.72d0837efff98p-1")),
    dd(h!("-0x1.21ea6f59be15bp-53"), h!("0x1.7b5df226aafbp-1")),
    dd(h!("0x1.d217be0e2b971p-53"), h!("0x1.83b0e0bff976cp-1")),
    dd(h!("0x1.69d0f6897664ap-54"), h!("0x1.8bc806b15174p-1")),
    dd(h!("-0x1.615f32b6f907ap-54"), h!("0x1.93a22499263fcp-1")),
    dd(h!("0x1.6788ebcc76dc6p-54"), h!("0x1.9b3e047f3874p-1")),
    dd(h!("0x1.ddae89fd441d1p-53"), h!("0x1.a29a7a046278p-1")),
    dd(h!("-0x1.f98273c5d2495p-54"), h!("0x1.a9b66290ea1a4p-1")),
    dd(h!("-0x1.926da300ffccep-55"), h!("0x1.b090a581502p-1")),
    dd(h!("0x1.90e58336c64a8p-53"), h!("0x1.b728345196e3cp-1")),
    dd(h!("0x1.9f6963354e3fep-53"), h!("0x1.bd7c0ac6f9528p-1")),
    dd(h!("0x1.a47d3a2a0dcbep-54"), h!("0x1.c38b2f180bdbp-1")),
    dd(h!("0x1.ed0489e16b9ap-54"), h!("0x1.c954b213411f4p-1")),
    dd(h!("-0x1.0f3db5dad5ac5p-53"), h!("0x1.ced7af43cc774p-1")),
    dd(h!("0x1.ac42b5a8b6943p-53"), h!("0x1.d4134d14dc938p-1")),
    dd(h!("-0x1.d75033dfb9ca8p-53"), h!("0x1.d906bcf328d48p-1")),
    dd(h!("0x1.83c37c6107db3p-55"), h!("0x1.ddb13b6ccc23cp-1")),
    dd(h!("0x1.7f59c49f6cd6dp-54"), h!("0x1.e212104f686e4p-1")),
    dd(h!("0x1.ee94a90d7b88bp-53"), h!("0x1.e6288ec48e11p-1")),
    dd(h!("-0x1.a27d3874701f9p-53"), h!("0x1.e9f4156c62ddcp-1")),
    dd(h!("-0x1.85f4e1b8298dp-54"), h!("0x1.ed740e7684964p-1")),
    dd(h!("-0x1.ab4e148e52d9ep-54"), h!("0x1.f0a7efb9230d8p-1")),
    dd(h!("0x1.8a11412b82346p-54"), h!("0x1.f38f3ac64e588p-1")),
    dd(h!("0x1.562172a361fd3p-56"), h!("0x1.f6297cff75cbp-1")),
    dd(h!("0x1.3564acef1ff97p-53"), h!("0x1.f8764fa714ba8p-1")),
    dd(h!("-0x1.5e82a3284d5c8p-53"), h!("0x1.fa7557f08a518p-1")),
    dd(h!("-0x1.709bccb89a989p-54"), h!("0x1.fc26470e19fd4p-1")),
    dd(h!("0x1.9e082721dfb8ep-53"), h!("0x1.fd88da3d12524p-1")),
    dd(h!("-0x1.eade132f3981dp-53"), h!("0x1.fe9cdad01883cp-1")),
    dd(h!("0x1.e3a843d1db55fp-53"), h!("0x1.ff621e3796d7cp-1")),
    dd(h!("0x1.765595d548d9ap-54"), h!("0x1.ffd886084cd0cp-1")), dd(0.0, 1.0),
    dd(h!("0x1.765595d548d9ap-54"), h!("0x1.ffd886084cd0cp-1")),
    dd(h!("0x1.e3a843d1db55fp-53"), h!("0x1.ff621e3796d7cp-1")),
    dd(h!("-0x1.eade132f3981dp-53"), h!("0x1.fe9cdad01883cp-1")),
    dd(h!("0x1.9e082721dfb8ep-53"), h!("0x1.fd88da3d12524p-1")),
    dd(h!("-0x1.709bccb89a989p-54"), h!("0x1.fc26470e19fd4p-1")),
    dd(h!("-0x1.5e82a3284d5c8p-53"), h!("0x1.fa7557f08a518p-1")),
    dd(h!("0x1.3564acef1ff97p-53"), h!("0x1.f8764fa714ba8p-1")),
    dd(h!("0x1.562172a361fd3p-56"), h!("0x1.f6297cff75cbp-1")),
    dd(h!("0x1.8a11412b82346p-54"), h!("0x1.f38f3ac64e588p-1")),
    dd(h!("-0x1.ab4e148e52d9ep-54"), h!("0x1.f0a7efb9230d8p-1")),
    dd(h!("-0x1.85f4e1b8298dp-54"), h!("0x1.ed740e7684964p-1")),
    dd(h!("-0x1.a27d3874701f9p-53"), h!("0x1.e9f4156c62ddcp-1")),
    dd(h!("0x1.ee94a90d7b88bp-53"), h!("0x1.e6288ec48e11p-1")),
    dd(h!("0x1.7f59c49f6cd6dp-54"), h!("0x1.e212104f686e4p-1")),
    dd(h!("0x1.83c37c6107db3p-55"), h!("0x1.ddb13b6ccc23cp-1")),
    dd(h!("-0x1.d75033dfb9ca8p-53"), h!("0x1.d906bcf328d48p-1")),
    dd(h!("0x1.ac42b5a8b6943p-53"), h!("0x1.d4134d14dc938p-1")),
    dd(h!("-0x1.0f3db5dad5ac5p-53"), h!("0x1.ced7af43cc774p-1")),
    dd(h!("0x1.ed0489e16b9ap-54"), h!("0x1.c954b213411f4p-1")),
    dd(h!("0x1.a47d3a2a0dcbep-54"), h!("0x1.c38b2f180bdbp-1")),
    dd(h!("0x1.9f6963354e3fep-53"), h!("0x1.bd7c0ac6f9528p-1")),
    dd(h!("0x1.90e58336c64a8p-53"), h!("0x1.b728345196e3cp-1")),
    dd(h!("-0x1.926da300ffccep-55"), h!("0x1.b090a581502p-1")),
    dd(h!("-0x1.f98273c5d2495p-54"), h!("0x1.a9b66290ea1a4p-1")),
    dd(h!("0x1.ddae89fd441d1p-53"), h!("0x1.a29a7a046278p-1")),
    dd(h!("0x1.6788ebcc76dc6p-54"), h!("0x1.9b3e047f3874p-1")),
    dd(h!("-0x1.615f32b6f907ap-54"), h!("0x1.93a22499263fcp-1")),
    dd(h!("0x1.69d0f6897664ap-54"), h!("0x1.8bc806b15174p-1")),
    dd(h!("0x1.d217be0e2b971p-53"), h!("0x1.83b0e0bff976cp-1")),
    dd(h!("-0x1.21ea6f59be15bp-53"), h!("0x1.7b5df226aafbp-1")),
    dd(h!("-0x1.bcac43c389ba9p-53"), h!("0x1.72d0837efff98p-1")),
    dd(h!("0x1.21165f626cdd5p-54"), h!("0x1.6a09e667f3bccp-1")),
    dd(h!("-0x1.24a366a5fe547p-53"), h!("0x1.610b7551d2cep-1")),
    dd(h!("-0x1.75720992bfbb2p-55"), h!("0x1.57d69348cecap-1")),
    dd(h!("0x1.13c293edceb32p-53"), h!("0x1.4e6cabbe3e5e8p-1")),
    dd(h!("-0x1.e7f895d302395p-53"), h!("0x1.44cf325091dd8p-1")),
    dd(h!("0x1.3c7c4bc72a92cp-53"), h!("0x1.3affa292050b8p-1")),
    dd(h!("0x1.c20673b2116b2p-54"), h!("0x1.30ff7fce17034p-1")),
    dd(h!("-0x1.5769d0fbcddc3p-53"), h!("0x1.26d054cdd12ep-1")),
    dd(h!("0x1.b25dd267f66p-55"), h!("0x1.1c73b39ae68c8p-1")),
    dd(h!("-0x1.7bc8eda6af93cp-53"), h!("0x1.11eb3541b4b24p-1")),
    dd(h!("0x1.9697faf2e2fe5p-53"), h!("0x1.073879922ffecp-1")),
    dd(h!("0x1.fb44f80f92225p-54"), h!("0x1.f8ba4dbf89ab8p-2")),
    dd(h!("-0x1.c3e4edc5872f8p-55"), h!("0x1.e2b5d3806f63cp-2")),
    dd(h!("-0x1.e97af1a63c807p-54"), h!("0x1.cc66e9931c46p-2")),
    dd(h!("0x1.5b362cb974183p-57"), h!("0x1.b5d1009e15ccp-2")),
    dd(h!("-0x1.d24afdade848bp-54"), h!("0x1.9ef7943a8ed8cp-2")),
    dd(h!("-0x1.2e59dba7ab4c2p-54"), h!("0x1.87de2a6aea964p-2")),
    dd(h!("-0x1.512c678219317p-54"), h!("0x1.7088530fa45ap-2")),
    dd(h!("0x1.fc2047e54e614p-55"), h!("0x1.58f9a75ab1fdcp-2")),
    dd(h!("0x1.4325f12be8946p-54"), h!("0x1.4135c941766p-2")),
    dd(h!("0x1.a8b5c974ee7b5p-54"), h!("0x1.294062ed59f04p-2")),
    dd(h!("-0x1.3ed9efaa42ab3p-55"), h!("0x1.111d262b1f678p-2")),
    dd(h!("-0x1.50b7bbc4768b1p-55"), h!("0x1.f19f97b215f1cp-3")),
    dd(h!("-0x1.035e2873ca432p-55"), h!("0x1.c0b826a7e4f64p-3")),
    dd(h!("-0x1.49b466e7fe36p-55"), h!("0x1.8f8b83c69a60cp-3")),
    dd(h!("-0x1.ab3802218894fp-55"), h!("0x1.5e214448b3fc8p-3")),
    dd(h!("-0x1.dd9ffeaecbdc4p-55"), h!("0x1.2c8106e8e613cp-3")),
    dd(h!("-0x1.cbb1f71aca352p-56"), h!("0x1.f564e56a9731p-4")),
    dd(h!("-0x1.e2718d26ed688p-60"), h!("0x1.917a6bc29b42cp-4")),
    dd(h!("0x1.ccbeeeae8129ap-56"), h!("0x1.2d52092ce19f4p-4")),
    dd(h!("-0x1.912bd0d569a9p-61"), h!("0x1.91f65f10dd814p-5")),
    dd(h!("0x1.f938a73db97fbp-58"), h!("0x1.92155f7a3667cp-6")), dd(0.0, 0.0),
    dd(h!("-0x1.f938a73db97fbp-58"), h!("-0x1.92155f7a3667cp-6")),
    dd(h!("0x1.912bd0d569a9p-61"), h!("-0x1.91f65f10dd814p-5")),
    dd(h!("-0x1.ccbeeeae8129ap-56"), h!("-0x1.2d52092ce19f4p-4")),
    dd(h!("0x1.e2718d26ed688p-60"), h!("-0x1.917a6bc29b42cp-4")),
    dd(h!("0x1.cbb1f71aca352p-56"), h!("-0x1.f564e56a9731p-4")),
    dd(h!("0x1.dd9ffeaecbdc4p-55"), h!("-0x1.2c8106e8e613cp-3")),
    dd(h!("0x1.ab3802218894fp-55"), h!("-0x1.5e214448b3fc8p-3")),
    dd(h!("0x1.49b466e7fe36p-55"), h!("-0x1.8f8b83c69a60cp-3")),
    dd(h!("0x1.035e2873ca432p-55"), h!("-0x1.c0b826a7e4f64p-3")),
    dd(h!("0x1.50b7bbc4768b1p-55"), h!("-0x1.f19f97b215f1cp-3")),
    dd(h!("0x1.3ed9efaa42ab3p-55"), h!("-0x1.111d262b1f678p-2")),
    dd(h!("-0x1.a8b5c974ee7b5p-54"), h!("-0x1.294062ed59f04p-2")),
    dd(h!("-0x1.4325f12be8946p-54"), h!("-0x1.4135c941766p-2")),
    dd(h!("-0x1.fc2047e54e614p-55"), h!("-0x1.58f9a75ab1fdcp-2")),
    dd(h!("0x1.512c678219317p-54"), h!("-0x1.7088530fa45ap-2")),
    dd(h!("0x1.2e59dba7ab4c2p-54"), h!("-0x1.87de2a6aea964p-2")),
    dd(h!("0x1.d24afdade848bp-54"), h!("-0x1.9ef7943a8ed8cp-2")),
    dd(h!("-0x1.5b362cb974183p-57"), h!("-0x1.b5d1009e15ccp-2")),
    dd(h!("0x1.e97af1a63c807p-54"), h!("-0x1.cc66e9931c46p-2")),
    dd(h!("0x1.c3e4edc5872f8p-55"), h!("-0x1.e2b5d3806f63cp-2")),
    dd(h!("-0x1.fb44f80f92225p-54"), h!("-0x1.f8ba4dbf89ab8p-2")),
    dd(h!("-0x1.9697faf2e2fe5p-53"), h!("-0x1.073879922ffecp-1")),
    dd(h!("0x1.7bc8eda6af93cp-53"), h!("-0x1.11eb3541b4b24p-1")),
    dd(h!("-0x1.b25dd267f66p-55"), h!("-0x1.1c73b39ae68c8p-1")),
    dd(h!("0x1.5769d0fbcddc3p-53"), h!("-0x1.26d054cdd12ep-1")),
    dd(h!("-0x1.c20673b2116b2p-54"), h!("-0x1.30ff7fce17034p-1")),
    dd(h!("-0x1.3c7c4bc72a92cp-53"), h!("-0x1.3affa292050b8p-1")),
    dd(h!("0x1.e7f895d302395p-53"), h!("-0x1.44cf325091dd8p-1")),
    dd(h!("-0x1.13c293edceb32p-53"), h!("-0x1.4e6cabbe3e5e8p-1")),
    dd(h!("0x1.75720992bfbb2p-55"), h!("-0x1.57d69348cecap-1")),
    dd(h!("0x1.24a366a5fe547p-53"), h!("-0x1.610b7551d2cep-1")),
    dd(h!("-0x1.21165f626cdd5p-54"), h!("-0x1.6a09e667f3bccp-1")),
    dd(h!("0x1.bcac43c389ba9p-53"), h!("-0x1.72d0837efff98p-1")),
    dd(h!("0x1.21ea6f59be15bp-53"), h!("-0x1.7b5df226aafbp-1")),
    dd(h!("-0x1.d217be0e2b971p-53"), h!("-0x1.83b0e0bff976cp-1")),
    dd(h!("-0x1.69d0f6897664ap-54"), h!("-0x1.8bc806b15174p-1")),
    dd(h!("0x1.615f32b6f907ap-54"), h!("-0x1.93a22499263fcp-1")),
    dd(h!("-0x1.6788ebcc76dc6p-54"), h!("-0x1.9b3e047f3874p-1")),
    dd(h!("-0x1.ddae89fd441d1p-53"), h!("-0x1.a29a7a046278p-1")),
    dd(h!("0x1.f98273c5d2495p-54"), h!("-0x1.a9b66290ea1a4p-1")),
    dd(h!("0x1.926da300ffccep-55"), h!("-0x1.b090a581502p-1")),
    dd(h!("-0x1.90e58336c64a8p-53"), h!("-0x1.b728345196e3cp-1")),
    dd(h!("-0x1.9f6963354e3fep-53"), h!("-0x1.bd7c0ac6f9528p-1")),
    dd(h!("-0x1.a47d3a2a0dcbep-54"), h!("-0x1.c38b2f180bdbp-1")),
    dd(h!("-0x1.ed0489e16b9ap-54"), h!("-0x1.c954b213411f4p-1")),
    dd(h!("0x1.0f3db5dad5ac5p-53"), h!("-0x1.ced7af43cc774p-1")),
    dd(h!("-0x1.ac42b5a8b6943p-53"), h!("-0x1.d4134d14dc938p-1")),
    dd(h!("0x1.d75033dfb9ca8p-53"), h!("-0x1.d906bcf328d48p-1")),
    dd(h!("-0x1.83c37c6107db3p-55"), h!("-0x1.ddb13b6ccc23cp-1")),
    dd(h!("-0x1.7f59c49f6cd6dp-54"), h!("-0x1.e212104f686e4p-1")),
    dd(h!("-0x1.ee94a90d7b88bp-53"), h!("-0x1.e6288ec48e11p-1")),
    dd(h!("0x1.a27d3874701f9p-53"), h!("-0x1.e9f4156c62ddcp-1")),
    dd(h!("0x1.85f4e1b8298dp-54"), h!("-0x1.ed740e7684964p-1")),
    dd(h!("0x1.ab4e148e52d9ep-54"), h!("-0x1.f0a7efb9230d8p-1")),
    dd(h!("-0x1.8a11412b82346p-54"), h!("-0x1.f38f3ac64e588p-1")),
    dd(h!("-0x1.562172a361fd3p-56"), h!("-0x1.f6297cff75cbp-1")),
    dd(h!("-0x1.3564acef1ff97p-53"), h!("-0x1.f8764fa714ba8p-1")),
    dd(h!("0x1.5e82a3284d5c8p-53"), h!("-0x1.fa7557f08a518p-1")),
    dd(h!("0x1.709bccb89a989p-54"), h!("-0x1.fc26470e19fd4p-1")),
    dd(h!("-0x1.9e082721dfb8ep-53"), h!("-0x1.fd88da3d12524p-1")),
    dd(h!("0x1.eade132f3981dp-53"), h!("-0x1.fe9cdad01883cp-1")),
    dd(h!("-0x1.e3a843d1db55fp-53"), h!("-0x1.ff621e3796d7cp-1")),
    dd(h!("-0x1.765595d548d9ap-54"), h!("-0x1.ffd886084cd0cp-1")), dd(0.0, -1.0),
    dd(h!("-0x1.765595d548d9ap-54"), h!("-0x1.ffd886084cd0cp-1")),
    dd(h!("-0x1.e3a843d1db55fp-53"), h!("-0x1.ff621e3796d7cp-1")),
    dd(h!("0x1.eade132f3981dp-53"), h!("-0x1.fe9cdad01883cp-1")),
    dd(h!("-0x1.9e082721dfb8ep-53"), h!("-0x1.fd88da3d12524p-1")),
    dd(h!("0x1.709bccb89a989p-54"), h!("-0x1.fc26470e19fd4p-1")),
    dd(h!("0x1.5e82a3284d5c8p-53"), h!("-0x1.fa7557f08a518p-1")),
    dd(h!("-0x1.3564acef1ff97p-53"), h!("-0x1.f8764fa714ba8p-1")),
    dd(h!("-0x1.562172a361fd3p-56"), h!("-0x1.f6297cff75cbp-1")),
    dd(h!("-0x1.8a11412b82346p-54"), h!("-0x1.f38f3ac64e588p-1")),
    dd(h!("0x1.ab4e148e52d9ep-54"), h!("-0x1.f0a7efb9230d8p-1")),
    dd(h!("0x1.85f4e1b8298dp-54"), h!("-0x1.ed740e7684964p-1")),
    dd(h!("0x1.a27d3874701f9p-53"), h!("-0x1.e9f4156c62ddcp-1")),
    dd(h!("-0x1.ee94a90d7b88bp-53"), h!("-0x1.e6288ec48e11p-1")),
    dd(h!("-0x1.7f59c49f6cd6dp-54"), h!("-0x1.e212104f686e4p-1")),
    dd(h!("-0x1.83c37c6107db3p-55"), h!("-0x1.ddb13b6ccc23cp-1")),
    dd(h!("0x1.d75033dfb9ca8p-53"), h!("-0x1.d906bcf328d48p-1")),
    dd(h!("-0x1.ac42b5a8b6943p-53"), h!("-0x1.d4134d14dc938p-1")),
    dd(h!("0x1.0f3db5dad5ac5p-53"), h!("-0x1.ced7af43cc774p-1")),
    dd(h!("-0x1.ed0489e16b9ap-54"), h!("-0x1.c954b213411f4p-1")),
    dd(h!("-0x1.a47d3a2a0dcbep-54"), h!("-0x1.c38b2f180bdbp-1")),
    dd(h!("-0x1.9f6963354e3fep-53"), h!("-0x1.bd7c0ac6f9528p-1")),
    dd(h!("-0x1.90e58336c64a8p-53"), h!("-0x1.b728345196e3cp-1")),
    dd(h!("0x1.926da300ffccep-55"), h!("-0x1.b090a581502p-1")),
    dd(h!("0x1.f98273c5d2495p-54"), h!("-0x1.a9b66290ea1a4p-1")),
    dd(h!("-0x1.ddae89fd441d1p-53"), h!("-0x1.a29a7a046278p-1")),
    dd(h!("-0x1.6788ebcc76dc6p-54"), h!("-0x1.9b3e047f3874p-1")),
    dd(h!("0x1.615f32b6f907ap-54"), h!("-0x1.93a22499263fcp-1")),
    dd(h!("-0x1.69d0f6897664ap-54"), h!("-0x1.8bc806b15174p-1")),
    dd(h!("-0x1.d217be0e2b971p-53"), h!("-0x1.83b0e0bff976cp-1")),
    dd(h!("0x1.21ea6f59be15bp-53"), h!("-0x1.7b5df226aafbp-1")),
    dd(h!("0x1.bcac43c389ba9p-53"), h!("-0x1.72d0837efff98p-1")),
    dd(h!("-0x1.21165f626cdd5p-54"), h!("-0x1.6a09e667f3bccp-1")),
    dd(h!("0x1.24a366a5fe547p-53"), h!("-0x1.610b7551d2cep-1")),
    dd(h!("0x1.75720992bfbb2p-55"), h!("-0x1.57d69348cecap-1")),
    dd(h!("-0x1.13c293edceb32p-53"), h!("-0x1.4e6cabbe3e5e8p-1")),
    dd(h!("0x1.e7f895d302395p-53"), h!("-0x1.44cf325091dd8p-1")),
    dd(h!("-0x1.3c7c4bc72a92cp-53"), h!("-0x1.3affa292050b8p-1")),
    dd(h!("-0x1.c20673b2116b2p-54"), h!("-0x1.30ff7fce17034p-1")),
    dd(h!("0x1.5769d0fbcddc3p-53"), h!("-0x1.26d054cdd12ep-1")),
    dd(h!("-0x1.b25dd267f66p-55"), h!("-0x1.1c73b39ae68c8p-1")),
    dd(h!("0x1.7bc8eda6af93cp-53"), h!("-0x1.11eb3541b4b24p-1")),
    dd(h!("-0x1.9697faf2e2fe5p-53"), h!("-0x1.073879922ffecp-1")),
    dd(h!("-0x1.fb44f80f92225p-54"), h!("-0x1.f8ba4dbf89ab8p-2")),
    dd(h!("0x1.c3e4edc5872f8p-55"), h!("-0x1.e2b5d3806f63cp-2")),
    dd(h!("0x1.e97af1a63c807p-54"), h!("-0x1.cc66e9931c46p-2")),
    dd(h!("-0x1.5b362cb974183p-57"), h!("-0x1.b5d1009e15ccp-2")),
    dd(h!("0x1.d24afdade848bp-54"), h!("-0x1.9ef7943a8ed8cp-2")),
    dd(h!("0x1.2e59dba7ab4c2p-54"), h!("-0x1.87de2a6aea964p-2")),
    dd(h!("0x1.512c678219317p-54"), h!("-0x1.7088530fa45ap-2")),
    dd(h!("-0x1.fc2047e54e614p-55"), h!("-0x1.58f9a75ab1fdcp-2")),
    dd(h!("-0x1.4325f12be8946p-54"), h!("-0x1.4135c941766p-2")),
    dd(h!("-0x1.a8b5c974ee7b5p-54"), h!("-0x1.294062ed59f04p-2")),
    dd(h!("0x1.3ed9efaa42ab3p-55"), h!("-0x1.111d262b1f678p-2")),
    dd(h!("0x1.50b7bbc4768b1p-55"), h!("-0x1.f19f97b215f1cp-3")),
    dd(h!("0x1.035e2873ca432p-55"), h!("-0x1.c0b826a7e4f64p-3")),
    dd(h!("0x1.49b466e7fe36p-55"), h!("-0x1.8f8b83c69a60cp-3")),
    dd(h!("0x1.ab3802218894fp-55"), h!("-0x1.5e214448b3fc8p-3")),
    dd(h!("0x1.dd9ffeaecbdc4p-55"), h!("-0x1.2c8106e8e613cp-3")),
    dd(h!("0x1.cbb1f71aca352p-56"), h!("-0x1.f564e56a9731p-4")),
    dd(h!("0x1.e2718d26ed688p-60"), h!("-0x1.917a6bc29b42cp-4")),
    dd(h!("-0x1.ccbeeeae8129ap-56"), h!("-0x1.2d52092ce19f4p-4")),
    dd(h!("0x1.912bd0d569a9p-61"), h!("-0x1.91f65f10dd814p-5")),
    dd(h!("-0x1.f938a73db97fbp-58"), h!("-0x1.92155f7a3667cp-6")),
];
static SIN_COEFFS: [F128; 7] = [
    F128::c(false, -127, 0x80000000_00000000_00000000_00000000),
    F128::c(true, -130, 0xaaaaaaaa_aaaaaaaa_aaaaaaaa_aaaaaaab),
    F128::c(false, -134, 0x88888888_88888888_88888888_88888889),
    F128::c(true, -140, 0xd00d00d0_0d00d00d_00d00d00_d00d00d0),
    F128::c(false, -146, 0xb8ef1d2a_b6399c7d_560e4472_800b8ef2),
    F128::c(true, -153, 0xd7322b3f_aa271c7f_3a3f25c1_bee38f10),
    F128::c(false, -160, 0xb092309d_43684be5_1c198e91_d7b4269e),
];
static COS_COEFFS: [F128; 7] = [
    F128::c(false, -127, 0x80000000_00000000_00000000_00000000),
    F128::c(true, -128, 0x80000000_00000000_00000000_00000000),
    F128::c(false, -132, 0xaaaaaaaa_aaaaaaaa_aaaaaaaa_aaaaaaab),
    F128::c(true, -137, 0xb60b60b6_0b60b60b_60b60b60_b60b60b6),
    F128::c(false, -143, 0xd00d00d0_0d00d00d_00d00d00_d00d00d0),
    F128::c(true, -149, 0x93f27dbb_c4fae397_780b69f5_333c725b),
    F128::c(false, -156, 0x8f76c77f_c6c4bdaa_26d4c3d6_7f425f60),
];
static TAN_COEFFS: [F128; 9] = [
    F128::c(false, -127, 0x80000000_00000000_00000000_00000000),
    F128::c(false, -129, 0xaaaaaaaa_aaaaaaaa_aaaaaaaa_aaaaaaab),
    F128::c(false, -130, 0x88888888_88888888_88888888_88888889),
    F128::c(false, -132, 0xdd0dd0dd_0dd0dd0d_d0dd0dd0_dd0dd0dd),
    F128::c(false, -133, 0xb327a441_6087cf99_6b5dd24e_ec0b327a),
    F128::c(false, -134, 0x91371aaf_3611e47a_da8e1cba_7d900eca),
    F128::c(false, -136, 0xeb69e870_abeefdaf_e606d2e4_d1e65fbc),
    F128::c(false, -137, 0xbed1b229_5baf15b5_0ec9af45_a2619971),
    F128::c(false, -138, 0x9aac1240_1b3a2291_1b2ac7e3_e4627d0a),
];
