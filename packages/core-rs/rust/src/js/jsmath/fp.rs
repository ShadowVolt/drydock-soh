// SPDX-License-Identifier: MIT AND Apache-2.0 WITH LLVM-exception
//! The arithmetic the correctly rounded functions are built from: double-double sums and products, 128-bit dyadic
//! floats, a fused multiply-add in software, and a const parser for the hex float literals the tables are written in.
//!
//! Part of this file is ported from LLVM libc (Part of the LLVM Project, under the Apache License v2.0 with LLVM
//! Exceptions; see https://llvm.org/LICENSE.txt and LICENSE.LLVM.txt beside this file): src/__support/FPUtil/
//! double_double.h, dyadic_float.h, multiply_add.h, nearest_integer.h, and src/__support/big_int.h's quick_mul_hi, at
//! llvm-project fe26c128. Only the round-to-nearest paths are kept (JavaScript has no other rounding mode), and only
//! the paths for a target without a fused multiply-add instruction (wasm32 has none), so the host's `cargo test` and
//! the WebAssembly module run the same operations and round the same way.
//!
//! Which parts are whose:
//!
//! - LLVM's (Apache-2.0 WITH LLVM-exception): `nearest_integer`, `madd`, `msub`, `submul`, `DD` and `TD` with
//!   `dd` and `td`, `scale_exp2`, `estrin`, `exact_add`, `exact_add2`, `split_n`, `split`, `exact_mult_split`,
//!   `exact_mult`, `exact_mult_n`, `quick_mult_d`, `quick_mult_n`, `quick_mult`, `div`, `quick_mul_hi`, `F128` and
//!   its methods, `f_add`, `f_mul`, `f_madd` and `f_poly`.
//! - This project's own (MIT): `hf` and the `h` macro, `fb`, `fused_mul_add`, `scalbn`, `unpack`, `shift_to`,
//!   `round_pack`, and the tests.

/// A double from a C hex float literal such as `"-0x1.921fb54442d18p-6"`, at compile time. The literal must name a
/// double exactly (the tables were printed from doubles), or the build fails.
pub(crate) const fn hf(s: &str) -> f64 {
    let b = s.as_bytes();
    let mut i = 0;
    let mut neg = false;
    if b[i] == b'-' {
        neg = true;
        i += 1;
    } else if b[i] == b'+' {
        i += 1;
    }
    assert!(b[i] == b'0' && (b[i + 1] == b'x' || b[i + 1] == b'X'), "a hex float starts with 0x");
    i += 2;
    let mut m: u128 = 0;
    let mut frac_digits: i32 = 0;
    let mut seen_point = false;
    while i < b.len() && b[i] != b'p' && b[i] != b'P' {
        let c = b[i];
        if c == b'.' {
            seen_point = true;
        } else if c != b'\'' {
            let d = match c {
                b'0'..=b'9' => c - b'0',
                b'a'..=b'f' => c - b'a' + 10,
                b'A'..=b'F' => c - b'A' + 10,
                _ => panic!("not a hex digit"),
            };
            assert!(m >> 120 == 0, "too many hex digits");
            m = (m << 4) | d as u128;
            if seen_point {
                frac_digits += 1;
            }
        }
        i += 1;
    }
    let mut e: i32 = 0;
    if i < b.len() {
        i += 1;
        let mut eneg = false;
        if b[i] == b'-' {
            eneg = true;
            i += 1;
        } else if b[i] == b'+' {
            i += 1;
        }
        while i < b.len() {
            e = e * 10 + (b[i] - b'0') as i32;
            i += 1;
        }
        if eneg {
            e = -e;
        }
    }
    e -= 4 * frac_digits;
    let sign = if neg { 1u64 << 63 } else { 0 };
    if m == 0 {
        return f64::from_bits(sign);
    }
    // Normalize so the top bit is bit 52.
    let lz = m.leading_zeros() as i32;
    let top = 127 - lz; // the top bit's index
    let exp = top + e; // the value's binary exponent
    let mut mant: u64;
    if top > 52 {
        let drop = top - 52;
        assert!(m & ((1u128 << drop) - 1) == 0, "the literal is not a double");
        mant = (m >> drop) as u64;
    } else {
        mant = (m << (52 - top)) as u64;
    }
    if exp >= -1022 {
        assert!(exp <= 1023, "the literal overflows");
        f64::from_bits(sign | (((exp + 1023) as u64) << 52) | (mant & ((1u64 << 52) - 1)))
    } else {
        // A subnormal: shift the 53-bit mantissa right, exactly.
        let shift = -1022 - exp;
        assert!(shift <= 52, "the literal underflows");
        assert!(mant & ((1u64 << shift) - 1) == 0, "the literal is not a double");
        mant >>= shift;
        f64::from_bits(sign | mant)
    }
}

