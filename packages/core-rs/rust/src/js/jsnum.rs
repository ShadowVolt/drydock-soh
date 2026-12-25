// SPDX-License-Identifier: MIT AND BSD-3-Clause
// Portions follow V8's DoubleToRadixCString (src/numbers/conversions.cc): Copyright 2014, the V8 project authors, as V8's
// LICENSE file states it. All rights reserved. Used under V8's BSD-3-Clause license (js/LICENSE.V8.txt; see NOTICE item 12).
//! JavaScript's number rules: the text of a number (`String(x)`, `toFixed`, `toPrecision`, `toExponential`,
//! `toString(radix)`, en-US `toLocaleString` and `Intl.NumberFormat`), the number a text gives (`Number(s)`,
//! `parseInt`), and the conversions and `Math` helpers whose JavaScript meaning differs from Rust's (`Math.round`,
//! `Math.max`, `x | 0`, `x >>> 0`, `Math.imul`). The crate writes number text only through this file, never with
//! `format!("{}", x)`: Rust's text for 1e21 is "1000000000000000000000", JavaScript's "1e+21".
//!
//! The digits come from Rust's float formatting, which is exact: the shortest digits that read back as the number
//! (and the closest such, as ECMAScript's Number::toString asks), or the number correctly rounded to a count of
//! digits. Rust breaks an exact tie to the even digit, where ECMAScript's toFixed, toPrecision and toExponential take
//! the larger; a tie is found exactly from the number's bits (`is_tie`), and rounded up.

use std::fmt::Write as _;

// ---------------------------------------------------------------------------------------------------------------
// Digits.

/// The shortest digits that read back as x (x finite and above 0), and n, the decimal point's place: x is
/// 0.d1 d2 ... dk times 10^n. Of two such digit strings equally close to x, the even one, as ECMAScript's
/// Number::toString asks (Rust's shortest form takes the upper one).
fn shortest(x: f64) -> (Vec<u8>, i32) {
    let mut s = String::with_capacity(32);
    // Rust's `{:e}` is the shortest round-trip form, d.ddde<exp>.
    write!(s, "{x:e}").expect("writing to a String");
    let (d, n) = sci_digits(&s);
    let k = d.len();
    if is_tie(x, k as i32 - n) {
        // x is halfway between two k-digit decimals: one digit more is exact (a 5), and its first k digits are the
        // lower one.
        s.clear();
        write!(s, "{x:.k$e}").expect("writing to a String");
        let (exact, en) = sci_digits(&s);
        let mut lower = exact[..k].to_vec();
        if (lower[k - 1] - b'0').is_multiple_of(2) {
            if reads_back(&lower, en, x) {
                return (lower, en);
            }
        } else {
            let carried = increment(&mut lower);
            let en = if carried {
                lower.pop();
                en + 1
            } else {
                en
            };
            if reads_back(&lower, en, x) {
                return (lower, en);
            }
        }
    }
    (d, n)
}

/// Whether 0.d1 d2 ... times 10^n reads back as x.
fn reads_back(d: &[u8], n: i32, x: f64) -> bool {
    let mut t = String::with_capacity(d.len() + 8);
    t.push_str("0.");
    push_digits(&mut t, d);
    write!(t, "e{n}").expect("writing to a String");
    t.parse::<f64>().ok() == Some(x)
}

/// The digits and point of Rust's `d.ddde<exp>` text: x is 0.d1 d2 ... dk times 10^n.
fn sci_digits(s: &str) -> (Vec<u8>, i32) {
    let (mant, exp) = s.split_once('e').expect("scientific text has an e");
    let exp: i32 = exp.parse().expect("an exponent");
    let digits: Vec<u8> = mant.bytes().filter(u8::is_ascii_digit).collect();
    (digits, exp + 1)
}

/// x (finite, above 0) as m * 2^e with m odd.
fn odd_mantissa(x: f64) -> (u64, i32) {
    let bits = x.to_bits();
    let exp = ((bits >> 52) & 0x7ff) as i32;
    let frac = bits & ((1u64 << 52) - 1);
    let (m, e) = if exp == 0 { (frac, -1074) } else { (frac | (1u64 << 52), exp - 1075) };
    let tz = m.trailing_zeros();
    (m >> tz, e + tz as i32)
}

