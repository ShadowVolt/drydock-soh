// SPDX-License-Identifier: MIT AND Apache-2.0 WITH LLVM-exception
//! `Math.pow` and `**`, correctly rounded, with ECMAScript's special cases.
//!
//! Ported from LLVM libc (Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions; see
//! https://llvm.org/LICENSE.txt and LICENSE.LLVM.txt beside this file), at llvm-project fe26c128:
//! src/__support/math/pow.h, pow_utils.h, pow_accurate_128.h and pow_accurate_256.h, and the fixed-point types of
//! src/__support/frac64.h, frac128.h and frac256.h, the paths for a target without a fused multiply-add.
//! x^y = 2^(y log2 x): log2 x in double-double with a table, 2^z by a 64-entry table and a polynomial, Ziv's test;
//! then a 128-bit pass, a check against exact results and midpoints (Lauter and Lefevre's bound), and a 256-bit pass.
//!
//! ECMAScript differs from C in three places (Number::exponentiate): y = NaN gives NaN even for x = 1, x = +-1 with
//! y = +-Infinity gives NaN, and y = +-0 gives 1 even for x = NaN. Those come first; the rest is C's pow.

use super::exp::{exp10, exp2, exp2_df128, EXP2_MID1};
use super::fp::*;
use super::log::{CD, RD};

const MIN_NORMAL: u64 = 0x0010_0000_0000_0000;
const INF: u64 = 0x7ff0_0000_0000_0000;
const Y_UPPER_BOUND: u64 = 0x43d7_4910_d52d_3052;
const Y_LOWER_BOUND: u64 = 0x3bee_829f_39ae_f509;
const RD_SMALL_K: [u8; 17] = [64, 60, 57, 54, 51, 49, 46, 44, 43, 41, 39, 38, 37, 35, 34, 33, 32];

#[inline]
fn signed_inf(neg: bool) -> f64 {
    if neg { f64::NEG_INFINITY } else { f64::INFINITY }
}

#[inline]
fn signed_zero(neg: bool) -> f64 {
    if neg { -0.0 } else { 0.0 }
}

fn is_integer(y: f64) -> bool {
    y.is_finite() && y.trunc() == y
}

fn is_odd_integer(y: f64) -> bool {
    is_integer(y) && (y.abs() < h!("0x1p53")) && (y % 2.0).abs() == 1.0
}

// 256-bit fixed-point fractions as four little-endian words (LLVM's Frac256: wrapping sums, products keep the high
// half by quick_mul_hi).

fn add4(a: &[u64; 4], b: &[u64; 4]) -> [u64; 4] {
    let mut r = [0u64; 4];
    let mut c = 0u64;
    for i in 0..4 {
        let (s1, c1) = a[i].overflowing_add(b[i]);
        let (s2, c2) = s1.overflowing_add(c);
        r[i] = s2;
        c = (c1 | c2) as u64;
    }
    r
}

fn sub4(a: &[u64; 4], b: &[u64; 4]) -> [u64; 4] {
    let mut r = [0u64; 4];
    let mut bw = 0u64;
    for i in 0..4 {
        let (d1, b1) = a[i].overflowing_sub(b[i]);
        let (d2, b2) = d1.overflowing_sub(bw);
        r[i] = d2;
        bw = (b1 | b2) as u64;
    }
    r
}

/// LLVM's multiword quick_mul_hi for four words: the high 256 bits of the product, the columns below word 3 left out.
fn qmh4(a: &[u64; 4], b: &[u64; 4]) -> [u64; 4] {
    let mut acc: u128 = 0;
    let mut carry: u64 = 0;
    for i in 0..4 {
        let (s, c) = acc.overflowing_add(a[i] as u128 * b[3 - i] as u128);
        acc = s;
        carry += c as u64;
    }
    let mut dst = [0u64; 4];
    for i in 4..7 {
        acc = (acc >> 64) | ((carry as u128) << 64);
        carry = 0;
        for j in (i - 3)..4 {
            let (s, c) = acc.overflowing_add(a[j] as u128 * b[i - j] as u128);
            acc = s;
            carry += c as u64;
        }
        dst[i - 4] = acc as u64;
    }
    dst[3] = (acc >> 64) as u64;
    dst
}

fn shl4(a: &[u64; 4], s: u32) -> [u64; 4] {
    let mut r = [0u64; 4];
    let (w, b) = ((s / 64) as usize, s % 64);
    for i in (w..4).rev() {
        r[i] = a[i - w] << b;
        if b != 0 && i > w {
            r[i] |= a[i - w - 1] >> (64 - b);
        }
    }
    r
}

fn shr4(a: &[u64; 4], s: u32) -> [u64; 4] {
    let mut r = [0u64; 4];
    let (w, b) = ((s / 64) as usize, s % 64);
    for i in 0..(4 - w) {
        r[i] = a[i + w] >> b;
        if b != 0 && i + w + 1 < 4 {
            r[i] |= a[i + w + 1] << (64 - b);
        }
    }
    r
}

#[inline]
fn hi128(a: &[u64; 4]) -> u128 {
    ((a[3] as u128) << 64) | a[2] as u128
}

#[inline]
fn mulhi64(a: u64, b: u64) -> u64 {
    ((a as u128 * b as u128) >> 64) as u64
}

/// a *= b in place (multiword), returning the word carried out of the top.
fn mul_uint64(a: &mut [u64], b: u64) -> u64 {
    let mut carry = 0u64;
    for w in a.iter_mut() {
        let prod = *w as u128 * b as u128;
        let (s, c) = (prod as u64).overflowing_add(carry);
        *w = s;
        carry = ((prod >> 64) as u64).wrapping_add(c as u64);
    }
    carry
}

/// A DyadicFloat<256>: (-1)^neg * m * 2^exp, m as four little-endian words.
#[derive(Clone, Copy)]
struct D256 {
    neg: bool,
    exp: i32,
    m: [u64; 4],
}

fn df_norm_1bit_128(neg: bool, exp: i32, m: u128) -> F128 {
    if m >> 127 != 0 {
        F128 { neg, exp, m }
    } else {
        F128 { neg, exp: exp - 1, m: m.wrapping_add(m) }
    }
}

fn df_norm_1bit_256(neg: bool, exp: i32, m: [u64; 4]) -> D256 {
    if m[3] >> 63 != 0 {
        D256 { neg, exp, m }
    } else {
        D256 { neg, exp: exp - 1, m: add4(&m, &m) }
    }
}

fn df_from_int_128(x: i32) -> F128 {
    if x == 0 {
        return F128 { neg: false, exp: 0, m: 0 };
    }
    let m = (x as i64).unsigned_abs() as u32;
    let lz = m.leading_zeros() as i32;
    F128 { neg: x < 0, exp: 31 - lz - 127, m: (((m as u64) << (lz + 32)) as u128) << 64 }
}

fn df_from_int_256(x: i32) -> D256 {
    if x == 0 {
        return D256 { neg: false, exp: 0, m: [0; 4] };
    }
    let m = (x as i64).unsigned_abs() as u32;
    let lz = m.leading_zeros() as i32;
    D256 { neg: x < 0, exp: 31 - lz - 255, m: [0, 0, 0, (m as u64) << (lz + 32)] }
}

