// SPDX-License-Identifier: MIT
//! A struct as the plain value the oracle has it as, both ways, by its fields' names: `plain!(SysVol { module, quality, volume })` gives
//! `{ module, quality, volume }`, and `room_id` is `roomId`. An Option is null when it is None, and left out when its field has a `[?]`. For
//! the bindings of functions that give and take many small structs (api/bind/u3a1.rs has some).

use super::plain_in::{design_of, flag, float, int, list, map, mesh, part, word, wrong, Res};
use super::plain_companion::Js;
use crate::companion::rec::{Rec, Text};
use crate::companion::{Companion, DesignState, Raster};
use crate::format::design::Design;
use crate::format::parts::{Part, PartId, StateId};
use crate::format::view;
use crate::handles::{self, Held, Mark};
use crate::js::json::Map;
use crate::js::map::{JsMap, JsSet};
use crate::mesh::Mesh;
use crate::model::change::{ChangeEvent, ChangeKind, ChangeRecord, How, NoteWarning, OverlayFollow, PartChange, PartIds, Who};
use crate::texture::paint::raster::PixelDelta;
use crate::vec3::{Bounds, Segment};
use crate::wire::Value;
use std::cell::Cell;
use std::collections::BTreeMap;
use std::hash::Hash;
use std::sync::Arc;

pub trait Plain: Sized {
    fn out(&self) -> Value;
    fn read(v: &Value) -> Res<Self>;
}

/// An argument, read as the type asked for; one that isn't there is undefined.
pub fn arg<T: Plain>(a: &[Value], i: usize) -> Res<T> {
    T::read(super::plain_in::at(a, i))
}

/// A field's name in the TypeScript core.
pub fn camel(name: &str) -> String {
    if name == "ty" {
        return "type".to_owned();
    }
    let mut up = false;
    let mut out = String::with_capacity(name.len());
    for c in name.trim_end_matches('_').chars() {
        if c == '_' {
            up = true;
        } else {
            out.push(if std::mem::take(&mut up) { c.to_ascii_uppercase() } else { c });
        }
    }
    out
}

/// A name of a `named!` enum, which can be an object's key.
pub trait Named: Sized {
    fn text(&self) -> &'static str;
    fn of(s: &str) -> Option<Self>;
}

macro_rules! plain {
    (@field $v:expr, ?) => {
        if let crate::wire::Value::Null = $v { crate::wire::Value::Undef } else { $v }
    };
    (@field $v:expr,) => { $v };
    ($($t:ty { $($f:ident $([$q:tt])?),* $(,)? })*) => { $(
        impl crate::api::plain_out::Plain for $t {
            fn out(&self) -> crate::wire::Value {
                let mut m = crate::js::json::Map::new();
                $({ let v = self.$f.out(); m.insert(crate::api::plain_out::camel(stringify!($f)), plain!(@field v, $($q)?)); })*
                crate::wire::Value::Obj(m)
            }
            fn read(v: &crate::wire::Value) -> crate::api::plain_in::Res<Self> {
                let m = crate::api::plain_in::map(v)?;
                Ok(Self { $($f: crate::api::plain_out::Plain::read(crate::api::plain_in::field(m, &crate::api::plain_out::camel(stringify!($f))))?),* })
            }
        }
    )* };
}
macro_rules! plain_names {
    ($($t:ty),* $(,)?) => { $(
        impl crate::api::plain_out::Named for $t {
            fn text(&self) -> &'static str { self.name() }
            fn of(s: &str) -> Option<Self> { Self::from_name(s) }
        }
        impl crate::api::plain_out::Plain for $t {
            fn out(&self) -> crate::wire::Value { crate::format::view::text(self.name()) }
            fn read(v: &crate::wire::Value) -> crate::api::plain_in::Res<Self> { Self::from_name(crate::api::plain_in::word(v)?).map_or_else(|| crate::api::plain_in::wrong("one of the names"), Ok) }
        }
    )* };
}
macro_rules! whole {
    ($($t:ty),*) => { $(
        impl crate::api::plain_out::Plain for $t {
            fn out(&self) -> crate::wire::Value { crate::wire::Value::Num(*self as f64) }
            fn read(v: &crate::wire::Value) -> crate::api::plain_in::Res<Self> { crate::api::plain_in::int(v) }
        }
    )* };
}
#[allow(unused_macros)]
macro_rules! shared {
    ($($t:ty),* $(,)?) => { $(
        impl crate::api::plain_out::Plain for Arc<$t> {
            fn out(&self) -> crate::wire::Value { (**self).out() }
            fn read(v: &crate::wire::Value) -> crate::api::plain_in::Res<Self> { <$t>::read(v).map(Arc::new) }
        }
    )* };
}
#[allow(unused_imports)]
pub(crate) use {plain, plain_names, shared};

