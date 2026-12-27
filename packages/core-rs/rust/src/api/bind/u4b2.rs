// SPDX-License-Identifier: MIT
//! Unit 4B-2's bindings (see harness.rs): the bevel.

use super::Bindings;
use super::common::{faces, floats, maybe, mesh_value, point, vec, vec2, vecs, yes, Res};
use super::format::{at, each, field, flag, float, int, map, opt, raw};
use super::hull::*;
use super::vec3;
use crate::build::hull::bevel::checks::{bevel_with, corner_hint, most_added, Asked, BevelWithInfo};
use crate::build::hull::bevel::common::{self, bevel_options, flat_of, read_bevel_options, turned, Region};
use crate::build::hull::bevel::corners::fold_in;
use crate::build::hull::bevel::cut::{agrees, corner_in, flat_at, flat_faces, foot_on, in_or_on, orient2, reaches, segments_meet, sliver_in, OUTSIDE_W};
use crate::build::hull::bevel::select::{bend_deg, check_edge_selector, read_edge_selector, select_edges};
use crate::build::hull::bevel::{bevel_as, bevel_faces, bevel_mesh, check_bevel_options};
use crate::format::view::{num, object, or_null};
use crate::js::map::JsMap;
use crate::ops::Ops;
use crate::vec3::{mid, same_bytes, unit_recip, Vec2};
use crate::wire::Value;

fn asked(v: &Value) -> Res<Asked> {
    let m = map(v)?;
    Ok(Asked { width: float(field(m, "width"))?, segments: opt(field(m, "segments"), float)?, round: flag(field(m, "round"))?, more: false })
}
/// A region with no loop, and its two axes.
fn region(v: &Value) -> Res<Region> {
    let m = map(v)?;
    Ok(Region {
        tris: u32s(field(m, "tris"))?,
        n: point(field(m, "n"))?,
        loop_: opt(field(m, "loop"), u32s)?.unwrap_or_default(),
        holes: vec![],
        e1: point(field(m, "e1"))?,
        e2: point(field(m, "e2"))?,
        keys: Default::default(),
        soft: flag(field(m, "soft"))?,
    })
}
/// Argument `i`, `{ segments }`, with what a bevel used written in it; nothing when it is not there.
fn with_info<T>(a: &mut [Value], i: usize, f: impl FnOnce(&[Value], Option<&mut BevelWithInfo>) -> T) -> Res<T> {
    if matches!(at(a, i), Value::Undef) {
        return Ok(f(a, None));
    }
    let mut info = BevelWithInfo { segments: float(field(map(at(a, i))?, "segments"))?, ..BevelWithInfo::default() };
    let r = f(a, Some(&mut info));
    a[i] = object([("segments", num(info.segments))]);
    Ok(r)
}
fn edge2(v: &Value) -> Res<[Vec2; 2]> {
    each(v, vec2_of)?.try_into().or_else(|_| super::format::wrong("two points"))
}
fn four(a: &[Value]) -> Res<[Vec2; 4]> {
    Ok([floats(at(a, 0))?, floats(at(a, 1))?, floats(at(a, 2))?, floats(at(a, 3))?])
}
fn selector(a: &[Value]) -> Res<Value> {
    Ok(or_null(check_edge_selector(at(a, 0), what(a, 1)?)?, |b| vecs(&b)))
}
fn selected(a: &[Value]) -> Res<Value> {
    let what = what(a, 2)?;
    Ok(pair_list(&select_edges(&*hull(a, 0)?, &read_edge_selector(at(a, 1), what)?, what)?))
}

pub fn register(b: &mut Bindings) {
    a_ops!(b,
        "h:bevel.bevelFaces" => |a| {
            let what = what(a, 3)?;
            // The options are checked before the selector.
            check_bevel_options(at(a, 2), what)?;
            Ok(mesh_value(&bevel_faces(&faces(a, 0)?, &read_edge_selector(at(a, 1), what)?, &read_bevel_options(at(a, 2), what)?, what)?))
        },
    );
}

