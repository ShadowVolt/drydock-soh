// SPDX-License-Identifier: MIT
//! JavaScript objects and JSON text.
//!
//! `Map` holds an object's keys and values in JavaScript's order: keys that are array indices (the canonical text of
//! an integer from 0 to 2^32 - 2) first, ascending by value, then every other key in the order it was first set.
//! Setting a key that is there keeps its place. That is the order `Object.keys` and `JSON.stringify` give
//! (ECMAScript, OrdinaryOwnPropertyKeys), so an object that crosses the boundary and comes back has its keys as they
//! were, and Rust code that builds one gets the order the TypeScript core would. A key made from a number is that
//! number's `String(x)` (jsnum::to_js_string): -0 gives "0", an index; 1e21 gives "1e+21", not one.
//!
//! `parse` is `JSON.parse` (no reviver) and `stringify` is `JSON.stringify` with an indent or none, on `Value`s.

use crate::js::jsnum::{parse_js_number, to_js_string};
use crate::js::jsstr::is_well_formed;
use crate::wire::{SohError, Value};
use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::sync::Arc;

/// An object's key: text, or, for a key that isn't well-formed UTF-16 (a lone surrogate), its UTF-16 units.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Key {
    Str(String),
    Wtf16(Arc<[u16]>),
}

impl Key {
    /// The key from UTF-16 units: text when they are well-formed.
    pub fn from_units(units: &[u16]) -> Key {
        if is_well_formed(units) {
            Key::Str(String::from_utf16(units).expect("well-formed UTF-16"))
        } else {
            Key::Wtf16(Arc::from(units))
        }
    }

    /// The key's text, or None for one with a lone surrogate.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Key::Str(s) => Some(s),
            Key::Wtf16(_) => None,
        }
    }

    /// The key's UTF-16 units.
    pub fn to_units(&self) -> Vec<u16> {
        match self {
            Key::Str(s) => s.encode_utf16().collect(),
            Key::Wtf16(u) => u.to_vec(),
        }
    }
}

impl From<String> for Key {
    fn from(s: String) -> Key {
        Key::Str(s)
    }
}

impl From<&str> for Key {
    fn from(s: &str) -> Key {
        Key::Str(s.to_owned())
    }
}

impl PartialEq<str> for Key {
    fn eq(&self, other: &str) -> bool {
        self.as_str() == Some(other)
    }
}

impl PartialEq<&str> for Key {
    fn eq(&self, other: &&str) -> bool {
        self.as_str() == Some(*other)
    }
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Key::Str(s) => f.write_str(s),
            Key::Wtf16(u) => f.write_str(&String::from_utf16_lossy(u)),
        }
    }
}

/// The key's value when it is an array index: the canonical text of an integer from 0 to 2^32 - 2.
pub fn array_index(k: &str) -> Option<u32> {
    let b = k.as_bytes();
    if b.is_empty() || b.len() > 10 || !b.iter().all(u8::is_ascii_digit) || (b[0] == b'0' && b.len() > 1) {
        return None;
    }
    let n: u64 = k.parse().ok()?;
    if n < u64::from(u32::MAX) {
        Some(n as u32)
    } else {
        None
    }
}

/// Plain keys are looked up by scanning up to this many; past it, through a hash index.
const SCAN: usize = 8;

/// An object's entries in JavaScript's key order.
#[derive(Clone, Default)]
pub struct Map {
    /// The keys that aren't array indices, in the order first set.
    plain: Vec<(Key, Value)>,
    /// The rest, made when first needed, so a `Value` stays small (40 bytes, as a list's).
    extra: Option<Box<Extra>>,
}

#[derive(Clone, Default)]
struct Extra {
    /// The array-index keys, by value (their text with them).
    indices: BTreeMap<u32, (Key, Value)>,
    /// Where each plain text key is in `plain`, once there are more than SCAN of them.
    lookup: Option<HashMap<String, usize>>,
}

impl PartialEq for Map {
    fn eq(&self, other: &Map) -> bool {
        self.len() == other.len() && self.iter().zip(other.iter()).all(|(a, b)| a == b)
    }
}