whole!(u8, u16, u32, i32, usize);

impl Plain for f64 {
    fn out(&self) -> Value {
        Value::Num(*self)
    }
    fn read(v: &Value) -> Res<Self> {
        float(v)
    }
}
impl Plain for bool {
    fn out(&self) -> Value {
        Value::Bool(*self)
    }
    fn read(v: &Value) -> Res<Self> {
        flag(v)
    }
}
impl Plain for String {
    fn out(&self) -> Value {
        view::text(self.clone())
    }
    fn read(v: &Value) -> Res<Self> {
        match v {
            Value::Wtf16(u) => Ok(String::from_utf16_lossy(u)),
            _ => word(v).map(str::to_owned),
        }
    }
}
impl Plain for PartId {
    fn out(&self) -> Value {
        self.0.out()
    }
    fn read(v: &Value) -> Res<Self> {
        int(v).map(PartId)
    }
}
impl Plain for StateId {
    fn out(&self) -> Value {
        self.0.out()
    }
    fn read(v: &Value) -> Res<Self> {
        int(v).map(StateId)
    }
}
impl<T: Plain> Plain for Option<T> {
    fn out(&self) -> Value {
        self.as_ref().map_or(Value::Null, T::out)
    }
    fn read(v: &Value) -> Res<Self> {
        super::plain_in::opt(v, T::read)
    }
}
impl<T: Plain> Plain for Vec<T> {
    fn out(&self) -> Value {
        Value::List(self.iter().map(T::out).collect())
    }
    fn read(v: &Value) -> Res<Self> {
        list(v)?.iter().map(T::read).collect()
    }
}
impl<T: Plain, const N: usize> Plain for [T; N] {
    fn out(&self) -> Value {
        Value::List(self.iter().map(T::out).collect())
    }
    fn read(v: &Value) -> Res<Self> {
        Vec::read(v)?.try_into().or_else(|_| wrong("as many values"))
    }
}
/// An object by the parts' ids.
impl<T: Plain> Plain for BTreeMap<PartId, T> {
    fn out(&self) -> Value {
        let mut m = Map::new();
        for (k, v) in self {
            m.insert(k.to_string(), v.out());
        }
        Value::Obj(m)
    }
    fn read(v: &Value) -> Res<Self> {
        let m = map(v)?;
        // An object's whole-number keys are its parts' ids.
        (0..=u16::MAX).filter_map(|id| Some((PartId(id), m.get(&id.to_string())?))).take(m.len()).map(|(id, v)| Ok((id, T::read(v)?))).collect()
    }
}
/// An object by names.
impl<K: Named + Eq + Hash + Clone, V: Plain> Plain for JsMap<K, V> {
    fn out(&self) -> Value {
        let mut m = Map::new();
        for (k, v) in self.iter() {
            m.insert(k.text().to_owned(), v.out());
        }
        Value::Obj(m)
    }
    fn read(v: &Value) -> Res<Self> {
        let Value::Obj(m) = v else { return wrong("an object") };
        m.iter().map(|(k, v)| Ok((k.as_str().and_then(K::of).map_or_else(|| wrong("one of the names"), Ok)?, V::read(v)?))).collect()
    }
}
impl<K: Plain + Eq + Hash + Clone> Plain for JsSet<K> {
    fn out(&self) -> Value {
        Value::Set(self.iter().map(K::out).collect())
    }
    fn read(v: &Value) -> Res<Self> {
        let Value::Set(l) = v else { return wrong("a set") };
        l.iter().map(K::read).collect()
    }
}
thread_local! {
    static BY_HANDLE: Cell<bool> = const { Cell::new(false) };
}
/// Runs `f` so that the designs and companions in what it makes are given by their handles, as every op of the main
/// module gives them. Without it they are given whole, as the harness compares them.
pub fn by_handle<T>(f: impl FnOnce() -> T) -> T {
    let was = BY_HANDLE.replace(true);
    let out = f();
    BY_HANDLE.set(was);
    out
}
/// Whether what is made now goes to a caller of the main module, not to the harness.
pub fn for_callers() -> bool {
    BY_HANDLE.get()
}
/// A design in a result: its handle for the main module's callers, or the whole of it.
pub fn design_value(d: &Arc<Design>) -> Res<Value> {
    if BY_HANDLE.get() { handles::hold(Held::Design(d.clone())) } else { view::whole_design(d) }
}

