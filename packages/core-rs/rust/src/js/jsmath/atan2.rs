// SPDX-License-Identifier: MIT
//! `Math.atan2` (and through it `Math.atan`), correctly rounded.
//!
//! Ported from CORE-MATH (https://core-math.gitlabpages.inria.fr/), src/binary64/atan2/atan2.c and tint.h at
//! core-math 8ef826f5, under the MIT license:
//!
//! > Copyright (c) 2024-2026 Paul Zimmermann and Alexei Sibidanov
//! > Copyright (c) 2026 eth100tx
//! >
//! > This file is part of the CORE-MATH project (https://core-math.gitlabpages.inria.fr/).
//! >
//! > Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated
//! > documentation files (the "Software"), to deal in the Software without restriction, including without limitation
//! > the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and
//! > to permit persons to whom the Software is furnished to do so, subject to the following conditions:
//! >
//! > The above copyright notice and this permission notice shall be included in all copies or substantial portions
//! > of the Software.
//! >
//! > THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO
//! > THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
//! > AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF
//! > CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS
//! > IN THE SOFTWARE.
//!
//! The rational approximation behind the accurate pass was designed by Silviu-Ioan Filip (CORE-MATH's note). A fast
//! pass by a table of atan(i/64) with two Ziv tests, then a 192-bit pass (`Tint`). The original's fused multiply-adds
//! are `fused_mul_add` here (one rounding, in software); its floating-point flag handling (errno and the underflow
//! flag) has no JavaScript meaning and is left out. Where the original would print "Unexpected worst-case" and exit,
//! this one returns the rounding it has (CORE-MATH's tests found no such case).

use super::fp::{fused_mul_add, h};

const PI_H: f64 = h!("0x1.921fb54442d18p+1");
const PI_L: f64 = h!("0x1.1a62633145c07p-53");
const PI_OVER2_H: f64 = h!("0x1.921fb54442d18p+0");
const PI_OVER2_L: f64 = h!("0x1.1a62633145c07p-54");

/// (-1)^sgn * (h/2^64 + m/2^128 + l/2^192) * 2^ex; zero is h = m = l = 0, else h's top bit is set.
#[derive(Clone, Copy, Debug)]
struct Tint {
    h: u64,
    m: u64,
    l: u64,
    ex: i64,
    sgn: u64,
}

impl Tint {
    const fn k(h: u64, m: u64, l: u64, ex: i64, sgn: u64) -> Tint {
        Tint { h, m, l, ex, sgn }
    }
    #[inline]
    fn hi(&self) -> u128 {
        ((self.h as u128) << 64) | self.m as u128
    }
    #[inline]
    fn set_hi(&mut self, v: u128) {
        self.h = (v >> 64) as u64;
        self.m = v as u64;
    }
}

const ZERO: Tint = Tint::k(0, 0, 0, -1076, 0);
const ONE: Tint = Tint::k(0x8000000000000000, 0, 0, 1, 0);
const PI: Tint = Tint::k(0xc90fdaa22168c234, 0xc4c6628b80dc1cd1, 0x29024e088a67cc74, 2, 0);
const PI2: Tint = Tint::k(0xc90fdaa22168c234, 0xc4c6628b80dc1cd1, 0x29024e088a67cc74, 1, 0);

/// a * b, with error < 10 ulps.
fn mul_tint(a: &Tint, b: &Tint) -> Tint {
    let mut r = Tint { h: 0, m: 0, l: 0, ex: a.ex + b.ex, sgn: a.sgn ^ b.sgn };
    let (ah, am, al) = (a.h as u128, a.m as u128, a.l as u128);
    let (bh, bm, bl) = (b.h as u128, b.m as u128, b.l as u128);
    let rh = ah * bh;
    let rm1 = ah * bm;
    let rm2 = am * bh;
    let mut rl1 = ah * bl;
    let rl2 = am * bm;
    let rl3 = al * bh;
    r.h = (rh >> 64) as u64;
    r.m = rh as u64;
    r.l = rm1 as u64;
    let mut h = (rm1 >> 64) as u64;
    r.m = r.m.wrapping_add(h);
    r.h = r.h.wrapping_add((r.m < h) as u64);
    let mut l = rm2 as u64;
    h = (rm2 >> 64) as u64;
    r.l = r.l.wrapping_add(l);
    let mut cm = (r.l < l) as u64;
    r.m = r.m.wrapping_add(h);
    r.h = r.h.wrapping_add((r.m < h) as u64);
    rl1 = (rl1 >> 64) + (rl2 >> 64) + (rl3 >> 64);
    l = rl1 as u64;
    cm = cm.wrapping_add((rl1 >> 64) as u64);
    r.l = r.l.wrapping_add(l);
    cm = cm.wrapping_add((r.l < l) as u64);
    r.m = r.m.wrapping_add(cm);
    r.h = r.h.wrapping_add((r.m < cm) as u64);
    if r.h >> 63 == 0 {
        r.h = (r.h << 1) | (r.m >> 63);
        r.m = (r.m << 1) | (r.l >> 63);
        r.l <<= 1;
        r.ex -= 1;
    }
    r
}

#[inline]
fn tint_zero_p(a: &Tint) -> bool {
    a.h == 0
}

/// Compares |a| and |b|.
fn cmp_tint_abs(a: &Tint, b: &Tint) -> i32 {
    if tint_zero_p(a) {
        return if tint_zero_p(b) { 0 } else { -1 };
    }
    if tint_zero_p(b) {
        return 1;
    }
    use std::cmp::Ordering::*;
    let c = match a.ex.cmp(&b.ex).then(a.hi().cmp(&b.hi())).then(a.l.cmp(&b.l)) {
        Less => -1,
        Equal => 0,
        Greater => 1,
    };
    c
}

/// b's significand shifted right by k bits.
fn rshift(b: &Tint, k: u64) -> (u128, u64) {
    let (bh, bl) = (b.hi(), b.l);
    match k {
        0 => (bh, bl),
        1..=63 => (bh >> k, ((bh << (64 - k)) as u64) | (bl >> k)),
        64 => (bh >> 64, bh as u64),
        65..=127 => (bh >> k, (bh >> (k - 64)) as u64),
        128..=191 => (0, (bh >> (k - 64)) as u64),
        _ => (0, 0),
    }
}