/// Whether x (finite, above 0) times 10^s is an integer and a half exactly: the tie that ECMAScript rounds up and
/// Rust's formatting rounds to even. With x = m * 2^e (m odd), x * 10^s = m * 5^s * 2^(s + e), which is an odd
/// number over 2 exactly when s + e = -1 (and, for s below 0, 5^-s divides m).
fn is_tie(x: f64, s: i32) -> bool {
    let (m, e) = odd_mantissa(x);
    if e != -(s + 1) {
        return false;
    }
    if s >= 0 {
        return true;
    }
    let t = -s;
    t <= 22 && m.is_multiple_of(5u64.pow(t as u32))
}

/// Adds one in the last digit of a string of decimal digits; true when it carried out of the first (the digits are
/// then 1 followed by zeros, one longer).
fn increment(digits: &mut Vec<u8>) -> bool {
    for d in digits.iter_mut().rev() {
        if *d == b'9' {
            *d = b'0';
        } else {
            *d += 1;
            return false;
        }
    }
    digits.insert(0, b'1');
    true
}

/// x (finite, above 0) rounded to p significant digits, a tie rounded up: the digits (p of them) and the exponent of
/// the first, x ~ d1.d2...dp times 10^e.
fn significant(x: f64, p: usize) -> (Vec<u8>, i32) {
    // One digit more: exact when x is a tie, as a tie ends in that digit, a 5.
    let mut s = String::with_capacity(p + 8);
    write!(s, "{x:.p$e}").expect("writing to a String");
    let (digits, n) = sci_digits(&s);
    let e = n - 1;
    if digits.last() == Some(&b'5') && is_tie(x, p as i32 - 1 - e) {
        let mut d = digits[..p].to_vec();
        let e = if increment(&mut d) {
            d.pop();
            e + 1
        } else {
            e
        };
        return (d, e);
    }
    s.clear();
    write!(s, "{x:.prec$e}", prec = p - 1).expect("writing to a String");
    let (digits, n) = sci_digits(&s);
    (digits, n - 1)
}

/// The exponent's text after the e: a sign, then the digits.
fn push_exponent(out: &mut String, e: i32) {
    out.push(if e < 0 { '-' } else { '+' });
    write!(out, "{}", e.unsigned_abs()).expect("writing to a String");
}

fn push_digits(out: &mut String, d: &[u8]) {
    out.extend(d.iter().map(|&b| b as char));
}

// ---------------------------------------------------------------------------------------------------------------
// Number to text.

/// `String(x)` and `x.toString()`: ECMAScript's Number::toString with the shortest digits that read back as x.
pub fn to_js_string(x: f64) -> String {
    if x.is_nan() {
        return "NaN".to_owned();
    }
    if x == 0.0 {
        return "0".to_owned();
    }
    if x.is_infinite() {
        return if x > 0.0 { "Infinity" } else { "-Infinity" }.to_owned();
    }
    let mut out = String::with_capacity(26);
    if x < 0.0 {
        out.push('-');
    }
    let (d, n) = shortest(x.abs());
    let k = d.len() as i32;
    if k <= n && n <= 21 {
        push_digits(&mut out, &d);
        out.extend(std::iter::repeat_n('0', (n - k) as usize));
    } else if 0 < n && n <= 21 {
        push_digits(&mut out, &d[..n as usize]);
        out.push('.');
        push_digits(&mut out, &d[n as usize..]);
    } else if -6 < n && n <= 0 {
        out.push_str("0.");
        out.extend(std::iter::repeat_n('0', (-n) as usize));
        push_digits(&mut out, &d);
    } else {
        out.push(d[0] as char);
        if k > 1 {
            out.push('.');
            push_digits(&mut out, &d[1..]);
        }
        out.push('e');
        push_exponent(&mut out, n - 1);
    }
    out
}