#[cfg(feature = "harness")]
pub fn register_harness(ops: &mut Ops) {
    h_ops!(ops,
        "h:bevel.MAX_BEVEL_SEGMENTS" => |_| Ok(num(common::MAX_BEVEL_SEGMENTS)),
        "h:bevel.checkEdgeSelector" => |a| selector(a),
        "h:bevel.selectEdges" => |a| selected(a),
        "h:bevel.checkBevelOptions" => |a| nothing(check_bevel_options(at(a, 0), what(a, 1)?)),
        "h:bevel.bevelMesh" => |a| with_info(a, 4, |a, info| -> Res<Value> {
            let what = what(a, 3)?;
            Ok(hull_value(&bevel_mesh(&hull(a, 0)?, &pairs(at(a, 1))?, &read_bevel_options(at(a, 2), what)?, what, info)?))
        })?,
        "h:bevel.bevelAs" => |a| {
            let what = what(a, 3)?;
            // The options are checked before the selector.
            check_bevel_options(at(a, 2), what)?;
            let r = bevel_as(&faces(a, 0)?, &read_edge_selector(at(a, 1), what)?, &read_bevel_options(at(a, 2), what)?, what, maybe_number(a, 4)?)?;
            Ok(object([("faces", mesh_value(&r.faces)), ("edges", num(r.edges)), ("segments", num(r.segments)), ("added", num(r.added))]))
        },

        "h:checks.cornerHint" => |a| Ok(crate::format::view::text(corner_hint(&hull(a, 0)?, &pairs(at(a, 1))?, &asked(at(a, 2))?, int(at(a, 3))?, what(a, 4)?)?)),
        "h:checks.bevelWith" => |a| with_info(a, 4, |a, info| -> Res<Value> {
            Ok(hull_value(&bevel_with(&hull(a, 0)?, &pairs(at(a, 1))?, &asked(at(a, 2))?, what(a, 3)?, info)?))
        })?,
        "h:checks.mostAdded" => |a| {
            let r = most_added(&*hull(a, 0)?, &pairs(at(a, 1))?, &asked(at(a, 2))?);
            Ok(object([("tris", num(r.tris)), ("segments", num(r.segments))]))
        },

        "h:common.MAX_BEVEL_SEGMENTS" => |_| Ok(num(common::MAX_BEVEL_SEGMENTS)),
        "h:common.MIN_BEND_DEG" => |_| Ok(num(common::MIN_BEND_DEG)),
        "h:common.DEG" => |_| Ok(num(common::DEG)),
        "h:common.unit" => |a| Ok(vec(&unit_recip(&vec3(a, 0)?))),
        "h:common.mid" => |a| Ok(vec(&mid(&vec3(a, 0)?, &vec3(a, 1)?))),
        "h:common.sameAttr" => |a| yes(same_bytes(raw(at(a, 0))?, raw(at(a, 1))?)),
        "h:common.turned" => |a| Ok(vec(&turned(&vec3(a, 0)?, &vec3(a, 1)?, &vec3(a, 2)?))),
        "h:common.bevelOptions" => |a| {
            let o = bevel_options(at(a, 0), what(a, 1)?)?;
            Ok(object([("width", num(o.width)), ("segments", or_null(o.segments, num)), ("round", Value::Bool(o.round))]))
        },

        "h:corners.foldIn" => |a| Ok(or_null(fold_in(&*faces(a, 0)?), |p| vec(&p))),

        "h:cut.OUTSIDE_W" => |_| Ok(num(OUTSIDE_W)),
        "h:cut.cornerIn" => |a| Ok(corner_value(&corner_in(&*hull(a, 0)?, &u32s(at(a, 1))?, &vec3(a, 2)?, maybe(a, 3, int)?))),
        "h:cut.orient2" => |a| Ok(num(orient2(&floats(at(a, 0))?, &floats(at(a, 1))?, &floats(at(a, 2))?))),
        "h:cut.segmentsMeet" => |a| {
            let [p0, p1, q0, q1] = four(a)?;
            yes(segments_meet(&p0, &p1, &q0, &q1))
        },
        "h:cut.sliverOf" => |a| Ok(or_null(sliver_in(&*super::common::face(a, 0)?), |p| vec(&p))),
        "h:cut.flatFaces" => |a| Ok(mesh_value(&flat_faces(&poly_of(at(a, 0))?, what(a, 1)?)?)),
        "h:cut.flatOf" => |a| Ok(vec2(&flat_of(&region(at(a, 0))?, &vec3(a, 1)?))),
        "h:cut.flatAt" => |a| {
            // The original keeps each answer in the region; the port reads it from the point each time.
            let v: u32 = int(at(a, 2))?;
            let p = vec2(&flat_at(&*hull(a, 0)?, &region(at(a, 1))?, v));
            if let Value::Obj(m) = &mut a[1] {
                m.insert("flat".to_owned(), Value::Map(vec![(num(v), p.clone())]));
            }
            Ok(p)
        },
        "h:cut.footOn" => |a| {
            let r = foot_on(&floats(at(a, 0))?, &floats(at(a, 1))?, &floats(at(a, 2))?);
            Ok(object([("t", num(r.t)), ("d", num(r.d))]))
        },
        "h:cut.inOrOn" => |a| yes(in_or_on(&floats(at(a, 0))?, &each(at(a, 1), edge2)?)),
        "h:cut.reaches" => |a| {
            let tri: [Vec2; 3] = each(at(a, 2), vec2_of)?.try_into().or_else(|_| super::format::wrong("three points"))?;
            yes(reaches(&floats(at(a, 0))?, &floats(at(a, 1))?, &tri))
        },
        "h:cut.agrees" => |a| {
            let data = by_number(at(a, 1), corner_of)?;
            let mut held = JsMap::new();
            for (k, c) in data.iter() {
                held.set(*k, c);
            }
            yes(agrees(&tri_of(at(a, 0))?, &held))
        },

        "h:select.checkEdgeSelector" => |a| selector(a),
        "h:select.bendDeg" => |a| Ok(or_null(bend_deg(&*hull(a, 0)?, int(at(a, 1))?, int(at(a, 2))?), num)),
        "h:select.selectEdges" => |a| selected(a),
    );
}
