// SPDX-License-Identifier: MIT
//! JavaScript's string rules: order and length count UTF-16 code units, not bytes or code points. A character past
//! U+FFFF is two units, a surrogate pair starting with D800 to DBFF, so it sorts before U+E000 to U+FFFF in
//! JavaScript though its code point is higher (and Rust's `str` order, by UTF-8 bytes, is code point order).
//!
//! A string that isn't well-formed UTF-16 (a lone surrogate, which a QString can hold) has no `str` form; it stays as
//! its units (`wire::Value::Wtf16`, `json::Key::Wtf16`), and the `_units` functions here order those.
//!
//! The default sorts: `Array.prototype.sort()` with no comparator compares `String(x)` of each element, so numbers
//! sort as text ([10, 9, -1] gives [-1, 10, 9]); `TypedArray.prototype.sort()` sorts numbers, -0 before +0 and every
//! NaN last. Rust's `sort_by` is stable, as JavaScript's sort is, so with a comparator that is a total order both give
//! the same result; with one that isn't (a NaN compared, a key that changes), they may not, so every sort site keeps a
//! total order.

use crate::js::jsnum::to_js_string;
use std::cmp::Ordering;

/// JavaScript's `<` and default sort order on strings: by UTF-16 code units.
pub fn cmp_utf16(a: &str, b: &str) -> Ordering {
    // Equal bytes up to the first difference are equal units; from there, the first differing units decide.
    let n = a.bytes().zip(b.bytes()).take_while(|(x, y)| x == y).count();
    // Back up to the start of the character the difference is in (a UTF-8 continuation byte is 10xxxxxx).
    let start = (0..=n).rev().find(|&i| a.is_char_boundary(i) && b.is_char_boundary(i)).unwrap_or(0);
    a[start..].encode_utf16().cmp(b[start..].encode_utf16())
}

/// The order of two strings given as UTF-16 units: plain unit order.
pub fn cmp_utf16_units(a: &[u16], b: &[u16]) -> Ordering {
    a.cmp(b)
}

/// A string's `length`: its UTF-16 code units.
pub fn len_utf16(s: &str) -> usize {
    s.chars().map(char::len_utf16).sum()
}

/// `String.prototype.toLowerCase()`: Unicode's full lower-case mapping, locale-free, with the Final_Sigma rule (a
/// capital sigma that ends a word becomes the final form), as Rust's `str::to_lowercase` does it. Rust's Unicode
/// tables and V8's ICU can be of different Unicode versions; js-rules.test.ts checks every code point against the
/// engine and lists the ones that differ.
pub fn to_lower_case(s: &str) -> String {
    s.to_lowercase()
}

/// `String.prototype.toUpperCase()`: Unicode's full upper-case mapping, locale-free (so "ß" gives "SS").
pub fn to_upper_case(s: &str) -> String {
    s.to_uppercase()
}

/// Either mapping on UTF-16 units that may hold a lone surrogate: each well-formed run is mapped, and a lone surrogate
/// stays as it is, as JavaScript leaves it (Final_Sigma looks within the run only).
pub fn case_map_units(units: &[u16], upper: bool) -> Vec<u16> {
    let mut out = Vec::with_capacity(units.len());
    let mut run = String::new();
    let flush = |run: &mut String, out: &mut Vec<u16>| {
        if !run.is_empty() {
            let mapped = if upper { to_upper_case(run) } else { to_lower_case(run) };
            out.extend(mapped.encode_utf16());
            run.clear();
        }
    };
    for c in char::decode_utf16(units.iter().copied()) {
        match c {
            Ok(c) => run.push(c),
            Err(e) => {
                flush(&mut run, &mut out);
                out.push(e.unpaired_surrogate());
            }
        }
    }
    flush(&mut run, &mut out);
    out
}

/// Whether UTF-16 units are well-formed: every high surrogate followed by a low one, no low one alone.
pub fn is_well_formed(units: &[u16]) -> bool {
    char::decode_utf16(units.iter().copied()).all(|c| c.is_ok())
}

/// `Array.prototype.sort()` on numbers: the order of `String(a)` and `String(b)`.
pub fn cmp_default_sort_f64(a: f64, b: f64) -> Ordering {
    cmp_utf16(&to_js_string(a), &to_js_string(b))
}