impl Plain for Arc<Design> {
    fn out(&self) -> Value {
        design_value(self).unwrap_or(Value::Null)
    }
    fn read(v: &Value) -> Res<Self> {
        design_of(v)
    }
}
impl Plain for Arc<Part> {
    fn out(&self) -> Value {
        view::part(self).unwrap_or(Value::Null)
    }
    fn read(v: &Value) -> Res<Self> {
        part(v).map(Arc::new)
    }
}
impl Plain for Arc<Mesh> {
    fn out(&self) -> Value {
        view::faces(self)
    }
    fn read(v: &Value) -> Res<Self> {
        mesh(v)
    }
}
impl Plain for DesignState {
    fn out(&self) -> Value {
        self.js()
    }
    fn read(v: &Value) -> Res<Self> {
        super::bind::common::state_of(v)
    }
}
plain! {
    Bounds { min, max }
    Segment { a, b }
}

impl Plain for Value {
    fn out(&self) -> Value {
        self.clone()
    }
    fn read(v: &Value) -> Res<Self> {
        Ok(v.clone())
    }
}
macro_rules! arrays {
    ($($t:ty => $v:ident, $what:literal);* $(;)?) => { $(
        /// A typed array: one copy each way, and never a number at a time.
        impl Plain for Arc<[$t]> {
            fn out(&self) -> Value { Value::$v(self.clone()) }
            fn read(v: &Value) -> Res<Self> { if let Value::$v(a) = v { Ok(a.clone()) } else { wrong($what) } }
        }
    )* };
}
arrays! {
    u8 => Bytes, "a Uint8Array";
    u16 => U16s, "a Uint16Array";
    u32 => U32s, "a Uint32Array";
    i32 => I32s, "an Int32Array";
    f32 => F32s, "a Float32Array";
    f64 => F64s, "a Float64Array";
}
macro_rules! as_in_a_companion {
    ($($t:ty),* $(,)?) => { $(
        impl Plain for $t {
            fn out(&self) -> Value { self.js() }
            fn read(v: &Value) -> Res<Self> { <$t as Js>::of(v) }
        }
    )* };
}
as_in_a_companion!(Text, Arc<str>, Arc<Raster>, Rec<String>, Rec<Text>, Rec<Arc<Raster>>);

/// A companion in a result, as `design_value` gives a design.
pub fn companion_value(c: &Arc<Companion>) -> Res<Value> {
    if BY_HANDLE.get() { handles::hold(Held::Companion(c.clone())) } else { Ok(c.js()) }
}