/// A hex float literal as a compile-time constant: `hf` evaluated in a const item, so it is never parsed at run time
/// (a const fn call in a function body is an ordinary call).
macro_rules! h {
    ($s:literal) => {{
        const V: f64 = $crate::js::jsmath::fp::hf($s);
        V
    }};
}
pub(crate) use h;

/// A double from its bits.
#[inline]
pub(crate) const fn fb(u: u64) -> f64 {
    f64::from_bits(u)
}

/// `nearest_integer`: round to the nearest integer, ties to even (the hardware's round-to-nearest).
#[inline]
pub(crate) fn nearest_integer(x: f64) -> f64 {
    x.round_ties_even()
}

/// `multiply_add` without a fused instruction: x * y + z, rounded twice.
#[inline]
pub(crate) fn madd(x: f64, y: f64, z: f64) -> f64 {
    x * y + z
}

/// `multiply_sub`: x * y - z, rounded twice.
#[inline]
pub(crate) fn msub(x: f64, y: f64, z: f64) -> f64 {
    x * y - z
}

/// `sub_multiply`: x - y * z, as LLVM writes it for a target without the instruction, x + (-y) * z (the same under
/// round-to-nearest).
#[inline]
pub(crate) fn submul(x: f64, y: f64, z: f64) -> f64 {
    x + (-y) * z
}

/// A double-double, hi + lo, in LLVM's field order (lo first, as its tables are written).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct DD {
    pub lo: f64,
    pub hi: f64,
}

/// A double-double from (lo, hi), as LLVM's `{lo, hi}` initializers.
#[inline]
pub(crate) const fn dd(lo: f64, hi: f64) -> DD {
    DD { lo, hi }
}

/// A triple-double, hi + mid + lo, in LLVM's field order.
#[derive(Clone, Copy, Debug)]
pub(crate) struct TD {
    #[allow(dead_code)]
    pub lo: f64,
    pub mid: f64,
    pub hi: f64,
}

/// A triple-double from (lo, mid, hi), as LLVM's initializers.
pub(crate) const fn td(lo: f64, mid: f64, hi: f64) -> TD {
    TD { lo, mid, hi }
}

/// r * 2^hi by adding hi to the exponent field (LLVM's scale_exp2): exact when r and the result are normal.
#[inline]
pub(crate) fn scale_exp2(r: f64, hi: i32) -> f64 {
    fb(r.to_bits().wrapping_add((hi as i64 as u64) << 52))
}

/// LLVM's estrin_polyeval: a[0] + a[1] x + ... by a right-heavy Estrin tree (its exact operation order).
pub(crate) fn estrin(x: f64, a: &[f64]) -> f64 {
    fn split_log2(len: usize) -> usize {
        let mut h = 0;
        while (1usize << (h + 1)) < len {
            h += 1;
        }
        let rem = len - (1usize << h);
        let mut k = 0;
        while (1usize << k) < rem {
            k += 1;
        }
        k
    }
    fn tree(pows: &[f64], a: &[f64]) -> f64 {
        let len = a.len();
        if len == 1 {
            return a[0];
        }
        if len == 2 {
            return madd(pows[0], a[1], a[0]);
        }
        let k = split_log2(len);
        let low = 1usize << k;
        if low == 1 {
            let hi = tree(pows, &a[1..]);
            return madd(pows[0], hi, a[0]);
        }
        let lo = tree(pows, &a[..low]);
        let hi = tree(pows, &a[low..]);
        madd(pows[k], hi, lo)
    }
    if a.len() == 1 {
        return a[0];
    }
    let mut max_k = 0;
    while (3usize << max_k) < a.len() {
        max_k += 1;
    }
    let mut pows = [0.0f64; 8];
    pows[0] = x;
    for i in 1..=max_k {
        pows[i] = pows[i - 1] * pows[i - 1];
    }
    tree(&pows[..=max_k], a)
}

/// Dekker's FastTwoSum: hi + lo = a + b exactly when |a| >= |b| (or lsb(a) >= ulp(b)).
#[inline]
pub(crate) fn exact_add(a: f64, b: f64) -> DD {
    let hi = a + b;
    let t = hi - a;
    DD { lo: b - t, hi }
}

/// Knuth's TwoSum (LLVM's exact_add<false>): exact for any a and b.
#[inline]
pub(crate) fn exact_add2(a: f64, b: f64) -> DD {
    let hi = a + b;
    let t1 = hi - a;
    let t2 = hi - t1;
    let t3 = b - t1;
    let t4 = a - t2;
    DD { lo: t3 + t4, hi }
}