/// b's significand shifted left by k bits.
fn lshift(bh: u128, bl: u64, k: u64) -> (u128, u64) {
    match k {
        0 => (bh, bl),
        1..=63 => ((bh << k) | (bl >> (64 - k)) as u128, bl << k),
        64 => ((bh << 64) | bl as u128, 0),
        65..=127 => ((bh << k) | ((bl as u128) << (k - 64)), 0),
        128..=191 => ((bl as u128) << (k - 64), 0),
        _ => (0, 0),
    }
}

fn clz192(h: u128, l: u64) -> u64 {
    let th = (h >> 64) as u64;
    if th != 0 {
        th.leading_zeros() as u64
    } else if h != 0 {
        64 + (h as u64).leading_zeros() as u64
    } else {
        128 + l.leading_zeros() as u64
    }
}

/// a + b, with error <= 2 ulps.
fn add_tint(a: &Tint, b: &Tint) -> Tint {
    let (a, b) = match cmp_tint_abs(a, b) {
        0 => {
            if a.sgn ^ b.sgn != 0 {
                return ZERO;
            }
            let mut r = *a;
            r.ex += 1;
            return r;
        }
        -1 => (b, a),
        _ => (a, b),
    };
    let mut r = Tint { sgn: a.sgn, ..*a };
    let sh = (a.ex - b.ex) as u64;
    let (mut th_, mut tl) = rshift(b, sh);
    if a.sgn ^ b.sgn != 0 {
        tl = a.l.wrapping_sub(tl);
        th_ = a.hi().wrapping_sub(th_).wrapping_sub((tl > a.l) as u128);
        let ex = clz192(th_, tl);
        if ex <= 1 || sh == 0 {
            let (rh, rl) = lshift(th_, tl, ex);
            r.set_hi(rh);
            r.l = rl;
            r.ex = a.ex - ex as i64;
        } else {
            let (bh2, bl2) = lshift(b.hi(), b.l, ex - sh);
            let (ah2, al2) = lshift(a.hi(), a.l, ex);
            let tl2 = al2.wrapping_sub(bl2);
            let th2 = ah2.wrapping_sub(bh2).wrapping_sub((tl2 > al2) as u128);
            let ex1 = clz192(th2, tl2);
            let (rh, rl) = lshift(th2, tl2, ex1);
            r.set_hi(rh);
            r.l = rl;
            r.ex = a.ex - (ex + ex1) as i64;
        }
    } else {
        let ah = a.hi();
        let al = a.l;
        let rl = al.wrapping_add(tl);
        let cl = (rl < al) as u128;
        let mut rh = ah.wrapping_add(th_);
        let mut ch = (rh < ah) as u128;
        rh = rh.wrapping_add(cl);
        ch += (rh < cl) as u128;
        if ch != 0 {
            r.ex = a.ex + 1;
            r.l = ((rh << 63) as u64) | (rl >> 1);
            r.set_hi((ch << 127) | (rh >> 1));
        } else {
            r.ex = a.ex;
            r.set_hi(rh);
            r.l = rl;
        }
    }
    r.sgn = a.sgn;
    r
}

/// x, exactly (x is finite and not zero).
fn tint_fromd(x: f64) -> Tint {
    let u = x.to_bits();
    let sgn = u >> 63;
    let ax = u & 0x7fff_ffff_ffff_ffff;
    let e = (ax >> 52) as i64;
    if e != 0 {
        Tint { h: (1u64 << 63) | (ax << 11), m: 0, l: 0, ex: e - 0x3fe, sgn }
    } else {
        let z = ax.leading_zeros() as i64;
        Tint { h: ax << z, m: 0, l: 0, ex: -0x3f2 - z, sgn }
    }
}

/// The correctly rounded quotients the accurate pass can't round, found by CORE-MATH (0 when (y, x) is not one).
fn exceptions(y: f64, x: f64) -> f64 {
    let subnormal = y.abs() < h!("0x1p-1022");
    let scale = if subnormal { h!("0x1p+64") } else { 1.0 };
    let vy = (y * scale).to_bits();
    let vx = (x * scale).to_bits();
    for t in EXCEPTIONS.iter() {
        let dy = vy.wrapping_sub(t[0].to_bits());
        let dx = vx.wrapping_sub(t[1].to_bits());
        if x > 0.0 && (dy << 12) == 0 && (dx << 12) == 0 && (dy << 1) == (dx << 1) {
            return y / x;
        }
    }
    0.0
}

/// a rounded to the nearest double; err bounds the error on a.l in ulps (0 when a holds a double).
fn tint_tod(a: &Tint, err: u64, y: f64, x: f64) -> f64 {
    if a.ex >= 1025 {
        return if a.sgn != 0 { f64::NEG_INFINITY } else { f64::INFINITY };
    }
    let tiny = h!("0x1p-1074");
    if a.ex <= -1074 {
        if a.ex < -1074 {
            return (if a.sgn != 0 { -tiny } else { tiny }) * 0.5;
        }
        let mid = a.h == (1u64 << 63) && a.m == 0 && a.l == 0;
        return (if a.sgn != 0 { -tiny } else { tiny }) * if mid { 0.5 } else { 0.75 };
    }
    let (mut hh, mut mm, mut ll) = (a.h, a.m, a.l);
    let mut ex = a.ex;
    let mut low = hh & 0x7ff;
    if (mm == 0 || !mm == 0)
        && ((mm == 0 && (low == 0 || low == 0x400) && ll < err) || (!mm == 0 && (low == 0x3ff || low == 0x7ff) && !ll < err))
    {
        let ret = exceptions(y, x);
        if ret != 0.0 {
            return ret;
        }
    }
    if ex <= -1022 {
        let sh = (-1021 - ex) as u32;
        ll = (mm << (64 - sh)) | (ll >> sh) | (ll > 0) as u64;
        mm = (hh << (64 - sh)) | (mm >> sh);
        hh >>= sh;
        low = hh & 0x7ff;
        ex += sh as i64;
    }
    let mut h = (hh >> 11) as f64;
    let l = if err == 0 {
        0.0
    } else if low < 0x400 {
        0.25
    } else if low > 0x400 {
        0.75
    } else if mm == 0 && ll == 0 {
        0.5
    } else {
        0.75
    };
    let s = if a.sgn != 0 { -1.0 } else { 1.0 };
    // l * s and s * h are exact, so this is the original's fused_mul_add(l, s, s * h).
    h = fused_mul_add(l, s, s * h);
    h *= h!("0x1p-52");
    h * f64::from_bits(1.0f64.to_bits().wrapping_add(((ex - 1) as u64) << 52))
}