fn combine_log2_df_128(x_e: i32, log2_m: u128) -> F128 {
    let mut neg = false;
    let mut m = x_e as u32;
    let mut frac = log2_m;
    if x_e < 0 {
        neg = true;
        m = (-x_e - 1) as u32;
        frac = (1u128 << 127).wrapping_sub(log2_m);
    }
    if m == 0 {
        let lz = ((frac >> 64) as u64).leading_zeros();
        return F128 { neg, exp: -127 - lz as i32, m: frac << lz };
    }
    let bw = 32 - m.leading_zeros() as i32;
    let exp = -128 + bw;
    if bw == 1 {
        return F128 { neg, exp, m: frac | (1u128 << 127) };
    }
    let shr = (bw - 1) as u32;
    F128 { neg, exp, m: (frac >> shr) | ((m as u128) << (128 - bw)) }
}

fn combine_log2_df_256(x_e: i32, log2_m: [u64; 4]) -> D256 {
    let mut neg = false;
    let mut m = x_e as u32;
    let mut frac = log2_m;
    if x_e < 0 {
        neg = true;
        m = (-x_e - 1) as u32;
        frac = sub4(&[0, 0, 0, 1u64 << 63], &log2_m);
    }
    if m == 0 {
        let lz = frac[3].leading_zeros();
        return D256 { neg, exp: -255 - lz as i32, m: shl4(&frac, lz) };
    }
    let bw = 32 - m.leading_zeros() as i32;
    let exp = -256 + bw;
    if bw == 1 {
        let mut r = frac;
        r[3] |= 1u64 << 63;
        return D256 { neg, exp, m: r };
    }
    let mut r = shr4(&frac, (bw - 1) as u32);
    r[3] |= (m as u64) << (64 - bw);
    D256 { neg, exp, m: r }
}

/// m_x = 1 + x_mant 2^-52 reduced exactly by r1 = RD_SMALL_K[idx1] 2^-6 and r2 = (128 - k2) 2^-7: dx = r1 r2 m_x - 1
/// as an integer with lsb 2^-65.
fn log2_range_reduce(x_mant: u64) -> (i64, usize, i32) {
    let mant_x = x_mant | (1u64 << 52);
    let idx1 = ((x_mant + (1u64 << 47)) >> 48) as usize;
    let d1 = (mant_x.wrapping_mul(RD_SMALL_K[idx1] as u64) as i64) - (1i64 << 58);
    let k2 = ((d1 + (1i64 << 50)) >> 51) as i32;
    let dx = ((d1 as u64).wrapping_shl(7).wrapping_sub((k2 as i64 as u64).wrapping_shl(58)) as i64).wrapping_sub(d1.wrapping_mul(k2 as i64));
    (dx, idx1, k2)
}

/// log2(x) in 128 bits for x = 2^x_e (1 + x_mant 2^-52).
fn log2_f128(x_e: i32, x_mant: u64) -> F128 {
    if x_mant == 0 {
        return df_from_int_128(x_e);
    }
    let (dx_int, idx1, k2) = log2_range_reduce(x_mant);
    let dx_is_neg = dx_int < 0;
    let abs_dx = dx_int.unsigned_abs();
    let y64 = abs_dx >> 1;
    let y: u128 = (((abs_dx >> 1) as u128) << 64) | (abs_dx << 63) as u128;
    let mut p64 = (LOG2_POLY_128[7] >> 64) as u64;
    for k in (0..=6).rev() {
        let py = mulhi64(p64, y64);
        let c = (LOG2_POLY_128[k] >> 64) as u64;
        p64 = if dx_is_neg { c.wrapping_add(py) } else { c.wrapping_sub(py) };
    }
    let mut p: u128 = (p64 as u128) << 64;
    for k in (0..=7).rev() {
        let py = quick_mul_hi(p, y);
        let c = hi128(&LOG2_POLY_256[k]);
        p = if dx_is_neg { c.wrapping_add(py) } else { c.wrapping_sub(py) };
    }
    let lz = abs_dx.leading_zeros();
    let norm_dx = abs_dx << lz;
    let norm_log2_1p = quick_mul_hi((norm_dx as u128) << 64, p);
    if (x_e == 0 && idx1 == 0 && k2 == 0) || (x_e == -1 && idx1 == 16 && k2 == 0) {
        return df_norm_1bit_128(dx_is_neg, -128 - lz as i32, norm_log2_1p);
    }
    let log2_1p = norm_log2_1p >> (lz + 1);
    let log2_rd = hi128(&LOG2_R1_FRAC256[idx1]).wrapping_add(hi128(&LOG2_R2_FRAC256[(k2 + 4) as usize]));
    let log2_m = if dx_is_neg { log2_rd.wrapping_sub(log2_1p) } else { log2_rd.wrapping_add(log2_1p) };
    combine_log2_df_128(x_e, log2_m)
}

/// log2(x) in 256 bits.
fn log2_f256(x_e: i32, x_mant: u64) -> D256 {
    if x_mant == 0 {
        return df_from_int_256(x_e);
    }
    let (dx_int, idx1, k2) = log2_range_reduce(x_mant);
    let dx_is_neg = dx_int < 0;
    let abs_dx = dx_int.unsigned_abs();
    let y64 = abs_dx >> 1;
    let y128: u128 = (((abs_dx >> 1) as u128) << 64) | (abs_dx << 63) as u128;
    let y: [u64; 4] = [0, 0, abs_dx << 63, abs_dx >> 1];
    let mut p64 = LOG2_POLY_64[11];
    for k in (0..=10).rev() {
        let py = mulhi64(p64, y64);
        p64 = if dx_is_neg { LOG2_POLY_64[k].wrapping_add(py) } else { LOG2_POLY_64[k].wrapping_sub(py) };
    }
    let mut p128: u128 = (p64 as u128) << 64;
    for k in (0..=8).rev() {
        let py = quick_mul_hi(p128, y128);
        p128 = if dx_is_neg { LOG2_POLY_128[k].wrapping_add(py) } else { LOG2_POLY_128[k].wrapping_sub(py) };
    }
    let mut p: [u64; 4] = [0, 0, p128 as u64, (p128 >> 64) as u64];
    for k in (0..=7).rev() {
        let py = qmh4(&p, &y);
        p = if dx_is_neg { add4(&LOG2_POLY_256[k], &py) } else { sub4(&LOG2_POLY_256[k], &py) };
    }
    let lz = abs_dx.leading_zeros();
    let norm_dx = abs_dx << lz;
    let norm_log2_1p = qmh4(&[0, 0, 0, norm_dx], &p);
    if (x_e == 0 && idx1 == 0 && k2 == 0) || (x_e == -1 && idx1 == 16 && k2 == 0) {
        return df_norm_1bit_256(dx_is_neg, -256 - lz as i32, norm_log2_1p);
    }
    let log2_1p = shr4(&norm_log2_1p, lz + 1);
    let log2_rd = add4(&LOG2_R1_FRAC256[idx1], &LOG2_R2_FRAC256[(k2 + 4) as usize]);
    let log2_m = if dx_is_neg { sub4(&log2_rd, &log2_1p) } else { add4(&log2_rd, &log2_1p) };
    combine_log2_df_256(x_e, log2_m)
}

