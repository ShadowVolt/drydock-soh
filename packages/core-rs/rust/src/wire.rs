// SPDX-License-Identifier: MIT
//! Values across the boundary: the wire format the TypeScript loader (src/index.ts) and the module speak.
//!
//! A value is a tag byte and its body, little-endian:
//!
//! | tag | kind     | body                                                                  |
//! |-----|----------|-----------------------------------------------------------------------|
//! | 0   | null     | none                                                                  |
//! | 1   | false    | none                                                                  |
//! | 2   | true     | none                                                                  |
//! | 3   | number   | f64, 8 bytes (every bit kept: -0 and NaN too)                         |
//! | 4   | bigint   | i64, 8 bytes                                                          |
//! | 5   | string   | u32 byte length, then UTF-8                                           |
//! | 6   | bytes    | u32 count, zero bytes up to the next multiple of 8, then the u8s      |
//! | 7   | f32s     | as bytes, with f32s                                                   |
//! | 8   | f64s     | as bytes, with f64s                                                   |
//! | 9   | u16s     | as bytes, with u16s                                                   |
//! | 10  | u32s     | as bytes, with u32s                                                   |
//! | 11  | list     | u32 count, then each value                                            |
//! | 12  | object   | u32 count, then each key and its value                                |
//! | 13  | wtf16    | u32 unit count, then the UTF-16 units: a string with a lone surrogate |
//! | 14  | undefined | none                                                                 |
//! | 15  | map      | u32 count, then each key (any value) and its value                    |
//! | 16  | set      | u32 count, then each value                                            |
//! | 17  | i32s     | as bytes, with i32s                                                   |
//! | 18  | handle   | u8 kind (handles.rs `Kind`), then its number and its `Rev`, f64s      |
//!
//! Undefined is a value in a list, a map or a set only. An object's property that is undefined is left out, on both
//! sides (as JSON.stringify leaves it out), so a buffer with one is refused, as is one that is undefined whole. A map
//! or set is JavaScript's Map or Set, its entries in the order they were made. JavaScript holds a scalar key once, so
//! a buffer with one twice is refused (a list or object as a key is itself, never the same as another).
//!
//! A typed array's data starts at a multiple of 8 from the buffer's start, and buffers start at a multiple of 8 in
//! memory (dd_alloc and the result buffers), so the loader reads and writes them through typed-array views. Scalars
//! and wtf16 units need no alignment. Lists and objects nest at most `MAX_DEPTH` deep.
//!
//! Every JavaScript string crosses unchanged. A well-formed one (every surrogate in a pair) is a string, UTF-8, and
//! `Value::Str` in Rust; one with a lone surrogate (a QString can hold one, and the core keeps it in names) is a
//! wtf16, its UTF-16 units, and `Value::Wtf16`. An object key is a u32 length and UTF-8 bytes, or, with the length's
//! top bit set, that many UTF-16 units, for a key with a lone surrogate (`json::Key`). A wtf16 string or key whose
//! units are well-formed is read as text, so a string has one form in Rust. An object never has a key twice (a
//! JavaScript object can't), so a buffer with one is refused.
//!
//! A call's result (boundary.rs) is an envelope: a u32 status (0 a value, 1 an error), four zero bytes, then the value,
//! or the error as an object `{ kind, message, suggest? }`.

use crate::format::errors::room;
use crate::handles::{Handle, Kind};
use crate::js::json::{string_value, Key, Map};
use std::collections::HashSet;
use std::sync::Arc;

/// A value across the boundary.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    /// A string with a lone surrogate, as its UTF-16 units (never well-formed: those are `Str`).
    Wtf16(Arc<[u16]>),
    Big(i64),
    Bytes(Arc<[u8]>),
    F32s(Arc<[f32]>),
    F64s(Arc<[f64]>),
    U16s(Arc<[u16]>),
    U32s(Arc<[u32]>),
    I32s(Arc<[i32]>),
    List(Vec<Value>),
    /// Keys in JavaScript's order (js/json.rs). A property whose value is Undef is left out when it is encoded.
    Obj(Map),
    /// JavaScript's undefined, in a list, a map or a set.
    Undef,
    /// A JavaScript Map: its entries, in the order made.
    Map(Vec<(Value, Value)>),
    /// A JavaScript Set: its values, in the order made.
    Set(Vec<Value>),
    /// Something this instance keeps, by its number (handles.rs). In TypeScript it is the object that stands for it.
    Handle(Handle),
}