impl Plain for Arc<Companion> {
    fn out(&self) -> Value {
        companion_value(self).unwrap_or(Value::Null)
    }
    fn read(v: &Value) -> Res<Self> {
        super::plain_companion::companion(std::slice::from_ref(v), 0)
    }
}
impl Plain for Mark {
    fn out(&self) -> Value {
        view::text(self.text())
    }
    fn read(_: &Value) -> Res<Self> {
        wrong("anything Rust reads: a mark is only compared")
    }
}

// ------------------------------------------------------------------ what a change says

plain_names!(How);
plain! {
    NoteWarning { note, short, parts[?] }
    OverlayFollow { followed, unattached }
    PixelDelta { file, w, h, tiles }
}
/// A tile that changed: `[place, bytes]`, null for one that is clear now.
impl Plain for (u32, Option<Arc<crate::companion::Tile>>) {
    fn out(&self) -> Value {
        Js::js(self)
    }
    fn read(v: &Value) -> Res<Self> {
        Js::of(v)
    }
}
impl Plain for Who {
    fn out(&self) -> Value {
        self.0.out()
    }
    fn read(v: &Value) -> Res<Self> {
        int(v).map(Who)
    }
}

/// A change event as document.ts has it.
pub fn event(e: &ChangeEvent) -> Value {
    let texts = |l: &[String]| Value::List(l.iter().map(view::text).collect());
    let ids = |l: &[PartId]| Value::List(l.iter().map(|id| view::num(id.0)).collect());
    let some = |there: bool, v: Value| if there { v } else { Value::Undef };
    let keys = || Value::List(e.companion.iter().map(|k| view::text(k.name())).collect());
    let of = |f: fn(&PartIds) -> &Vec<PartId>| view::or_undef(e.ids.as_ref(), |i| ids(f(i)));
    let companion = e.kind == ChangeKind::Companion;
    view::object([
        ("kind", view::text(match e.kind { ChangeKind::Design => "design", ChangeKind::Parts => "parts", ChangeKind::Companion => "companion" })),
        ("keys", some(companion, keys())),
        ("added", of(|i| &i.added)),
        ("removed", of(|i| &i.removed)),
        ("changed", of(|i| &i.changed)),
        ("props", some(e.props, Value::Bool(true))),
        ("notes", some(!e.notes.is_empty(), texts(&e.notes))),
        ("warnings", some(!e.warnings.is_empty(), e.warnings.out())),
        ("overlays", view::or_undef(e.overlays.as_ref(), Plain::out)),
        ("across", some(!e.across.is_empty(), ids(&e.across))),
        ("companion", some(!companion && !e.companion.is_empty(), keys())),
    ])
}

/// What of a part changed, as the bits of `ChangeRecord.what` in ops.ts (PART_CHANGED).
pub fn part_bits(c: &PartChange) -> u8 {
    [c.shape, c.normals, c.uvs, c.look, c.header, c.body].iter().enumerate().fold(0, |n, (i, on)| n | u8::from(*on) << i)
}

/// A change record as it crosses (`ChangeRecord` in ops.ts): the parts as columns, since an edit may change every one.
pub fn record(r: &ChangeRecord) -> Value {
    let ids = |l: &[PartId]| Value::U32s(l.iter().map(|id| u32::from(id.0)).collect());
    view::object([
        ("how", r.how.out()),
        ("who", r.who.out()),
        ("added", ids(&r.added)),
        ("removed", ids(&r.removed)),
        ("changed", Value::U32s(r.changed.iter().map(|(id, _)| u32::from(id.0)).collect())),
        ("what", Value::Bytes(r.changed.iter().map(|(_, c)| part_bits(c)).collect())),
        ("head", view::object([("name", r.head.name.out()), ("images", r.head.images.out()), ("properties", r.head.properties.out())])),
        ("companion", Value::List(r.companion.iter().map(|k| view::text(k.name())).collect())),
        ("notes", r.notes.out()),
        ("warnings", r.warnings.out()),
        ("overlays", r.overlays.out()),
        ("across", if r.across.is_empty() { Value::Undef } else { Value::List(r.across.iter().map(|id| view::num(id.0)).collect()) }),
    ])
}