impl fmt::Debug for Map {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_map().entries(self.iter()).finish()
    }
}

impl Map {
    pub fn new() -> Map {
        Map::default()
    }

    pub fn len(&self) -> usize {
        self.extra.as_ref().map_or(0, |x| x.indices.len()) + self.plain.len()
    }

    fn lookup(&self) -> Option<&HashMap<String, usize>> {
        self.extra.as_ref().and_then(|x| x.lookup.as_ref())
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Where a plain key is in `plain`.
    fn plain_position(&self, k: &Key) -> Option<usize> {
        match (k, self.lookup()) {
            (Key::Str(s), Some(lookup)) => lookup.get(s.as_str()).copied(),
            _ => self.plain.iter().position(|(e, _)| e == k),
        }
    }

    /// The value of a key.
    pub fn get(&self, k: &str) -> Option<&Value> {
        if let Some(i) = array_index(k) {
            return self.extra.as_ref().and_then(|x| x.indices.get(&i)).map(|(_, v)| v);
        }
        let p = match self.lookup() {
            Some(lookup) => lookup.get(k).copied(),
            None => self.plain.iter().position(|(e, _)| e == k),
        };
        p.map(|p| &self.plain[p].1)
    }

    /// The value of a key given as a `Key` (one with a lone surrogate too).
    pub fn get_key(&self, k: &Key) -> Option<&Value> {
        match k {
            Key::Str(s) => self.get(s),
            Key::Wtf16(_) => self.plain_position(k).map(|p| &self.plain[p].1),
        }
    }

    /// Sets a key, as `o[k] = v` does: a key that is there keeps its place and gets the new value (the old one is
    /// returned); a new one goes where JavaScript's order puts it.
    pub fn insert(&mut self, k: String, v: Value) -> Option<Value> {
        self.insert_key(Key::Str(k), v)
    }

    /// `insert` with a `Key`.
    pub fn insert_key(&mut self, k: Key, v: Value) -> Option<Value> {
        if let Some(i) = k.as_str().and_then(array_index) {
            return match self.extra.get_or_insert_default().indices.entry(i) {
                std::collections::btree_map::Entry::Occupied(mut e) => Some(std::mem::replace(&mut e.get_mut().1, v)),
                std::collections::btree_map::Entry::Vacant(e) => {
                    e.insert((k, v));
                    None
                }
            };
        }
        if let Some(p) = self.plain_position(&k) {
            return Some(std::mem::replace(&mut self.plain[p].1, v));
        }
        let at = self.plain.len();
        if let (Some(lookup), Key::Str(s)) = (self.extra.as_mut().and_then(|x| x.lookup.as_mut()), &k) {
            lookup.insert(s.clone(), at);
        }
        self.plain.push((k, v));
        if self.plain.len() > SCAN && self.lookup().is_none() {
            let lookup = self.plain.iter().enumerate().filter_map(|(i, (k, _))| k.as_str().map(|s| (s.to_owned(), i))).collect();
            self.extra.get_or_insert_default().lookup = Some(lookup);
        }
        None
    }

    /// The entries in order.
    pub fn iter(&self) -> impl Iterator<Item = (&Key, &Value)> {
        self.extra.iter().flat_map(|x| x.indices.values()).map(|(k, v)| (k, v)).chain(self.plain.iter().map(|(k, v)| (k, v)))
    }

    /// The entries in order, taken.
    pub fn into_entries(self) -> Vec<(Key, Value)> {
        let mut out: Vec<(Key, Value)> = self.extra.map(|x| x.indices.into_values().collect()).unwrap_or_default();
        out.extend(self.plain);
        out
    }
}

// ---------------------------------------------------------------------------------------------------------------
// JSON.parse

/// A string's value: text when its units are well-formed, else the units.
pub fn string_value(units: &[u16]) -> Value {
    match Key::from_units(units) {
        Key::Str(s) => Value::Str(s),
        Key::Wtf16(u) => Value::Wtf16(u),
    }
}

/// How deep `parse` lets arrays and objects nest (V8's limit is the stack; this one is far past any text the core
/// writes).
const PARSE_DEPTH: usize = 4096;

struct Parser<'a> {
    b: &'a [u8],
    at: usize,
}

