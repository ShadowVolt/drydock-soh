// SPDX-License-Identifier: MIT AND Apache-2.0 WITH LLVM-exception
//! `Math.exp`, correctly rounded, and the correctly rounded 2^x and 10^x that `pow` hands its x = 2 and x = 10 cases
//! to.
//!
//! Ported from LLVM libc (Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions; see
//! https://llvm.org/LICENSE.txt and LICENSE.LLVM.txt beside this file), at llvm-project fe26c128:
//! src/__support/math/exp_double_eval.h, exp2_double_eval.h, exp10_double_eval.h, exp_utils.h,
//! exp2_accurate_128.h and exp_constants.h, the paths for a target without a fused multiply-add. b^x = 2^hi *
//! 2^(idx/128) * exp(u) in double-double with Ziv's rounding test, then a 128-bit fixed-point pass.

use super::fp::*;

const ROUND_BIAS: f64 = h!("0x1.8000080000001p+20");
const ROUND_SHIFT: f64 = h!("0x1.8p+20");
const ROUND_MASK: u64 = 0xffff_ffff_0000_0000;
const EXP_N_BITS: i32 = 7;
const EXP_SCALE: f64 = 128.0;
const EXP_SCALE_INV: f64 = h!("0x1.0p-7");
const EXP_MASK: u32 = 0x7f;
const MLOG_2_EXP2_HI: f64 = h!("-0x1.62e42fefcp-8");
const MLOG_2_EXP2_MID: f64 = h!("0x1.c610ca86c3899p-44");
const SPLIT_18: f64 = h!("0x1.8p34");
const SPLIT_30: f64 = h!("0x1.8p22");
const LOG_2_HI_12: f64 = h!("0x1.62ep-1");
const LOG_2_LO_12: f64 = h!("0x1.0bfbe8e7bcd5ep-15");
const EXP_ERR_D: f64 = h!("0x1.4p-62");
const EXP2_ERR_D: f64 = h!("0x1.0p-64");
const LOG2_E_DD: DD = dd(h!("0x1.777d0ffda0d24p-56"), h!("0x1.71547652b82fep+0"));
const MIN_NORMAL: u64 = 0x0010_0000_0000_0000;

/// log2(b) in 192-bit fixed point: words w (little-endian), lsb 2^(base_exp - 191).
pub(crate) struct Base192 {
    base_exp: i32,
    w: [u64; 3],
}

const LOG2_E_192: Base192 = Base192 { base_exp: 0, w: [0xeb577aa8dd695a59, 0xbe87fed0691d3e88, 0xb8aa3b295c17f0bb] };
const LOG2_10_192: Base192 = Base192 { base_exp: 1, w: [0xd96c55fe37b3ad4f, 0x492bf6ff4dafdb4c, 0xd49a784bcd1b8afe] };

/// Tiny, overflowing, underflowing, infinite and NaN inputs (the caller has checked x is in one of those ranges).
fn set_exceptional(x: f64) -> f64 {
    let xu = x.to_bits();
    if xu & 0x7fff_ffff_ffff_ffff <= 0x3ca0_0000_0000_0000 {
        return 1.0 + x;
    }
    if x.is_nan() {
        return f64::NAN;
    }
    if xu >> 63 != 0 {
        return 0.0;
    }
    f64::INFINITY
}

/// Ziv's test for 2^hi * (mid + lo) when the result may be subnormal: the "+1 trick" puts the rounding point where a
/// subnormal's is. None when the test fails or the result reaches the smallest normal.
fn ziv_test_denorm(hi: i32, mid: f64, lo: f64, mut err: f64) -> Option<f64> {
    let scale_up = hi + 1022;
    let mid_hi = scale_exp2(mid, scale_up);
    let lo_scaled = if lo != 0.0 { scale_exp2(lo, scale_up) } else { 0.0 };
    let mut extra_factor = 0.0;
    let mut scale_down = -1022;
    if (1.0 - mid_hi) > lo_scaled {
        err += h!("0x1.0p-52");
        extra_factor = 1.0;
        scale_down = -1023;
    }
    let err_scaled = scale_exp2(err, scale_up);
    let lo_u = lo_scaled + err_scaled;
    let lo_l = lo_scaled - err_scaled;
    let upper = extra_factor + (mid_hi + lo_u);
    let lower = extra_factor + (mid_hi + lo_l);
    if upper == lower {
        let res = scale_exp2(upper, scale_down);
        if res.to_bits() == MIN_NORMAL {
            return None;
        }
        return Some(res);
    }
    None
}

/// 2^(idx/16 + u) in [1, 2), lsb 2^-127, for u in [0, 2^-4) with lsb 2^-128.
fn exp2_eval_frac128(idx: usize, u: u128) -> u128 {
    // Horner on 128-bit fractions: each product keeps its high 128 bits.
    let mut p = EXP2_POLY_128[14];
    for i in (0..14).rev() {
        p = quick_mul_hi(u, p).wrapping_add(EXP2_POLY_128[i]);
    }
    let m = EXP2_MID_FRAC128[idx];
    m.wrapping_add(quick_mul_hi(m, quick_mul_hi(u, p)))
}