/// `x.toFixed(digits)`, digits from 0 to 100: x rounded to that many places, a tie rounded up (away from zero).
/// From 1e21 up (and for NaN and the infinities) it is `String(x)`.
pub fn to_fixed(x: f64, digits: u32) -> String {
    assert!(digits <= 100, "toFixed takes 0 to 100 digits, not {digits}");
    if !x.is_finite() || x.abs() >= 1e21 {
        return to_js_string(x);
    }
    let f = digits as usize;
    let a = x.abs();
    let mut out = String::with_capacity(f + 24);
    if x < 0.0 {
        out.push('-');
    }
    if a != 0.0 && is_tie(a, digits as i32) {
        // Exact with one place more (it ends in 5): drop that place and round up.
        let s = format!("{a:.prec$}", prec = f + 1);
        let mut d: Vec<u8> = s.bytes().filter(u8::is_ascii_digit).collect();
        d.pop();
        let carried = increment(&mut d);
        let int_len = s.find('.').expect("a point") + usize::from(carried);
        push_digits(&mut out, &d[..int_len]);
        if f > 0 {
            out.push('.');
            push_digits(&mut out, &d[int_len..]);
        }
        return out;
    }
    write!(out, "{a:.f$}").expect("writing to a String");
    out
}

/// `x.toPrecision(p)`, p from 1 to 100: x to p significant digits, a tie rounded up, in exponent form when the
/// exponent is below -6 or at p and up. NaN and the infinities are `String(x)`.
pub fn to_precision(x: f64, p: u32) -> String {
    assert!((1..=100).contains(&p), "toPrecision takes 1 to 100 digits, not {p}");
    if !x.is_finite() {
        return to_js_string(x);
    }
    let p = p as usize;
    let mut out = String::with_capacity(p + 10);
    if x == 0.0 {
        out.push('0');
        if p > 1 {
            out.push('.');
            out.extend(std::iter::repeat_n('0', p - 1));
        }
        return out;
    }
    if x < 0.0 {
        out.push('-');
    }
    let (d, e) = significant(x.abs(), p);
    if e < -6 || e >= p as i32 {
        out.push(d[0] as char);
        if p > 1 {
            out.push('.');
            push_digits(&mut out, &d[1..]);
        }
        out.push('e');
        push_exponent(&mut out, e);
    } else if e == p as i32 - 1 {
        push_digits(&mut out, &d);
    } else if e >= 0 {
        push_digits(&mut out, &d[..=e as usize]);
        out.push('.');
        push_digits(&mut out, &d[e as usize + 1..]);
    } else {
        out.push_str("0.");
        out.extend(std::iter::repeat_n('0', (-(e + 1)) as usize));
        push_digits(&mut out, &d);
    }
    out
}

/// `x.toExponential(digits)`, digits from 0 to 100: one digit, the point and that many more, a tie rounded up, then
/// the exponent. NaN and the infinities are `String(x)`.
pub fn to_exponential(x: f64, digits: u32) -> String {
    assert!(digits <= 100, "toExponential takes 0 to 100 digits, not {digits}");
    if !x.is_finite() {
        return to_js_string(x);
    }
    let f = digits as usize;
    let mut out = String::with_capacity(f + 10);
    if x < 0.0 {
        out.push('-');
    }
    let (d, e) = if x == 0.0 { (vec![b'0'; f + 1], 0) } else { significant(x.abs(), f + 1) };
    out.push(d[0] as char);
    if f > 0 {
        out.push('.');
        push_digits(&mut out, &d[1..]);
    }
    out.push('e');
    push_exponent(&mut out, e);
    out
}