impl<'a> Parser<'a> {
    /// A fault at the parser's place, as V8 names one: the position in UTF-16 units, then the line and column.
    fn fail(&self, what: &str) -> SohError {
        let (mut at, mut line, mut start, mut last) = (0, 1, 0, 0);
        for &c in &self.b[..self.at] {
            // A continuation byte adds no unit; a four-byte character is two.
            at += usize::from(c & 0xc0 != 0x80) + usize::from(c >= 0xf0);
            if c == b'\r' || (c == b'\n' && last != b'\r') {
                line += 1;
            }
            if c == b'\r' || c == b'\n' {
                start = at;
            }
            last = c;
        }
        SohError::new(format!("{what} at position {at} (line {line} column {})", at - start + 1))
    }

    /// Text that can't be there, where V8 says nothing of what it wanted: named by what was found, with up to ten
    /// UTF-16 units of the text on each side. (Half of a surrogate pair shows as U+FFFD: the message is a String.)
    fn unexpected(&self) -> SohError {
        const SIDE: usize = 10;
        match self.b.get(self.at) {
            None => return SohError::new("Unexpected end of JSON input"),
            Some(b'0'..=b'9' | b'-') => return self.fail("Unexpected number in JSON"),
            Some(b'"') => return self.fail("Unexpected string in JSON"),
            Some(_) => {}
        }
        let text = std::str::from_utf8(self.b).expect("UTF-8 text");
        if matches!(text, "NaN" | "Infinity" | "undefined" | "[object Object]") {
            return SohError::new(format!("\"{text}\" is not valid JSON"));
        }
        let units: Vec<u16> = text.encode_utf16().collect();
        let (at, n) = (text[..self.at].encode_utf16().count(), units.len());
        let (from, to) = match () {
            () if n <= 2 * SIDE => (0, n),
            () if at < SIDE => (0, at + SIDE),
            () if at < n - SIDE => (at - SIDE, at + SIDE),
            () => (at - SIDE, n),
        };
        let part = |a: usize, b: usize| String::from_utf16_lossy(&units[a..b]);
        let dots = |cut: bool| if cut { "..." } else { "" };
        SohError::new(format!("Unexpected token '{}', {}\"{}\"{} is not valid JSON", part(at, at + 1), dots(from > 0), part(from, to), dots(to < n)))
    }

    fn ws(&mut self) {
        while self.at < self.b.len() && matches!(self.b[self.at], b' ' | b'\t' | b'\n' | b'\r') {
            self.at += 1;
        }
    }

    fn eat(&mut self, c: u8) -> bool {
        if self.at < self.b.len() && self.b[self.at] == c {
            self.at += 1;
            true
        } else {
            false
        }
    }

    fn literal(&mut self, word: &str, v: Value) -> Result<Value, SohError> {
        for &c in word.as_bytes() {
            if !self.eat(c) {
                return Err(self.unexpected());
            }
        }
        Ok(v)
    }

