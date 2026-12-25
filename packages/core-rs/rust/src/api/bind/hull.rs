// SPDX-License-Identifier: MIT
//! What the bindings of the hull tools share (Units 2A-3, 4A and 4B): their meshes over welded corners, corners, polygons,
//! places on a surface, moves, planes of symmetry, from the plain values the oracle has them as and back.

use super::common::{floats, maybe, point, vec, vecs, Res};
use super::format::{at, each, field, float, int, list, map, opt, raw, word, wrong};
use crate::build::hull::kernel::{Corner, HullMesh, MeshTri, Poly, NEW_FACE, NO_GROUP};
use crate::build::hull::slice::SurfacePoint;
use crate::build::hull::symmetry::{check_symmetry, Symmetry};
use crate::companion::Axis;
use crate::format::view::{bytes, num, nums, object, or_null, text};
use crate::js::json::Map;
use crate::js::map::{JsMap, JsSet};
use crate::vec3::{Moved, Vec2};
use crate::wire::Value;
use std::sync::Arc;

// ------------------------------------------------------------------ arguments

/// What an edit's refusal begins with, or a name.
pub(super) fn what(a: &[Value], i: usize) -> Res<&str> {
    word(at(a, i))
}
pub(super) fn name(a: &[Value], i: usize) -> Res<Option<&str>> {
    maybe(a, i, word)
}
pub(super) fn number(a: &[Value], i: usize) -> Res<f64> {
    float(at(a, i))
}
pub(super) fn maybe_number(a: &[Value], i: usize) -> Res<Option<f64>> {
    maybe(a, i, float)
}
pub(super) fn vec2_of(v: &Value) -> Res<Vec2> {
    floats(v)
}
pub(super) fn u32s(v: &Value) -> Res<Vec<u32>> {
    each(v, int)
}
pub(super) fn pairs(v: &Value) -> Res<Vec<[u32; 2]>> {
    each(v, |p| u32s(p)?.try_into().or_else(|_| wrong("two numbers")))
}
pub(super) fn corner_of(v: &Value) -> Res<Corner> {
    let m = map(v)?;
    Ok(Corner { pos: point(field(m, "pos"))?, uv: vec2_of(field(m, "uv"))?, normal: point(field(m, "normal"))?, extra: raw(field(m, "extra"))?.to_vec() })
}
pub(super) fn tri_of(v: &Value) -> Res<MeshTri> {
    let m = map(v)?;
    let face: i64 = int(field(m, "face"))?;
    Ok(MeshTri {
        v: u32s(field(m, "v"))?.try_into().or_else(|_| wrong("three corners"))?,
        c: each(field(m, "c"), corner_of)?.try_into().or_else(|_| wrong("three corners"))?,
        attr: raw(field(m, "attr"))?.to_vec(),
        face: if face < 0 { NEW_FACE } else { face as u32 },
        group: NO_GROUP, quad_of: opt(field(m, "quadOf"), int)?,
    })
}
pub(super) fn hull_of(v: &Value) -> Res<HullMesh> {
    let m = map(v)?;
    Ok(HullMesh { pos: each(field(m, "pos"), point)?, tris: each(field(m, "tris"), tri_of)? })
}
pub(super) fn hull(a: &[Value], i: usize) -> Res<Arc<HullMesh>> {
    hull_of(at(a, i)).map(Arc::new)
}
pub(super) fn poly_of(v: &Value) -> Res<Poly> {
    let m = map(v)?;
    Ok(Poly { corners: each(field(m, "corners"), corner_of)?, attr: raw(field(m, "attr"))?.to_vec() })
}
pub(super) fn surface_point_of(v: &Value) -> Res<SurfacePoint> {
    let m = map(v)?;
    Ok(SurfacePoint { tri: int(field(m, "tri"))?, w: point(field(m, "w"))? })
}
pub(super) fn moves_of(v: &Value) -> Res<Vec<Moved>> {
    each(v, |x| {
        let m = map(x)?;
        Ok(Moved { from: point(field(m, "from"))?, to: point(field(m, "to"))? })
    })
}
/// A JavaScript Map with whole numbers for keys.
pub(super) fn by_number<T>(v: &Value, f: impl Fn(&Value) -> Res<T>) -> Res<JsMap<u32, T>> {
    let Value::Map(l) = v else { return wrong("a Map") };
    let mut out = JsMap::new();
    for (k, x) in l {
        out.set(int(k)?, f(x)?);
    }
    Ok(out)
}
/// A checked plane, as checkSymmetry gives it.
pub(super) fn symmetry_of(v: &Value) -> Res<Symmetry> {
    let m = map(v)?;
    let mut spec = Map::new();
    for k in ["axis", "at", "keep", "twin"] {
        if let Some(v) = m.get(k) {
            spec.insert(k.to_owned(), v.clone());
        }
    }
    check_symmetry(&Value::Obj(spec), "a checked plane")
}
// ------------------------------------------------------------------ results

pub(super) fn whole(l: &[u32]) -> Value {
    Value::List(l.iter().map(|x| num(*x)).collect())
}
pub(super) fn wholes(l: &[Vec<u32>]) -> Value {
    Value::List(l.iter().map(|x| whole(x)).collect())
}
pub(super) fn pair_list(l: &[[u32; 2]]) -> Value {
    Value::List(l.iter().map(|x| whole(x)).collect())
}
pub(super) fn corner_value(c: &Corner) -> Value {
    object([("pos", vec(&c.pos)), ("uv", nums(&c.uv)), ("normal", vec(&c.normal)), ("extra", bytes(&c.extra))])
}
pub(super) fn corners_value(l: &[Corner]) -> Value {
    Value::List(l.iter().map(corner_value).collect())
}
pub(super) fn hull_value(m: &HullMesh) -> Value {
    let tri = |t: &MeshTri| {
        let face = if t.face == NEW_FACE { -1.0 } else { f64::from(t.face) };
        object([("v", whole(&t.v)), ("c", corners_value(&t.c)), ("attr", bytes(&t.attr)), ("face", num(face)), ("quadOf", or_null(t.quad_of, num))])
    };
    object([("pos", vecs(&m.pos)), ("tris", Value::List(m.tris.iter().map(tri).collect()))])
}
pub(super) fn poly_value(p: &Poly) -> Value {
    object([("corners", corners_value(&p.corners)), ("attr", bytes(&p.attr))])
}
pub(super) fn surface_point_value(s: &SurfacePoint) -> Value {
    object([("tri", num(s.tri)), ("w", vec(&s.w))])
}
pub(super) fn moves_value(l: &[Moved]) -> Value {
    Value::List(l.iter().map(|m| object([("from", vec(&m.from)), ("to", vec(&m.to))])).collect())
}
pub(super) fn set_value(s: &JsSet<u32>) -> Value {
    Value::Set(s.iter().map(|x| num(*x)).collect())
}
pub(super) fn texts(l: &[String]) -> Value {
    Value::List(l.iter().map(|s| text(s.as_str())).collect())
}
pub(super) fn axis_name(a: Axis) -> &'static str {
    match a {
        Axis::X => "x",
        Axis::Y => "y",
        Axis::Z => "z",
    }
}
/// A reader's or a guard's answer: nothing.
pub(super) fn nothing<T>(r: Res<T>) -> Res<Value> {
    r.map(|_| Value::Undef)
}
/// A list of lists of points on a surface.
pub(super) fn loops_of(v: &Value) -> Res<Vec<Vec<SurfacePoint>>> {
    list(v)?.iter().map(|l| each(l, surface_point_of)).collect()
}
