// SPDX-License-Identifier: MIT
//! What the bindings of the layers from geometry up share: whole designs, their parts and states, silhouettes, points
//! and lists, from the plain values the oracle has them as and back.
//!
//! A part that a function takes beside its design is the design's own (the oracle tells parts apart by which object they
//! are): `own_part` finds it by its id.

use super::format::{at, design_of, each, field, flag, float, int, list, map, opt, part, raw, word, wrong};
pub(super) use super::format::{floats, mesh, Res};
use crate::companion::{DesignState, DoorsAre, GearIs};
use crate::format::design::Design;
use crate::format::parts::{Part, PartId, StateId};
use crate::format::view::{self, nums, object};
use crate::geometry::fill::Bits;
use crate::geometry::obstruction::{obstruction_model, ObstructionModel};
use crate::geometry::silhouette::{Plane, Silhouette};
use crate::mesh::Mesh;
use crate::model::change::{ChangeEvent, ChangeKind, PartIds};
use crate::vec3::{Bounds, Vec2, Vec3};
use crate::wire::Value;
use std::sync::Arc;

pub(crate) use crate::api::plain_out::event;

// ------------------------------------------------------------------ arguments, by their place

pub(crate) fn design(a: &[Value], i: usize) -> Res<Arc<Design>> {
    design_of(at(a, i))
}
/// The design an edit made of `before` (argument `was`): a part that is as it was there is the same one, as in the oracle.
pub(super) fn design_after(before: &Design, a: &[Value], was: usize, i: usize) -> Res<Arc<Design>> {
    let (d, old) = (design(a, i)?, list(field(map(at(a, was))?, "parts"))?);
    let parts = list(field(map(at(a, i))?, "parts"))?.iter().zip(d.parts.iter()).map(|(v, p)| {
        let same = before.parts.held(p.id).filter(|q| old.iter().zip(before.parts.iter()).any(|(o, x)| x.rev == q.rev && o == v));
        same.unwrap_or(p).clone()
    });
    Ok(Design::made((*d.head).clone(), before.parts.after(parts.collect())))
}
/// A part on its own.
pub(super) fn part_at(a: &[Value], i: usize) -> Res<Arc<Part>> {
    part(at(a, i)).map(Arc::new)
}
/// The design's part that argument `i` is.
pub(super) fn own_part(d: &Design, a: &[Value], i: usize) -> Res<Arc<Part>> {
    part_like(d, at(a, i))
}
pub(super) fn part_like(d: &Design, v: &Value) -> Res<Arc<Part>> {
    let id = PartId(int(field(map(v)?, "id"))?);
    d.parts.held(id).cloned().map_or_else(|| wrong("a part of the design"), Ok)
}
pub(super) fn faces(a: &[Value], i: usize) -> Res<Arc<Mesh>> {
    mesh(at(a, i))
}
/// One face, as a mesh of it alone.
pub(super) fn face(a: &[Value], i: usize) -> Res<Arc<Mesh>> {
    mesh(&Value::List(vec![at(a, i).clone()]))
}
pub(super) fn state(a: &[Value], i: usize) -> Res<DesignState> {
    state_of(at(a, i))
}
pub(crate) fn state_of(v: &Value) -> Res<DesignState> {
    let m = map(v)?;
    Ok(DesignState {
        doors: match word(field(m, "doors"))? {
            "closed" => DoorsAre::Closed,
            "open" => DoorsAre::Open,
            "stored" => DoorsAre::Stored,
            _ => return wrong("how doors stand"),
        },
        gear: gear_of(word(field(m, "gear"))?)?,
        can_unlock_doors: flag(field(m, "canUnlockDoors"))?,
        apart: crate::companion::text::read_apart(m).or_else(wrong)?,
    })
}
pub(super) fn gear_of(s: &str) -> Res<GearIs> {
    Ok(match s {
        "retracted" => GearIs::Retracted,
        "extended" => GearIs::Extended,
        "stored" => GearIs::Stored,
        _ => return wrong("how gear stands"),
    })
}
pub(super) fn state_id(a: &[Value], i: usize) -> Res<StateId> {
    int(at(a, i)).map(StateId)
}
pub(super) fn point(v: &Value) -> Res<Vec3> {
    floats(v)
}
pub(super) fn points(v: &Value) -> Res<Vec<Vec3>> {
    each(v, point)
}
pub(super) fn tri(v: &Value) -> Res<[Vec3; 3]> {
    points(v)?.try_into().or_else(|_| wrong("three points"))
}
/// An argument that may be left out.
pub(super) fn maybe<'a, T>(a: &'a [Value], i: usize, f: impl FnOnce(&'a Value) -> Res<T>) -> Res<Option<T>> {
    opt(at(a, i), f)
}
/// A field of an options object, itself maybe left out.
pub(super) fn option<'a, T>(a: &'a [Value], i: usize, k: &str, f: impl FnOnce(&'a Value) -> Res<T>) -> Res<Option<T>> {
    match at(a, i) {
        Value::Undef | Value::Null => Ok(None),
        v => opt(field(map(v)?, k), f),
    }
}
/// A name of an enum made by `named!`.
pub(super) fn named<T>(v: &Value, f: fn(&str) -> Option<T>) -> Res<T> {
    f(word(v)?).map_or_else(|| wrong("one of the names"), Ok)
}
pub(super) fn bounds_of(v: &Value) -> Res<Bounds> {
    let m = map(v)?;
    Ok(Bounds { min: point(field(m, "min"))?, max: point(field(m, "max"))? })
}
pub(super) fn f64s(a: &[Value], i: usize) -> Res<&[f64]> {
    if let Value::F64s(x) = at(a, i) { Ok(x) } else { wrong("a Float64Array") }
}
pub(super) fn i32s(a: &[Value], i: usize) -> Res<&[i32]> {
    if let Value::I32s(x) = at(a, i) { Ok(x) } else { wrong("an Int32Array") }
}
pub(super) fn numbers(v: &Value) -> Res<Vec<f64>> {
    each(v, float)
}