    fn value(&mut self, depth: usize) -> Result<Value, SohError> {
        self.ws();
        let Some(&c) = self.b.get(self.at) else {
            return Err(self.unexpected());
        };
        match c {
            b'{' | b'[' if depth >= PARSE_DEPTH => Err(self.fail("JSON.parse: nesting too deep")),
            b'{' => {
                self.at += 1;
                let mut m = Map::new();
                self.ws();
                if self.eat(b'}') {
                    return Ok(Value::Obj(m));
                }
                let mut wanted = "Expected property name or '}' in JSON";
                loop {
                    self.ws();
                    if self.b.get(self.at) != Some(&b'"') {
                        return Err(self.fail(wanted));
                    }
                    wanted = "Expected double-quoted property name in JSON";
                    let k = Key::from_units(&self.string_units()?);
                    self.ws();
                    if !self.eat(b':') {
                        return Err(self.fail("Expected ':' after property name in JSON"));
                    }
                    let v = self.value(depth + 1)?;
                    // A key given twice keeps its first place and its last value, as JSON.parse's.
                    m.insert_key(k, v);
                    self.ws();
                    if self.eat(b',') {
                        continue;
                    }
                    if self.eat(b'}') {
                        return Ok(Value::Obj(m));
                    }
                    return Err(self.fail("Expected ',' or '}' after property value in JSON"));
                }
            }
            b'[' => {
                self.at += 1;
                let mut l = Vec::new();
                self.ws();
                if self.eat(b']') {
                    return Ok(Value::List(l));
                }
                loop {
                    l.push(self.value(depth + 1)?);
                    self.ws();
                    if self.eat(b',') {
                        continue;
                    }
                    if self.eat(b']') {
                        return Ok(Value::List(l));
                    }
                    return Err(self.fail("Expected ',' or ']' after array element in JSON"));
                }
            }
            b'"' => Ok(string_value(&self.string_units()?)),
            b't' => self.literal("true", Value::Bool(true)),
            b'f' => self.literal("false", Value::Bool(false)),
            b'n' => self.literal("null", Value::Null),
            b'-' | b'0'..=b'9' => self.number(),
            _ => Err(self.unexpected()),
        }
    }

    fn digits(&mut self) -> usize {
        let start = self.at;
        while self.at < self.b.len() && self.b[self.at].is_ascii_digit() {
            self.at += 1;
        }
        self.at - start
    }

    fn number(&mut self) -> Result<Value, SohError> {
        let start = self.at;
        self.eat(b'-');
        if self.eat(b'0') {
            // No leading zeros.
            if self.b.get(self.at).is_some_and(u8::is_ascii_digit) {
                return Err(self.fail("Unexpected number in JSON"));
            }
        } else if self.digits() == 0 {
            return Err(self.fail("No number after minus sign in JSON"));
        }
        if self.eat(b'.') && self.digits() == 0 {
            return Err(self.fail("Unterminated fractional number in JSON"));
        }
        if self.eat(b'e') || self.eat(b'E') {
            if !self.eat(b'+') {
                self.eat(b'-');
            }
            if self.digits() == 0 {
                return Err(self.fail("Exponent part is missing a number in JSON"));
            }
        }
        let text = std::str::from_utf8(&self.b[start..self.at]).expect("ASCII");
        Ok(Value::Num(parse_js_number(text)))
    }

    /// A string literal's UTF-16 units (lone surrogates from \u escapes kept).
    fn string_units(&mut self) -> Result<Vec<u16>, SohError> {
        self.at += 1;
        let mut out: Vec<u16> = Vec::new();
        loop {
            let run = self.at;
            while self.at < self.b.len() && !matches!(self.b[self.at], b'"' | b'\\' | 0..=0x1f) {
                self.at += 1;
            }
            // The text is a &str, so a run of plain bytes is UTF-8.
            out.extend(std::str::from_utf8(&self.b[run..self.at]).expect("UTF-8 text").encode_utf16());
            match self.b.get(self.at) {
                None => return Err(self.fail("Unterminated string in JSON")),
                Some(b'"') => {
                    self.at += 1;
                    return Ok(out);
                }
                Some(b'\\') => {
                    self.at += 1;
                    let Some(&e) = self.b.get(self.at) else {
                        return Err(SohError::new("Unexpected end of JSON input"));
                    };
                    self.at += 1;
                    out.push(match e {
                        b'"' => 0x22,
                        b'\\' => 0x5c,
                        b'/' => 0x2f,
                        b'b' => 0x08,
                        b'f' => 0x0c,
                        b'n' => 0x0a,
                        b'r' => 0x0d,
                        b't' => 0x09,
                        b'u' => {
                            let mut u = 0;
                            for _ in 0..4 {
                                let Some(d) = self.b.get(self.at).and_then(|&c| char::from(c).to_digit(16)) else {
                                    return Err(self.fail("Bad Unicode escape in JSON"));
                                };
                                u = u * 16 + d as u16;
                                self.at += 1;
                            }
                            u
                        }
                        _ => {
                            self.at -= 1;
                            return Err(self.fail("Bad escaped character in JSON"));
                        }
                    });
                }
                Some(_) => return Err(self.fail("Bad control character in string literal in JSON")),
            }
        }
    }
}