/// `x.toString(radix)`, radix from 2 to 36, as V8 writes it (src/numbers/conversions.cc, DoubleToRadixCString):
/// the integer part exactly below 2^53 (zeros for the digits past a double's precision above it), and the fraction
/// to the shortest digits that tell x from its neighbors.
pub fn to_radix_string(x: f64, radix: u32) -> String {
    assert!((2..=36).contains(&radix), "toString takes a radix from 2 to 36, not {radix}");
    if radix == 10 || !x.is_finite() {
        return to_js_string(x);
    }
    if x == 0.0 {
        return "0".to_owned();
    }
    const CHARS: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let r = f64::from(radix);
    let negative = x < 0.0;
    let value = x.abs();
    let mut integer = value.floor();
    let mut fraction = value - integer;
    // Half the distance to the next double up, or the least subnormal.
    let mut delta = (0.5 * (f64::from_bits(value.to_bits() + 1) - value)).max(f64::from_bits(1));
    let mut frac_digits: Vec<u8> = Vec::new();
    if fraction >= delta {
        loop {
            fraction *= r;
            delta *= r;
            let digit = fraction as u32;
            frac_digits.push(CHARS[digit as usize]);
            fraction -= f64::from(digit);
            if (fraction > 0.5 || (fraction == 0.5 && (digit & 1) == 1)) && fraction + delta > 1.0 {
                // Round up, carrying back through the digits written.
                loop {
                    match frac_digits.pop() {
                        None => {
                            integer += 1.0;
                            break;
                        }
                        Some(c) => {
                            let d = if c > b'9' { u32::from(c - b'a') + 10 } else { u32::from(c - b'0') };
                            if d + 1 < radix {
                                frac_digits.push(CHARS[(d + 1) as usize]);
                                break;
                            }
                        }
                    }
                }
                break;
            }
            if fraction < delta {
                break;
            }
        }
    }
    // The integer part: zeros for the digits past a double's precision, then exact digits.
    let mut int_digits: Vec<u8> = Vec::new();
    while exponent_of(integer / r) > 0 {
        integer /= r;
        int_digits.push(b'0');
    }
    loop {
        let remainder = integer % r;
        int_digits.push(CHARS[remainder as usize]);
        integer = (integer - remainder) / r;
        if integer <= 0.0 {
            break;
        }
    }
    let mut out = String::with_capacity(int_digits.len() + frac_digits.len() + 2);
    if negative {
        out.push('-');
    }
    out.extend(int_digits.iter().rev().map(|&b| b as char));
    if !frac_digits.is_empty() {
        out.push('.');
        push_digits(&mut out, &frac_digits);
    }
    out
}

/// double-conversion's Double::Exponent: e in x = f * 2^e with f the 53-bit significand (an integer).
fn exponent_of(x: f64) -> i32 {
    let bits = x.to_bits();
    let biased = ((bits >> 52) & 0x7ff) as i32;
    if biased == 0 {
        -1074
    } else {
        biased - 1075
    }
}

/// `x.toLocaleString('en-US', { minimumFractionDigits: min, maximumFractionDigits: max })` and
/// `new Intl.NumberFormat('en-US', ...).format(x)`, as ICU writes it: the shortest digits of x (ICU starts from
/// them, not from x's exact value), rounded half away from zero to `max` places, trailing zeros dropped down to
/// `min` places, the integer digits grouped by threes with commas. A negative number, -0 and a negative number that
/// rounds to 0 have a minus sign; the infinities are "∞". `x.toLocaleString('en-US')` is min 0, max 3.
pub fn to_locale_en_us(x: f64, min: u32, max: u32) -> String {
    assert!(min <= max && max <= 100, "fraction digits from 0 to 100, min at most max (not {min} and {max})");
    if x.is_nan() {
        return "NaN".to_owned();
    }
    let mut out = String::new();
    if x.is_sign_negative() {
        out.push('-');
    }
    if x.is_infinite() {
        out.push('∞');
        return out;
    }
    // Integer digits and fraction digits of the shortest form.
    let (mut int, mut frac): (Vec<u8>, Vec<u8>) = if x == 0.0 {
        (vec![b'0'], vec![])
    } else {
        let (d, n) = shortest(x.abs());
        if n <= 0 {
            let mut f = vec![b'0'; (-n) as usize];
            f.extend_from_slice(&d);
            (vec![b'0'], f)
        } else if n as usize >= d.len() {
            let mut i = d.clone();
            i.resize(n as usize, b'0');
            (i, vec![])
        } else {
            (d[..n as usize].to_vec(), d[n as usize..].to_vec())
        }
    };
    let max = max as usize;
    if frac.len() > max {
        let up = frac[max] >= b'5';
        frac.truncate(max);
        if up {
            let mut all = int.clone();
            all.extend_from_slice(&frac);
            let carried = increment(&mut all);
            let int_len = int.len() + usize::from(carried);
            frac = all.split_off(int_len);
            int = all;
        }
    }
    while frac.len() > min as usize && frac.last() == Some(&b'0') {
        frac.pop();
    }
    frac.resize(frac.len().max(min as usize), b'0');
    for (i, &c) in int.iter().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c as char);
    }
    if !frac.is_empty() {
        out.push('.');
        push_digits(&mut out, &frac);
    }
    out
}

// ---------------------------------------------------------------------------------------------------------------
// Text to number.