/// 2^z in 128 bits for z with its leading bit at bit 126 or 127, 2^-54 < |z| < 2^11, and an optional extra low word
/// (lsb 2^(z.exp - 64)).
pub(crate) fn exp2_df128(z: &F128, lo: u64) -> F128 {
    let shift = z.exp + 132;
    let mut k: i32 = 0;
    let mut frac: u128;
    let (v0, v1) = (z.m as u64, (z.m >> 64) as u64);
    if shift > 0 {
        let shr = (64 - shift) as u32;
        let s = shift as u32;
        k = (v1 >> shr) as i32;
        let f0 = (v0 << s) | (lo >> shr);
        let f1 = (v1 << s) | (v0 >> shr);
        frac = ((f1 as u128) << 64) | f0 as u128;
    } else {
        frac = z.m >> (-shift) as u32;
    }
    if z.neg {
        if frac == 0 {
            k = -k;
        } else {
            frac = !frac;
            k = !k;
        }
    }
    let hi = k >> 4;
    let idx = (k & 0x0f) as usize;
    let u = frac >> 4;
    let mut m_final = exp2_eval_frac128(idx, u);
    if shift <= 0 && z.neg {
        m_final = m_final.wrapping_add(5);
    }
    F128 { neg: false, exp: hi - 127, m: m_final }
}

/// b^x in 128 bits from x's bits and log2(b) in 192 bits (b = 2 when base is None).
fn exp_accurate_128(x: f64, base: Option<&Base192>) -> f64 {
    let xu = x.to_bits();
    let exp_x = ((xu >> 52) & 0x7ff) as i32 - 1023;
    let mant_x = ((xu & ((1u64 << 52) - 1)) | (1u64 << 52)) << 11;
    let neg = xu >> 63 != 0;
    let (z, w0) = match base {
        Some(b) => {
            let m = mant_x as u128;
            let t0 = b.w[0] as u128 * m;
            let t1 = b.w[1] as u128 * m + (t0 >> 64);
            let t2 = b.w[2] as u128 * m + (t1 >> 64);
            let (p1, p2, p3) = (t1 as u64, t2 as u64, (t2 >> 64) as u64);
            (F128 { neg, exp: exp_x + b.base_exp - 126, m: ((p3 as u128) << 64) | p2 as u128 }, p1)
        }
        None => (F128 { neg, exp: exp_x - 127, m: (mant_x as u128) << 64 }, 0),
    };
    exp2_df128(&z, w0).to_f64()
}

fn exp_denorm(x: f64, hi: i32, r_hi: f64, lo_u: f64, err_d: f64, base: Option<&Base192>) -> f64 {
    if base.is_none() && hi as f64 == x {
        return fb(1u64 << (hi + 1074));
    }
    match ziv_test_denorm(hi, r_hi, lo_u - err_d, err_d) {
        Some(res) => res,
        None => exp_accurate_128(x, base),
    }
}

/// b^x = 2^hi * 2^(idx/128) * exp(u) in double-double with Ziv's test, else the denormal or 128-bit path.
fn exp2_eval(x: f64, u: DD, hi: i32, idx: usize, err_d: f64, base: Option<&Base192>) -> f64 {
    let exp2_mid = EXP2_MID[idx];
    let u_sum = u.hi + u.lo;
    let u2 = u_sum * u_sum;
    let p = estrin(u_sum, &EXP_P_COEFFS);
    let m_hi = fb(exp2_mid.hi.to_bits() & 0xffff_ffff_c000_0000);
    let m_lo = (exp2_mid.hi - m_hi) + exp2_mid.lo;
    let prod_hi = m_hi * u.hi;
    let r_hi = m_hi + prod_hi;
    let u2_p = u2 * p;
    let poly_lo = u.lo + u2_p;
    let l0 = exp2_mid.hi * poly_lo;
    let l1 = m_lo * (1.0 + u.hi);
    let r_lo = l0 + l1;
    let lo_u = r_lo + err_d;
    let lo_l = r_lo - err_d;
    let upper = r_hi + lo_u;
    let lower = r_hi + lo_l;
    if upper == lower && hi > -1022 {
        return scale_exp2(upper, hi);
    }
    if hi <= -1022 {
        return exp_denorm(x, hi, r_hi, lo_u, err_d, base);
    }
    exp_accurate_128(x, base)
}

/// k_biased = x * scale + ROUND_BIAS, and from it kd, hi and idx (LLVM's fused rounding trick, two roundings here as
/// in its build without the instruction).
#[inline]
fn round_k(x: f64, scale: f64) -> (f64, i32, usize) {
    let k_biased = madd(x, scale, ROUND_BIAS);
    let kd = fb(k_biased.to_bits() & ROUND_MASK) - ROUND_SHIFT;
    let k_bits = k_biased.to_bits();
    let hi = ((k_bits >> 19) as u32 as i32) >> (13 + EXP_N_BITS);
    let idx = ((k_bits >> 32) as u32 & EXP_MASK) as usize;
    (kd, hi, idx)
}

/// `Math.exp(x)`, correctly rounded.
pub fn exp(x: f64) -> f64 {
    let x_u = x.to_bits();
    let x_abs = x_u & 0x7fff_ffff_ffff_ffff;
    const TINY_BOUND: u64 = 0x3ca0_0000_0000_0000;
    const OVERFLOW_BOUND: u64 = 0x4086_2e42_fefa_39f0;
    const NEG_OVERFLOW_BOUND: u64 = 0xc086_2e42_fefa_39f0;
    const UNDERFLOW_BOUND: u64 = 0xc087_4910_d52d_3052;
    if x_abs.wrapping_sub(TINY_BOUND) >= OVERFLOW_BOUND - TINY_BOUND && (x_u < NEG_OVERFLOW_BOUND || x_u >= UNDERFLOW_BOUND)
    {
        return set_exceptional(x);
    }
    let (kd, hi, idx) = round_k(x, EXP_SCALE * LOG2_E_DD.hi);
    let t1 = madd(kd, MLOG_2_EXP2_HI, x);
    let t2 = kd * MLOG_2_EXP2_MID;
    let u_hi = (t1 + SPLIT_30) - SPLIT_30;
    let t1_lo = t1 - u_hi;
    let u_lo = t1_lo + t2;
    exp2_eval(x, dd(u_lo, u_hi), hi, idx, EXP_ERR_D, Some(&LOG2_E_192))
}