/// `JSON.parse(text)`: a key given twice keeps its first place and its last value; numbers are read as `Number`
/// reads them. Malformed text is a SohError in V8's words (json-parser.cc, as Node 23 words them), which some callers
/// hand on.
pub fn parse(text: &str) -> Result<Value, SohError> {
    let mut p = Parser { b: text.as_bytes(), at: 0 };
    let v = p.value(0)?;
    p.ws();
    if p.at != p.b.len() {
        return Err(p.fail("Unexpected non-whitespace character after JSON"));
    }
    Ok(v)
}

// ---------------------------------------------------------------------------------------------------------------
// JSON.stringify

const HEX: &[u8; 16] = b"0123456789abcdef";

fn push_escaped_unit(out: &mut String, u: u16) {
    match u {
        0x22 => out.push_str("\\\""),
        0x5c => out.push_str("\\\\"),
        0x08 => out.push_str("\\b"),
        0x0c => out.push_str("\\f"),
        0x0a => out.push_str("\\n"),
        0x0d => out.push_str("\\r"),
        0x09 => out.push_str("\\t"),
        _ => {
            out.push_str("\\u");
            for s in [12, 8, 4, 0] {
                out.push(HEX[usize::from((u >> s) & 0xf)] as char);
            }
        }
    }
}

/// A string as JSON.stringify quotes it (well-formed JSON.stringify: a lone surrogate as a \u escape).
fn quote_str(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        if c < ' ' || c == '"' || c == '\\' {
            push_escaped_unit(out, c as u16);
        } else {
            out.push(c);
        }
    }
    out.push('"');
}

fn quote_units(out: &mut String, units: &[u16]) {
    out.push('"');
    for c in char::decode_utf16(units.iter().copied()) {
        match c {
            Ok(c) if c < ' ' || c == '"' || c == '\\' => push_escaped_unit(out, c as u16),
            Ok(c) => out.push(c),
            Err(e) => push_escaped_unit(out, e.unpaired_surrogate()),
        }
    }
    out.push('"');
}

fn quote_key(out: &mut String, k: &Key) {
    match k {
        Key::Str(s) => quote_str(out, s),
        Key::Wtf16(u) => quote_units(out, u),
    }
}

struct Writer<'a> {
    out: String,
    gap: &'a str,
    indent: String,
}