/// Veltkamp's split with the constant 2^n + 1.
#[inline]
pub(crate) fn split_n(a: f64, n: u32) -> DD {
    let c = ((1u64 << n) as f64) + 1.0;
    let t1 = c * a;
    let t2 = a - t1;
    let hi = t1 + t2;
    DD { lo: a - hi, hi }
}

/// Veltkamp's split with the default constant 2^27 + 1.
#[inline]
pub(crate) fn split(a: f64) -> DD {
    split_n(a, 27)
}

/// Dekker's product with a already split (as) and b split by 2^split_b + 1: hi + lo = a * b exactly.
#[inline]
pub(crate) fn exact_mult_split(a_s: DD, a: f64, b: f64, split_b: u32) -> DD {
    let bs = split_n(b, split_b);
    let hi = a * b;
    let t1 = a_s.hi * bs.hi - hi;
    let t2 = a_s.hi * bs.lo + t1;
    let t3 = a_s.lo * bs.hi + t2;
    DD { lo: a_s.lo * bs.lo + t3, hi }
}

/// Dekker's product: hi + lo = a * b exactly (no overflow or underflow).
#[inline]
pub(crate) fn exact_mult(a: f64, b: f64) -> DD {
    exact_mult_split(split(a), a, b, 27)
}

/// Dekker's product, b split by 2^split_b + 1 (LLVM's exact_mult<double, SPLIT_B>).
#[inline]
pub(crate) fn exact_mult_n(a: f64, b: f64, split_b: u32) -> DD {
    exact_mult_split(split(a), a, b, split_b)
}

/// A double times a double-double.
#[inline]
pub(crate) fn quick_mult_d(a: f64, b: DD) -> DD {
    let mut r = exact_mult(a, b.hi);
    r.lo = madd(a, b.lo, r.lo);
    r
}

/// A double-double times a double-double, the high product split by 2^split_b + 1.
#[inline]
pub(crate) fn quick_mult_n(a: DD, b: DD, split_b: u32) -> DD {
    let mut r = exact_mult_n(a.hi, b.hi, split_b);
    let t1 = madd(a.hi, b.lo, r.lo);
    let t2 = madd(a.lo, b.hi, t1);
    r.lo = t2;
    r
}

/// A double-double times a double-double.
#[inline]
pub(crate) fn quick_mult(a: DD, b: DD) -> DD {
    quick_mult_n(a, b, 27)
}

/// Double-double division, Karp and Markstein's way (LLVM's fputil::div, as CORE-MATH's tan.c does it).
#[inline]
pub(crate) fn div(a: DD, b: DD) -> DD {
    let q = 1.0 / b.hi;
    let hi = a.hi * q;
    let b_hi_r_hi = exact_mult(b.hi, -hi);
    let b_lo_r_hi = exact_mult(b.lo, -hi);
    let e_hi = (a.hi + b_hi_r_hi.hi) + b_hi_r_hi.lo;
    let e_lo = (a.lo + b_lo_r_hi.hi) + b_lo_r_hi.lo;
    DD { lo: q * (e_hi + e_lo), hi }
}

/// The high 128 bits of a 128 by 128 bit product, as LLVM's UInt<128>::quick_mul_hi computes them: the low words'
/// product is left out, so the result may be short of the true high part by 1.
#[inline]
pub(crate) fn quick_mul_hi(a: u128, b: u128) -> u128 {
    let (a0, a1) = (a as u64 as u128, a >> 64);
    let (b0, b1) = (b as u64 as u128, b >> 64);
    let m1 = a0 * b1;
    let m2 = a1 * b0;
    let (s, c) = m1.overflowing_add(m2);
    let mid = (s >> 64) | ((c as u128) << 64);
    (a1 * b1).wrapping_add(mid)
}

/// LLVM's DyadicFloat<128>: (-1)^neg * m * 2^exp, normalized so m's top bit is set (or m is 0).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct F128 {
    pub neg: bool,
    pub exp: i32,
    pub m: u128,
}

impl F128 {
    /// From (sign, exponent, mantissa), normalized, as LLVM's `{Sign, exponent, mantissa}` initializers.
    pub(crate) const fn c(neg: bool, exp: i32, m: u128) -> F128 {
        if m == 0 {
            return F128 { neg, exp, m };
        }
        let s = m.leading_zeros();
        F128 { neg, exp: exp - s as i32, m: m << s }
    }