/// 2^x, correctly rounded (pow's x = 2 case).
pub(crate) fn exp2(x: f64) -> f64 {
    let x_u = x.to_bits();
    let x_abs = x_u & 0x7fff_ffff_ffff_ffff;
    const TINY_BOUND: u64 = 0x3c90_0000_0000_0001;
    const OVERFLOW_BOUND: u64 = 0x4090_0000_0000_0000;
    const NEG_OVERFLOW_BOUND: u64 = 0xc090_0000_0000_0000;
    const UNDERFLOW_BOUND: u64 = 0xc090_cc00_0000_0000;
    if x_abs.wrapping_sub(TINY_BOUND) >= OVERFLOW_BOUND - TINY_BOUND && (x_u < NEG_OVERFLOW_BOUND || x_u >= UNDERFLOW_BOUND)
    {
        return set_exceptional(x);
    }
    let (kd, hi, idx) = round_k(x, EXP_SCALE);
    let dx = submul(x, kd, EXP_SCALE_INV);
    let dx_hi = (dx + SPLIT_18) - SPLIT_18;
    let dx_lo = dx - dx_hi;
    let u_hi = dx_hi * LOG_2_HI_12;
    let t0 = dx_lo * LOG_2_HI_12;
    let t1 = dx * LOG_2_LO_12;
    let u_lo = t0 + t1;
    exp2_eval(x, dd(u_lo, u_hi), hi, idx, EXP2_ERR_D, None)
}

/// 10^x, correctly rounded (pow's x = 10 case).
pub(crate) fn exp10(x: f64) -> f64 {
    const LOG2_10_HI: f64 = h!("0x1.a934f0979a371p+1");
    const LOG_10_DD: DD = dd(h!("-0x1.f48ad494ea3e9p-53"), h!("0x1.26bb1bbb55516p+1"));
    const MLOG10_2_EXP2_HI: f64 = h!("-0x1.3441350ap-9");
    const MLOG10_2_EXP2_MID: f64 = h!("0x1.0c0219dc1da99p-46");
    const LOG_10_HI_12: f64 = h!("0x1.26cp+1");
    const EXP10_ERR_D: f64 = h!("0x1.8p-64");
    let log_10_lo_12 = (LOG_10_DD.hi - LOG_10_HI_12) + LOG_10_DD.lo;
    let x_u = x.to_bits();
    let x_abs = x_u & 0x7fff_ffff_ffff_ffff;
    const TINY_BOUND: u64 = 0x3c7b_cb7b_1526_e50f;
    const OVERFLOW_BOUND: u64 = 0x4073_4413_509f_79ff;
    const NEG_OVERFLOW_BOUND: u64 = 0xc073_4413_509f_79ff;
    const UNDERFLOW_BOUND: u64 = 0xc074_39b7_46e3_6b53;
    if x_abs.wrapping_sub(TINY_BOUND) >= OVERFLOW_BOUND - TINY_BOUND && (x_u < NEG_OVERFLOW_BOUND || x_u >= UNDERFLOW_BOUND)
    {
        return set_exceptional(x);
    }
    // 10^k for the integers 1 to 22, exactly.
    if (x_u << 16) == 0 {
        let d = ((x_u >> 48) as u32).wrapping_sub(0x3ff0);
        if d <= 0x46 {
            let scaled = (16 | (d & 0xf)) << (d >> 4);
            if scaled & 0xf == 0 {
                return EXP10_EXACT[((scaled >> 4) - 1) as usize];
            }
        }
    }
    let (kd, hi, idx) = round_k(x, EXP_SCALE * LOG2_10_HI);
    let dx1 = madd(kd, MLOG10_2_EXP2_HI, x);
    let dx2 = kd * MLOG10_2_EXP2_MID;
    let dx_sum = dx1 + dx2;
    let dx_hi = (dx1 + SPLIT_18) - SPLIT_18;
    let dx_lo = (dx1 - dx_hi) + dx2;
    let u_hi = dx_hi * LOG_10_HI_12;
    let u_lo = dx_lo * LOG_10_HI_12 + dx_sum * log_10_lo_12;
    exp2_eval(x, dd(u_lo, u_hi), hi, idx, EXP10_ERR_D, Some(&LOG2_10_192))
}