/// An error result: a refusal (`kind` "SohError", which the loader throws as core's SohError with the same message and
/// suggest) or a fault of the call itself (another kind, thrown as an Error with that name).
#[derive(Clone, Debug, PartialEq)]
pub struct SohError {
    pub kind: &'static str,
    pub message: String,
    pub suggest: Option<Value>,
    /// In a list of edits, which one refused and what it said without its name; `message` is the whole text.
    pub edit: Option<Box<EditNamed>>,
    /// Refused for want of palette slots, and how many are missing: the runner makes room and tries again (texture/make_room.rs).
    pub no_room: Option<usize>,
}

/// The edit of a list that refused: its number from 1, its op (None for one that has no name), and its own words.
#[derive(Clone, Debug, PartialEq)]
pub struct EditNamed {
    pub number: u32,
    pub op: Option<String>,
    pub reason: String,
}

impl SohError {
    /// A refusal, with its words as the user reads them.
    pub fn new(message: impl Into<String>) -> SohError {
        SohError { kind: "SohError", message: message.into(), suggest: None, edit: None, no_room: None }
    }

    /// A refusal that names the value that builds (core's Suggestion: `{ op, path, value }`).
    pub fn with_suggest(message: impl Into<String>, suggest: Value) -> SohError {
        SohError { kind: "SohError", message: message.into(), suggest: Some(suggest), edit: None, no_room: None }
    }

    /// The same refusal, for want of this many palette slots.
    pub fn for_room(self, slots: usize) -> SohError {
        SohError { no_room: Some(slots.max(1)), ..self }
    }

    /// An argument of the wrong shape (a bug of the caller, not a refusal).
    pub fn arg(message: impl Into<String>) -> SohError {
        SohError { kind: crate::ops::ARG_ERROR, message: message.into(), suggest: None, edit: None, no_room: None }
    }

    /// A buffer that isn't the wire format.
    pub fn wire(message: impl Into<String>) -> SohError {
        SohError { kind: "WireError", message: message.into(), suggest: None, edit: None, no_room: None }
    }
}

/// How deep lists and objects may nest.
pub const MAX_DEPTH: usize = 128;

const NULL: u8 = 0;
const FALSE: u8 = 1;
const TRUE: u8 = 2;
const NUM: u8 = 3;
const BIG: u8 = 4;
const STR: u8 = 5;
const BYTES: u8 = 6;
const F32S: u8 = 7;
const F64S: u8 = 8;
const U16S: u8 = 9;
const U32S: u8 = 10;
const LIST: u8 = 11;
const OBJ: u8 = 12;
const WTF16: u8 = 13;
const UNDEF: u8 = 14;
const MAP: u8 = 15;
const SET: u8 = 16;
const I32S: u8 = 17;
const HANDLE: u8 = 18;

/// The top bit of a key's length: the key is UTF-16 units, not UTF-8.
const KEY_UNITS: u32 = 0x8000_0000;

#[inline]
fn align8(at: usize) -> usize {
    (at + 7) & !7
}

/// The end of a value encoded at `at` (the bytes it takes, alignment included).
pub fn encoded_end(v: &Value, at: usize) -> usize {
    let at = at + 1;
    match v {
        Value::Null | Value::Bool(_) | Value::Undef => at,
        Value::Num(_) | Value::Big(_) => at + 8,
        Value::Handle(_) => at + 17,
        Value::Str(s) => at + 4 + s.len(),
        Value::Wtf16(u) => at + 4 + 2 * u.len(),
        Value::Bytes(a) => align8(at + 4) + a.len(),
        Value::F32s(a) => align8(at + 4) + 4 * a.len(),
        Value::F64s(a) => align8(at + 4) + 8 * a.len(),
        Value::U16s(a) => align8(at + 4) + 2 * a.len(),
        Value::U32s(a) => align8(at + 4) + 4 * a.len(),
        Value::I32s(a) => align8(at + 4) + 4 * a.len(),
        Value::List(l) | Value::Set(l) => l.iter().fold(at + 4, |end, x| encoded_end(x, end)),
        Value::Obj(m) => present(m).fold(at + 4, |end, (k, x)| encoded_end(x, end + key_len(k))),
        Value::Map(m) => m.iter().fold(at + 4, |end, (k, x)| encoded_end(x, encoded_end(k, end))),
    }
}