    /// A double, exactly.
    pub(crate) fn from_f64(x: f64) -> F128 {
        let u = x.to_bits();
        let neg = u >> 63 != 0;
        let be = ((u >> 52) & 0x7ff) as i32;
        let frac = u & ((1u64 << 52) - 1);
        let (e, m) = if be == 0 {
            if frac == 0 {
                (0, 0u64)
            } else {
                (-1022, frac)
            }
        } else {
            (be - 1023, frac | (1u64 << 52))
        };
        F128::c(neg, e - 52, m as u128)
    }

    fn shift_right(&mut self, s: u32) {
        self.exp += s as i32;
        self.m = if s < 128 { self.m >> s } else { 0 };
    }

    fn shift_left(&mut self, s: u32) {
        self.exp -= s as i32;
        self.m = if s < 128 { self.m << s } else { 0 };
    }

    fn normalize(mut self) -> F128 {
        if self.m != 0 {
            let s = self.m.leading_zeros();
            self.exp -= s as i32;
            self.m <<= s;
        }
        self
    }

    /// Rounded to a double, to nearest (LLVM's fast_as<double>).
    pub(crate) fn to_f64(&self) -> f64 {
        let sign = if self.neg { 1u64 << 63 } else { 0 };
        if self.m == 0 {
            return fb(sign);
        }
        const PRECISION: u32 = 53;
        let mut exp_hi = self.exp + (127 + 1023);
        if exp_hi > 2 * 1023 {
            return fb(sign | 0x7ff0_0000_0000_0000);
        }
        let mut denorm = false;
        let mut shift: u32 = 128 - PRECISION;
        if exp_hi <= 0 {
            denorm = true;
            shift = (128 - PRECISION) + (1 - exp_hi) as u32;
            exp_hi = 1023;
        }
        let exp_lo = exp_hi - PRECISION as i32 - 1;
        let m_hi = if shift >= 128 { 0 } else { (self.m >> shift) as u64 };
        let d_hi = fb(sign | ((exp_hi as u64) << 52) | (m_hi & ((1u64 << 52) - 1)));
        let round_mask: u128 = if shift - 1 >= 128 { 0 } else { 1u128 << (shift - 1) };
        let sticky_mask = round_mask.wrapping_sub(1);
        let round_bit = self.m & round_mask != 0;
        let sticky_bit = self.m & sticky_mask != 0;
        let round_and_sticky = (round_bit as i32 * 2 + sticky_bit as i32) as f64;
        if exp_lo <= 0 {
            let scale_up_exponent = 1 - exp_lo;
            let scale_up = fb(((1023 + scale_up_exponent) as u64) << 52);
            let scale_down = fb(((1023 - scale_up_exponent) as u64) << 52);
            let d_lo = fb(sign | (((exp_lo + scale_up_exponent) as u64) << 52));
            return madd(d_lo, round_and_sticky, d_hi * scale_up) * scale_down;
        }
        let d_lo = fb(sign | ((exp_lo as u64) << 52));
        let r = madd(d_lo, round_and_sticky, d_hi);
        if denorm {
            let clear_exp = (exp_hi as u64) << 52;
            let r_bits = r.to_bits().wrapping_sub(clear_exp);
            return fb(r_bits);
        }
        r
    }
}

/// LLVM's quick_add on DyadicFloat<128>: the smaller operand is shifted right (its low bits dropped) before the sum.
pub(crate) fn f_add(mut a: F128, mut b: F128) -> F128 {
    if a.m == 0 {
        return b;
    }
    if b.m == 0 {
        return a;
    }
    if a.exp > b.exp {
        b.shift_right((a.exp - b.exp) as u32);
    } else if b.exp > a.exp {
        a.shift_right((b.exp - a.exp) as u32);
    }
    if a.neg == b.neg {
        let mut r = F128 { neg: a.neg, exp: a.exp, m: a.m };
        let (s, carry) = r.m.overflowing_add(b.m);
        r.m = s;
        if carry {
            r.shift_right(1);
            r.m |= 1u128 << 127;
        }
        return r;
    }
    let r = if a.m >= b.m {
        F128 { neg: a.neg, exp: a.exp, m: a.m - b.m }
    } else {
        F128 { neg: b.neg, exp: b.exp, m: b.m - a.m }
    };
    r.normalize()
}

/// LLVM's quick_mul on DyadicFloat<128>.
pub(crate) fn f_mul(a: &F128, b: &F128) -> F128 {
    let mut r = F128 { neg: a.neg != b.neg, exp: a.exp + b.exp + 128, m: 0 };
    if !(a.m == 0 || b.m == 0) {
        r.m = quick_mul_hi(a.m, b.m);
        if r.m >> 127 == 0 {
            r.shift_left(1);
        }
    }
    r
}