/// 2^z in 256 bits for 2^-54 <= |z| < 1076.
fn exp2_f256(z: &D256) -> D256 {
    let e = z.exp + 255;
    let mut int_z: i32 = 0;
    let m = &z.m;
    let frac_z: [u64; 4];
    if e > 0 {
        let (eu, shr) = (e as u32, (64 - e) as u32);
        int_z = (m[3] >> (shr - 1)) as i32;
        frac_z = [
            m[0] << eu,
            (m[1] << eu) | (m[0] >> shr),
            (m[2] << eu) | (m[1] >> shr),
            ((m[3] << eu) | (m[2] >> shr)) & 0x7fff_ffff_ffff_ffff,
        ];
    } else if e == 0 {
        int_z = 1;
        frac_z = [m[0], m[1], m[2], m[3] & 0x7fff_ffff_ffff_ffff];
    } else {
        let shr = (-e) as u32;
        let shl = 64 - shr;
        frac_z = [(m[0] >> shr) | (m[1] << shl), (m[1] >> shr) | (m[2] << shl), (m[2] >> shr) | (m[3] << shl), m[3] >> shr];
    }
    let mut hi = -int_z;
    let mut f = frac_z;
    if !z.neg {
        if frac_z == [0; 4] {
            hi = int_z;
        } else {
            hi = int_z + 1;
            f = sub4(&[0, 0, 0, 1u64 << 63], &frac_z);
        }
    }
    let q = f[3] >> 47;
    let p2 = 15512 + ((q * 4561) >> 16);
    let p1 = 45462 + ((q * p2) >> 16);
    let idx1 = ((q * p1 + (1u64 << 27)) >> 28) as usize;
    let rem_hi = f[3].wrapping_sub(LOG2_R1_FRAC256[idx1][3]) as i64;
    let k2 = (((rem_hi >> 32) * 5814539 + (1i64 << 46)) >> 47).clamp(-4, 4) as i32;
    let log2_rd = add4(&LOG2_R1_FRAC256[idx1], &LOG2_R2_FRAC256[(k2 + 4) as usize]);
    let u_signed = sub4(&log2_rd, &f);
    let u_is_neg = (u_signed[3] >> 63) != 0;
    let abs_u = if u_is_neg { sub4(&[0; 4], &u_signed) } else { u_signed };
    let u = shl4(&abs_u, 1);
    let u128v = hi128(&u);
    let mut p128 = EXP2_POLY_128[9];
    for i in (0..=8).rev() {
        let pu = quick_mul_hi(p128, u128v);
        p128 = if u_is_neg { EXP2_POLY_128[i].wrapping_sub(pu) } else { EXP2_POLY_128[i].wrapping_add(pu) };
    }
    let mut p: [u64; 4] = [0, 0, p128 as u64, (p128 >> 64) as u64];
    for i in (0..=9).rev() {
        let pu = qmh4(&p, &u);
        p = if u_is_neg { sub4(&EXP2_POLY_256[i], &pu) } else { add4(&EXP2_POLY_256[i], &pu) };
    }
    let t = qmh4(&u, &p);
    let m_int = RD_SMALL_K[idx1] as u64 * (128 - k2) as u64;
    let m_256: [u64; 4] = [0, 0, 0, m_int << 50];
    let mt = qmh4(&m_256, &t);
    let m_final = if u_is_neg { sub4(&m_256, &mt) } else { add4(&m_256, &mt) };
    df_norm_1bit_256(false, hi - 255, m_final)
}

/// pow in 256 bits, folded with a sticky bit into 128 bits for the final rounding.
fn pow_accurate_256(y_neg: bool, exp_y: i32, mant_y: u64, is_neg: bool, x_e: i32, x_mant: u64) -> F128 {
    let mut log2_x = log2_f256(x_e, x_mant);
    let z_hi = mul_uint64(&mut log2_x.m, mant_y);
    let lm = log2_x.m;
    let neg = y_neg != log2_x.neg;
    let z = if z_hi >> 63 != 0 {
        D256 { neg, exp: log2_x.exp + exp_y + 1, m: [lm[1], lm[2], lm[3], z_hi] }
    } else {
        D256 {
            neg,
            exp: log2_x.exp + exp_y,
            m: [(lm[1] << 1) | (lm[0] >> 63), (lm[2] << 1) | (lm[1] >> 63), (lm[3] << 1) | (lm[2] >> 63), (z_hi << 1) | (lm[3] >> 63)],
        }
    };
    let r = exp2_f256(&z);
    let sticky = ((r.m[0] | r.m[1]) != 0) as u64;
    F128 { neg: is_neg, exp: r.exp + 128, m: ((r.m[3] as u128) << 64) | (r.m[2] | sticky) as u128 }
}

/// Whether |x|^y is a 54-bit dyadic number (a double or a midpoint), and which: exact_m * 2^exact_exp.
fn is_exact_rounding_boundary(x_e: i32, x_mant: u64, y: f64) -> Option<(u64, i32)> {
    if x_mant == 0 {
        let ey = x_e as f64 * y;
        if is_integer(ey) {
            return Some((1, ey as i32));
        }
        return None;
    }
    if !(h!("0x1.0p-5")..=35.0).contains(&y) {
        return None;
    }
    let yu = y.to_bits();
    let y_mant = (yu & ((1u64 << 52) - 1)) | (1u64 << 52);
    let tz_y = y_mant.trailing_zeros() as i32;
    let n = y_mant >> tz_y;
    let f = ((yu >> 52) & 0x7ff) as i32 - 1023 - 52 + tz_y;
    if n > 35 || f < -5 {
        return None;
    }
    let full_x_mant = x_mant | (1u64 << 52);
    let tz_x = full_x_mant.trailing_zeros() as i32;
    let mut cur = full_x_mant >> tz_x;
    let e = x_e - 52 + tz_x;
    let exp_int: i32;
    let cand_exp: i32;
    if f < 0 {
        let shift = -f;
        if (e as u32) & ((1u32 << shift) - 1) != 0 {
            return None;
        }
        for _ in 0..shift {
            let s = (cur as f64).sqrt() as u64;
            if s.wrapping_mul(s) != cur {
                return None;
            }
            cur = s;
        }
        exp_int = n as i32;
        cand_exp = (e >> shift) * exp_int;
    } else {
        exp_int = (n as i32) << f;
        cand_exp = e * exp_int;
    }
    if (63 - cur.leading_zeros() as i32) * exp_int >= 54 {
        return None;
    }
    let mut res: u64 = 1;
    for _ in 0..exp_int {
        res = res.wrapping_mul(cur);
        if res > (1u64 << 54) {
            return None;
        }
    }
    Some((res, cand_exp))
}

/// pow in 128 bits (with the exact-boundary check and the 256-bit fallback).
fn pow_accurate(y: f64, is_neg: bool, x_e: i32, x_mant: u64) -> f64 {
    if x_e == 0 && x_mant == 0 {
        return if is_neg { -1.0 } else { 1.0 };
    }
    let yu = y.to_bits();
    let exp_y = ((yu >> 52) & 0x7ff) as i32 - 1023;
    let mant_y = ((yu & ((1u64 << 52) - 1)) | (1u64 << 52)) << 11;
    let y_neg = yu >> 63 != 0;
    let log2_x = log2_f128(x_e, x_mant);
    let mut words = [log2_x.m as u64, (log2_x.m >> 64) as u64];
    let z_hi = mul_uint64(&mut words, mant_y);
    let z_lo = words[0];
    let z = F128 { neg: y_neg != log2_x.neg, exp: log2_x.exp + exp_y + 1, m: ((z_hi as u128) << 64) | words[1] as u128 };
    let msb = (z_hi >> 63) as i32;
    let z_exp = z.exp + 126 + msb;
    if z_exp >= 10 {
        let int_z = if z_exp > 10 { 2048 } else { z_hi >> (52 + msb) };
        if !z.neg && int_z >= 1025 {
            return signed_inf(is_neg);
        }
        if z.neg && int_z >= 1076 {
            return signed_zero(is_neg);
        }
    }
    if z_exp <= -55 {
        let r = if z.neg {
            F128 { neg: is_neg, exp: -128, m: u128::MAX }
        } else {
            F128 { neg: is_neg, exp: -127, m: (1u128 << 127) | 1 }
        };
        return r.to_f64();
    }
    let mut r = exp2_df128(&z, z_lo);
    r.neg = is_neg;
    let unbiased_exp = r.exp + 127;
    if unbiased_exp >= 1024 {
        return signed_inf(is_neg);
    }
    let mut is_boundary_candidate = true;
    if unbiased_exp >= -1022 {
        let (v0, v1) = (r.m as u64, (r.m >> 64) as u64);
        let frac_hi = (v1 << 54) | (v0 >> 10);
        let shift_e = if exp_y > 4 { exp_y - 4 } else { 0 };
        let eps10 = 8u64 + (1u64 << shift_e);
        is_boundary_candidate = frac_hi.wrapping_add(eps10) < (eps10 << 1);
    }
    if is_boundary_candidate {
        if let Some((exact_m, exact_exp)) = is_exact_rounding_boundary(x_e, x_mant, y) {
            let l = 64 - exact_m.leading_zeros() as i32;
            r.exp = exact_exp + l - 128;
            r.m = ((exact_m << (64 - l)) as u128) << 64;
        } else {
            r = pow_accurate_256(y_neg, exp_y, mant_y, is_neg, x_e, x_mant);
        }
    }
    if r.exp + 127 >= 1024 {
        return signed_inf(is_neg);
    }
    let res = r.to_f64();
    if res.is_infinite() {
        return signed_inf(is_neg);
    }
    res
}