/// An approximation of 1/A (absolute error < 2^-103.9 when 1 <= r <= 2).
fn inv_tint(a_t: &Tint) -> Tint {
    let mut a = tint_tod(a_t, 0, 0.0, 0.0);
    let subnormal = a.abs() < h!("0x1p-1022");
    if subnormal {
        a *= h!("0x1p53");
    }
    let mut r = tint_fromd(1.0 / a);
    if subnormal {
        r.ex += 53;
    }
    let mut q = mul_tint(a_t, &r);
    q.sgn = 1 - q.sgn;
    q = add_tint(&ONE, &q);
    q = mul_tint(&r, &q);
    add_tint(&r, &q)
}

/// b / a, with relative error < 2^-185.53.
fn div_tint(b: &Tint, a: &Tint) -> Tint {
    let y = inv_tint(a);
    let r = mul_tint(&y, b);
    let mut z = mul_tint(a, &r);
    z.sgn = 1 - z.sgn;
    z = add_tint(b, &z);
    z = mul_tint(&y, &z);
    add_tint(&r, &z)
}

fn div_tint_d(b: f64, a: f64) -> Tint {
    div_tint(&tint_fromd(b), &tint_fromd(a))
}

fn atan2_accurate(y: f64, x: f64) -> f64 {
    let t = y / x;
    if t == 0.0 {
        if x > 0.0 {
            return t;
        }
        return if y > 0.0 { PI_H + PI_L } else { -PI_H - PI_L };
    }
    let mut corr = fused_mul_add(t, x, -y);
    if corr == 0.0 && x > 0.0 && t.abs() <= h!("0x1.d12ed0af1a27fp-27") {
        if y.abs() >= h!("0x1p-915") {
            return fused_mul_add(t, h!("-0x1p-54"), t);
        }
        corr = fused_mul_add(t * h!("0x1p105"), x, -y * h!("0x1p105"));
        if corr == 0.0 {
            return fused_mul_add(t, h!("-0x1p-54"), t);
        }
    }
    let inv = y.abs() > x.abs();
    let mut z = if inv { div_tint_d(x, y) } else { div_tint_d(y, x) };
    if !inv && x > 0.0 && z.ex <= -96 {
        // As the original writes it.
        z.l = z.l.wrapping_sub(2);
        z.m = z.m.wrapping_sub((z.l < 2) as u64);
        z.h = z.h.wrapping_sub((z.m < 1) as u64);
        return tint_tod(&z, 1, y, x);
    }
    let sz = z.sgn;
    z.sgn = 0;
    let mut p = P[29];
    let mut q = Q[29];
    for i in (0..=28).rev() {
        p = mul_tint(&p, &z);
        q = mul_tint(&q, &z);
        p = add_tint(&p, &P[i]);
        q = add_tint(&q, &Q[i]);
    }
    p = mul_tint(&p, &z);
    z = div_tint(&p, &q);
    let mut err = 662;
    z.sgn = sz;
    if inv {
        if z.sgn == 0 {
            z.sgn = 1;
            z = add_tint(&PI2, &z);
        } else {
            z = add_tint(&PI2, &z);
            z.sgn = 1;
        }
        err = 524;
    }
    if x < 0.0 {
        if z.sgn == 0 {
            z.sgn = 1;
            z = add_tint(&PI, &z);
            z.sgn = 1;
        } else {
            z = add_tint(&PI, &z);
        }
        err = 266;
    }
    tint_tod(&z, err, y, x)
}

/// FastTwoSum: (s, e) with s + e = x + y exactly when |x| >= |y|.
#[inline]
fn fasttwosum(x: f64, y: f64) -> (f64, f64) {
    let s = x + y;
    let z = s - x;
    (s, y - z)
}

#[inline]
fn fastsum(xh: f64, xl: f64, yh: f64, yl: f64) -> (f64, f64) {
    let (sh, sl) = fasttwosum(xh, yh);
    (sh, (xl + yl) + sl)
}

fn atan2_special(y0: f64, x0: f64) -> f64 {
    let (iy, ix) = (y0.to_bits(), x0.to_bits());
    let (aiy, aix) = (iy << 1, ix << 1);
    if aiy >= 0x7ffu64 << 53 || aix >= 0x7ffu64 << 53 {
        if aiy > 0x7ffu64 << 53 || aix > 0x7ffu64 << 53 {
            return f64::NAN;
        }
        if aiy == 0x7ffu64 << 53 && aix == 0x7ffu64 << 53 {
            const FINF: [[f64; 2]; 2] = [[h!("0x1p-55"), h!("0x1.921fb54442d18p-1")], [h!("0x1p-54"), h!("0x1.2d97c7f3321d2p+1")]];
            let f = FINF[(ix >> 63) as usize];
            return f[1].copysign(y0) + f[0].copysign(y0);
        }
        if aix == 0x7ffu64 << 53 {
            if x0 < 0.0 {
                return PI_H.copysign(y0) + PI_L.copysign(y0);
            }
            return 0.0f64.copysign(y0);
        }
        return PI_OVER2_H.copysign(y0) + PI_OVER2_L.copysign(y0);
    }
    if aiy == 0 || aix == 0 {
        if aiy == 0 && aix == 0 {
            if ix == 0 {
                return y0;
            }
            return if iy == 0 { PI_H + PI_L } else { -PI_H - PI_L };
        }
        if aiy == 0 {
            if x0 > 0.0 {
                return y0 / x0;
            }
            return if iy >> 63 == 0 { PI_H + PI_L } else { -PI_H - PI_L };
        }
        return if y0 > 0.0 { PI_OVER2_H + PI_OVER2_L } else { -PI_OVER2_H - PI_OVER2_L };
    }
    0.0
}