/// c + a * b (LLVM's multiply_add on DyadicFloat).
#[inline]
pub(crate) fn f_madd(a: &F128, b: &F128, c: &F128) -> F128 {
    f_add(*c, f_mul(a, b))
}

/// Horner's rule over the coefficients, lowest first (LLVM's polyeval and loop_polyeval on DyadicFloat).
pub(crate) fn f_poly(x: &F128, coeffs: &[F128]) -> F128 {
    let n = coeffs.len();
    let mut r = coeffs[n - 1];
    for i in (0..n - 1).rev() {
        r = f_madd(x, &r, &coeffs[i]);
    }
    r
}

/// x * y + z rounded once, in software (wasm32 has no fused instruction, and the host's libm is not ours to trust).
/// For the CORE-MATH code, whose error bounds count on a single rounding.
pub(crate) fn fused_mul_add(x: f64, y: f64, z: f64) -> f64 {
    let (xu, yu, zu) = (x.to_bits(), y.to_bits(), z.to_bits());
    let ex = ((xu >> 52) & 0x7ff) as i32;
    let ey = ((yu >> 52) & 0x7ff) as i32;
    let ez = ((zu >> 52) & 0x7ff) as i32;
    // x and y finite, z infinite or NaN: the exact product is finite, so the answer is z (x * y + z would be NaN
    // where the rounded product overflows to the other infinity).
    if ex != 0x7ff && ey != 0x7ff && ez == 0x7ff {
        return z;
    }
    // Infinities, NaNs and zeros: the plain expression gives the right answer (x * y is exact or overflows the same
    // way, or is zero and the sum is z with IEEE's sign rules).
    if ex == 0x7ff || ey == 0x7ff || x == 0.0 || y == 0.0 {
        return x * y + z;
    }
    let sp = ((xu ^ yu) >> 63) != 0;
    // The exact product as mp * 2^ep.
    let (mx, nx) = unpack(xu);
    let (my, ny) = unpack(yu);
    let mp = (mx as u128) * (my as u128);
    let ep = nx + ny;
    if z == 0.0 {
        // The product alone, rounded once (z's sign only matters when the product is zero, which it is not).
        return round_pack(sp, mp, ep);
    }
    let sz = (zu >> 63) != 0;
    let (mz, nz) = unpack(zu);
    // Align both on a common exponent, with 3 guard bits of room kept by working in i128 with sticky folding.
    // The product has up to 106 bits; z up to 53. Put both into a 128-bit frame whose low end is e_lo.
    let mz = mz as u128;
    // Exponent of the top bit of each.
    let tp = ep + 127 - mp.leading_zeros() as i32;
    let tz = nz + 127 - mz.leading_zeros() as i32;
    let top = tp.max(tz) + 1; // room for a carry
    // The frame: bits [top - 124, top] hold the values, the bits below fold into a sticky bit at position 0.
    let lo = top - 124;
    let (ap, sticky_p) = shift_to(mp, ep, lo);
    let (az, sticky_z) = shift_to(mz, nz, lo);
    let (neg, mag, sticky) = if sp == sz {
        (sp, ap + az, sticky_p | sticky_z)
    } else if ap > az || (ap == az && sticky_p && !sticky_z) {
        // A sticky bit lost from the subtrahend means the true difference is a little below ap - az.
        let d = ap - az;
        if sticky_z {
            // (ap - az) - tiny: borrow one unit and keep the sticky.
            (sp, d - 1, true)
        } else {
            (sp, d, sticky_p)
        }
    } else if az > ap {
        let d = az - ap;
        if sticky_p {
            (sz, d - 1, true)
        } else {
            (sz, d, sticky_z)
        }
    } else {
        // Exact cancellation: +0 under round-to-nearest.
        return 0.0;
    };
    // mag is an integer at scale 2^lo; the sticky bit stands for a positive fraction below 2^lo. Fold it into bit 0
    // after making room.
    let m = (mag << 1) | sticky as u128;
    round_pack(neg, m, lo - 1)
}

/// x * 2^n rounded once to the nearest double (ties to even), at a subnormal result too.
pub(crate) fn scalbn(x: f64, n: i32) -> f64 {
    let u = x.to_bits();
    if x == 0.0 || !x.is_finite() {
        return x;
    }
    let (m, e) = unpack(u);
    round_pack(u >> 63 != 0, m as u128, e.saturating_add(n.clamp(-4000, 4000)))
}

/// The 53-bit integer mantissa and exponent of a finite nonzero double: value = m * 2^e.
fn unpack(u: u64) -> (u64, i32) {
    let be = ((u >> 52) & 0x7ff) as i32;
    let frac = u & ((1u64 << 52) - 1);
    if be == 0 {
        (frac, -1074)
    } else {
        (frac | (1u64 << 52), be - 1075)
    }
}