/// Ziv's test for 2^hi * (mid + lo) when the result may be subnormal, by the "+-1 trick".
fn ziv_test_denorm(hi: i32, mid: f64, lo: f64, mut err: f64, is_neg: bool) -> Option<f64> {
    let exp_scale = fb(((hi + 2045) as u64) << 52);
    let mid_hi = mid * exp_scale;
    let lo_scaled = lo * exp_scale;
    let mut extra_factor = 0.0;
    let mut scale_down: u64 = 0x3fe0_0000_0000_0000;
    if is_neg {
        if (-1.0 - mid_hi) < lo_scaled {
            extra_factor = -1.0;
            scale_down = 0x3ff0_0000_0000_0000;
            err += h!("0x1.0p-52");
        }
    } else if (1.0 - mid_hi) > lo_scaled {
        extra_factor = 1.0;
        scale_down = 0x3ff0_0000_0000_0000;
        err += h!("0x1.0p-52");
    }
    let err_scaled = err * exp_scale;
    let lo_u = lo_scaled + err_scaled;
    let lo_l = lo_scaled - err_scaled;
    let upper = extra_factor + (mid_hi + lo_u);
    let lower = extra_factor + (mid_hi + lo_l);
    if upper == lower {
        let res = fb(upper.to_bits().wrapping_sub(scale_down));
        if res.to_bits() & 0x7fff_ffff_ffff_ffff == MIN_NORMAL {
            return None;
        }
        return Some(res);
    }
    None
}

/// C's special inputs: x = 0, +-1, 2^k, 10, +-Infinity; y = 0, +-1, 2, 0.5.
fn check_special_inputs(x: f64, y: f64) -> Option<f64> {
    let (x_u, y_u) = (x.to_bits(), y.to_bits());
    let x_neg = x_u >> 63 != 0;
    let y_neg = y_u >> 63 != 0;
    let y_a = y_u & 0x7fff_ffff_ffff_ffff;
    let x_abs = x.abs();
    if x == 1.0 || y == 0.0 {
        return Some(1.0);
    }
    if x == 0.0 {
        if y.is_nan() {
            return Some(f64::NAN);
        }
        if y.is_infinite() {
            return Some(if y_neg { f64::INFINITY } else { 0.0 });
        }
        let out_is_neg = x_neg && is_odd_integer(y);
        if y_neg {
            return Some(signed_inf(out_is_neg));
        }
        return Some(signed_zero(out_is_neg));
    }
    if y == 1.0 {
        return Some(if x.is_nan() { f64::NAN } else { x });
    }
    if y == 2.0 {
        return Some(if x.is_nan() { f64::NAN } else { x * x });
    }
    if y == 0.5 && !x_neg {
        return Some(if x.is_nan() { f64::NAN } else { x.sqrt() });
    }
    if x == 2.0 {
        return Some(exp2(y));
    }
    if x == 10.0 {
        return Some(exp10(y));
    }
    let x_normal = x_abs >= fb(MIN_NORMAL) && x_abs < fb(INF);
    if !x_neg && x_normal && (x_u & ((1u64 << 52) - 1)) == 0 && y_a > Y_LOWER_BOUND && y_a < Y_UPPER_BOUND {
        let e_x = ((x_u >> 52) & 0x7ff) as i32 - 1023;
        let abs_e = e_x.unsigned_abs();
        if abs_e.is_power_of_two() {
            let hi = e_x as f64 * y;
            if hi >= 1024.0 {
                return Some(f64::INFINITY);
            }
            if hi < -1075.0 {
                return Some(0.0);
            }
            if hi >= -1022.0 {
                return Some(exp2(hi));
            }
        }
    }
    None
}

/// Extreme ranges, infinities, NaNs and negative bases; Some(result) when settled, else the updated state.
fn check_exceptional_cases(x: &mut f64, y: &mut f64, e_x: &mut f64, x_mant: &mut u64, is_neg: &mut bool, sign_d: &mut f64) -> Option<f64> {
    let (x_u, y_u) = (x.to_bits(), y.to_bits());
    let x_neg = x_u >> 63 != 0;
    let y_neg = y_u >> 63 != 0;
    let y_mant = y_u & ((1u64 << 52) - 1);
    let x_a = x_u & 0x7fff_ffff_ffff_ffff;
    let y_a = y_u & 0x7fff_ffff_ffff_ffff;
    let one = 1.0f64.to_bits();
    if y_a > Y_UPPER_BOUND {
        if y_a >= INF {
            if y_mant != 0 {
                return Some(f64::NAN);
            }
            if x.is_nan() {
                return Some(f64::NAN);
            }
            if x_a == one {
                return Some(1.0);
            }
            return Some(if (x_a < one) == y_neg { f64::INFINITY } else { 0.0 });
        }
        *y = if y_neg { h!("-0x1.0p100") } else { h!("0x1.0p100") };
    }
    if x_a > INF {
        return Some(f64::NAN);
    }
    if x_neg {
        if is_integer(*y) {
            *x = -*x;
            if is_odd_integer(*y) {
                *is_neg = true;
                *sign_d = -1.0;
            }
        } else if *x != 0.0 && x_a < INF {
            return Some(f64::NAN);
        }
    }
    if x_a == INF {
        if y_neg {
            return Some(signed_zero(*is_neg));
        }
        return Some(signed_inf(*is_neg));
    }
    if y_a <= Y_LOWER_BOUND {
        // 1 + -+2^-100: rounds to 1 under round-to-nearest.
        let eps = if (x_a < one) == !y_neg { h!("-0x1.0p-100") } else { h!("0x1.0p-100") };
        return Some(1.0 + eps);
    }
    if x_a < MIN_NORMAL {
        let x_norm = (*x * h!("0x1.0p64")).to_bits();
        *e_x = (((x_norm >> 52) & 0x7ff) as i32 - 1023) as f64 - 64.0;
        *x_mant = x_norm & ((1u64 << 52) - 1);
    }
    None
}