/// An object's properties that are not undefined: the ones it is written with.
fn present(m: &Map) -> impl Iterator<Item = (&Key, &Value)> {
    m.iter().filter(|(_, x)| !matches!(x, Value::Undef))
}

/// The bytes a key takes.
fn key_len(k: &Key) -> usize {
    match k {
        Key::Str(s) => 4 + s.len(),
        Key::Wtf16(u) => 4 + 2 * u.len(),
    }
}

fn put_units(buf: &mut [u8], at: usize, u: &[u16]) -> usize {
    for (c, x) in buf[at..at + 2 * u.len()].as_chunks_mut::<2>().0.iter_mut().zip(u.iter()) {
        c.copy_from_slice(&x.to_le_bytes());
    }
    at + 2 * u.len()
}

fn put_key(buf: &mut [u8], at: usize, k: &Key) -> usize {
    // A key's length shares its 32 bits with KEY_UNITS: a longer one would be read as another key (wire.ts refuses
    // one in measure). No result holds a key of 2 GB, so this is a bug's trap, not a refusal.
    let n = match k {
        Key::Str(s) => s.len(),
        Key::Wtf16(u) => u.len(),
    };
    assert!(n < KEY_UNITS as usize, "a key of {n} bytes or units is past the wire's 2^31 - 1");
    match k {
        Key::Str(s) => put_str(buf, at, s),
        Key::Wtf16(u) => {
            let at = put_u32(buf, at, u.len() | KEY_UNITS as usize);
            put_units(buf, at, u)
        }
    }
}

fn put_u32(buf: &mut [u8], at: usize, n: usize) -> usize {
    buf[at..at + 4].copy_from_slice(&(n as u32).to_le_bytes());
    at + 4
}

fn put_str(buf: &mut [u8], at: usize, s: &str) -> usize {
    let at = put_u32(buf, at, s.len());
    buf[at..at + s.len()].copy_from_slice(s.as_bytes());
    at + s.len()
}

/// A typed array's head: its tag, count and the zero padding up to its data; returns where the data starts.
fn put_array_head(buf: &mut [u8], at: usize, tag: u8, n: usize) -> usize {
    buf[at] = tag;
    let at = put_u32(buf, at + 1, n);
    let data = align8(at);
    buf[at..data].fill(0);
    data
}