impl Writer<'_> {
    fn number(&mut self, x: f64) {
        if x.is_finite() {
            self.out.push_str(&to_js_string(x));
        } else {
            self.out.push_str("null");
        }
    }

    fn open(&mut self, c: char) {
        self.out.push(c);
        if !self.gap.is_empty() {
            self.indent.push_str(self.gap);
        }
    }

    fn sep(&mut self, first: bool) {
        if !first {
            self.out.push(',');
        }
        if !self.gap.is_empty() {
            self.out.push('\n');
            self.out.push_str(&self.indent);
        }
    }

    fn close(&mut self, c: char) {
        if !self.gap.is_empty() {
            self.indent.truncate(self.indent.len() - self.gap.len());
            self.out.push('\n');
            self.out.push_str(&self.indent);
        }
        self.out.push(c);
    }

    /// A typed array, as JSON.stringify writes one: an object of its elements by index.
    fn elements(&mut self, xs: impl ExactSizeIterator<Item = f64>) {
        if xs.len() == 0 {
            self.out.push_str("{}");
            return;
        }
        self.open('{');
        for (i, x) in xs.enumerate() {
            self.sep(i == 0);
            self.out.push('"');
            self.out.push_str(&i.to_string());
            self.out.push_str(if self.gap.is_empty() { "\":" } else { "\": " });
            self.number(x);
        }
        self.close('}');
    }

    fn value(&mut self, v: &Value) -> Result<(), SohError> {
        match v {
            Value::Null => self.out.push_str("null"),
            Value::Bool(b) => self.out.push_str(if *b { "true" } else { "false" }),
            Value::Num(x) => self.number(*x),
            Value::Str(s) => quote_str(&mut self.out, s),
            Value::Wtf16(u) => quote_units(&mut self.out, u),
            Value::Big(_) => return Err(SohError::arg("Do not know how to serialize a BigInt")),
            Value::Handle(_) => return Err(SohError::arg("a handle is a number of this instance, which no text can hold")),
            Value::Bytes(a) => self.elements(a.iter().map(|&x| f64::from(x))),
            Value::F32s(a) => self.elements(a.iter().map(|&x| f64::from(x))),
            Value::F64s(a) => self.elements(a.iter().copied()),
            Value::U16s(a) => self.elements(a.iter().map(|&x| f64::from(x))),
            Value::U32s(a) => self.elements(a.iter().map(|&x| f64::from(x))),
            Value::I32s(a) => self.elements(a.iter().map(|&x| f64::from(x))),
            Value::List(l) => {
                if l.is_empty() {
                    self.out.push_str("[]");
                    return Ok(());
                }
                self.open('[');
                for (i, x) in l.iter().enumerate() {
                    self.sep(i == 0);
                    self.value(x)?;
                }
                self.close(']');
            }
            // In a list, undefined is null; a property that is undefined is left out below. A Map or a Set has no
            // properties of its own.
            Value::Undef => self.out.push_str("null"),
            Value::Map(_) | Value::Set(_) => self.out.push_str("{}"),
            Value::Obj(m) => {
                let mut present = m.iter().filter(|(_, x)| !matches!(x, Value::Undef)).peekable();
                if present.peek().is_none() {
                    self.out.push_str("{}");
                    return Ok(());
                }
                self.open('{');
                for (i, (k, x)) in present.enumerate() {
                    self.sep(i == 0);
                    quote_key(&mut self.out, k);
                    self.out.push(':');
                    if !self.gap.is_empty() {
                        self.out.push(' ');
                    }
                    self.value(x)?;
                }
                self.close('}');
            }
        }
        Ok(())
    }
}

/// `JSON.stringify(v, null, indent)`: -0 as 0, NaN and the infinities as null, typed arrays as objects by index,
/// strings escaped as JSON.stringify escapes them. An indent past 10 characters is cut to 10, as JavaScript's is.
/// Undefined in a list is null, a property that is undefined is left out, a Map or a Set is {} (undefined whole, which
/// JavaScript gives no text for, is null here). A bigint has no JSON (JavaScript throws a TypeError): `try_stringify`
/// gives that as an error, and this panics.
pub fn stringify(v: &Value, indent: Option<&str>) -> String {
    try_stringify(v, indent).expect("JSON.stringify of a value with a bigint")
}

