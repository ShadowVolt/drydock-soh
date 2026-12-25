// SPDX-License-Identifier: MIT
//! What the readers of the companion's sections share: the small questions they ask of a value read from the file, and the
//! small pieces the writers put together. In the TypeScript core each of its files has its own copy of most.

use super::rec::{IdMap, Rec, Text};
use super::types::Extra;
use crate::format::parts::PartId;
use crate::js::json::{array_index, string_value, Key, Map};
use crate::model::args::is_int;
use crate::wire::Value;
use std::sync::Arc;

pub(super) fn obj(v: &Value) -> Option<&Map> {
    if let Value::Obj(m) = v { Some(m) } else { None }
}

pub(super) fn list(v: Option<&Value>) -> Option<&[Value]> {
    if let Some(Value::List(l)) = v { Some(l) } else { None }
}

pub(super) fn text(v: Option<&Value>) -> Option<Text> {
    match v {
        Some(Value::Str(s)) => Some(Key::Str(s.clone())),
        Some(Value::Wtf16(u)) => Some(Key::Wtf16(u.clone())),
        _ => None,
    }
}

pub(super) fn flag(v: Option<&Value>) -> Option<bool> {
    if let Some(Value::Bool(b)) = v { Some(*b) } else { None }
}

/// A finite number.
pub(super) fn num(v: Option<&Value>) -> Option<f64> {
    match v {
        Some(Value::Num(x)) if x.is_finite() => Some(*x),
        _ => None,
    }
}

/// `N` finite numbers.
pub(super) fn nums<const N: usize>(v: Option<&Value>) -> Option<[f64; N]> {
    let l = list(v)?;
    let mut out = [0.0; N];
    if l.len() != N {
        return None;
    }
    for (o, x) in out.iter_mut().zip(l) {
        *o = num(Some(x))?;
    }
    Some(out)
}

/// A part id as the format holds it: a whole number from 0 to 65535.
pub(super) fn id(v: Option<&Value>) -> Option<PartId> {
    is_int(v, 0.0, 65535.0).map(|x| PartId(x as u16))
}

pub(super) fn ids(v: Option<&Value>) -> Option<Vec<PartId>> {
    list(v)?.iter().map(|x| id(Some(x))).collect()
}

/// A part id as a record's key.
pub(super) fn id_key(k: &Key) -> Option<PartId> {
    k.as_str().and_then(array_index).and_then(|n| u16::try_from(n).ok()).map(PartId)
}

/// One of these words.
pub(super) fn one_of<T: Copy>(v: Option<&Value>, words: &[(&str, T)]) -> Option<T> {
    let Some(Value::Str(s)) = v else { return None };
    words.iter().find(|(w, _)| w == s).map(|(_, t)| *t)
}

/// The word for one of these.
pub(super) fn word<T: Copy + PartialEq>(t: T, words: &[(&'static str, T)]) -> Value {
    str_value(words.iter().find(|(_, x)| *x == t).map_or("", |(w, _)| w))
}

/// The number after `prefix` in a key like `prop-12`: whole, from 1, with no 0 in front.
pub(super) fn number_after(k: &str, prefix: &str) -> Option<f64> {
    let n = k.strip_prefix(prefix)?;
    let good = !n.starts_with('0') && !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit());
    good.then(|| n.parse().unwrap_or(f64::INFINITY))
}

/// Whether `s` is an id as the checks and the guide's steps have them: small letters and digits in words joined by '-', at most 64.
pub(super) fn is_id(s: &str) -> bool {
    s.len() <= 64 && s.split('-').all(|w| !w.is_empty() && w.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()))
}

pub(super) fn has_other_keys(m: &Map, known: &[&str]) -> bool {
    m.iter().any(|(k, _)| !known.iter().any(|n| k == n))
}

/// The entries whose keys aren't in `known`; None when there are none.
pub(super) fn rest(m: &Map, known: &[&str]) -> Extra {
    if !has_other_keys(m, known) {
        return None;
    }
    let mut out = Map::new();
    m.iter().filter(|(k, _)| !known.iter().any(|n| k == n)).for_each(|(k, v)| drop(out.insert_key(k.clone(), v.clone())));
    Some(Arc::new(out))
}

/// None for a record without entries.
pub(super) fn some_map(m: Map) -> Extra {
    (!m.is_empty()).then(|| Arc::new(m))
}

pub(super) fn is_line_break(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

/// How many characters JavaScript's [...s] has: a lone surrogate counts as one.
pub(super) fn chars(t: &Text) -> usize {
    char::decode_utf16(t.to_units()).count()
}

/// Whether a character of a text passes; a lone surrogate never does.
pub(super) fn any_char(t: &Text, f: impl Fn(char) -> bool) -> bool {
    char::decode_utf16(t.to_units()).any(|c| c.is_ok_and(&f))
}

/// Whether String.trim() would take something from it, or it is empty.
pub(super) fn is_untrimmed(t: &Text) -> bool {
    let u = t.to_units();
    let space = |u: Option<&u16>| u.is_none_or(|u| char::from_u32(u32::from(*u)).is_some_and(crate::js::jsnum::is_js_whitespace));
    space(u.first()) || space(u.last())
}

// ------------------------------------------------------------------ writing

pub(super) fn str_value(s: &str) -> Value {
    Value::Str(s.to_owned())
}

pub(super) fn text_value(t: &Text) -> Value {
    match t {
        Key::Str(s) => Value::Str(s.clone()),
        Key::Wtf16(u) => string_value(u),
    }
}

pub(super) fn num_list(x: &[f64]) -> Value {
    Value::List(x.iter().map(|x| Value::Num(*x)).collect())
}

/// The same copied as JSON copies it: -0 is 0.
pub(super) fn plain_num_list(x: &[f64]) -> Value {
    Value::List(x.iter().map(|x| Value::Num(*x + 0.0)).collect())
}

pub(super) fn id_list(x: &[PartId]) -> Value {
    Value::List(x.iter().map(|x| Value::Num(f64::from(x.0))).collect())
}

pub(super) fn text_list(x: &[Text]) -> Value {
    Value::List(x.iter().map(text_value).collect())
}

/// An object of fields being put together over the keys that weren't known.
pub(super) struct Out(pub Map);

impl Out {
    pub fn over(extra: &Extra) -> Out {
        Out(extra.as_ref().map_or_else(Map::new, |m| (**m).clone()))
    }

    pub fn new() -> Out {
        Out(Map::new())
    }

    pub fn put(mut self, k: &str, v: Value) -> Out {
        self.0.insert(k.to_owned(), v);
        self
    }

    /// A field that is left out when it has no value.
    pub fn maybe(self, k: &str, v: Option<Value>) -> Out {
        match v {
            Some(v) => self.put(k, v),
            None => self,
        }
    }

    pub fn done(self) -> Value {
        Value::Obj(self.0)
    }
}

/// A record by part id over the entries that couldn't be used.
pub(super) fn id_record<T>(unused: Option<&Map>, m: &IdMap<T>, f: impl Fn(&T) -> Value) -> Map {
    let mut out = unused.cloned().unwrap_or_default();
    m.iter().for_each(|(k, v)| drop(out.insert(k.to_string(), f(v))));
    out
}

/// The same for a record by text.
pub(super) fn record<T>(unused: Option<&Map>, m: &Rec<T>, f: impl Fn(&T) -> Value) -> Map {
    let mut out = unused.cloned().unwrap_or_default();
    m.iter().for_each(|(k, v)| drop(out.insert_key(k.clone(), f(v))));
    out
}