/// Writes the value at `at` into a buffer long enough for it (`encoded_end`); returns its end.
pub fn encode_into(v: &Value, buf: &mut [u8], at: usize) -> usize {
    match v {
        Value::Null => {
            buf[at] = NULL;
            at + 1
        }
        Value::Bool(b) => {
            buf[at] = if *b { TRUE } else { FALSE };
            at + 1
        }
        Value::Num(x) => {
            buf[at] = NUM;
            buf[at + 1..at + 9].copy_from_slice(&x.to_le_bytes());
            at + 9
        }
        Value::Big(x) => {
            buf[at] = BIG;
            buf[at + 1..at + 9].copy_from_slice(&x.to_le_bytes());
            at + 9
        }
        Value::Handle(h) => {
            buf[at] = HANDLE;
            buf[at + 1] = h.kind as u8;
            buf[at + 2..at + 10].copy_from_slice(&h.n.to_le_bytes());
            buf[at + 10..at + 18].copy_from_slice(&h.rev.to_le_bytes());
            at + 18
        }
        Value::Str(s) => {
            buf[at] = STR;
            put_str(buf, at + 1, s)
        }
        Value::Wtf16(u) => {
            buf[at] = WTF16;
            let at = put_u32(buf, at + 1, u.len());
            put_units(buf, at, u)
        }
        Value::Bytes(a) => {
            let d = put_array_head(buf, at, BYTES, a.len());
            buf[d..d + a.len()].copy_from_slice(a);
            d + a.len()
        }
        Value::F32s(a) => {
            let d = put_array_head(buf, at, F32S, a.len());
            for (c, x) in buf[d..d + 4 * a.len()].as_chunks_mut::<4>().0.iter_mut().zip(a.iter()) {
                c.copy_from_slice(&x.to_le_bytes());
            }
            d + 4 * a.len()
        }
        Value::F64s(a) => {
            let d = put_array_head(buf, at, F64S, a.len());
            for (c, x) in buf[d..d + 8 * a.len()].as_chunks_mut::<8>().0.iter_mut().zip(a.iter()) {
                c.copy_from_slice(&x.to_le_bytes());
            }
            d + 8 * a.len()
        }
        Value::U16s(a) => {
            let d = put_array_head(buf, at, U16S, a.len());
            for (c, x) in buf[d..d + 2 * a.len()].as_chunks_mut::<2>().0.iter_mut().zip(a.iter()) {
                c.copy_from_slice(&x.to_le_bytes());
            }
            d + 2 * a.len()
        }
        Value::U32s(a) => {
            let d = put_array_head(buf, at, U32S, a.len());
            for (c, x) in buf[d..d + 4 * a.len()].as_chunks_mut::<4>().0.iter_mut().zip(a.iter()) {
                c.copy_from_slice(&x.to_le_bytes());
            }
            d + 4 * a.len()
        }
        Value::I32s(a) => {
            let d = put_array_head(buf, at, I32S, a.len());
            for (c, x) in buf[d..d + 4 * a.len()].as_chunks_mut::<4>().0.iter_mut().zip(a.iter()) {
                c.copy_from_slice(&x.to_le_bytes());
            }
            d + 4 * a.len()
        }
        Value::Undef => {
            buf[at] = UNDEF;
            at + 1
        }
        Value::List(l) | Value::Set(l) => {
            buf[at] = if matches!(v, Value::Set(_)) { SET } else { LIST };
            let mut end = put_u32(buf, at + 1, l.len());
            for x in l {
                end = encode_into(x, buf, end);
            }
            end
        }
        Value::Obj(m) => {
            buf[at] = OBJ;
            let mut end = put_u32(buf, at + 1, present(m).count());
            for (k, x) in present(m) {
                end = put_key(buf, end, k);
                end = encode_into(x, buf, end);
            }
            end
        }
        Value::Map(m) => {
            buf[at] = MAP;
            let mut end = put_u32(buf, at + 1, m.len());
            for (k, x) in m {
                end = encode_into(k, buf, end);
                end = encode_into(x, buf, end);
            }
            end
        }
    }
}