/// ECMAScript's StrWhiteSpaceChar: WhiteSpace and LineTerminator (not Rust's `char::is_whitespace`, which has U+0085
/// and lacks U+FEFF).
pub fn is_js_whitespace(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\u{B}' | '\u{C}' | '\r' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'..='\u{200A}' | '\u{2028}' | '\u{2029}' | '\u{202F}' | '\u{205F}' | '\u{3000}' | '\u{FEFF}')
}

/// An integer in a power-of-two radix, correctly rounded (ties to even), as `Number('0x...')` reads it.
fn parse_pow2(digits: &str, radix: u32) -> f64 {
    let bits_per = radix.trailing_zeros();
    // The value's first 64 bits, how many bits there are in all, and whether any bit past those 64 is set.
    let mut top: u64 = 0;
    let mut nbits: u32 = 0;
    let mut sticky = false;
    for c in digits.chars() {
        let d = u64::from(c.to_digit(radix).expect("a digit"));
        for b in (0..bits_per).rev() {
            let bit = (d >> b) & 1;
            if nbits == 0 && bit == 0 {
                continue;
            }
            if nbits < 64 {
                top = (top << 1) | bit;
            } else if bit == 1 {
                sticky = true;
            }
            nbits = nbits.saturating_add(1);
        }
    }
    if nbits == 0 {
        return 0.0;
    }
    if nbits <= 64 {
        // u64 to f64 is correctly rounded.
        return top as f64;
    }
    // Round the first 64 bits to 53 with the sticky bit, then scale.
    let mut m = (top >> 11) as f64;
    let rest = top & 0x7ff;
    let half = 0x400;
    if rest > half || (rest == half && (sticky || (top >> 11) & 1 == 1)) {
        m += 1.0;
    }
    // Exact: m has at most 54 bits (Infinity past the largest double).
    crate::js::jsmath::scalbn(m, (nbits - 53).min(2000) as i32)
}

/// `Number(s)`: ECMAScript's StringToNumber. Whitespace around is dropped; "" is 0; a decimal literal (digits, a
/// point, an exponent, a sign), "Infinity" with or without a sign, or 0x, 0o and 0b integers; anything else is NaN.
pub fn parse_js_number(s: &str) -> f64 {
    let t = s.trim_matches(is_js_whitespace);
    if t.is_empty() {
        return 0.0;
    }
    let b = t.as_bytes();
    if b.len() > 2 && b[0] == b'0' {
        let radix = match b[1] {
            b'x' | b'X' => 16,
            b'o' | b'O' => 8,
            b'b' | b'B' => 2,
            _ => 0,
        };
        if radix != 0 {
            let digits = &t[2..];
            return if digits.chars().all(|c| c.is_digit(radix)) { parse_pow2(digits, radix) } else { f64::NAN };
        }
    }
    let (sign, body) = match b[0] {
        b'+' => (1.0, &t[1..]),
        b'-' => (-1.0, &t[1..]),
        _ => (1.0, t),
    };
    if body == "Infinity" {
        return sign * f64::INFINITY;
    }
    if !is_decimal_literal(body) {
        return f64::NAN;
    }
    // Rust reads this grammar correctly rounded; it is checked first, as Rust also reads "inf" and "nan".
    sign * body.parse::<f64>().expect("a decimal literal")
}

/// StrUnsignedDecimalLiteral: digits with an optional point and fraction, or a point and digits; then an optional
/// exponent (e or E, a sign, digits).
fn is_decimal_literal(s: &str) -> bool {
    let b = s.as_bytes();
    let mut i = 0;
    let int = b.iter().take_while(|c| c.is_ascii_digit()).count();
    i += int;
    let mut frac = 0;
    if i < b.len() && b[i] == b'.' {
        i += 1;
        frac = b[i..].iter().take_while(|c| c.is_ascii_digit()).count();
        i += frac;
    }
    if int == 0 && frac == 0 {
        return false;
    }
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        i += 1;
        if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
            i += 1;
        }
        let exp = b[i..].iter().take_while(|c| c.is_ascii_digit()).count();
        if exp == 0 {
            return false;
        }
        i += exp;
    }
    i == b.len()
}