/// `Float64Array.prototype.sort()` (and Float32Array's): numeric, -0 before +0, every NaN last.
pub fn cmp_typed_f64(a: f64, b: f64) -> Ordering {
    match (a.is_nan(), b.is_nan()) {
        (true, true) => Ordering::Equal,
        (true, false) => Ordering::Greater,
        (false, true) => Ordering::Less,
        _ => a.total_cmp(&b),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strings_sort_by_utf16_units() {
        // U+1F680 is D83D DE80, which sorts before U+FF5E (one unit, FF5E) though its code point is higher.
        assert_eq!(cmp_utf16("🚀", "～"), Ordering::Less);
        assert_eq!("🚀".cmp("～"), Ordering::Greater);
        assert_eq!(cmp_utf16("a🚀", "a～"), Ordering::Less);
        assert_eq!(cmp_utf16("ab", "abc"), Ordering::Less);
        assert_eq!(cmp_utf16("abc", "abc"), Ordering::Equal);
        assert_eq!(cmp_utf16("é", "e"), Ordering::Greater);
        assert_eq!(cmp_utf16("", "a"), Ordering::Less);
        // Same first byte of a multibyte character (U+00E9 and U+00EA both start with C3).
        assert_eq!(cmp_utf16("é", "ê"), Ordering::Less);
        assert_eq!(cmp_utf16("\u{E000}", "\u{10000}"), Ordering::Greater);
        assert_eq!(len_utf16("a🚀é"), 4);
        assert_eq!(len_utf16(""), 0);
    }

    #[test]
    fn units_and_the_default_sorts() {
        assert!(is_well_formed(&[0x61, 0xD83D, 0xDE80]));
        for bad in [&[0xD800u16][..], &[0xDC00], &[0xDC00, 0xD800], &[0xD800, 0x61]] {
            assert!(!is_well_formed(bad), "{bad:x?}");
        }
        assert_eq!(cmp_utf16_units(&[0xD800], &[0xE000]), Ordering::Less);
        let mut xs = [10.0, 9.0, -1.0, 1e21, 0.5];
        xs.sort_by(|a, b| cmp_default_sort_f64(*a, *b));
        assert_eq!(xs, [-1.0, 0.5, 10.0, 1e21, 9.0]);
        let mut ys = [f64::NAN, 1.0, 0.0, -0.0, -f64::NAN, -1.0];
        ys.sort_by(|a, b| cmp_typed_f64(*a, *b));
        assert_eq!(ys[..4].iter().map(|x| x.to_bits()).collect::<Vec<_>>(), [(-1f64).to_bits(), (-0f64).to_bits(), 0f64.to_bits(), 1f64.to_bits()]);
        assert!(ys[4].is_nan() && ys[5].is_nan());
    }

    /// The NaN rule on arrays long enough that the sort merges runs, not only inserts: NaN at the start, middle and
    /// end, one or many, among ±0 and ±Infinity. The result must be the numbers in order, -0 before +0, then every NaN.
    #[test]
    fn typed_sort_puts_every_nan_last() {
        let base: Vec<f64> = (0..40).map(|i| ((i * 37) % 41) as f64 - 20.0).collect();
        let mut extras = vec![f64::INFINITY, f64::NEG_INFINITY, 0.0, -0.0, 0.0, -0.0];
        extras.extend_from_slice(&base);
        let n = extras.len();
        for nans in [vec![0], vec![n / 2], vec![n - 1], vec![0, n / 2, n - 1], vec![0, 1, 2, 3], (0..n).step_by(3).collect()] {
            let mut xs = extras.clone();
            for &at in &nans {
                xs.insert(at.min(xs.len()), f64::NAN);
            }
            xs.sort_by(|a, b| cmp_typed_f64(*a, *b));
            let k = nans.len();
            let (nums, tail) = xs.split_at(xs.len() - k);
            assert!(tail.iter().all(|x| x.is_nan()), "NaN not last with NaN at {nans:?}");
            assert!(nums.iter().all(|x| !x.is_nan()), "NaN among the numbers with NaN at {nans:?}");
            assert!(nums.windows(2).all(|w| w[0].total_cmp(&w[1]).is_le()), "not in order with NaN at {nans:?}");
            assert_eq!(nums.first(), Some(&f64::NEG_INFINITY));
            assert_eq!(nums.last(), Some(&f64::INFINITY));
        }
    }
}