/// A reader over one buffer.
struct Reader<'a> {
    buf: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], SohError> {
        let end = self.at.checked_add(n).filter(|&e| e <= self.buf.len());
        let Some(end) = end else {
            return Err(SohError::wire(format!("the buffer ends at byte {} inside a value", self.buf.len())));
        };
        let s = &self.buf[self.at..end];
        self.at = end;
        Ok(s)
    }

    fn u8(&mut self) -> Result<u8, SohError> {
        Ok(self.take(1)?[0])
    }

    fn u32(&mut self) -> Result<usize, SohError> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
    }

    fn eight(&mut self) -> Result<[u8; 8], SohError> {
        let b = self.take(8)?;
        let mut a = [0u8; 8];
        a.copy_from_slice(b);
        Ok(a)
    }

    fn utf8(&mut self, n: usize) -> Result<String, SohError> {
        let at = self.at;
        let b = self.take(n)?;
        match std::str::from_utf8(b) {
            Ok(s) => Ok(s.to_owned()),
            Err(_) => Err(SohError::wire(format!("the string at byte {at} isn't UTF-8"))),
        }
    }

    fn units(&mut self, n: usize) -> Result<Vec<u16>, SohError> {
        let bytes = n.checked_mul(2).ok_or_else(|| SohError::wire("a string's length overflows"))?;
        Ok(self.take(bytes)?.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect())
    }

    fn key(&mut self) -> Result<Key, SohError> {
        let n = self.u32()?;
        if n as u32 & KEY_UNITS != 0 {
            Ok(Key::from_units(&self.units(n & !(KEY_UNITS as usize))?))
        } else {
            Ok(Key::Str(self.utf8(n)?))
        }
    }

    /// A typed array's count and data, `size` bytes each, after its padding.
    fn array(&mut self, size: usize) -> Result<&'a [u8], SohError> {
        let n = self.u32()?;
        let pad = align8(self.at) - self.at;
        let at = self.at;
        if self.take(pad)?.iter().any(|&b| b != 0) {
            return Err(SohError::wire(format!("the padding at byte {at} isn't zero")));
        }
        let bytes = n.checked_mul(size).ok_or_else(|| SohError::wire("a typed array's length overflows"))?;
        self.take(bytes)
    }

    /// A map's key or a set's value, refused when it is a scalar that is there already or -0 (JavaScript holds a scalar
    /// once, and a -0 as 0): `seen` has the encoding of each scalar so far.
    fn unique(&mut self, depth: usize, seen: &mut HashSet<&'a [u8]>) -> Result<Value, SohError> {
        let at = self.at;
        let v = self.value(depth)?;
        if matches!(v, Value::Num(x) if x == 0.0 && x.is_sign_negative()) {
            return Err(SohError::wire(format!("the map's key or set's value at byte {at} is -0, which JavaScript holds as 0")));
        }
        let scalar = matches!(v, Value::Null | Value::Undef | Value::Bool(_) | Value::Num(_) | Value::Str(_) | Value::Wtf16(_) | Value::Big(_));
        if scalar && !seen.insert(&self.buf[at..self.at]) {
            return Err(SohError::wire(format!("the map's key or set's value at byte {at} is there twice")));
        }
        Ok(v)
    }

    /// The count of a list, map or set. Each entry takes `least` bytes at least, so a count past the bytes left is a
    /// broken buffer, not an allocation.
    fn count(&mut self, at: usize, least: usize, what: &str) -> Result<usize, SohError> {
        let n = self.u32()?;
        if n > (self.buf.len() - self.at) / least {
            return Err(SohError::wire(format!("the {what} at byte {at} counts {n} values past the buffer's end")));
        }
        Ok(n)
    }

    fn value(&mut self, depth: usize) -> Result<Value, SohError> {
        let at = self.at;
        Ok(match self.u8()? {
            NULL => Value::Null,
            FALSE => Value::Bool(false),
            TRUE => Value::Bool(true),
            NUM => Value::Num(f64::from_le_bytes(self.eight()?)),
            BIG => Value::Big(i64::from_le_bytes(self.eight()?)),
            STR => {
                let n = self.u32()?;
                Value::Str(self.utf8(n)?)
            }
            WTF16 => {
                let n = self.u32()?;
                string_value(&self.units(n)?)
            }
            BYTES => {
                // A file whole, so its size is the one a user decides: refused when there is no room for the copy.
                let b = self.array(1)?;
                room(b.len(), 0)?;
                Value::Bytes(Arc::from(b))
            }
            F32S => Value::F32s(self.array(4)?.as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c)).collect()),
            F64S => Value::F64s(self.array(8)?.as_chunks::<8>().0.iter().map(|c| f64::from_le_bytes(*c)).collect()),
            U16S => Value::U16s(self.array(2)?.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect()),
            U32S => Value::U32s(self.array(4)?.as_chunks::<4>().0.iter().map(|c| u32::from_le_bytes(*c)).collect()),
            I32S => Value::I32s(self.array(4)?.as_chunks::<4>().0.iter().map(|c| i32::from_le_bytes(*c)).collect()),
            LIST | OBJ | MAP | SET if depth >= MAX_DEPTH => {
                return Err(SohError::wire(format!("lists and objects nest deeper than {MAX_DEPTH} at byte {at}")));
            }
            LIST => {
                let n = self.count(at, 1, "list")?;
                let mut l = Vec::with_capacity(n);
                for _ in 0..n {
                    l.push(self.value(depth + 1)?);
                }
                Value::List(l)
            }
            UNDEF => Value::Undef,
            HANDLE => {
                let kind = self.u8()?;
                let kind = Kind::of(kind).ok_or_else(|| SohError::wire(format!("no handle is of kind {kind}, at byte {at}")))?;
                Value::Handle(Handle { kind, n: f64::from_le_bytes(self.eight()?), rev: f64::from_le_bytes(self.eight()?) })
            }
            MAP => {
                let n = self.count(at, 2, "map")?;
                let mut seen = HashSet::new();
                let mut m = Vec::with_capacity(n);
                for _ in 0..n {
                    let k = self.unique(depth + 1, &mut seen)?;
                    m.push((k, self.value(depth + 1)?));
                }
                Value::Map(m)
            }
            SET => {
                let n = self.count(at, 1, "set")?;
                let mut seen = HashSet::new();
                let mut l = Vec::with_capacity(n);
                for _ in 0..n {
                    l.push(self.unique(depth + 1, &mut seen)?);
                }
                Value::Set(l)
            }
            OBJ => {
                let n = self.u32()?;
                if n > self.buf.len() - self.at {
                    return Err(SohError::wire(format!("the object at byte {at} counts {n} keys past the buffer's end")));
                }
                let mut m = Map::new();
                for _ in 0..n {
                    let key_at = self.at;
                    let k = self.key()?;
                    let v = self.value(depth + 1)?;
                    if matches!(v, Value::Undef) {
                        return Err(SohError::wire(format!("the object at byte {at} has undefined for the key at byte {key_at}, which is left out")));
                    }
                    if m.insert_key(k, v).is_some() {
                        return Err(SohError::wire(format!("the object at byte {at} has the key at byte {key_at} twice")));
                    }
                }
                Value::Obj(m)
            }
            tag => return Err(SohError::wire(format!("unknown tag {tag} at byte {at}"))),
        })
    }
}