/// The obstruction model of the design and the state that a model given as a value has.
pub(super) fn model(a: &[Value], i: usize) -> Res<ObstructionModel> {
    let m = map(at(a, i))?;
    obstruction_model(&design_of(field(m, "design"))?, &state_of(field(m, "state"))?)
}
/// A part a caller kept from this design or from one before an edit: the design's own when the two are the same.
pub(super) fn kept_part(d: &Design, v: &Value) -> Res<Arc<Part>> {
    let given = part(v).map(Arc::new)?;
    Ok(match d.parts.held(given.id) {
        Some(own) if view::part(own)? == view::part(&given)? => own.clone(),
        _ => given,
    })
}

/// A silhouette from its pictures of a byte a pixel.
pub(super) fn silhouette_of(v: &Value) -> Res<Arc<Silhouette>> {
    let m = map(v)?;
    let plane = |k: &str| {
        let p = map(field(m, k))?;
        let mut px = Bits::new(int(field(p, "width"))?, int(field(p, "height"))?);
        let (w, stride) = (px.w as usize, px.stride());
        let bits = raw(field(p, "bits"))?;
        if bits.len() != w * px.h as usize {
            return wrong("a picture of its size");
        }
        for (i, _) in bits.iter().enumerate().filter(|(_, b)| **b == 1) {
            px.words[i / w * stride + i % w / 64] |= 1 << (i % w % 64);
        }
        Ok(Plane { min: float(field(p, "min"))?, max: float(field(p, "max"))?, px })
    };
    Ok(Arc::new(Silhouette::new(float(field(m, "margin"))?, plane("xy")?, plane("xz")?, plane("yz")?)))
}

// ------------------------------------------------------------------ results

pub(super) fn yes(b: bool) -> Res<Value> {
    Ok(Value::Bool(b))
}
pub(super) fn vec2(p: &Vec2) -> Value {
    nums(p)
}
pub(super) fn vec(p: &Vec3) -> Value {
    nums(p)
}
pub(super) fn each_of<'a, T: 'a>(l: impl IntoIterator<Item = &'a T>, f: impl FnMut(&'a T) -> Value) -> Value {
    Value::List(l.into_iter().map(f).collect())
}
pub(super) fn vecs(l: &[Vec3]) -> Value {
    each_of(l, vec)
}
pub(super) fn tri_value(t: &[Vec3; 3]) -> Value {
    vecs(t)
}
pub(super) fn bounds(b: &Bounds) -> Value {
    object([("min", vec(&b.min)), ("max", vec(&b.max))])
}
pub(super) fn segment(a: &Vec3, b: &Vec3) -> Value {
    object([("a", vec(a)), ("b", vec(b))])
}
pub(super) fn part_value(p: &Arc<Part>) -> Res<Value> {
    view::part(p)
}
pub(super) fn part_or_null(p: Option<&Arc<Part>>) -> Res<Value> {
    p.map_or(Ok(Value::Null), part_value)
}
pub(super) fn parts<'a>(l: impl IntoIterator<Item = &'a Arc<Part>>) -> Res<Value> {
    l.into_iter().map(part_value).collect::<Res<_>>().map(Value::List)
}
pub(super) fn mesh_value(m: &Arc<Mesh>) -> Value {
    view::faces(m)
}
/// A picture as a byte a pixel.
pub(super) fn picture(px: &Bits) -> Value {
    Value::Bytes((0..px.h).flat_map(|y| (0..px.w).map(move |x| u8::from(px.get(x, y)))).collect())
}
pub(super) fn silhouette(s: &Silhouette) -> Value {
    let plane = |p: &Plane| object([("max", view::num(p.max)), ("min", view::num(p.min)), ("width", view::num(p.px.w)), ("height", view::num(p.px.h)), ("bits", picture(&p.px))]);
    object([("margin", view::num(s.margin)), ("xy", plane(&s.xy)), ("xz", plane(&s.xz)), ("yz", plane(&s.yz))])
}
pub(super) fn silhouette_or_null(s: Option<&Arc<Silhouette>>) -> Value {
    s.map_or(Value::Null, |s| silhouette(s))
}
pub(super) fn state_value(s: &DesignState) -> Value {
    crate::api::plain_companion::Js::js(s)
}
/// A list argument, whole.
pub(super) fn items(a: &[Value], i: usize) -> Res<&[Value]> {
    list(at(a, i))
}

/// A change event given with a state, without its companion's part, which the runner finds.
pub(crate) fn told(v: &Value) -> Res<ChangeEvent> {
    let m = map(v)?;
    let ids = |k: &str| list(field(m, k))?.iter().map(|x| int(x).map(PartId)).collect::<Res<Vec<_>>>();
    let texts = |k: &str| opt(field(m, k), |v| list(v)?.iter().map(|n| word(n).map(str::to_owned)).collect::<Res<Vec<_>>>());
    let mut e = ChangeEvent::unknown();
    if word(field(m, "kind"))? == "parts" {
        e.kind = ChangeKind::Parts;
    }
    if matches!(field(m, "added"), Value::List(_)) {
        e.ids = Some(PartIds { added: ids("added")?, removed: ids("removed")?, changed: ids("changed")? });
    }
    e.props = matches!(field(m, "props"), Value::Bool(true));
    e.notes = texts("notes")?.unwrap_or_default();
    Ok(e)
}