/// `Math.atan2(y, x)`, correctly rounded.
pub fn atan2(y0: f64, x0: f64) -> f64 {
    const MASK: u64 = 0x7fff_ffff_ffff_ffff;
    const O: [[f64; 2]; 8] = [
        [0.0, 0.0],
        [h!("0x1.921fb54442d18p+0"), h!("0x1.1a62633145c07p-54")],
        [0.0, 0.0],
        [h!("-0x1.921fb54442d18p+0"), h!("-0x1.1a62633145c07p-54")],
        [h!("0x1.921fb54442d18p+1"), h!("0x1.1a62633145c07p-53")],
        [h!("0x1.921fb54442d18p+0"), h!("0x1.1a62633145c07p-54")],
        [h!("-0x1.921fb54442d18p+1"), h!("-0x1.1a62633145c07p-53")],
        [h!("-0x1.921fb54442d18p+0"), h!("-0x1.1a62633145c07p-54")],
    ];
    let (iy, ix) = (y0.to_bits(), x0.to_bits());
    let aiy = iy & MASK;
    if aiy == 0 || aiy >= 0x7ffu64 << 52 {
        return atan2_special(y0, x0);
    }
    let aix = ix & MASK;
    if aix == 0 || aix >= 0x7ffu64 << 52 {
        return atan2_special(y0, x0);
    }
    let (ax, ay) = (x0.abs(), y0.abs());
    let (mut x, mut y) = (ax.max(ay), ax.min(ay));
    let (sy, sx) = (iy >> 63, ix >> 63);
    let gt = (aix < aiy) as u64;
    let dxy = aix.wrapping_sub(aiy) ^ gt.wrapping_neg();
    if dxy >= 53u64 << 52 {
        return atan2_accurate(y0, x0);
    }
    let sgn = if (gt ^ sx ^ sy) != 0 { -1.0 } else { 1.0 };
    let kw = (sx << 2 | sy << 1 | gt) as usize;
    let jj = (y / x + (2.0 + 1.0 / 128.0)).to_bits();
    let jt = ((jj >> (52 - 7)) & 127) as usize;
    let mut fh = F2[jt][1] * sgn;
    let mut fl = F2[jt][0] * sgn;
    fh += O[kw][0];
    fl += O[kw][1];
    if x < h!("0x1p-917") {
        x *= h!("0x1p917");
        y *= h!("0x1p917");
    }
    if x > h!("0x1p1022") && jt != 0 {
        x *= h!("0x1p-1");
        y *= h!("0x1p-1");
    }
    let t0 = T2[jt];
    let zn = fused_mul_add(-t0, x, y);
    let zd = fused_mul_add(t0, y, x);
    let mut z = zn / zd;
    const B: [f64; 3] = [h!("-0x1.55555555554d2p-2"), h!("0x1.999999860e1cap-3"), h!("-0x1.248ad469844a1p-3")];
    let mut z2 = z * z;
    z *= sgn;
    let dz = (z * z2) * (B[0] + z2 * (B[1] + z2 * B[2]));
    let mut eps = z.abs() * h!("0x1.051p-51") + h!("0x1p-90");
    let (rh, zl0) = fasttwosum(fh, z);
    let rl = (fl + dz) + zl0;
    let mut lb = rh + (rl - eps);
    let mut ub = rh + (rl + eps);
    if lb != ub {
        let mut dh = y * t0;
        let mut dl = fused_mul_add(y, t0, -dh);
        let (dh2, e) = fasttwosum(x, dh);
        dh = dh2;
        let rdh = 1.0 / dh;
        dl += e;
        let mut nh = x * t0;
        let mut nl = fused_mul_add(x, t0, -nh);
        let dt = y - nh;
        let y1 = dt + nh;
        if y1 == y {
            (nh, nl) = fasttwosum(dt, -nl);
        } else {
            (nh, nl) = fasttwosum(dt, (y - y1) - nl);
        }
        let mut zh = nh * rdh;
        z2 = zh * zh;
        let mut zl = rdh * (fused_mul_add(dh, -zh, nh) + (nl - (nh * rdh) * dl));
        const B2: [f64; 4] =
            [h!("-0x1.5555555555555p-2"), h!("0x1.999999999755ep-3"), h!("-0x1.24924883596f8p-3"), h!("0x1.c6f7d73531bc2p-4")];
        zl += zh * z2 * ((B2[0] + z2 * B2[1]) + (z2 * z2) * (B2[2] + z2 * B2[3]));
        zh *= sgn;
        zl *= sgn;
        eps = h!("0x1.4p-50") * (zh.abs() * z2 + h!("0x1p-51"));
        (fh, fl) = fastsum(fh, fl, zh, zl);
        lb = fh + (fl - eps);
        ub = fh + (fl + eps);
        if lb != ub {
            return atan2_accurate(y0, x0);
        }
    }
    ub
}