/// The value a whole buffer holds; an error when it isn't the wire format or bytes are left after it.
pub fn decode(buf: &[u8]) -> Result<Value, SohError> {
    let mut r = Reader { buf, at: 0 };
    let v = r.value(0)?;
    if matches!(v, Value::Undef) {
        return Err(SohError::wire("the whole value is undefined, which is a value in a list, a map or a set only"));
    }
    if r.at != buf.len() {
        return Err(SohError::wire(format!("{} bytes are left after the value", buf.len() - r.at)));
    }
    Ok(v)
}

/// The value's encoding on its own, from byte 0 (for tests and for callers that keep a value as bytes).
pub fn encode(v: &Value) -> Vec<u8> {
    let mut buf = vec![0u8; encoded_end(v, 0)];
    let end = encode_into(v, &mut buf, 0);
    debug_assert_eq!(end, buf.len());
    buf
}

#[cfg(test)]
mod tests {
    use super::*;

    fn obj(pairs: &[(&str, Value)]) -> Value {
        let mut m = Map::new();
        for (k, v) in pairs {
            m.insert((*k).to_owned(), v.clone());
        }
        Value::Obj(m)
    }

    /// Equal, with every float compared by its bits (so NaN equals NaN and -0 differs from 0).
    fn same(a: &Value, b: &Value) -> bool {
        match (a, b) {
            (Value::Num(x), Value::Num(y)) => x.to_bits() == y.to_bits(),
            (Value::F32s(x), Value::F32s(y)) => x.len() == y.len() && x.iter().zip(y.iter()).all(|(p, q)| p.to_bits() == q.to_bits()),
            (Value::F64s(x), Value::F64s(y)) => x.len() == y.len() && x.iter().zip(y.iter()).all(|(p, q)| p.to_bits() == q.to_bits()),
            (Value::List(x), Value::List(y)) | (Value::Set(x), Value::Set(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same(p, q)),
            (Value::Obj(x), Value::Obj(y)) => {
                x.len() == y.len() && x.iter().zip(y.iter()).all(|((k, p), (l, q))| k == l && same(p, q))
            }
            (Value::Map(x), Value::Map(y)) => x.len() == y.len() && x.iter().zip(y).all(|((k, p), (l, q))| same(k, l) && same(p, q)),
            _ => a == b,
        }
    }

    fn every_kind() -> Value {
        obj(&[
            ("null", Value::Null),
            ("t", Value::Bool(true)),
            ("f", Value::Bool(false)),
            ("neg_zero", Value::Num(-0.0)),
            ("nan", Value::Num(f64::from_bits(0x7ff8_0000_0000_0001))),
            ("inf", Value::Num(f64::NEG_INFINITY)),
            ("big", Value::Big(i64::MIN)),
            ("s", Value::Str("é ✓ 🚀".to_owned())),
            ("bytes", Value::Bytes(Arc::from(&[1u8, 2, 3][..]))),
            ("f32s", Value::F32s(Arc::from(&[-0.0f32, f32::NAN, 1.5][..]))),
            ("f64s", Value::F64s(Arc::from(&[-0.0f64, f64::NAN, 1e300][..]))),
            ("u16s", Value::U16s(Arc::from(&[0u16, 65535][..]))),
            ("u32s", Value::U32s(Arc::from(&[0u32, u32::MAX][..]))),
            ("i32s", Value::I32s(Arc::from(&[0i32, -1, i32::MIN, i32::MAX][..]))),
            ("list", Value::List(vec![Value::Null, Value::Str("x".to_owned()), Value::List(vec![])])),
            ("2", Value::Num(2.0)),
            ("lone", Value::Wtf16(Arc::from(&[0x61u16, 0xD800, 0x62, 0xDC00][..]))),
            ("holes", Value::List(vec![Value::Undef, Value::Null, Value::Undef])),
            ("map", Value::Map(vec![
                (Value::Num(3.0), Value::Undef),
                (Value::Undef, Value::F64s(Arc::from(&[-0.0f64][..]))),
                (Value::List(vec![]), Value::Null),
                (Value::List(vec![]), Value::Set(vec![Value::Str("b".to_owned()), Value::Str("a".to_owned()), Value::Undef])),
            ])),
            ("none", Value::Map(vec![])),
            ("empty", Value::Set(vec![])),
        ])
    }

    #[test]
    fn every_kind_round_trips_bit_for_bit() {
        let v = every_kind();
        let buf = encode(&v);
        assert_eq!(buf.len(), encoded_end(&v, 0));
        assert!(same(&decode(&buf).unwrap(), &v));
    }

    #[test]
    fn strings_with_lone_surrogates_round_trip_as_units() {
        let mut m = Map::new();
        m.insert_key(Key::from_units(&[0xDC00, 0xD800]), Value::Num(1.0));
        m.insert("ok".to_owned(), Value::Wtf16(Arc::from(&[0xD83Du16][..])));
        let v = Value::List(vec![Value::Obj(m), Value::Wtf16(Arc::from(&[0xDE80u16][..])), Value::Str("🚀".to_owned())]);
        let buf = encode(&v);
        assert_eq!(decode(&buf).unwrap(), v);
        // A wtf16 whose units are well-formed is read as text, as is such a key.
        assert_eq!(decode(&[WTF16, 2, 0, 0, 0, 0x3D, 0xD8, 0x80, 0xDE]).unwrap(), Value::Str("🚀".to_owned()));
        let Value::Obj(m) = decode(&[OBJ, 1, 0, 0, 0, 1, 0, 0, 0x80, 0x61, 0, NULL]).unwrap() else { panic!("not an object") };
        assert_eq!(m.get("a"), Some(&Value::Null));
        // A broken one: units past the end.
        assert!(decode(&[WTF16, 3, 0, 0, 0, 0x3D, 0xD8]).is_err());
    }

    #[test]
    fn a_key_twice_is_refused() {
        // { a: null, a: true } can't be a JavaScript object.
        let buf = [OBJ, 2, 0, 0, 0, 1, 0, 0, 0, b'a', NULL, 1, 0, 0, 0, b'a', TRUE];
        assert!(decode(&buf).unwrap_err().message.contains("twice"));
        let idx = [OBJ, 2, 0, 0, 0, 1, 0, 0, 0, b'7', NULL, 1, 0, 0, 0, b'7', TRUE];
        assert!(decode(&idx).unwrap_err().message.contains("twice"));
        let ok = [OBJ, 2, 0, 0, 0, 1, 0, 0, 0, b'a', NULL, 1, 0, 0, 0, b'b', TRUE];
        assert!(decode(&ok).is_ok());
    }

    #[test]
    fn undefined_is_a_value_in_a_list_a_map_and_a_set_only() {
        // As a property it is left out, not written.
        let v = obj(&[("a", Value::Undef), ("b", Value::Num(1.0)), ("7", Value::Undef)]);
        let buf = encode(&v);
        assert_eq!(buf.len(), encoded_end(&v, 0));
        assert_eq!(decode(&buf).unwrap(), obj(&[("b", Value::Num(1.0))]));
        // A buffer with one as a property, or whole, is refused.
        assert!(decode(&[OBJ, 1, 0, 0, 0, 1, 0, 0, 0, b'a', UNDEF]).unwrap_err().message.contains("undefined for the key at byte 5"));
        assert!(decode(&[UNDEF]).unwrap_err().message.contains("whole value is undefined"));
    }

    #[test]
    fn a_map_or_set_javascript_cannot_hold_is_refused() {
        // new Map([[true, null], [false, true]]) and new Set([undefined, null]).
        assert_eq!(decode(&[MAP, 2, 0, 0, 0, TRUE, NULL, FALSE, TRUE]).unwrap(), Value::Map(vec![(Value::Bool(true), Value::Null), (Value::Bool(false), Value::Bool(true))]));
        assert_eq!(decode(&[SET, 2, 0, 0, 0, UNDEF, NULL]).unwrap(), Value::Set(vec![Value::Undef, Value::Null]));
        assert!(decode(&[MAP, 2, 0, 0, 0, TRUE, NULL, TRUE, TRUE]).unwrap_err().message.contains("at byte 7 is there twice"));
        assert!(decode(&[SET, 2, 0, 0, 0, NULL, NULL]).unwrap_err().message.contains("at byte 6 is there twice"));
        let with_neg_zero = |tag: u8, tail: &[u8]| [&[tag, 1, 0, 0, 0, NUM, 0, 0, 0, 0, 0, 0, 0, 0x80][..], tail].concat();
        assert!(decode(&with_neg_zero(MAP, &[NULL])).unwrap_err().message.contains("is -0"));
        assert!(decode(&with_neg_zero(SET, &[])).unwrap_err().message.contains("is -0"));
        // -0 as a map's value is a value like any other.
        let m = decode(&[&[MAP, 1, 0, 0, 0, NULL][..], &encode(&Value::Num(-0.0))].concat()).unwrap();
        assert!(same(&m, &Value::Map(vec![(Value::Null, Value::Num(-0.0))])));
        // A count past the end, or an entry cut short, allocates nothing and is refused.
        assert!(decode(&[MAP, 0xff, 0xff, 0xff, 0xff, NULL, NULL]).unwrap_err().message.contains("the map at byte 0 counts"));
        assert!(decode(&[SET, 0xff, 0xff, 0xff, 0xff]).unwrap_err().message.contains("the set at byte 0 counts"));
        assert!(decode(&[MAP, 1, 0, 0, 0, NULL]).is_err());
    }

    #[test]
    fn typed_array_data_starts_at_a_multiple_of_8() {
        // After an odd-length string, each array's data still starts on 8.
        for s in ["", "a", "ab", "abc", "abcdefg"] {
            let v = Value::List(vec![Value::Str(s.to_owned()), Value::F64s(Arc::from(&[1.0f64][..]))]);
            let buf = encode(&v);
            let data = buf.len() - 8;
            assert_eq!(data % 8, 0, "after {s:?}");
            assert_eq!(&buf[data..], &1.0f64.to_le_bytes());
        }
    }

    #[test]
    fn broken_buffers_are_refused() {
        let buf = encode(&every_kind());
        for cut in [0, 1, 5, buf.len() / 2, buf.len() - 1] {
            assert_eq!(decode(&buf[..cut]).unwrap_err().kind, "WireError", "cut at {cut}");
        }
        let mut long = buf.clone();
        long.push(0);
        assert!(decode(&long).unwrap_err().message.contains("left after"));
        assert!(decode(&[99]).unwrap_err().message.contains("unknown tag 99"));
        assert!(decode(&[STR, 2, 0, 0, 0, 0xff, 0xfe]).unwrap_err().message.contains("UTF-8"));
        // Nonzero padding before a typed array's data.
        let mut pad = encode(&Value::Bytes(Arc::from(&[7u8][..])));
        pad[5] = 1;
        assert!(decode(&pad).unwrap_err().message.contains("padding"));
        // A count past the end allocates nothing.
        assert!(decode(&[LIST, 0xff, 0xff, 0xff, 0xff]).unwrap_err().message.contains("past the buffer"));
        assert!(decode(&[U32S, 0xff, 0xff, 0xff, 0x3f, 0, 0, 0]).is_err());
    }

    #[test]
    fn nesting_is_limited() {
        let mut v = Value::Null;
        for _ in 0..MAX_DEPTH {
            v = Value::List(vec![v]);
        }
        assert!(decode(&encode(&v)).is_ok());
        let deeper = Value::List(vec![v]);
        assert!(decode(&encode(&deeper)).unwrap_err().message.contains("deeper than 128"));
        // Maps and sets count as levels too.
        let mut v = Value::Null;
        for i in 0..=MAX_DEPTH {
            v = if i % 2 == 0 { Value::Set(vec![v]) } else { Value::Map(vec![(Value::Null, v)]) };
        }
        assert!(decode(&encode(&v)).unwrap_err().message.contains("deeper than 128"));
    }
}