/// `stringify`, with a bigint in the value as an error (an ArgError, "Do not know how to serialize a BigInt").
pub fn try_stringify(v: &Value, indent: Option<&str>) -> Result<String, SohError> {
    let gap = indent.unwrap_or("");
    // The first 10 UTF-16 units, as JavaScript cuts it (at a char boundary: a pair that straddles unit 10 goes).
    let mut units = 0;
    let cut = gap.char_indices().find(|(_, c)| {
        units += c.len_utf16();
        units > 10
    });
    let gap = match cut {
        Some((i, _)) => &gap[..i],
        None => gap,
    };
    let mut w = Writer { out: String::new(), gap, indent: String::new() };
    w.value(v)?;
    Ok(w.out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(m: &Map) -> Vec<String> {
        m.iter().map(|(k, _)| k.to_string()).collect()
    }

    #[test]
    fn array_indices_are_canonical_integers_below_2_pow_32_minus_1() {
        for (k, want) in [("0", Some(0)), ("7", Some(7)), ("4294967294", Some(4_294_967_294)), ("4294967295", None), ("01", None), ("-0", None),
            ("-1", None), ("1.5", None), ("1e3", None), ("", None), (" 1", None), ("99999999999", None), ("+1", None)] {
            assert_eq!(array_index(k), want, "{k:?}");
        }
    }

    #[test]
    fn keys_go_in_javascripts_order() {
        // As `const o = {}; o.b = 0; o[10] = 0; o.a = 0; o[2] = 0; o['01'] = 0; o[4294967295] = 0; o[0] = 0;
        // Object.keys(o)` gives.
        let mut m = Map::new();
        for k in ["b", "10", "a", "2", "01", "4294967295", "0"] {
            assert_eq!(m.insert(k.to_owned(), Value::Null), None);
        }
        assert_eq!(keys(&m), ["0", "2", "10", "b", "a", "01", "4294967295"]);
        // Setting a key again keeps its place and returns the old value.
        assert_eq!(m.insert("b".to_owned(), Value::Bool(true)), Some(Value::Null));
        assert_eq!(m.insert("2".to_owned(), Value::Bool(true)), Some(Value::Null));
        assert_eq!(keys(&m), ["0", "2", "10", "b", "a", "01", "4294967295"]);
        assert_eq!(m.get("b"), Some(&Value::Bool(true)));
        assert_eq!(m.get("2"), Some(&Value::Bool(true)));
        assert_eq!(m.get("01"), Some(&Value::Null));
        assert_eq!(m.get("1"), None);
        assert_eq!(m.len(), 7);
    }

    #[test]
    fn a_value_stays_small() {
        assert!(std::mem::size_of::<Value>() <= 40, "{}", std::mem::size_of::<Value>());
    }

    #[test]
    fn keys_made_from_numbers_are_their_javascript_text() {
        let mut m = Map::new();
        for x in [5e-7, 1e21, -0.0, 4294967295.0, 4294967294.0, 1.5, -1.0, 3.0] {
            m.insert(to_js_string(x), Value::Num(x));
        }
        assert_eq!(keys(&m), ["0", "3", "4294967294", "5e-7", "1e+21", "4294967295", "1.5", "-1"]);
    }

    #[test]
    fn a_large_object_looks_keys_up_by_hash_and_keeps_order() {
        let mut m = Map::new();
        for i in 0..100_000 {
            m.insert(format!("k{i}"), Value::Num(f64::from(i)));
            m.insert(format!("{}", 99_999 - i), Value::Num(f64::from(i)));
        }
        assert_eq!(m.len(), 200_000);
        assert_eq!(m.get("k77777"), Some(&Value::Num(77777.0)));
        assert_eq!(m.get("0"), Some(&Value::Num(99999.0)));
        let ks: Vec<String> = keys(&m);
        assert_eq!(ks[0], "0");
        assert_eq!(ks[99_999], "99999");
        assert_eq!(ks[100_000], "k0");
        assert_eq!(ks[199_999], "k99999");
        // Setting one again keeps its place.
        assert_eq!(m.insert("k5".to_owned(), Value::Null), Some(Value::Num(5.0)));
        assert_eq!(m.len(), 200_000);
        assert_eq!(keys(&m)[100_005], "k5");
        assert_eq!(m.get("k5"), Some(&Value::Null));
    }

    #[test]
    fn keys_with_a_lone_surrogate_keep_their_place() {
        let mut m = Map::new();
        m.insert("a".to_owned(), Value::Null);
        let lone = Key::from_units(&[0xD800]);
        assert!(matches!(lone, Key::Wtf16(_)));
        m.insert_key(lone.clone(), Value::Num(1.0));
        m.insert("b".to_owned(), Value::Null);
        m.insert_key(lone.clone(), Value::Num(2.0));
        assert_eq!(m.get_key(&lone), Some(&Value::Num(2.0)));
        assert_eq!(m.iter().map(|(k, _)| k.to_units()).collect::<Vec<_>>(), [vec![0x61], vec![0xD800], vec![0x62]]);
        assert_eq!(Key::from_units(&[0xD83D, 0xDE80]), Key::Str("🚀".to_owned()));
    }

    #[test]
    fn stringify_is_json_stringify() {
        let v = parse(r#"{"b":1,"10":[1,-0,1e21,5e-7,null,true,"x"],"a":{"2":"two","1":"one","":{}},"e":[]}"#).unwrap();
        assert_eq!(stringify(&v, None), r#"{"10":[1,0,1e+21,5e-7,null,true,"x"],"b":1,"a":{"1":"one","2":"two","":{}},"e":[]}"#);
        assert_eq!(stringify(&v, Some("  ")), "{\n  \"10\": [\n    1,\n    0,\n    1e+21,\n    5e-7,\n    null,\n    true,\n    \"x\"\n  ],\n  \"b\": 1,\n  \"a\": {\n    \"1\": \"one\",\n    \"2\": \"two\",\n    \"\": {}\n  },\n  \"e\": []\n}");
        assert_eq!(stringify(&Value::Num(f64::NAN), None), "null");
        assert_eq!(stringify(&Value::Num(f64::NEG_INFINITY), None), "null");
        assert_eq!(stringify(&Value::Str("a\"\\\n\u{1}\u{7f}é🚀\u{2028}".to_owned()), None), "\"a\\\"\\\\\\n\\u0001\u{7f}é🚀\u{2028}\"");
        assert_eq!(stringify(&Value::Wtf16(Arc::from(&[0x61u16, 0xDC00, 0xD800][..])), None), "\"a\\udc00\\ud800\"");
        assert_eq!(stringify(&Value::F64s(Arc::from(&[1.5f64, -0.0][..])), None), r#"{"0":1.5,"1":0}"#);
        assert_eq!(stringify(&Value::Bytes(Arc::from(&[][..])), None), "{}");
        assert_eq!(stringify(&Value::I32s(Arc::from(&[-7i32, 7][..])), None), r#"{"0":-7,"1":7}"#);
        assert_eq!(stringify(&Value::List(vec![Value::Null]), Some("0123456789abc")), "[\n0123456789null\n]");
        assert!(try_stringify(&Value::List(vec![Value::Big(1)]), None).is_err());
        // JSON.stringify([undefined, new Map([[1, 2]]), new Set([1]), { a: undefined }, { a: undefined, b: 1, c: undefined }])
        let undef = |keys: &[(&str, Value)]| {
            let mut m = Map::new();
            for (k, v) in keys {
                m.insert((*k).to_owned(), v.clone());
            }
            Value::Obj(m)
        };
        let v = Value::List(vec![
            Value::Undef,
            Value::Map(vec![(Value::Num(1.0), Value::Num(2.0))]),
            Value::Set(vec![Value::Num(1.0)]),
            undef(&[("a", Value::Undef)]),
            undef(&[("a", Value::Undef), ("b", Value::Num(1.0)), ("c", Value::Undef)]),
        ]);
        assert_eq!(stringify(&v, None), r#"[null,{},{},{},{"b":1}]"#);
        assert_eq!(stringify(&undef(&[("a", Value::Undef)]), Some(" ")), "{}");
    }

    #[test]
    fn parse_is_json_parse() {
        // The last of a key given twice wins, in the first one's place.
        let v = parse(r#"{"a":1,"b":2,"a":3}"#).unwrap();
        assert_eq!(stringify(&v, None), r#"{"a":3,"b":2}"#);
        assert_eq!(parse(" [1.5e3, -0, 0.1, \"\\u00e9\\ud83d\\ude80\"] ").unwrap(), Value::List(vec![Value::Num(1500.0), Value::Num(-0.0), Value::Num(0.1), Value::Str("é🚀".to_owned())]));
        let Value::Num(z) = parse("-0").unwrap() else { panic!() };
        assert!(z == 0.0 && z.is_sign_negative());
        assert_eq!(parse(r#""\ud800""#).unwrap(), Value::Wtf16(Arc::from(&[0xD800u16][..])));
        for bad in ["", "01", "1.", ".1", "+1", "[1,]", "{\"a\":1,}", "{a:1}", "'a'", "\"\t\"", "\"\\x\"", "\"\\u12\"", "nul", "1 2", "[", "NaN", "Infinity", "-", "1e", "\"a"] {
            assert!(parse(bad).is_err(), "{bad:?}");
        }
    }
}