// The tables, as LLVM prints them.
static EXP2_MID: [DD; 128] = [
    dd(0.0, h!("0x1p0")), dd(h!("0x1.b61299ab8cdb7p-54"), h!("0x1.0163da9fb3335p0")),
    dd(h!("-0x1.19083535b085dp-56"), h!("0x1.02c9a3e778061p0")),
    dd(h!("-0x1.0a31c1977c96ep-54"), h!("0x1.04315e86e7f85p0")),
    dd(h!("0x1.d73e2a475b465p-55"), h!("0x1.059b0d3158574p0")),
    dd(h!("-0x1.c91dfe2b13c27p-55"), h!("0x1.0706b29ddf6dep0")),
    dd(h!("0x1.186be4bb284ffp-57"), h!("0x1.0874518759bc8p0")),
    dd(h!("0x1.1487818316136p-54"), h!("0x1.09e3ecac6f383p0")),
    dd(h!("0x1.8a62e4adc610bp-54"), h!("0x1.0b5586cf9890fp0")),
    dd(h!("0x1.01edc16e24f71p-54"), h!("0x1.0cc922b7247f7p0")),
    dd(h!("0x1.03a1727c57b53p-59"), h!("0x1.0e3ec32d3d1a2p0")),
    dd(h!("-0x1.b9bedc44ebd7bp-57"), h!("0x1.0fb66affed31bp0")),
    dd(h!("-0x1.6c51039449b3ap-54"), h!("0x1.11301d0125b51p0")),
    dd(h!("-0x1.1b514b36ca5c7p-58"), h!("0x1.12abdc06c31ccp0")),
    dd(h!("-0x1.32fbf9af1369ep-54"), h!("0x1.1429aaea92dep0")),
    dd(h!("0x1.2406ab9eeab0ap-55"), h!("0x1.15a98c8a58e51p0")),
    dd(h!("-0x1.19041b9d78a76p-55"), h!("0x1.172b83c7d517bp0")),
    dd(h!("-0x1.11023d1970f6cp-54"), h!("0x1.18af9388c8deap0")),
    dd(h!("0x1.e5b4c7b4968e4p-55"), h!("0x1.1a35beb6fcb75p0")),
    dd(h!("-0x1.95386352ef607p-54"), h!("0x1.1bbe084045cd4p0")),
    dd(h!("0x1.e016e00a2643cp-54"), h!("0x1.1d4873168b9aap0")),
    dd(h!("-0x1.1df98027bb78cp-54"), h!("0x1.1ed5022fcd91dp0")),
    dd(h!("0x1.dc775814a8495p-55"), h!("0x1.2063b88628cd6p0")),
    dd(h!("0x1.2a97e9494a5eep-55"), h!("0x1.21f49917ddc96p0")),
    dd(h!("0x1.9b07eb6c70573p-54"), h!("0x1.2387a6e756238p0")),
    dd(h!("0x1.ac155bef4f4a4p-55"), h!("0x1.251ce4fb2a63fp0")),
    dd(h!("0x1.2bd339940e9d9p-55"), h!("0x1.26b4565e27cddp0")),
    dd(h!("-0x1.a4c3a8c3f0d7ep-54"), h!("0x1.284dfe1f56381p0")),
    dd(h!("0x1.612e8afad1255p-55"), h!("0x1.29e9df51fdee1p0")),
    dd(h!("-0x1.10adcd6381aa4p-59"), h!("0x1.2b87fd0dad99p0")),
    dd(h!("0x1.0024754db41d5p-54"), h!("0x1.2d285a6e4030bp0")),
    dd(h!("0x1.1ca0f45d52383p-56"), h!("0x1.2ecafa93e2f56p0")),
    dd(h!("0x1.6f46ad23182e4p-55"), h!("0x1.306fe0a31b715p0")),
    dd(h!("0x1.a9ce78e18047cp-55"), h!("0x1.32170fc4cd831p0")),
    dd(h!("0x1.32721843659a6p-54"), h!("0x1.33c08b26416ffp0")),
    dd(h!("-0x1.b5cee5c4e4628p-55"), h!("0x1.356c55f929ff1p0")),
    dd(h!("-0x1.63aeabf42eae2p-54"), h!("0x1.371a7373aa9cbp0")),
    dd(h!("-0x1.e958d3c9904bdp-54"), h!("0x1.38cae6d05d866p0")),
    dd(h!("-0x1.5e436d661f5e3p-56"), h!("0x1.3a7db34e59ff7p0")),
    dd(h!("-0x1.efff8375d29c3p-54"), h!("0x1.3c32dc313a8e5p0")),
    dd(h!("0x1.ada0911f09ebcp-55"), h!("0x1.3dea64c123422p0")),
    dd(h!("-0x1.7d023f956f9f3p-54"), h!("0x1.3fa4504ac801cp0")),
    dd(h!("-0x1.ef3691c309278p-58"), h!("0x1.4160a21f72e2ap0")),
    dd(h!("-0x1.1c7dde35f7999p-55"), h!("0x1.431f5d950a897p0")),
    dd(h!("0x1.89b7a04ef80dp-59"), h!("0x1.44e086061892dp0")),
    dd(h!("0x1.c944bd1648a76p-54"), h!("0x1.46a41ed1d0057p0")),
    dd(h!("0x1.3c1a3b69062fp-56"), h!("0x1.486a2b5c13cdp0")),
    dd(h!("0x1.9cb62f3d1be56p-54"), h!("0x1.4a32af0d7d3dep0")),
    dd(h!("0x1.d4397afec42e2p-56"), h!("0x1.4bfdad5362a27p0")),
    dd(h!("0x1.8ecdbbc6a7833p-54"), h!("0x1.4dcb299fddd0dp0")),
    dd(h!("-0x1.4b309d25957e3p-54"), h!("0x1.4f9b2769d2ca7p0")),
    dd(h!("-0x1.f768569bd93efp-55"), h!("0x1.516daa2cf6642p0")),
    dd(h!("-0x1.07abe1db13cadp-55"), h!("0x1.5342b569d4f82p0")),
    dd(h!("-0x1.d689cefede59bp-55"), h!("0x1.551a4ca5d920fp0")),
    dd(h!("0x1.9bb2c011d93adp-54"), h!("0x1.56f4736b527dap0")),
    dd(h!("0x1.295e15b9a1de8p-55"), h!("0x1.58d12d497c7fdp0")),
    dd(h!("0x1.6324c054647adp-54"), h!("0x1.5ab07dd485429p0")),
    dd(h!("0x1.c4b1b816986a2p-60"), h!("0x1.5c9268a5946b7p0")),
    dd(h!("0x1.ba6f93080e65ep-54"), h!("0x1.5e76f15ad2148p0")),
    dd(h!("-0x1.3e2429b56de47p-54"), h!("0x1.605e1b976dc09p0")),
    dd(h!("-0x1.383c17e40b497p-54"), h!("0x1.6247eb03a5585p0")),
    dd(h!("-0x1.c483c759d8933p-55"), h!("0x1.6434634ccc32p0")),
    dd(h!("-0x1.bb60987591c34p-54"), h!("0x1.6623882552225p0")),
    dd(h!("0x1.038ae44f73e65p-57"), h!("0x1.68155d44ca973p0")),
    dd(h!("-0x1.bdd3413b26456p-54"), h!("0x1.6a09e667f3bcdp0")),
    dd(h!("-0x1.2895667ff0b0dp-56"), h!("0x1.6c012750bdabfp0")),
    dd(h!("-0x1.bbe3a683c88abp-57"), h!("0x1.6dfb23c651a2fp0")),
    dd(h!("-0x1.83c0f25860ef6p-55"), h!("0x1.6ff7df9519484p0")),
    dd(h!("-0x1.16e4786887a99p-55"), h!("0x1.71f75e8ec5f74p0")),
    dd(h!("-0x1.0a8d96c65d53cp-54"), h!("0x1.73f9a48a58174p0")),
    dd(h!("-0x1.0245957316dd3p-54"), h!("0x1.75feb564267c9p0")),
    dd(h!("0x1.866b80a02162dp-54"), h!("0x1.780694fde5d3fp0")),
    dd(h!("-0x1.41577ee04992fp-55"), h!("0x1.7a11473eb0187p0")),
    dd(h!("0x1.f124cd1164dd6p-54"), h!("0x1.7c1ed0130c132p0")),
    dd(h!("0x1.05d02ba15797ep-56"), h!("0x1.7e2f336cf4e62p0")),
    dd(h!("-0x1.27c86626d972bp-54"), h!("0x1.80427543e1a12p0")),
    dd(h!("-0x1.d4c1dd41532d8p-54"), h!("0x1.82589994cce13p0")),
    dd(h!("-0x1.8d684a341cdfbp-55"), h!("0x1.8471a4623c7adp0")),
    dd(h!("-0x1.fc6f89bd4f6bap-54"), h!("0x1.868d99b4492edp0")),
    dd(h!("0x1.994c2f37cb53ap-54"), h!("0x1.88ac7d98a6699p0")),
    dd(h!("0x1.6e9f156864b27p-54"), h!("0x1.8ace5422aa0dbp0")),
    dd(h!("-0x1.0d55e32e9e3aap-56"), h!("0x1.8cf3216b5448cp0")),
    dd(h!("0x1.5cc13a2e3976cp-55"), h!("0x1.8f1ae99157736p0")),
    dd(h!("-0x1.dd6792e582524p-54"), h!("0x1.9145b0b91ffc6p0")),
    dd(h!("-0x1.75fc781b57ebcp-57"), h!("0x1.93737b0cdc5e5p0")),
    dd(h!("-0x1.64b7c96a5f039p-56"), h!("0x1.95a44cbc8520fp0")),
    dd(h!("-0x1.d185b7c1b85d1p-54"), h!("0x1.97d829fde4e5p0")),
    dd(h!("-0x1.173bd91cee632p-54"), h!("0x1.9a0f170ca07bap0")),
    dd(h!("0x1.c7c46b071f2bep-56"), h!("0x1.9c49182a3f09p0")),
    dd(h!("0x1.824ca78e64c6ep-56"), h!("0x1.9e86319e32323p0")),
    dd(h!("-0x1.359495d1cd533p-54"), h!("0x1.a0c667b5de565p0")),
    dd(h!("0x1.6305c7ddc36abp-54"), h!("0x1.a309bec4a2d33p0")),
    dd(h!("-0x1.d2f6edb8d41e1p-54"), h!("0x1.a5503b23e255dp0")),
    dd(h!("0x1.bcb7ecac563c7p-54"), h!("0x1.a799e1330b358p0")),
    dd(h!("0x1.0fac90ef7fd31p-54"), h!("0x1.a9e6b5579fdbfp0")),
    dd(h!("-0x1.f9234cae76cdp-55"), h!("0x1.ac36bbfd3f37ap0")),
    dd(h!("0x1.7a1cd345dcc81p-54"), h!("0x1.ae89f995ad3adp0")),
    dd(h!("-0x1.bdef54c80e425p-54"), h!("0x1.b0e07298db666p0")),
    dd(h!("-0x1.2805e3084d708p-57"), h!("0x1.b33a2b84f15fbp0")),
    dd(h!("-0x1.c71dfbbba6de3p-54"), h!("0x1.b59728de5593ap0")),
    dd(h!("-0x1.5584f7e54ac3bp-56"), h!("0x1.b7f76f2fb5e47p0")),
    dd(h!("-0x1.efcd30e54292ep-54"), h!("0x1.ba5b030a1064ap0")),
    dd(h!("0x1.23dd07a2d9e84p-55"), h!("0x1.bcc1e904bc1d2p0")),
    dd(h!("-0x1.efdca3f6b9c73p-54"), h!("0x1.bf2c25bd71e09p0")),
    dd(h!("0x1.11065895048ddp-55"), h!("0x1.c199bdd85529cp0")),
    dd(h!("0x1.b4537e083c60ap-54"), h!("0x1.c40ab5fffd07ap0")),
    dd(h!("0x1.2884dff483cadp-54"), h!("0x1.c67f12e57d14bp0")),
    dd(h!("0x1.1acbc48805c44p-56"), h!("0x1.c8f6d9406e7b5p0")),
    dd(h!("0x1.503cbd1e949dbp-56"), h!("0x1.cb720dcef9069p0")),
    dd(h!("-0x1.dd83b53829d72p-55"), h!("0x1.cdf0b555dc3fap0")),
    dd(h!("-0x1.cbc3743797a9cp-54"), h!("0x1.d072d4a07897cp0")),
    dd(h!("-0x1.d487b719d8578p-54"), h!("0x1.d2f87080d89f2p0")),
    dd(h!("0x1.2ed02d75b3707p-55"), h!("0x1.d5818dcfba487p0")),
    dd(h!("-0x1.11ec18beddfe8p-54"), h!("0x1.d80e316c98398p0")),
    dd(h!("0x1.c2300696db532p-54"), h!("0x1.da9e603db3285p0")),
    dd(h!("0x1.2da5778f018c3p-54"), h!("0x1.dd321f301b46p0")),
    dd(h!("-0x1.1a5cd4f184b5cp-54"), h!("0x1.dfc97337b9b5fp0")),
    dd(h!("-0x1.7b627817a1496p-54"), h!("0x1.e264614f5a129p0")),
    dd(h!("0x1.39e8980a9cc8fp-55"), h!("0x1.e502ee78b3ff6p0")),
    dd(h!("0x1.2d522ca0c8de2p-54"), h!("0x1.e7a51fbc74c83p0")),
    dd(h!("-0x1.e9c23179c2893p-54"), h!("0x1.ea4afa2a490dap0")),
    dd(h!("-0x1.c93f3b411ad8cp-54"), h!("0x1.ecf482d8e67f1p0")),
    dd(h!("0x1.dc7f486a4b6bp-54"), h!("0x1.efa1bee615a27p0")),
    dd(h!("0x1.3a1a5bf0d8e43p-54"), h!("0x1.f252b376bba97p0")),
    dd(h!("0x1.9d3e12dd8a18bp-54"), h!("0x1.f50765b6e454p0")),
    dd(h!("-0x1.dbb12d006350ap-54"), h!("0x1.f7bfdad9cbe14p0")),
    dd(h!("0x1.74853f3a5931ep-55"), h!("0x1.fa7c1819e90d8p0")),
    dd(h!("0x1.2eb74966579e7p-57"), h!("0x1.fd3c22b8f71f1p0")),
];
static EXP_P_COEFFS: [f64; 4] = [
    h!("0x1.ffffffffffdbdp-2"), h!("0x1.555555555543dp-3"), h!("0x1.55555cf16d6eep-5"), h!("0x1.111116782220ap-7"),
];
static EXP2_MID_FRAC128: [u128; 16] = [
    0x8000000000000000_0000000000000000, 0x85aac367cc487b14_c5c95b8c2154c1b2, 0x8b95c1e3ea8bd6e6_fbe4628758a53c90,
    0x91c3d373ab11c336_0fd6d8e0ae5ac9d8, 0x9837f0518db8a96f_46ad23182e42f6f6, 0x9ef5326091a111ad_a0911f09ebb9fdd1,
    0xa5fed6a9b15138ea_1cbd7f621710701b, 0xad583eea42a14ac6_4980a8c8f59a2ec4, 0xb504f333f9de6484_597d89b3754abe9f,
    0xbd08a39f580c36be_a8811fb66d0faf7a, 0xc5672a115506dadd_3e2ad0c964dd9f37, 0xce248c151f8480e3_e235838f95f2c6ed,
    0xd744fccad69d6af4_39a68bb9902d3fde, 0xe0ccdeec2a94e111_065895048dd333ca, 0xeac0c6e7dd24392e_d02d75b3706e54fb,
    0xf5257d152486cc2c_7b9d0c7aed980fc3,
];
static EXP2_POLY_128: [u128; 15] = [
    0xb17217f7d1cf79ab_c9e3b39803f2f6af, 0x3d7f7bff058b1d50_de2d60dd92e6c1ce, 0x0e35846b82505fc5_99d3b15d9958cfa0,
    0x0276556df749cee5_39977c16aee20457, 0x005761ff9e299cc4_41c5fda1c13b8fb1, 0x000a184897c363c3_b7a58759e18c05e7,
    0x0000ffe5fe2c4586_3434f0e418799c8b, 0x0000162c0223a5c8_241c41f55c65febb, 0x000001b5253d395e_77e77364ac415ce2,
    0x0000001e4cf5158b_fe79c174054850e2, 0x00000001e8cac72d_29d719d4d61d89c9, 0x000000001c3bd6b4_d15314bfa6b56886,
    0x0000000001815e5d_d8de7d5b7789dd3a, 0x0000000000132403_491912c310d5531b, 0x000000000000c220_8d1d877caeba1cfc,
];
static EXP10_EXACT: [f64; 22] = [
    h!("0x1.4p+3"), h!("0x1.9p+6"), h!("0x1.f4p+9"), h!("0x1.388p+13"), h!("0x1.86ap+16"), h!("0x1.e848p+19"),
    h!("0x1.312dp+23"), h!("0x1.7d784p+26"), h!("0x1.dcd65p+29"), h!("0x1.2a05f2p+33"), h!("0x1.74876e8p+36"),
    h!("0x1.d1a94a2p+39"), h!("0x1.2309ce54p+43"), h!("0x1.6bcc41e9p+46"), h!("0x1.c6bf52634p+49"),
    h!("0x1.1c37937e08p+53"), h!("0x1.6345785d8ap+56"), h!("0x1.bc16d674ec8p+59"), h!("0x1.158e460913d00p+63"),
    h!("0x1.5af1d78b58c40p+66"), h!("0x1.b1ae4d6e2ef50p+69"), h!("0x1.0f0cf064dd592p+73"),
];
pub(crate) static EXP2_MID1: [TD; 64] = [
    td(0.0, 0.0, h!("0x1p0")),
    td(h!("-0x1.9085b0a3d74d5p-110"), h!("-0x1.19083535b085dp-56"), h!("0x1.02c9a3e778061p0")),
    td(h!("0x1.05ff94f8d257ep-110"), h!("0x1.d73e2a475b465p-55"), h!("0x1.059b0d3158574p0")),
    td(h!("0x1.15820d96b414fp-111"), h!("0x1.186be4bb284ffp-57"), h!("0x1.0874518759bc8p0")),
    td(h!("-0x1.67c9bd6ebf74cp-108"), h!("0x1.8a62e4adc610bp-54"), h!("0x1.0b5586cf9890fp0")),
    td(h!("-0x1.5aa76994e9ddbp-113"), h!("0x1.03a1727c57b53p-59"), h!("0x1.0e3ec32d3d1a2p0")),
    td(h!("0x1.9d58b988f562dp-109"), h!("-0x1.6c51039449b3ap-54"), h!("0x1.11301d0125b51p0")),
    td(h!("-0x1.2fe7bb4c76416p-108"), h!("-0x1.32fbf9af1369ep-54"), h!("0x1.1429aaea92dep0")),
    td(h!("0x1.4f2406aa13ffp-109"), h!("-0x1.19041b9d78a76p-55"), h!("0x1.172b83c7d517bp0")),
    td(h!("0x1.ad36183926ae8p-111"), h!("0x1.e5b4c7b4968e4p-55"), h!("0x1.1a35beb6fcb75p0")),
    td(h!("0x1.ea62d0881b918p-110"), h!("0x1.e016e00a2643cp-54"), h!("0x1.1d4873168b9aap0")),
    td(h!("-0x1.781dbc16f1ea4p-111"), h!("0x1.dc775814a8495p-55"), h!("0x1.2063b88628cd6p0")),
    td(h!("-0x1.4d89f9af532ep-109"), h!("0x1.9b07eb6c70573p-54"), h!("0x1.2387a6e756238p0")),
    td(h!("0x1.277393a461b77p-110"), h!("0x1.2bd339940e9d9p-55"), h!("0x1.26b4565e27cddp0")),
    td(h!("0x1.de5448560469p-111"), h!("0x1.612e8afad1255p-55"), h!("0x1.29e9df51fdee1p0")),
    td(h!("-0x1.ee9d8f8cb9307p-110"), h!("0x1.0024754db41d5p-54"), h!("0x1.2d285a6e4030bp0")),
    td(h!("0x1.7b7b2f09cd0d9p-110"), h!("0x1.6f46ad23182e4p-55"), h!("0x1.306fe0a31b715p0")),
    td(h!("-0x1.406a2ea6cfc6bp-108"), h!("0x1.32721843659a6p-54"), h!("0x1.33c08b26416ffp0")),
    td(h!("0x1.87e3e12516bfap-108"), h!("-0x1.63aeabf42eae2p-54"), h!("0x1.371a7373aa9cbp0")),
    td(h!("0x1.9b0b1ff17c296p-111"), h!("-0x1.5e436d661f5e3p-56"), h!("0x1.3a7db34e59ff7p0")),
    td(h!("-0x1.808ba68fa8fb7p-109"), h!("0x1.ada0911f09ebcp-55"), h!("0x1.3dea64c123422p0")),
    td(h!("-0x1.32b43eafc6518p-114"), h!("-0x1.ef3691c309278p-58"), h!("0x1.4160a21f72e2ap0")),
    td(h!("-0x1.0ac312de3d922p-114"), h!("0x1.89b7a04ef80dp-59"), h!("0x1.44e086061892dp0")),
    td(h!("0x1.e1eebae743acp-111"), h!("0x1.3c1a3b69062fp-56"), h!("0x1.486a2b5c13cdp0")),
    td(h!("0x1.c06c7745c2b39p-113"), h!("0x1.d4397afec42e2p-56"), h!("0x1.4bfdad5362a27p0")),
    td(h!("-0x1.1aa1fd7b685cdp-112"), h!("-0x1.4b309d25957e3p-54"), h!("0x1.4f9b2769d2ca7p0")),
    td(h!("0x1.fa733951f214cp-111"), h!("-0x1.07abe1db13cadp-55"), h!("0x1.5342b569d4f82p0")),
    td(h!("-0x1.ff86852a613ffp-111"), h!("0x1.9bb2c011d93adp-54"), h!("0x1.56f4736b527dap0")),
    td(h!("-0x1.744ee506fdafep-109"), h!("0x1.6324c054647adp-54"), h!("0x1.5ab07dd485429p0")),
    td(h!("-0x1.95f9ab75fa7d6p-108"), h!("0x1.ba6f93080e65ep-54"), h!("0x1.5e76f15ad2148p0")),
    td(h!("0x1.5d8e757cfb991p-111"), h!("-0x1.383c17e40b497p-54"), h!("0x1.6247eb03a5585p0")),
    td(h!("0x1.4a337f4dc0a3bp-108"), h!("-0x1.bb60987591c34p-54"), h!("0x1.6623882552225p0")),
    td(h!("0x1.57d3e3adec175p-108"), h!("-0x1.bdd3413b26456p-54"), h!("0x1.6a09e667f3bcdp0")),
    td(h!("0x1.a59f88abbe778p-115"), h!("-0x1.bbe3a683c88abp-57"), h!("0x1.6dfb23c651a2fp0")),
    td(h!("-0x1.269796953a4c3p-109"), h!("-0x1.16e4786887a99p-55"), h!("0x1.71f75e8ec5f74p0")),
    td(h!("-0x1.8f8e7fa19e5e8p-108"), h!("-0x1.0245957316dd3p-54"), h!("0x1.75feb564267c9p0")),
    td(h!("-0x1.4217a932d10d4p-113"), h!("-0x1.41577ee04992fp-55"), h!("0x1.7a11473eb0187p0")),
    td(h!("0x1.70a1427f8fcdfp-112"), h!("0x1.05d02ba15797ep-56"), h!("0x1.7e2f336cf4e62p0")),
    td(h!("0x1.0f6ad65cbbac1p-112"), h!("-0x1.d4c1dd41532d8p-54"), h!("0x1.82589994cce13p0")),
    td(h!("-0x1.f16f65181d921p-109"), h!("-0x1.fc6f89bd4f6bap-54"), h!("0x1.868d99b4492edp0")),
    td(h!("-0x1.30644a7836333p-110"), h!("0x1.6e9f156864b27p-54"), h!("0x1.8ace5422aa0dbp0")),
    td(h!("0x1.3bf26d2b85163p-114"), h!("0x1.5cc13a2e3976cp-55"), h!("0x1.8f1ae99157736p0")),
    td(h!("0x1.697e257ac0db2p-111"), h!("-0x1.75fc781b57ebcp-57"), h!("0x1.93737b0cdc5e5p0")),
    td(h!("0x1.7edb9d7144b6fp-108"), h!("-0x1.d185b7c1b85d1p-54"), h!("0x1.97d829fde4e5p0")),
    td(h!("0x1.6376b7943085cp-110"), h!("0x1.c7c46b071f2bep-56"), h!("0x1.9c49182a3f09p0")),
    td(h!("0x1.354084551b4fbp-109"), h!("-0x1.359495d1cd533p-54"), h!("0x1.a0c667b5de565p0")),
    td(h!("-0x1.bfd7adfd63f48p-111"), h!("-0x1.d2f6edb8d41e1p-54"), h!("0x1.a5503b23e255dp0")),
    td(h!("0x1.8b16ae39e8cb9p-109"), h!("0x1.0fac90ef7fd31p-54"), h!("0x1.a9e6b5579fdbfp0")),
    td(h!("0x1.a7fbc3ae675eap-108"), h!("0x1.7a1cd345dcc81p-54"), h!("0x1.ae89f995ad3adp0")),
    td(h!("0x1.2babc0edda4d9p-111"), h!("-0x1.2805e3084d708p-57"), h!("0x1.b33a2b84f15fbp0")),
    td(h!("0x1.aa64481e1ab72p-111"), h!("-0x1.5584f7e54ac3bp-56"), h!("0x1.b7f76f2fb5e47p0")),
    td(h!("0x1.9a164050e1258p-109"), h!("0x1.23dd07a2d9e84p-55"), h!("0x1.bcc1e904bc1d2p0")),
    td(h!("0x1.99e51125928dap-110"), h!("0x1.11065895048ddp-55"), h!("0x1.c199bdd85529cp0")),
    td(h!("-0x1.fc44c329d5cb2p-109"), h!("0x1.2884dff483cadp-54"), h!("0x1.c67f12e57d14bp0")),
    td(h!("0x1.d8765566b032ep-110"), h!("0x1.503cbd1e949dbp-56"), h!("0x1.cb720dcef9069p0")),
    td(h!("-0x1.e7044039da0f6p-108"), h!("-0x1.cbc3743797a9cp-54"), h!("0x1.d072d4a07897cp0")),
    td(h!("-0x1.ab053b05531fcp-111"), h!("0x1.2ed02d75b3707p-55"), h!("0x1.d5818dcfba487p0")),
    td(h!("0x1.7f6246f0ec615p-108"), h!("0x1.c2300696db532p-54"), h!("0x1.da9e603db3285p0")),
    td(h!("0x1.b7225a944efd6p-108"), h!("-0x1.1a5cd4f184b5cp-54"), h!("0x1.dfc97337b9b5fp0")),
    td(h!("0x1.1e92cb3c2d278p-109"), h!("0x1.39e8980a9cc8fp-55"), h!("0x1.e502ee78b3ff6p0")),
    td(h!("-0x1.fc0f242bbf3dep-109"), h!("-0x1.e9c23179c2893p-54"), h!("0x1.ea4afa2a490dap0")),
    td(h!("0x1.f6dd5d229ff69p-108"), h!("0x1.dc7f486a4b6bp-54"), h!("0x1.efa1bee615a27p0")),
    td(h!("-0x1.4019bffc80ef3p-110"), h!("0x1.9d3e12dd8a18bp-54"), h!("0x1.f50765b6e454p0")),
    td(h!("0x1.dc060c36f7651p-112"), h!("0x1.74853f3a5931ep-55"), h!("0x1.fa7c1819e90d8p0")),
];