/// `parseInt(s, radix)`, radix from 2 to 36 (0 for none: 10, or 16 after a 0x): leading whitespace and a sign, the
/// longest run of digits; NaN when there are none. Exact for radix 10 and powers of two; for other radices exact
/// while the value is below 2^53 (the core uses radices 2, 10 and 16).
pub fn parse_int(s: &str, radix: u32) -> f64 {
    let t = s.trim_start_matches(is_js_whitespace);
    let (sign, mut t) = match t.as_bytes().first() {
        Some(b'-') => (-1.0, &t[1..]),
        Some(b'+') => (1.0, &t[1..]),
        _ => (1.0, t),
    };
    let mut radix = radix;
    let strip = radix == 0 || radix == 16;
    if radix == 0 {
        radix = 10;
    }
    if !(2..=36).contains(&radix) {
        return f64::NAN;
    }
    if strip && (t.starts_with("0x") || t.starts_with("0X")) {
        t = &t[2..];
        radix = 16;
    }
    let end = t.find(|c: char| !c.is_digit(radix)).unwrap_or(t.len());
    let digits = &t[..end];
    if digits.is_empty() {
        return f64::NAN;
    }
    let v = if radix == 10 {
        digits.parse::<f64>().expect("decimal digits")
    } else if radix.is_power_of_two() {
        parse_pow2(digits, radix)
    } else {
        digits.chars().fold(0.0, |acc, c| acc * f64::from(radix) + f64::from(c.to_digit(radix).expect("a digit")))
    };
    sign * v
}

// ---------------------------------------------------------------------------------------------------------------
// Conversions and Math helpers.

/// `Math.fround`: x rounded to the nearest float (ties to even).
pub fn fround(x: f64) -> f64 {
    f64::from(x as f32)
}

/// `Math.round`: the nearest integer, a half rounded up (toward +Infinity); -0 for x from -0.5 to -0, as V8 computes
/// it (ceil, then one less when that is more than a half above x), which is right for 0.49999999999999994 too.
pub fn js_round(x: f64) -> f64 {
    let r = x.ceil();
    if r - 0.5 > x {
        r - 1.0
    } else {
        r
    }
}

/// A sum from 0, as `reduce((a, b) => a + b, 0)` makes it. Rust's own `sum` of no floats is -0.
pub fn js_sum(xs: impl IntoIterator<Item = f64>) -> f64 {
    xs.into_iter().fold(0.0, |a, b| a + b)
}

/// `Math.max(a, b)`: NaN when either is NaN, and +0 over -0 (Rust's `f64::max` drops a NaN).
pub fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a == b {
        if a.is_sign_negative() {
            b
        } else {
            a
        }
    } else if a > b {
        a
    } else {
        b
    }
}

/// `Math.min(a, b)`: NaN when either is NaN, and -0 over +0.
pub fn js_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a == b {
        if a.is_sign_negative() {
            a
        } else {
            b
        }
    } else if a < b {
        a
    } else {
        b
    }
}

/// `Math.sign`: -1, -0, +0, 1 or NaN.
pub fn js_sign(x: f64) -> f64 {
    if x > 0.0 {
        1.0
    } else if x < 0.0 {
        -1.0
    } else {
        x
    }
}

/// ECMAScript's ToInt32 (`x | 0`): x truncated and taken modulo 2^32, as a signed word; 0 for NaN and the
/// infinities. Rust's `x as i32` saturates instead.
pub fn to_int32(x: f64) -> i32 {
    to_uint32(x) as i32
}

/// ECMAScript's ToUint32 (`x >>> 0`): x truncated and taken modulo 2^32.
pub fn to_uint32(x: f64) -> u32 {
    if !x.is_finite() {
        return 0;
    }
    let t = x.trunc();
    // |t| below 2^63 converts exactly; above, t is a multiple of 2^32 (doubles that large are multiples of 2^11, and
    // from 2^84 of 2^32), and the low bits that remain are found by the remainder.
    let m = t % 4294967296.0;
    let m = if m < 0.0 { m + 4294967296.0 } else { m };
    m as u32
}