/// m * 2^e as an integer at scale 2^lo, and whether nonzero bits were dropped.
fn shift_to(m: u128, e: i32, lo: i32) -> (u128, bool) {
    if m == 0 {
        return (0, false);
    }
    let d = e - lo;
    if d >= 0 {
        (m << d, false)
    } else {
        let s = (-d) as u32;
        if s >= 128 {
            (0, true)
        } else {
            (m >> s, m & ((1u128 << s) - 1) != 0)
        }
    }
}

/// (-1)^neg * m * 2^e rounded to the nearest double, ties to even, where bit 0 of m may be a sticky bit (it stands for
/// any positive amount below 2^(e+1) and never makes an exact tie, so callers that fold a sticky bit keep it there).
fn round_pack(neg: bool, m: u128, e: i32) -> f64 {
    let sign = if neg { 1u64 << 63 } else { 0 };
    if m == 0 {
        return fb(sign);
    }
    let top = 127 - m.leading_zeros() as i32; // bit index of the leading 1
    let vexp = top + e; // the value's binary exponent
    // The lowest kept bit's exponent: normal results keep 53 bits, subnormals keep down to 2^-1074.
    let lsb_exp = (vexp - 52).max(-1074);
    let drop = lsb_exp - e; // how many low bits of m to drop
    let mut q: u128;
    if drop <= 0 {
        q = m << (-drop) as u32;
    } else if drop >= 128 {
        // Far below the smallest subnormal: m * 2^e < 2^(lsb_exp - 1), rounds to zero.
        return fb(sign);
    } else {
        let d = drop as u32;
        q = m >> d;
        let rem = m & ((1u128 << d) - 1);
        let half = 1u128 << (d - 1);
        if rem > half || (rem == half && (q & 1) == 1) {
            q += 1;
        }
    }
    // q * 2^lsb_exp; q may have grown to 2^53 by the rounding.
    let mut lsb = lsb_exp;
    if q >> 53 != 0 {
        q >>= 1;
        lsb += 1;
    }
    if q == 0 {
        return fb(sign);
    }
    if q >> 52 == 0 {
        // Subnormal (lsb is -1074).
        return fb(sign | q as u64);
    }
    let be = lsb + 52 + 1023;
    if be >= 0x7ff {
        return fb(sign | 0x7ff0_0000_0000_0000);
    }
    fb(sign | ((be as u64) << 52) | (q as u64 & ((1u64 << 52) - 1)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2^k exactly, from the bits, for -1074 <= k <= 1023. Not `f64::powi`: its answer depends on the target (the
    /// compiler's `__powidf2` takes 1 / 2^-k, which overflows to Infinity, then 0, below 2^-1023 on wasm32 and Linux).
    fn p2(k: i32) -> f64 {
        assert!((-1074..=1023).contains(&k), "2^{k} is not a finite double");
        if k >= -1022 { f64::from_bits(((k + 1023) as u64) << 52) } else { f64::from_bits(1u64 << (k + 1074)) }
    }

    /// a * b + c rounded once, by plain big-integer arithmetic on a fixed-point frame wide enough for any finite
    /// operands (an independent check of fused_mul_add's frame and sticky-bit logic).
    fn exact_fma(a: f64, b: f64, c: f64) -> f64 {
        const W: usize = 72; // 4608 bits, scale 2^-2300
        const BASE: i32 = -2300;
        fn put(v: &mut [u64; W], m: u128, e: i32) {
            let sh = (e - BASE) as usize;
            let (w, bit) = (sh / 64, sh % 64);
            let lo = m << bit;
            let hi = if bit == 0 { 0 } else { m >> (128 - bit) };
            for (k, part) in [lo as u64, (lo >> 64) as u64, hi as u64, (hi >> 64) as u64].into_iter().enumerate() {
                v[w + k] = part;
            }
        }
        let (ma, ea) = unpack(a.to_bits());
        let (mb, eb) = unpack(b.to_bits());
        let (mc, ec) = unpack(c.to_bits());
        let (mut p, mut q) = ([0u64; W], [0u64; W]);
        put(&mut p, ma as u128 * mb as u128, ea + eb);
        put(&mut q, mc as u128, ec);
        let sp = (a.to_bits() ^ b.to_bits()) >> 63 != 0;
        let sc = c.to_bits() >> 63 != 0;
        let ge = |x: &[u64; W], y: &[u64; W]| (0..W).rev().find(|&i| x[i] != y[i]).is_none_or(|i| x[i] > y[i]);
        let mut r = [0u64; W];
        let neg;
        if sp == sc {
            let mut carry = 0u128;
            for i in 0..W {
                let t = p[i] as u128 + q[i] as u128 + carry;
                r[i] = t as u64;
                carry = t >> 64;
            }
            neg = sp;
        } else {
            let (x, y, s) = if ge(&p, &q) { (&p, &q, sp) } else { (&q, &p, sc) };
            let mut borrow = 0i128;
            for i in 0..W {
                let t = x[i] as i128 - y[i] as i128 - borrow;
                r[i] = t as u64;
                borrow = (t < 0) as i128;
            }
            neg = s;
            if r.iter().all(|&w| w == 0) {
                return 0.0;
            }
        }
        // Round r * 2^BASE to 53 bits (or to 2^-1074), ties to even.
        let top = (0..W).rev().find(|&i| r[i] != 0).map(|i| i * 64 + 63 - r[i].leading_zeros() as usize).unwrap() as i32;
        let vexp = top + BASE;
        let lsb = (vexp - 52).max(-1074);
        let cut = (lsb - BASE) as usize; // bits below this go
        let bit = |i: usize| (r[i / 64] >> (i % 64)) & 1;
        let mut q53: u64 = 0;
        for i in (cut..=top as usize).rev() {
            q53 = (q53 << 1) | bit(i);
        }
        let half = cut > 0 && bit(cut - 1) == 1;
        let rest = (0..cut.saturating_sub(1)).any(|i| bit(i) == 1);
        if half && (rest || q53 & 1 == 1) {
            q53 += 1;
        }
        let v = q53 as f64 * p2(lsb.max(-1022)) * if lsb < -1022 { p2(lsb + 1022) } else { 1.0 };
        if neg { -v } else { v }
    }

    #[test]
    fn hex_floats_parse_exactly() {
        assert_eq!(hf("0x1.921fb54442d18p1"), std::f64::consts::PI);
        assert_eq!(hf("-0x1.0p-6"), -1.0 / 64.0);
        assert_eq!(hf("0x1p-1074"), f64::from_bits(1));
        assert_eq!(hf("0x0.000p+0"), 0.0);
        assert_eq!(hf("0x1.fffffffffffffp1023"), f64::MAX);
        assert_eq!(hf("0x1.0000000014p5").to_bits(), 0x4040_0000_0001_4000);
        assert_eq!(hf("0x2.09c0fe2d4c44p-12"), hf("0x1.04e07f16a622p-11"));
    }

    #[test]
    fn dyadic_round_trips_and_rounds_to_nearest_even() {
        for x in [1.0, -3.5, 1e-310, 5e-324, f64::MAX, 0.1, -0.0] {
            assert_eq!(F128::from_f64(x).to_f64().to_bits(), x.to_bits());
        }
        // 1 + 2^-53 exactly is a tie: it rounds to 1 (even); a hair above rounds up.
        let tie = F128::c(false, -127, (1u128 << 127) | (1u128 << 74));
        assert_eq!(tie.to_f64(), 1.0);
        let above = F128::c(false, -127, (1u128 << 127) | (1u128 << 74) | 1);
        assert_eq!(above.to_f64(), 1.0 + f64::EPSILON);
        // A tie at an odd last bit rounds up.
        let odd = F128::c(false, -127, (1u128 << 127) | (1u128 << 75) | (1u128 << 74));
        assert_eq!(odd.to_f64(), 1.0 + 2.0 * f64::EPSILON);
        // Subnormal: 1.5 * 2^-1074 rounds to 2 * 2^-1074 (even), 1.25 * 2^-1074 to 2^-1074.
        assert_eq!(F128::c(false, -1075, 3).to_f64().to_bits(), 2);
        assert_eq!(F128::c(false, -1076, 5).to_f64().to_bits(), 1);
    }

    #[test]
    fn fused_multiply_add_rounds_once() {
        // (1 + 2^-52)(1 - 2^-52) - 1 = -2^-104: lost to two roundings, kept by one.
        let a = 1.0 + f64::EPSILON;
        let b = 1.0 - f64::EPSILON;
        assert_eq!(fused_mul_add(a, b, -1.0), -(p2(-104)));
        assert_eq!(a * b - 1.0, 0.0);
        // Exact products and sums.
        assert_eq!(fused_mul_add(3.0, 4.0, 5.0), 17.0);
        assert_eq!(fused_mul_add(-3.0, 4.0, 12.0).to_bits(), 0.0f64.to_bits());
        assert_eq!(fused_mul_add(0.1, 10.0, -1.0), 5.551115123125783e-17);
        // Subnormal results, overflow and special values.
        assert_eq!(fused_mul_add(1e-300, 1e-20, 0.0), 1e-320);
        assert_eq!(fused_mul_add(f64::MAX, 2.0, -f64::MAX), f64::MAX);
        assert!(fused_mul_add(f64::INFINITY, 0.0, 1.0).is_nan());
        assert_eq!(fused_mul_add(2.0, 3.0, f64::INFINITY), f64::INFINITY);
        // x * y is finite in exact arithmetic, so the infinite z is the answer, even where the rounded product
        // overflows to the other infinity (x * y + z would be NaN).
        assert_eq!(fused_mul_add(f64::MAX, 2.0, f64::NEG_INFINITY), f64::NEG_INFINITY);
        assert_eq!(fused_mul_add(-f64::MAX, 2.0, f64::INFINITY), f64::INFINITY);
        assert_eq!(fused_mul_add(1e300, -1e300, f64::INFINITY), f64::INFINITY);
        assert!(fused_mul_add(f64::MAX, 2.0, f64::NAN).is_nan());
        assert_eq!(fused_mul_add(0.0, 5.0, f64::NEG_INFINITY), f64::NEG_INFINITY);
        // Ties go to even, and a hair past a tie rounds away.
        assert_eq!(fused_mul_add(1.0 + f64::EPSILON, 1.0, f64::EPSILON / 2.0), 1.0 + 2.0 * f64::EPSILON);
        assert_eq!(fused_mul_add(1.0, 1.0, f64::EPSILON / 2.0), 1.0);
        assert_eq!(fused_mul_add(1.0, 1.0, f64::from_bits((f64::EPSILON / 2.0).to_bits() + 1)), 1.0 + f64::EPSILON);
        // A product that sits on a tie is pushed off it by a z far below: its bits are a sticky bit.
        let (x, y) = (1.0 + p2(-26), 1.0 + p2(-27));
        let tie_down = 1.0 + p2(-26) + p2(-27);
        assert_eq!(fused_mul_add(x, y, 0.0), tie_down);
        assert_eq!(fused_mul_add(x, y, p2(-200)), tie_down + f64::EPSILON);
        assert_eq!(fused_mul_add(x, y, -(p2(-200))), tie_down);
        assert_eq!(fused_mul_add(-x, y, -(p2(-200))), -(tie_down + f64::EPSILON));
        // A product far above z still feels z's sign past the rounding point.
        assert_eq!(fused_mul_add(1.0, 1.0, -(p2(-200))), 1.0);
        assert_eq!(fused_mul_add(1.0, 1.0, -(p2(-54))), 1.0);
        assert_eq!(fused_mul_add(1.0, 1.0, -(p2(-54) + p2(-106))), 1.0 - f64::EPSILON / 2.0);
        assert_eq!(fused_mul_add(1.0 + f64::EPSILON, 1.0 + f64::EPSILON, p2(-300)), 1.0 + 2.0 * f64::EPSILON);
        // Against exact big-integer arithmetic on seeded inputs (not the host's mul_add: MinGW's fma is wrong on
        // some inputs, -3.7275648474619707e-51 * 3.0261999441573203e-52 + its rounded negation for one).
        assert_eq!(fused_mul_add(-3.7275648474619707e-51, 3.0261999441573203e-52, 3.7275648474619707e-51 * 3.0261999441573203e-52), -7.012956630650947e-119);
        let mut s = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = || {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            s
        };
        for _ in 0..50_000 {
            let a = f64::from_bits(next() & 0xbfff_ffff_ffff_ffff | 0x3000_0000_0000_0000);
            let b = f64::from_bits(next() & 0xbfff_ffff_ffff_ffff | 0x3000_0000_0000_0000);
            let c = f64::from_bits((next() & 0x8fff_ffff_ffff_ffff) | 0x3000_0000_0000_0000);
            assert_eq!(fused_mul_add(a, b, c).to_bits(), exact_fma(a, b, c).to_bits(), "{a:e} {b:e} {c:e}");
            assert_eq!(fused_mul_add(a, b, -a * b).to_bits(), exact_fma(a, b, -a * b).to_bits(), "{a:e} {b:e}");
            let d = f64::from_bits(next() & 0x800f_ffff_ffff_ffff | 0x0010_0000_0000_0000);
            assert_eq!(fused_mul_add(a, d, c).to_bits(), exact_fma(a, d, c).to_bits(), "{a:e} {d:e} {c:e}");
            let tiny = f64::from_bits(next() & 0x800f_ffff_ffff_ffff);
            assert_eq!(fused_mul_add(d, 0.5, tiny).to_bits(), exact_fma(d, 0.5, tiny).to_bits(), "{d:e} {tiny:e}");
        }
    }
}