// The tables, as CORE-MATH prints them.
static P: [Tint; 30] = [
    Tint::k(0x82703f8b53112eca, 0x71ce6279d467aa45, 0x19c9b28466b6fc0, -10, 0),
    Tint::k(0xb3cf74b427d53e03, 0xee590b839e751890, 0xf2570b12bcb2381a, -8, 0),
    Tint::k(0xb08498b17b88c39a, 0x11e37821d784d8fa, 0x2795b14b84b9d78c, -6, 0),
    Tint::k(0xfd4baa7bb52b0d83, 0xb25425beb0a04dc3, 0x92008d9fb34b68ff, -5, 0),
    Tint::k(0x96541948b85fb386, 0xe0b815ace425a859, 0xbeca17c69bb4f7a0, -3, 0),
    Tint::k(0x96aaa5d4baffc590, 0xf23db783b6e4ce55, 0x2c54e054d3b69f7e, -2, 0),
    Tint::k(0x83cd41b5fa862b11, 0xad8f9d6e3eb9d833, 0x4ef470d801fa03ca, -1, 0),
    Tint::k(0xcbbc7752197cc106, 0xbc66cfb3edefa6e3, 0x568b2f9e4feb8910, -1, 0),
    Tint::k(0x8cf8f7c585767042, 0xcd92a5b9ac13d8c8, 0x43bd4a023dbe04d, 0, 0),
    Tint::k(0xafdc36d6b36139bf, 0x11df63474e3859d4, 0x42b30b2c089a2b6c, 0, 0),
    Tint::k(0xc6f8fb1463822519, 0x2f9f04cf55c10377, 0x1c44675c6d483606, 0, 0),
    Tint::k(0xcce79f10f754e315, 0x91ce47edcbc8a4ee, 0xb2a6f721ac656b42, 0, 0),
    Tint::k(0xc090384dbd77132e, 0x1dfb4d9a1d595de7, 0xe506ca899a394f70, 0, 0),
    Tint::k(0xa556ac9eee25e867, 0xd84dafa25141d203, 0xf1c7c2a5156b3ec3, 0, 0),
    Tint::k(0x81bd2677ddfcbc38, 0x1df33f27dbb60939, 0xcb4c2c73286a6c29, 0, 0),
    Tint::k(0xb9ed12169d72e8d9, 0xc81d95dcef13c227, 0x974b95796b93c332, -1, 0),
    Tint::k(0xf2df6da875b666fa, 0xc29dd3a69c274c65, 0x83b9260976c8f0c5, -2, 0),
    Tint::k(0x902d34d4db910ed8, 0x6f3ecddfd6af0a9f, 0x8e950d7e70a8e9b2, -2, 0),
    Tint::k(0x9aefa41961ce1207, 0xacd0317666753751, 0x3eaf42a53fcc6534, -3, 0),
    Tint::k(0x95db9977c5e6e263, 0x85367a63fab8a720, 0xfc2b63bd115998d8, -4, 0),
    Tint::k(0x817cb6d8236d5f4d, 0x70c7815f28909d9b, 0xc54e97155d12158, -5, 0),
    Tint::k(0xc5eec4228c352098, 0x789e56be1dee9b67, 0xba25bda81292ccc1, -7, 0),
    Tint::k(0x840c38ccfcb5dc64, 0xb55a44095bf7f312, 0x6668b8792d4ecd08, -8, 0),
    Tint::k(0x97074af7b286b19e, 0xc20aac21f3130f1d, 0x369e9fdbdd48528a, -10, 0),
    Tint::k(0x9054011c32d4b7a5, 0xc68d3c5d525f4af4, 0xeeb3c98615dee188, -12, 0),
    Tint::k(0xdddb4a2eaab2bb15, 0x753761a8f0e9aa8d, 0x3f20620cd3e075bb, -15, 0),
    Tint::k(0x80ef9a1b3e59abe5, 0x18e6afe0651fdf49, 0xd1c0329e6a702d9d, -17, 0),
    Tint::k(0xca16dd49cd30854c, 0xbad8ca379401027c, 0x1fc7f47985486f16, -21, 0),
    Tint::k(0xa0ba01b8742ba801, 0xe6dc14a9516d7f04, 0x1f5303d878905d2f, -25, 0),
    Tint::k(0x9c0440896ce6515c, 0xcf3470fa7f10ac3, 0xa9dc80682c111a9d, -59, 1),
];
static Q: [Tint; 30] = [
    Tint::k(0x82703f8b53112eca, 0x71ce6279d467aa45, 0x19c9b28466b6fc0, -10, 0),
    Tint::k(0xb3cf74b427d53e03, 0xee590b839e751890, 0xf2570b12bcb238cf, -8, 0),
    Tint::k(0xb33c44af0d43c9e8, 0xf4426f84614701db, 0x979e49dc5b858442, -6, 0),
    Tint::k(0x8264d256f0bf4d61, 0xee21431cc0f29764, 0xce0cc1b593ac9952, -4, 0),
    Tint::k(0x9d97c4947687b2ee, 0xef4087c49dde5229, 0x742bc6e02bfb6df8, -3, 0),
    Tint::k(0xa0f888dc7aab949e, 0xf623f19ac413db23, 0x854744a164f70ecd, -2, 0),
    Tint::k(0x8fd9c7172ab0828e, 0x1a9f72fadafc3dfb, 0xaf96a180ea297178, -1, 0),
    Tint::k(0xe38168b78a51ee15, 0x604a47815c8091eb, 0x9faaa42312e8eb30, -1, 0),
    Tint::k(0xa164ccdbb65ee133, 0xe623433c5e086402, 0xcb228afd335a245f, 0, 0),
    Tint::k(0xced0c0cbe44fac2f, 0xd7c2adfc7c5dda9e, 0xa22b4a311cf5a5b1, 0, 0),
    Tint::k(0xf0e6660438c90371, 0x3dca1a0f58f0d943, 0x8a92b9de68c4488c, 0, 0),
    Tint::k(0x8000000000000000, 0x0, 0x0, 1, 0),
    Tint::k(0xf8ea68f9ad849103, 0xb257e4bfc606967f, 0x818fa2816928c4aa, 0, 0),
    Tint::k(0xddc64eeee3506234, 0x47a33ea40a2b22e4, 0xa6a2c129ace2470a, 0, 0),
    Tint::k(0xb52ddfba2d37c8e2, 0x24551a9b19fa064a, 0x3d78c68b54bc3850, 0, 0),
    Tint::k(0x87ac113d26b683a1, 0x4e97756c38785b0b, 0xf75f0a4506931ba8, 0, 0),
    Tint::k(0xba065070b900f3d5, 0xe49d8f9f238f1eeb, 0x6805d48d67f1dcd9, -1, 0),
    Tint::k(0xe902d2a4bfc22441, 0x945cfe6c83a5b828, 0x519ebb457f8ccca0, -2, 0),
    Tint::k(0x84e405c915f7769b, 0xfaaf34c3c51dd39, 0xa97fa0ae99382c93, -2, 0),
    Tint::k(0x896da46c7e6cebb3, 0xe0afc0b6db3dbbf5, 0x61ccff6e78efff4, -3, 0),
    Tint::k(0x801a0c1a0dfefc92, 0xf8e0a97902e08d47, 0x81898e0b7d8ef0bc, -4, 0),
    Tint::k(0xd59d088930df07db, 0xa8cb00021849fbaf, 0xf80cc91aa0bddf89, -6, 0),
    Tint::k(0x9db56a6984b77231, 0xcf7c2074e0480959, 0x3316ecaa6aa4604e, -7, 0),
    Tint::k(0xcb7450d9d62d2e68, 0x9787b4265977d004, 0xba615cee00a841d7, -9, 0),
    Tint::k(0xe12a52e02b64b23e, 0x97c9139a8ced716c, 0x70a176ad2b5f16d2, -11, 0),
    Tint::k(0xd057b6d0900ed30d, 0x5e04bb17eb879a5e, 0x23ed135b60bea070, -13, 0),
    Tint::k(0x9b1f1ca22fef7ae5, 0x19a687f0a4073eee, 0x5a9ccbc8c14578b, -15, 0),
    Tint::k(0xaeba710f053aac3b, 0x30ea5d6fb116f775, 0x8a9bcfef5698f8f1, -18, 0),
    Tint::k(0x84b9ada076cd007d, 0x13e55006073f76b1, 0x4cf4259968228f3e, -21, 0),
    Tint::k(0xcca4b9046786937d, 0x233c1e691c127c1f, 0xf493e0b7a3de459a, -26, 0),
];
static T2: [f64; 65] = [
    h!("0x0p+0"), h!("0x1p-6"), h!("0x1p-5"), h!("0x1.8p-5"), h!("0x1p-4"), h!("0x1.4p-4"), h!("0x1.8p-4"),
    h!("0x1.cp-4"), h!("0x1p-3"), h!("0x1.2p-3"), h!("0x1.4p-3"), h!("0x1.6p-3"), h!("0x1.8p-3"), h!("0x1.ap-3"),
    h!("0x1.cp-3"), h!("0x1.ep-3"), h!("0x1p-2"), h!("0x1.1p-2"), h!("0x1.2p-2"), h!("0x1.3p-2"), h!("0x1.4p-2"),
    h!("0x1.5p-2"), h!("0x1.6p-2"), h!("0x1.7p-2"), h!("0x1.8p-2"), h!("0x1.9p-2"), h!("0x1.ap-2"), h!("0x1.bp-2"),
    h!("0x1.cp-2"), h!("0x1.dp-2"), h!("0x1.ep-2"), h!("0x1.fp-2"), h!("0x1p-1"), h!("0x1.08p-1"), h!("0x1.1p-1"),
    h!("0x1.18p-1"), h!("0x1.2p-1"), h!("0x1.28p-1"), h!("0x1.3p-1"), h!("0x1.38p-1"), h!("0x1.4p-1"),
    h!("0x1.48p-1"), h!("0x1.5p-1"), h!("0x1.58p-1"), h!("0x1.6p-1"), h!("0x1.68p-1"), h!("0x1.7p-1"),
    h!("0x1.78p-1"), h!("0x1.8p-1"), h!("0x1.88p-1"), h!("0x1.9p-1"), h!("0x1.98p-1"), h!("0x1.ap-1"),
    h!("0x1.a8p-1"), h!("0x1.bp-1"), h!("0x1.b8p-1"), h!("0x1.cp-1"), h!("0x1.c8p-1"), h!("0x1.dp-1"),
    h!("0x1.d8p-1"), h!("0x1.ep-1"), h!("0x1.e8p-1"), h!("0x1.fp-1"), h!("0x1.f8p-1"), h!("0x1p+0"),
];
static F2: [[f64; 2]; 65] = [
    [h!("0x0p+0"), h!("0x0p+0")],
    [h!("-0x1.95220c39d4dffp-53"), h!("0x1.fff555bbb73p-7")],
    [h!("0x1.2542779d776dep-53"), h!("0x1.ffd55bba976p-6")],
    [h!("-0x1.6061bbe3de53cp-53"), h!("0x1.7fb818430da4p-5")],
    [h!("-0x1.639269b0da47ep-53"), h!("0x1.ff55bb72cfep-5")],
    [h!("-0x1.4a7663af440f7p-55"), h!("0x1.3f59f0e7c55ap-4")],
    [h!("0x1.d1824d59f9e13p-53"), h!("0x1.7ee182602f1p-4")],
    [h!("0x1.bef71e5340b31p-55"), h!("0x1.be39ebe6f07cp-4")],
    [h!("0x1.b8cb225e627dp-53"), h!("0x1.fd5ba9aac2f6p-4")],
    [h!("0x1.b92de9bac94c2p-53"), h!("0x1.1e1fafb04372p-3")],
    [h!("-0x1.d3cb89e62dafdp-54"), h!("0x1.3d6eee8c6627p-3")],
    [h!("-0x1.882a55960087ap-53"), h!("0x1.5c9811e3ec27p-3")],
    [h!("0x1.1347b0b4f881dp-54"), h!("0x1.7b97b4bce5bp-3")],
    [h!("0x1.873d8079ed0d2p-53"), h!("0x1.9a6a8e96c862p-3")],
    [h!("0x1.022f621a5c1cbp-54"), h!("0x1.b90d7529260ap-3")],
    [h!("0x1.9c648d1534598p-53"), h!("0x1.d77d5df20573p-3")],
    [h!("-0x1.4ea9238610a08p-54"), h!("0x1.f5b75f92c80ep-3")],
    [h!("0x1.2c5c8e721970dp-53"), h!("0x1.09dc597d8636p-2")],
    [h!("0x1.30ca4748b1bf9p-57"), h!("0x1.18bf5a30bf178p-2")],
    [h!("-0x1.20ef9ba6dbf9p-53"), h!("0x1.278372057ef48p-2")],
    [h!("0x1.e69c5abb498d2p-53"), h!("0x1.362773707ebc8p-2")],
    [h!("0x1.a8a86f0ea9311p-54"), h!("0x1.44aa436c2af08p-2")],
    [h!("0x1.db5336feef7fp-54"), h!("0x1.530ad9951cd48p-2")],
    [h!("0x1.9636a3aa3b84p-54"), h!("0x1.614840309cfep-2")],
    [h!("0x1.1ce2a8c848b74p-55"), h!("0x1.6f61941e4defp-2")],
    [h!("-0x1.4b1bbd1ea6db3p-55"), h!("0x1.7d5604b63b3f8p-2")],
    [h!("-0x1.4925e8b916e0bp-53"), h!("0x1.8b24d394a1b28p-2")],
    [h!("0x1.9e6c988fd0a77p-56"), h!("0x1.98cd5454d6b18p-2")],
    [h!("-0x1.a49bd836a17p-53"), h!("0x1.a64eec3cc24p-2")],
    [h!("-0x1.ca3cf09c6b5f8p-53"), h!("0x1.b3a911da65c7p-2")],
    [h!("-0x1.cc1ce70934c34p-56"), h!("0x1.c0db4c94ec9fp-2")],
    [h!("0x1.2e982ddf3872ap-55"), h!("0x1.cde53432c135p-2")],
    [h!("-0x1.2ea406ee84d0fp-55"), h!("0x1.dac670561bb5p-2")],
    [h!("-0x1.de35847c81979p-53"), h!("0x1.e77eb7f175a38p-2")],
    [h!("-0x1.a3992dc382a23p-57"), h!("0x1.f40dd0b541418p-2")],
    [h!("-0x1.b32c949c9d593p-55"), h!("0x1.0039c73c1a40cp-1")],
    [h!("-0x1.d5b495f6349e6p-56"), h!("0x1.0657e94db30dp-1")],
    [h!("-0x1.f34582f6255fep-53"), h!("0x1.0c6145b5b43dcp-1")],
    [h!("0x1.ed42511e3f11dp-54"), h!("0x1.1255d9bfbd2a8p-1")],
    [h!("-0x1.1cef189ff9e7fp-54"), h!("0x1.1835a88be7c14p-1")],
    [h!("-0x1.928df287a668fp-58"), h!("0x1.1e00babdefeb4p-1")],
    [h!("-0x1.e3bde360c7ddbp-53"), h!("0x1.23b71e2cc9e6cp-1")],
    [h!("0x1.bd86313ce4fdep-54"), h!("0x1.2958e59308e3p-1")],
    [h!("-0x1.8e8a85803cc1dp-53"), h!("0x1.2ee628406cbccp-1")],
    [h!("-0x1.77ef7641c777fp-54"), h!("0x1.345f01cce37bcp-1")],
    [h!("0x1.b73ef3389d02fp-53"), h!("0x1.39c391cd41718p-1")],
    [h!("0x1.ecf8b492644fp-56"), h!("0x1.3f13fb89e96f4p-1")],
    [h!("0x1.c1125fd3810c7p-53"), h!("0x1.445065b795b54p-1")],
    [h!("0x1.2483350fe548bp-53"), h!("0x1.4978fa3269eep-1")],
    [h!("0x1.4a33dbeb3796cp-55"), h!("0x1.4e8de5bb6ec04p-1")],
    [h!("-0x1.46edd2af69483p-53"), h!("0x1.538f57b89062p-1")],
    [h!("-0x1.2bcb93b18b52ap-53"), h!("0x1.587d81f732fbcp-1")],
    [h!("0x1.0028e4bc5e7cap-57"), h!("0x1.5d58987169b18p-1")],
    [h!("0x1.ed487acaf1174p-53"), h!("0x1.6220d115d7b8cp-1")],
    [h!("-0x1.2dd4dfd7d1777p-53"), h!("0x1.66d663923e088p-1")],
    [h!("0x1.2bfe3cf3b9d79p-54"), h!("0x1.6b798920b3d98p-1")],
    [h!("-0x1.8c34d25aadef6p-56"), h!("0x1.700a7c5784634p-1")],
    [h!("-0x1.f426acf4d3bdbp-54"), h!("0x1.748978fba8e1p-1")],
    [h!("-0x1.afe57dd9ff23p-53"), h!("0x1.78f6bbd5d316p-1")],
    [h!("-0x1.54fbef0e862abp-54"), h!("0x1.7d528289fa094p-1")],
    [h!("0x1.90227758b11bap-54"), h!("0x1.819d0b7158a4cp-1")],
    [h!("0x1.16b66e7fc8b8cp-53"), h!("0x1.85d69576cc2c4p-1")],
    [h!("-0x1.55b9a5e177a1bp-55"), h!("0x1.89ff5ff57f1f8p-1")],
    [h!("0x1.c27cfaa9f7a14p-53"), h!("0x1.8e17aa99cc05cp-1")],
    [h!("0x1.1a62633145c07p-55"), h!("0x1.921fb54442d18p-1")],
];
static EXCEPTIONS: [[f64; 2]; 76] = [
    [h!("0x1.8000000000003p-51"), h!("0x1.0000000000003p+0")],
    [h!("0x1.7fffffffffffdp-51"), h!("0x1.ffffffffffffap-1")],
    [h!("0x1.dffffffffffe2p-49"), h!("0x1.3ffffffffffe2p-1")],
    [h!("0x1.4ffffffffffebp-48"), h!("0x1.bffffffffffd6p-1")],
    [h!("0x1.e00000000000fp-50"), h!("0x1.400000000000fp-1")],
    [h!("0x1.dffffffffffb5p-47"), h!("0x1.fffffffffff88p-1")],
    [h!("0x1.b00000000001bp-49"), h!("0x1.200000000001bp-1")],
    [h!("0x1.800000000000cp-50"), h!("0x1.000000000000cp-1")],
    [h!("0x1.2000000000012p-48"), h!("0x1.8000000000024p-1")],
    [h!("0x1.8000000000006p-51"), h!("0x1.0000000000006p-1")],
    [h!("0x1.7fffffffffff4p-49"), h!("0x1.fffffffffffe8p-1")],
    [h!("0x1.2000000000009p-49"), h!("0x1.8000000000012p-1")],
    [h!("0x1.e00000000001ep-49"), h!("0x1.400000000001ep-1")],
    [h!("0x1.1fffffffffff7p-49"), h!("0x1.7ffffffffffeep-1")],
    [h!("0x1.affffffffffe5p-49"), h!("0x1.1ffffffffffe5p-1")],
    [h!("0x1.7fffffffffffap-50"), h!("0x1.ffffffffffff4p-1")],
    [h!("0x1.1ffffffffffeep-48"), h!("0x1.7ffffffffffdcp-1")],
    [h!("0x1.7ffffffffffe8p-48"), h!("0x1.fffffffffffdp-1")],
    [h!("0x1.1ffffffffffe5p-47"), h!("0x1.fffffffffffb8p-1")],
    [h!("0x1.dfffffffffff1p-50"), h!("0x1.3fffffffffff1p-1")],
    [h!("0x1.5000000000015p-48"), h!("0x1.c00000000002ap-1")],
    [h!("0x1.200000000001bp-48"), h!("0x1.0000000000024p-1")],
    [h!("0x1.8000000000018p-49"), h!("0x1.0000000000018p-1")],
    [h!("0x1.e00000000004bp-48"), h!("0x1.000000000003cp-1")],
    [h!("0x1.1ffffffffff94p-45"), h!("0x1.ffffffffffeep-1")],
    [h!("0x1.7ffffffffffap-46"), h!("0x1.fffffffffff4p-1")],
    [h!("0x1.dffffffffff88p-47"), h!("0x1.3ffffffffff88p-1")],
    [h!("0x1.07fffffffffbep-46"), h!("0x1.5ffffffffff7cp-1")],
    [h!("0x1.07fffffffffdfp-47"), h!("0x1.5ffffffffffbep-1")],
    [h!("0x1.0800000000021p-47"), h!("0x1.6000000000042p-1")],
    [h!("0x1.0800000000042p-46"), h!("0x1.6000000000084p-1")],
    [h!("0x1.1ffffffffffb8p-46"), h!("0x1.7ffffffffff7p-1")],
    [h!("0x1.1ffffffffffcap-46"), h!("0x1.fffffffffff7p-1")],
    [h!("0x1.1ffffffffffdcp-47"), h!("0x1.7ffffffffffb8p-1")],
    [h!("0x1.2000000000024p-47"), h!("0x1.8000000000048p-1")],
    [h!("0x1.2000000000036p-47"), h!("0x1.0000000000048p-1")],
    [h!("0x1.2000000000048p-46"), h!("0x1.800000000009p-1")],
    [h!("0x1.200000000006cp-46"), h!("0x1.000000000009p-1")],
    [h!("0x1.37fffffffffb2p-46"), h!("0x1.9ffffffffff64p-1")],
    [h!("0x1.37fffffffffd9p-47"), h!("0x1.9ffffffffffb2p-1")],
    [h!("0x1.3800000000027p-47"), h!("0x1.a00000000004ep-1")],
    [h!("0x1.380000000004ep-46"), h!("0x1.a00000000009cp-1")],
    [h!("0x1.4ffffffffffacp-46"), h!("0x1.bffffffffff58p-1")],
    [h!("0x1.4ffffffffffd6p-47"), h!("0x1.bffffffffffacp-1")],
    [h!("0x1.500000000002ap-47"), h!("0x1.c000000000054p-1")],
    [h!("0x1.5000000000054p-46"), h!("0x1.c0000000000a8p-1")],
    [h!("0x1.67fffffffff79p-46"), h!("0x1.3ffffffffff4cp-1")],
    [h!("0x1.67fffffffffa6p-46"), h!("0x1.dffffffffff4cp-1")],
    [h!("0x1.67fffffffffd3p-47"), h!("0x1.dffffffffffa6p-1")],
    [h!("0x1.680000000002dp-47"), h!("0x1.e00000000005ap-1")],
    [h!("0x1.680000000005ap-46"), h!("0x1.e0000000000b4p-1")],
    [h!("0x1.6800000000087p-46"), h!("0x1.40000000000b4p-1")],
    [h!("0x1.7ffffffffffdp-47"), h!("0x1.fffffffffffap-1")],
    [h!("0x1.800000000003p-48"), h!("0x1.000000000003p-1")],
    [h!("0x1.800000000006p-47"), h!("0x1.000000000006p-1")],
    [h!("0x1.97fffffffffcdp-48"), h!("0x1.0ffffffffffcdp-1")],
    [h!("0x1.9800000000033p-48"), h!("0x1.1000000000033p-1")],
    [h!("0x1.affffffffff5ep-46"), h!("0x1.7ffffffffff28p-1")],
    [h!("0x1.affffffffff94p-47"), h!("0x1.1ffffffffff94p-1")],
    [h!("0x1.affffffffffafp-47"), h!("0x1.7ffffffffff94p-1")],
    [h!("0x1.affffffffffcap-48"), h!("0x1.1ffffffffffcap-1")],
    [h!("0x1.b000000000036p-48"), h!("0x1.2000000000036p-1")],
    [h!("0x1.b000000000051p-47"), h!("0x1.800000000006cp-1")],
    [h!("0x1.b00000000006cp-47"), h!("0x1.200000000006cp-1")],
    [h!("0x1.b0000000000a2p-46"), h!("0x1.80000000000d8p-1")],
    [h!("0x1.c7fffffffffc7p-48"), h!("0x1.2ffffffffffc7p-1")],
    [h!("0x1.c800000000039p-48"), h!("0x1.3000000000039p-1")],
    [h!("0x1.dffffffffff6ap-46"), h!("0x1.fffffffffff1p-1")],
    [h!("0x1.dffffffffffc4p-48"), h!("0x1.3ffffffffffc4p-1")],
    [h!("0x1.e00000000003cp-48"), h!("0x1.400000000003cp-1")],
    [h!("0x1.e000000000078p-47"), h!("0x1.4000000000078p-1")],
    [h!("0x1.e000000000096p-47"), h!("0x1.0000000000078p-1")],
    [h!("0x1.f7fffffffff43p-46"), h!("0x1.bffffffffff04p-1")],
    [h!("0x1.f7fffffffffc1p-48"), h!("0x1.4ffffffffffc1p-1")],
    [h!("0x1.f80000000003fp-48"), h!("0x1.500000000003fp-1")],
    [h!("0x1.f8000000000bdp-46"), h!("0x1.c0000000000fcp-1")],
];