/// C's pow(x, y), correctly rounded (LLVM's pow).
fn pow_c(mut x: f64, mut y: f64) -> f64 {
    let x_u = x.to_bits();
    let y_u = y.to_bits();
    let y_a = y_u & 0x7fff_ffff_ffff_ffff;
    if (x_u & 0x0003_ffff_ffff_ffff) == 0 || (y_u & 0x000f_ffff_ffff_ffff) == 0 {
        if let Some(r) = check_special_inputs(x, y) {
            return r;
        }
    }
    let mut e_x = (((x_u >> 52) & 0x7ff) as i32 - 1023) as f64;
    let mut x_mant = x_u & ((1u64 << 52) - 1);
    let mut is_neg = false;
    let mut sign_d = 1.0;
    if y_a <= Y_LOWER_BOUND || y_a >= Y_UPPER_BOUND || x_u >= INF || x_u < MIN_NORMAL {
        if let Some(r) = check_exceptional_cases(&mut x, &mut y, &mut e_x, &mut x_mant, &mut is_neg, &mut sign_d) {
            return r;
        }
    }
    let idx_x = (x_mant >> (52 - 7)) as usize;
    let m_x = fb(x_mant | 0x3ff0_0000_0000_0000);
    const COEFFS: [f64; 6] = [
        h!("-0x1.71547652b82fdp-2"),
        h!("0x1.2776c50ef8f9bp-2"),
        h!("-0x1.ec709dc4f0fedp-3"),
        h!("0x1.a617677f716dep-3"),
        h!("-0x1.715423d54d5p-3"),
        h!("0x1.44e6355fc4d03p-3"),
    ];
    const C1: DD = dd(h!("0x1.777d0ffda0d24p-56"), h!("0x1.71547652b82fep0"));
    const C2: DD = dd(h!("-0x1.777d0ffda0d24p-57"), h!("-0x1.71547652b82fep-1"));
    const C3: DD = dd(h!("0x1.b749fc15522bcp-50"), h!("0x1.ec709dc3a03e2p-2"));
    let c = fb(m_x.to_bits() & 0x3fff_e000_0000_0000);
    let dx = madd(RD[idx_x], m_x - c, CD[idx_x]);
    let dx_c2 = exact_mult(dx, C2.hi);
    let r_sum = exact_add(C1.hi, dx_c2.hi);
    let r_hi = r_sum.hi;
    let r_lo = r_sum.lo + dx_c2.lo;
    let lo_tail = madd(dx, C3.lo, C2.lo);
    let mut lo_poly = madd(dx, lo_tail, C1.lo + r_lo);
    let dx2 = dx * dx;
    let c0 = madd(dx, COEFFS[1], COEFFS[0]);
    let c1 = madd(dx, COEFFS[3], COEFFS[2]);
    let c2 = madd(dx, COEFFS[5], COEFFS[4]);
    let dx4 = dx2 * dx2;
    let d0 = madd(dx2, c1, c0);
    let p = madd(dx4, c2, d0);
    let q = madd(dx, p, C3.hi);
    lo_poly = madd(dx2, q, lo_poly);
    let mut log2_1p = exact_mult(dx, r_hi);
    log2_1p.lo = madd(dx, lo_poly, log2_1p.lo);
    let log2_x_hi = exact_add(e_x + LOG2_R_DD[idx_x].hi, log2_1p.hi);
    let log2_x_lo = log2_1p.lo + LOG2_R_DD[idx_x].lo;
    let mut log2_x = exact_add(log2_x_hi.hi, log2_x_lo);
    log2_x.lo += log2_x_hi.lo;
    const SCALE: f64 = 64.0;
    let y6 = y * SCALE;
    let mut y6_log2_x = exact_mult(y6, log2_x.hi);
    y6_log2_x.lo = madd(y6, log2_x.lo, y6_log2_x.lo);
    let mut scale = 1.0;
    let mut is_denorm = false;
    const UPPER_EXP_BOUND: f64 = 511.0 * SCALE;
    if y6_log2_x.hi.abs() >= UPPER_EXP_BOUND {
        if y6_log2_x.hi.to_bits() >> 63 == 0 {
            if y6_log2_x.hi > 1025.0 * SCALE {
                return signed_inf(is_neg);
            }
            scale = h!("0x1.0p600");
            y6_log2_x.hi -= 600.0 * SCALE;
        } else if y6_log2_x.hi <= -1021.0 * SCALE {
            if y6_log2_x.hi < -1076.0 * SCALE {
                return signed_zero(is_neg);
            }
            is_denorm = true;
        } else {
            scale = h!("0x1.0p-600");
            y6_log2_x.hi += 600.0 * SCALE;
        }
    }
    let hm = nearest_integer(y6_log2_x.hi);
    let lo6 = exact_add(y6_log2_x.hi - hm, y6_log2_x.lo);
    let hm_i = hm as i32;
    let idx_y = (hm_i as u32 & 0x3f) as usize;
    let hi = hm_i >> 6;
    let mut exp2_hi = 1.0;
    if !is_denorm {
        exp2_hi = fb(((hi + 1023) as u64) << 52);
    }
    let exp2_mid = dd(EXP2_MID1[idx_y].mid * sign_d, EXP2_MID1[idx_y].hi * sign_d);
    const LOG_2_OVER_64: DD = dd(h!("0x1.abc9e3b39803fp-62"), h!("0x1.62e42fefa39efp-7"));
    const EXP2_COEFFS: [f64; 6] = [
        h!("0x1.ebfbdff82c58fp-15"),
        h!("0x1.c6b08d704a0cp-23"),
        h!("0x1.3b2ab6fb4d08fp-31"),
        h!("0x1.5d87fe77a735dp-40"),
        h!("0x1.430d835610044p-49"),
        h!("0x1.ffe67c38112c3p-59"),
    ];
    let lo_log_2 = quick_mult(lo6, LOG_2_OVER_64);
    let mut lo_log_2_p1 = exact_add(1.0, lo_log_2.hi);
    lo_log_2_p1.lo += lo_log_2.lo;
    let lo6_sq = lo6.hi * lo6.hi;
    let e0 = madd(lo6.hi, EXP2_COEFFS[1], EXP2_COEFFS[0]);
    let e1 = madd(lo6.hi, EXP2_COEFFS[3], EXP2_COEFFS[2]);
    let e2 = madd(lo6.hi, EXP2_COEFFS[5], EXP2_COEFFS[4]);
    let lo6_4 = lo6_sq * lo6_sq;
    let f0 = madd(lo6_sq, e0, lo_log_2_p1.lo);
    let f1 = madd(lo6_sq, e2, e1);
    lo_log_2_p1.lo = madd(lo6_4, f1, f0);
    let r = quick_mult(exp2_mid, lo_log_2_p1);
    let err_r = madd(y.abs(), h!("0x1.cp-72"), h!("0x1.0p-63"));
    let e_x_i = e_x as i32;
    if is_denorm {
        if let Some(res) = ziv_test_denorm(hi, r.hi, r.lo, err_r, is_neg) {
            return res;
        }
        return pow_accurate(y, is_neg, e_x_i, x_mant);
    }
    let upper = r.hi + (r.lo + err_r);
    let lower = r.hi + (r.lo - err_r);
    if upper == lower {
        let tmp1 = upper * exp2_hi;
        if scale == h!("0x1.0p600") && tmp1.abs() >= h!("0x1.0p424") {
            return signed_inf(is_neg);
        }
        return tmp1 * scale;
    }
    pow_accurate(y, is_neg, e_x_i, x_mant)
}

/// `Math.pow(x, y)` and `x ** y`, correctly rounded, with ECMAScript's special cases.
pub fn pow(x: f64, y: f64) -> f64 {
    if y.is_nan() {
        return f64::NAN;
    }
    if y == 0.0 {
        return 1.0;
    }
    if x.is_nan() {
        return f64::NAN;
    }
    if x.abs() == 1.0 && y.is_infinite() {
        return f64::NAN;
    }
    pow_c(x, y)
}