/// `Math.imul(a, b)`: the low 32 bits of the product of ToInt32(a) and ToInt32(b), signed.
pub fn imul(a: f64, b: f64) -> i32 {
    to_int32(a).wrapping_mul(to_int32(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn number_text_is_javascripts() {
        for (x, want) in [
            (0.0, "0"),
            (-0.0, "0"),
            (f64::NAN, "NaN"),
            (f64::INFINITY, "Infinity"),
            (f64::NEG_INFINITY, "-Infinity"),
            (1.0, "1"),
            (-1.5, "-1.5"),
            (0.1, "0.1"),
            (0.1 + 0.2, "0.30000000000000004"),
            (1e21, "1e+21"),
            (1e20, "100000000000000000000"),
            (123456789012345680000.0, "123456789012345680000"),
            (1e-6, "0.000001"),
            (1e-7, "1e-7"),
            (1.5e-7, "1.5e-7"),
            (5e-324, "5e-324"),
            (f64::MAX, "1.7976931348623157e+308"),
            (2.2250738585072014e-308, "2.2250738585072014e-308"),
            (9007199254740991.0, "9007199254740991"),
            (9007199254740993.0, "9007199254740992"),
            (-9007199254740992.0, "-9007199254740992"),
            (1e23, "1e+23"),
            (4294967295.0, "4294967295"),
            (5e-7, "5e-7"),
            (123e-20, "1.23e-18"),
            (100.0, "100"),
            // Halfway between two shortest forms: the even last digit.
            (0.21535110473632812, "0.21535110473632812"),
            (-595664112932468.2, "-595664112932468.2"),
            (171696324250442.12, "171696324250442.12"),
        ] {
            assert_eq!(to_js_string(x), want, "{x:e}");
        }
    }

    #[test]
    fn fixed_precision_and_exponential_round_ties_up() {
        assert_eq!(to_fixed(0.5, 0), "1");
        assert_eq!(to_fixed(1.5, 0), "2");
        assert_eq!(to_fixed(2.5, 0), "3");
        assert_eq!(to_fixed(-2.5, 0), "-3");
        assert_eq!(to_fixed(1.25, 1), "1.3");
        assert_eq!(to_fixed(1.005, 2), "1.00");
        assert_eq!(to_fixed(9.995, 2), "9.99");
        assert_eq!(to_fixed(99.5, 0), "100");
        assert_eq!(to_fixed(0.0, 2), "0.00");
        assert_eq!(to_fixed(-0.0, 2), "0.00");
        assert_eq!(to_fixed(-1e-10, 2), "-0.00");
        assert_eq!(to_fixed(1e21, 2), "1e+21");
        assert_eq!(to_fixed(123.456, 10), "123.4560000000");
        assert_eq!(to_fixed(f64::NAN, 2), "NaN");
        assert_eq!(to_precision(0.0, 3), "0.00");
        assert_eq!(to_precision(123.456, 1), "1e+2");
        assert_eq!(to_precision(250.0, 1), "3e+2");
        assert_eq!(to_precision(0.000001234, 2), "0.0000012");
        assert_eq!(to_precision(0.0000001234, 2), "1.2e-7");
        assert_eq!(to_precision(99.95, 3), "100");
        assert_eq!(to_precision(9.5, 1), "1e+1");
        assert_eq!(to_precision(1.0, 3), "1.00");
        assert_eq!(to_precision(-1.25, 2), "-1.3");
        assert_eq!(to_exponential(0.0, 2), "0.00e+0");
        assert_eq!(to_exponential(12345.0, 2), "1.23e+4");
        assert_eq!(to_exponential(1.25, 1), "1.3e+0");
        assert_eq!(to_exponential(-9.5e-10, 0), "-1e-9");
        assert_eq!(to_exponential(1.0, 0), "1e+0");
    }

    #[test]
    fn locale_text_groups_and_rounds_the_shortest_digits() {
        assert_eq!(to_locale_en_us(1234567.0, 0, 3), "1,234,567");
        assert_eq!(to_locale_en_us(1234.5678, 0, 3), "1,234.568");
        assert_eq!(to_locale_en_us(1.005, 0, 2), "1.01");
        assert_eq!(to_locale_en_us(2.5, 0, 0), "3");
        assert_eq!(to_locale_en_us(-2.5, 0, 0), "-3");
        assert_eq!(to_locale_en_us(999.9996, 0, 3), "1,000");
        assert_eq!(to_locale_en_us(12.0, 2, 2), "12.00");
        assert_eq!(to_locale_en_us(-0.0, 0, 3), "-0");
        assert_eq!(to_locale_en_us(-0.0001, 0, 3), "-0");
        assert_eq!(to_locale_en_us(1e21, 0, 3), "1,000,000,000,000,000,000,000");
        assert_eq!(to_locale_en_us(f64::INFINITY, 0, 3), "∞");
        assert_eq!(to_locale_en_us(f64::NEG_INFINITY, 0, 3), "-∞");
        assert_eq!(to_locale_en_us(f64::NAN, 0, 3), "NaN");
        assert_eq!(to_locale_en_us(0.5, 0, 3), "0.5");
    }

    #[test]
    fn radix_text() {
        assert_eq!(to_radix_string(255.0, 16), "ff");
        assert_eq!(to_radix_string(-255.0, 2), "-11111111");
        assert_eq!(to_radix_string(4294967295.0, 36), "1z141z3");
        assert_eq!(to_radix_string(0.5, 2), "0.1");
        assert_eq!(to_radix_string(0.0, 16), "0");
    }

    #[test]
    fn text_to_number_is_string_to_number() {
        for (s, want) in [
            ("", 0.0),
            ("  ", 0.0),
            ("1", 1.0),
            (" 1.5 ", 1.5),
            ("-0", -0.0),
            ("+21", 21.0),
            (".5", 0.5),
            ("5.", 5.0),
            ("1e3", 1000.0),
            ("1E+3", 1000.0),
            ("1e-3", 0.001),
            ("Infinity", f64::INFINITY),
            ("-Infinity", f64::NEG_INFINITY),
            ("0x1F", 31.0),
            ("0b101", 5.0),
            ("0o17", 15.0),
            ("\u{FEFF}7\u{2028}", 7.0),
            ("1e400", f64::INFINITY),
            ("2.2250738585072011e-308", 2.225073858507201e-308),
        ] {
            let got = parse_js_number(s);
            assert_eq!(got.to_bits(), want.to_bits(), "{s:?}");
        }
        for s in ["inf", "nan", "NaN", "infinity", "1e", "e1", ".", "1.2.3", "0x", "-0x1", "1_000", "\u{85}1", "0x1g", "+-1", "1 2"] {
            assert!(parse_js_number(s).is_nan(), "{s:?}");
        }
        assert_eq!(parse_js_number("0x20000000000001"), 9007199254740992.0);
        assert_eq!(parse_js_number("0x20000000000003"), 9007199254740996.0);
        assert_eq!(parse_int("ff", 16), 255.0);
        assert_eq!(parse_int("0x1A", 16), 26.0);
        assert_eq!(parse_int("101", 2), 5.0);
        assert_eq!(parse_int("  -12px", 10), -12.0);
        assert!(parse_int("px", 10).is_nan());
    }

    #[test]
    fn math_helpers_keep_javascripts_zeros_and_nans() {
        assert_eq!(js_round(0.49999999999999994).to_bits(), 0f64.to_bits());
        assert_eq!(js_round(-0.5).to_bits(), (-0f64).to_bits());
        assert_eq!(js_round(-0.2).to_bits(), (-0f64).to_bits());
        assert_eq!(js_round(2.5), 3.0);
        assert_eq!(js_round(-2.5), -2.0);
        assert_eq!(js_round(-2.6), -3.0);
        assert_eq!(js_round(4503599627370497.0), 4503599627370497.0);
        for (a, b) in [(1.0, f64::NAN), (f64::NAN, 1.0), (f64::NAN, f64::NAN), (-0.0, f64::NAN)] {
            assert!(js_max(a, b).is_nan() && js_min(a, b).is_nan(), "{a} {b}");
        }
        assert_eq!(js_max(-0.0, 0.0).to_bits(), 0f64.to_bits());
        assert_eq!(js_max(0.0, -0.0).to_bits(), 0f64.to_bits());
        assert_eq!(js_min(0.0, -0.0).to_bits(), (-0f64).to_bits());
        assert_eq!(js_min(-0.0, 0.0).to_bits(), (-0f64).to_bits());
        assert_eq!(fround(0.1), 0.10000000149011612);
        assert_eq!(to_int32(4294967296.0 + 5.0), 5);
        assert_eq!(to_int32(2147483648.0), -2147483648);
        assert_eq!(to_int32(-1.9), -1);
        assert_eq!(to_int32(f64::NAN), 0);
        assert_eq!(to_int32(1e20), 1661992960);
        assert_eq!(to_uint32(-1.0), 4294967295);
        assert_eq!(imul(0xffffffffu32 as f64, 5.0), -5);
        assert_eq!(js_sign(-0.0).to_bits(), (-0f64).to_bits());
    }
}