// The tables, as LLVM prints them.
static LOG2_R_DD: [DD; 128] = [
    dd(0.0, 0.0), dd(h!("-0x1.19b14945cf6bap-44"), h!("0x1.72c7ba21p-7")),
    dd(h!("-0x1.95539356f93dcp-43"), h!("0x1.743ee862p-6")), dd(h!("0x1.abe0a48f83604p-43"), h!("0x1.184b8e4c5p-5")),
    dd(h!("0x1.635577970e04p-43"), h!("0x1.77394c9d9p-5")), dd(h!("-0x1.401fbaaa67e3cp-45"), h!("0x1.d6ebd1f2p-5")),
    dd(h!("-0x1.5b1799ceaeb51p-43"), h!("0x1.1bb32a6008p-4")),
    dd(h!("0x1.7c407050799bfp-43"), h!("0x1.4c560fe688p-4")),
    dd(h!("0x1.da6339da288fcp-43"), h!("0x1.7d60496cf8p-4")),
    dd(h!("0x1.be4f6f22dbbadp-43"), h!("0x1.960caf9ab8p-4")),
    dd(h!("-0x1.c760bc9b188c4p-45"), h!("0x1.c7b528b71p-4")), dd(h!("0x1.164e932b2d51cp-44"), h!("0x1.f9c95dc1dp-4")),
    dd(h!("0x1.924ae921f7ecap-45"), h!("0x1.097e38ce6p-3")),
    dd(h!("-0x1.6d25a5b8a19b2p-44"), h!("0x1.22dadc2ab4p-3")),
    dd(h!("0x1.e50a1644ac794p-43"), h!("0x1.3c6fb650ccp-3")),
    dd(h!("0x1.f34baa74a7942p-43"), h!("0x1.494f863b8cp-3")),
    dd(h!("-0x1.8f7aac147fdc1p-46"), h!("0x1.633a8bf438p-3")),
    dd(h!("0x1.f84be19cb9578p-43"), h!("0x1.7046031c78p-3")),
    dd(h!("-0x1.66cccab240e9p-46"), h!("0x1.8a8980abfcp-3")),
    dd(h!("-0x1.3f7a55cd2af4cp-47"), h!("0x1.97c1cb13c8p-3")),
    dd(h!("0x1.3458cde69308cp-43"), h!("0x1.b2602497d4p-3")), dd(h!("-0x1.667f21fa8423fp-44"), h!("0x1.bfc67a8p-3")),
    dd(h!("0x1.d2fe4574e09b9p-47"), h!("0x1.dac22d3e44p-3")), dd(h!("0x1.367bde40c5e6dp-43"), h!("0x1.e857d3d36p-3")),
    dd(h!("0x1.d45da26510033p-46"), h!("0x1.01d9bbcfa6p-2")),
    dd(h!("-0x1.7204f55bbf90dp-44"), h!("0x1.08bce0d96p-2")),
    dd(h!("-0x1.d4f1b95e0ff45p-43"), h!("0x1.169c05364p-2")),
    dd(h!("0x1.c20d74c0211bfp-44"), h!("0x1.1d982c9d52p-2")),
    dd(h!("0x1.ad89a083e072ap-43"), h!("0x1.249cd2b13cp-2")),
    dd(h!("0x1.cd0cb4492f1bcp-43"), h!("0x1.32bfee370ep-2")),
    dd(h!("-0x1.2101a9685c779p-47"), h!("0x1.39de8e155ap-2")),
    dd(h!("0x1.9451cd394fe8dp-43"), h!("0x1.4106017c3ep-2")),
    dd(h!("0x1.661e393a16b95p-44"), h!("0x1.4f6fbb2cecp-2")),
    dd(h!("-0x1.c6d8d86531d56p-44"), h!("0x1.56b22e6b58p-2")),
    dd(h!("0x1.c1c885adb21d3p-43"), h!("0x1.5dfdcf1eeap-2")),
    dd(h!("0x1.3bb5921006679p-45"), h!("0x1.6552b49986p-2")),
    dd(h!("0x1.1d406db502403p-43"), h!("0x1.6cb0f6865cp-2")),
    dd(h!("0x1.55a63e278bad5p-43"), h!("0x1.7b89f02cf2p-2")),
    dd(h!("-0x1.66ae2a7ada553p-49"), h!("0x1.8304d90c12p-2")),
    dd(h!("-0x1.66cccab240e9p-45"), h!("0x1.8a8980abfcp-2")),
    dd(h!("-0x1.62404772a151dp-45"), h!("0x1.921800924ep-2")),
    dd(h!("0x1.ac9bca36fd02ep-44"), h!("0x1.99b072a96cp-2")), dd(h!("0x1.4bc302ffa76fbp-43"), h!("0x1.a8ff97181p-2")),
    dd(h!("0x1.01fea1ec47c71p-43"), h!("0x1.b0b67f4f46p-2")),
    dd(h!("-0x1.f20203b3186a6p-43"), h!("0x1.b877c57b1cp-2")),
    dd(h!("-0x1.2642415d47384p-45"), h!("0x1.c043859e3p-2")),
    dd(h!("-0x1.bc76a2753b99bp-50"), h!("0x1.c819dc2d46p-2")),
    dd(h!("-0x1.da93ae3a5f451p-43"), h!("0x1.cffae611aep-2")),
    dd(h!("-0x1.50e785694a8c6p-43"), h!("0x1.d7e6c0abc4p-2")),
    dd(h!("0x1.c56138c894641p-43"), h!("0x1.dfdd89d586p-2")),
    dd(h!("0x1.5669df6a2b592p-43"), h!("0x1.e7df5fe538p-2")),
    dd(h!("-0x1.ea92d9e0e8ac2p-48"), h!("0x1.efec61b012p-2")),
    dd(h!("0x1.a0331af2e6feap-43"), h!("0x1.f804ae8d0cp-2")), dd(h!("0x1.9518ce032f41dp-48"), h!("0x1.0014332bep-1")),
    dd(h!("-0x1.b3b3864c60011p-44"), h!("0x1.042bd4b9a8p-1")),
    dd(h!("-0x1.103e8f00d41c8p-45"), h!("0x1.08494c66b9p-1")),
    dd(h!("0x1.65be75cc3da17p-43"), h!("0x1.0c6caaf0c5p-1")),
    dd(h!("0x1.3676289cd3dd4p-43"), h!("0x1.1096015deep-1")),
    dd(h!("-0x1.41dfc7d7c3321p-43"), h!("0x1.14c560fe69p-1")),
    dd(h!("0x1.e0cda8bd74461p-44"), h!("0x1.18fadb6e2dp-1")),
    dd(h!("0x1.2a606046ad444p-44"), h!("0x1.1d368296b5p-1")), dd(h!("0x1.f9ea977a639cp-43"), h!("0x1.217868b0c3p-1")),
    dd(h!("-0x1.50520a377c7ecp-45"), h!("0x1.25c0a0463cp-1")),
    dd(h!("0x1.6e3cb71b554e7p-47"), h!("0x1.2a0f3c3407p-1")),
    dd(h!("-0x1.4275f1035e5e8p-48"), h!("0x1.2e644fac05p-1")),
    dd(h!("-0x1.4275f1035e5e8p-48"), h!("0x1.2e644fac05p-1")),
    dd(h!("-0x1.979a5db68721dp-45"), h!("0x1.32bfee370fp-1")),
    dd(h!("0x1.1ee969a95f529p-43"), h!("0x1.37222bb707p-1")),
    dd(h!("0x1.bb4b69336b66ep-43"), h!("0x1.3b8b1c68fap-1")),
    dd(h!("0x1.d5e6a8a4fb059p-45"), h!("0x1.3ffad4e74fp-1")),
    dd(h!("0x1.3106e404cabb7p-44"), h!("0x1.44716a2c08p-1")),
    dd(h!("0x1.3106e404cabb7p-44"), h!("0x1.44716a2c08p-1")),
    dd(h!("-0x1.9bcaf1aa4168ap-43"), h!("0x1.48eef19318p-1")),
    dd(h!("0x1.1646b761c48dep-44"), h!("0x1.4d7380dcc4p-1")),
    dd(h!("0x1.2f0c0bfe9dbecp-43"), h!("0x1.51ff2e3021p-1")), dd(h!("0x1.29904613e33cp-43"), h!("0x1.5692101d9bp-1")),
    dd(h!("0x1.1d406db502403p-44"), h!("0x1.5b2c3da197p-1")),
    dd(h!("0x1.1d406db502403p-44"), h!("0x1.5b2c3da197p-1")),
    dd(h!("-0x1.125d6cbcd1095p-44"), h!("0x1.5fcdce2728p-1")),
    dd(h!("-0x1.bd9b32266d92cp-43"), h!("0x1.6476d98adap-1")),
    dd(h!("0x1.54243b21709cep-44"), h!("0x1.6927781d93p-1")),
    dd(h!("0x1.54243b21709cep-44"), h!("0x1.6927781d93p-1")),
    dd(h!("-0x1.ce60916e52e91p-44"), h!("0x1.6ddfc2a79p-1")), dd(h!("0x1.f1f5ae718f241p-43"), h!("0x1.729fd26b7p-1")),
    dd(h!("-0x1.6eb9612e0b4f3p-43"), h!("0x1.7767c12968p-1")),
    dd(h!("-0x1.6eb9612e0b4f3p-43"), h!("0x1.7767c12968p-1")),
    dd(h!("0x1.fed21f9cb2cc5p-43"), h!("0x1.7c37a9227ep-1")),
    dd(h!("0x1.7f5dc57266758p-43"), h!("0x1.810fa51bf6p-1")),
    dd(h!("0x1.7f5dc57266758p-43"), h!("0x1.810fa51bf6p-1")),
    dd(h!("0x1.5b338360c2ae2p-43"), h!("0x1.85efd062c6p-1")),
    dd(h!("-0x1.96fc8f4b56502p-43"), h!("0x1.8ad846cf37p-1")),
    dd(h!("-0x1.96fc8f4b56502p-43"), h!("0x1.8ad846cf37p-1")),
    dd(h!("-0x1.bdc81c4db3134p-44"), h!("0x1.8fc924c89bp-1")),
    dd(h!("0x1.36c101ee1344p-43"), h!("0x1.94c287492cp-1")), dd(h!("0x1.36c101ee1344p-43"), h!("0x1.94c287492cp-1")),
    dd(h!("0x1.e41fa0a62e6aep-44"), h!("0x1.99c48be206p-1")),
    dd(h!("-0x1.d97ee9124773bp-46"), h!("0x1.9ecf50bf44p-1")),
    dd(h!("-0x1.d97ee9124773bp-46"), h!("0x1.9ecf50bf44p-1")),
    dd(h!("-0x1.3f94e00e7d6bcp-46"), h!("0x1.a3e2f4ac44p-1")),
    dd(h!("-0x1.6879fa00b120ap-43"), h!("0x1.a8ff971811p-1")),
    dd(h!("-0x1.6879fa00b120ap-43"), h!("0x1.a8ff971811p-1")),
    dd(h!("0x1.1659d8e2d7d38p-44"), h!("0x1.ae255819fp-1")), dd(h!("0x1.1e5e0ae0d3f8ap-43"), h!("0x1.b35458761dp-1")),
    dd(h!("0x1.1e5e0ae0d3f8ap-43"), h!("0x1.b35458761dp-1")),
    dd(h!("0x1.484a15babcf88p-43"), h!("0x1.b88cb9a2abp-1")),
    dd(h!("0x1.484a15babcf88p-43"), h!("0x1.b88cb9a2abp-1")),
    dd(h!("0x1.871a7610e40bdp-45"), h!("0x1.bdce9dcc96p-1")),
    dd(h!("-0x1.2d90e5edaeceep-43"), h!("0x1.c31a27dd01p-1")),
    dd(h!("-0x1.2d90e5edaeceep-43"), h!("0x1.c31a27dd01p-1")),
    dd(h!("-0x1.5dd31d962d373p-43"), h!("0x1.c86f7b7ea5p-1")),
    dd(h!("-0x1.5dd31d962d373p-43"), h!("0x1.c86f7b7ea5p-1")),
    dd(h!("-0x1.9ad57391924a7p-43"), h!("0x1.cdcebd2374p-1")),
    dd(h!("-0x1.3167ccc538261p-44"), h!("0x1.d338120a6ep-1")),
    dd(h!("-0x1.3167ccc538261p-44"), h!("0x1.d338120a6ep-1")),
    dd(h!("0x1.c7a4ff65ddbc9p-45"), h!("0x1.d8aba045bp-1")), dd(h!("0x1.c7a4ff65ddbc9p-45"), h!("0x1.d8aba045bp-1")),
    dd(h!("-0x1.f9ab3cf74babap-44"), h!("0x1.de298ec0bbp-1")),
    dd(h!("-0x1.f9ab3cf74babap-44"), h!("0x1.de298ec0bbp-1")),
    dd(h!("0x1.52842c1c1e586p-43"), h!("0x1.e3b20546f5p-1")),
    dd(h!("0x1.52842c1c1e586p-43"), h!("0x1.e3b20546f5p-1")),
    dd(h!("0x1.3c6764fc87b4ap-48"), h!("0x1.e9452c8a71p-1")),
    dd(h!("0x1.3c6764fc87b4ap-48"), h!("0x1.e9452c8a71p-1")),
    dd(h!("-0x1.a0976c0a2827dp-44"), h!("0x1.eee32e2aedp-1")),
    dd(h!("-0x1.a0976c0a2827dp-44"), h!("0x1.eee32e2aedp-1")),
    dd(h!("-0x1.a45314dc4fc42p-43"), h!("0x1.f48c34bd1fp-1")),
    dd(h!("-0x1.a45314dc4fc42p-43"), h!("0x1.f48c34bd1fp-1")), dd(h!("0x1.ef5d00e390ap-44"), h!("0x1.fa406bd244p-1")),
    dd(0.0, 1.0),
];
static LOG2_R1_FRAC256: [[u64; 4]; 17] = [
    [0x0000000000000000, 0x0000000000000000, 0x0000000000000000, 0x0000000000000000],
    [0x9e9fded86733d3ca, 0xbaad60b1bf6bcd42, 0x9da288fc615a727d, 0x0beb024b67dda633],
    [0x6816ff4ab1e1af50, 0x20909dd35a2a212a, 0x8720de5377caf325, 0x1563dc29ffacb20c],
    [0x4627a78c47089d0d, 0x4892260a8c79779f, 0x8fef64f0f62e7b46, 0x1f5fd8a9063e3490],
    [0x9d7b13b46dda1849, 0x885dce30d5e9e813, 0xc9d0b5ca5a8e7bb5, 0x29edf7659d8b30f1],
    [0x4429d9e262f3c8c6, 0xc7395ab7fe8e9835, 0xd536fc5bec1a57b8, 0x315130157f7a64cc],
    [0xe91dc50aab435aa9, 0xe06bcb114a0f1719, 0xf6a2b59276887aab, 0x3cfbebfca715669d],
    [0x3ad4311182915175, 0x60c67a245f78bb52, 0x8283ccdf555594a0, 0x4531583f9a2be203],
    [0xe61b71e474e99f75, 0x75abfd08dec73401, 0xd7220e04ebb0e2a4, 0x497028118efabeb7],
    [0x2e147034099ccfcf, 0xb03b7d7e6bd0493f, 0xe55be97611f87779, 0x523bbc64c5e64350],
    [0xf662658135c18184, 0x5f0bcac4e6cfec7b, 0x748d68b767f88088, 0x5b77f0a9e3f18cfb],
    [0xa609c77144ded04c, 0xb30a91252b56f94a, 0x572667587b10ca0d, 0x6043e946fd97f5dc],
    [0x5509d9aded608bcc, 0xdf7d4115ebc0ee87, 0x1ee1343fe7c9cb4a, 0x6530a1d24b136c10],
    [0x7ea793f02baad929, 0xb0c4015f8fdff17d, 0xd843902f5aad7542, 0x6f73a77325861c69],
    [0xdb6ddbdb00d73945, 0x1ad7c182a716c033, 0x99d63ecf5dd4529e, 0x74ce04829b7674c1],
    [0xfce168eaef943079, 0xce4c86d28e4be331, 0xb27e43da520fbdb7, 0x7a514b229c409e33],
    [0x0000000000000000, 0x0000000000000000, 0x0000000000000000, 0x8000000000000000],
];
static LOG2_R2_FRAC256: [[u64; 4]; 9] = [
    [0xfce168eaef943079, 0xce4c86d28e4be331, 0xb27e43da520fbdb7, 0xfa514b229c409e33],
    [0x59576b46a119898a, 0x254008aeb4167a33, 0x9faebec15b2e2b43, 0xfbb8cb8abb32fb44],
    [0x10e7d4a6c2ef9745, 0x3ead121a489569ff, 0xb23b03bdcfdea0d7, 0xfd230d2f47a5bace],
    [0xa828a9bde1ec7e79, 0xe33209b70d9a5be1, 0x071c84ffe86b0bbb, 0xfe901af4910f7ae8],
    [0x0000000000000000, 0x0000000000000000, 0x0000000000000000, 0x0000000000000000],
    [0x6e26f44a7ba5ed8a, 0xd4a6b5a62ff68790, 0xb5d184a2c615b70a, 0x0172c7ba20f73275],
    [0x262f5ca40b7fa26c, 0x3ea8c6b85ced9bda, 0xca906c23ef817e0b, 0x02e87dd0c3e6aac6],
    [0x95b7f4fcee92de52, 0xe775fc0ab1c9f028, 0x48f836042de0dc32, 0x04612e39315abe0a],
    [0xa3a1e195dfe2d23b, 0xfc9f0716c9c77bc6, 0x7970e03f821c75d5, 0x05dce53276563557],
];
static LOG2_POLY_256: [[u64; 4]; 8] = [
    [0x8b25166cd1a13248, 0xeb577aa8dd695a58, 0xbe87fed0691d3e88, 0xb8aa3b295c17f0bb],
    [0x45928b3668d0990f, 0x75abbd546eb4ad2c, 0xdf43ff68348e9f44, 0x5c551d94ae0bf85d],
    [0x2e61b22445ceb3f3, 0x4e727e3849cdc8c8, 0x3f82aa45785f14d8, 0x3d8e13b87407fae9],
    [0x22c9459b3f6eb564, 0x3ad5deaa375a5696, 0xefa1ffb41a474fa2, 0x2e2a8eca5705fc2e],
    [0x4f076da17511bc00, 0x2f117eee92aeabab, 0x594e6629ae9f72e8, 0x24eed8a1df37fcf2],
    [0x172f21933a77f0c1, 0x27393f1c24e6e464, 0x9fc15522bc2f8a6c, 0x1ec709dc3a03fd74],
    [0x05837685e5671b1a, 0x219ec86144339f31, 0x645c921dc5df9b38, 0x1a61762a7aded93f],
    [0xfa3f8f34cb3f2ee5, 0x1d6aef551bad2b6a, 0x77d0ffda0d23a7d1, 0x171547652b82fe17],
];
static LOG2_POLY_128: [u128; 9] = [
    0x1484b13d7c02a8f8_6a80e36c7d7506f2, 0x12776c50ef9bfe79_2ca73314d74fb974, 0x10c9a84994022d28_5723a2cd20d41cf5,
    0x0f6384ee1d01feba_4fe0aa915e17c536, 0x0e347ab4698bb00e_711e274b1bc72c31, 0x0d30bb153d6f6c9f_b22e490ee2efcd9b,
    0x0c4f9d8b4a67fefb_731a220de4dfd03e, 0x0b8aa3b295c17f0b_bbe87fed0692488a, 0x0adcd64dba1f86a1_a1cbc3b1e9a2722b,
];
static LOG2_POLY_64: [u64; 12] = [
    0x0a42589ebe01547c, 0x09b81e0fa687ff32, 0x093bb62877cdff3c, 0x08cb27637e4a486a, 0x0864d424ca011692,
    0x080766bf04010878, 0x07b1c2770e823fbf, 0x0762f82060d60050, 0x071a3d5995afd976, 0x06d6e5744c41469b,
    0x06988c480b11e361, 0x06681a21fa0d204c,
];
static EXP2_POLY_256: [[u64; 4]; 10] = [
    [0x8a0d175b8baafa2c, 0x40f343267298b62d, 0xc9e3b39803f2f6af, 0xb17217f7d1cf79ab],
    [0x857d27776272dcdd, 0x4744ea38619cd3a9, 0xde2d60dd92e6bf95, 0x3d7f7bff058b1d50],
    [0x8ea63315bc46c28d, 0x4f5c47444da0110e, 0x99d3b15d995e96f7, 0x0e35846b82505fc5],
    [0xd336e12d33c302bf, 0xe48f1d4a7cc7223a, 0x39977c16a7dd58a0, 0x0276556df749cee5],
    [0x919b86d5480c127e, 0xc15db29a5b9c65c3, 0x41c5fda69452fb0c, 0x005761ff9e299cc4],
    [0xa92b25fedad56f0d, 0x9f6629ff9988f760, 0xb7a58544c3591a0f, 0x000a184897c363c3],
    [0xba623264ff59063b, 0x959c22a5d1021fdc, 0x34358a8e643ec734, 0x0000ffe5fe2c4586],
    [0xfab6439a0b2d00d1, 0x4b0dc341ee20f572, 0x23fd8ffe606da77c, 0x0000162c0223a5c8],
    [0xe715fa54922e6ef4, 0x08a319719553744c, 0x7c3da4a70e5a4ff9, 0x000001b5253d395e],
    [0x308d164959a6077d, 0x699c540c1142cae1, 0x8ec9f6fda1d952e7, 0x0000001e4cf5158b],
];
static EXP2_POLY_128: [u128; 10] = [
    0x00000001e8cac735_1bb24c0f57995e47, 0x000000001c3bd650_fc2985e2b5687e18, 0x0000000001816193_166d0f96281ac301,
    0x0000000000131496_4d5878a973f14362, 0x000000000000e1b7_421d82010f33d8ac, 0x00000000000009c7_44d73cfc59c91c7f,
    0x0000000000000066_1112d070969f5587, 0x0000000000000003_ee2ed7b686d2bae6, 0x0000000000000000_24b4fd9706b8c9b6,
    0x0000000000000000_0145acc4b5051358,
];
