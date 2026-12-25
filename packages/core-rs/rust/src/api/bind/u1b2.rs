// SPDX-License-Identifier: MIT
//! Unit 1B-2's bindings (see harness.rs): what the edits of parts and faces are made with, doors and gear, pads, the old plan.

use super::Bindings;
use super::common::{design, faces, mesh_value, option, part_at, part_value, vec, vecs, yes};
use crate::api::plain_companion::{arg, arg_opt, companion, get, items, obj, Js};
use super::format::{at, map, raw, word, Res};
use super::u1c1::{matrix, out};
use crate::format::binary::QStr;
use crate::format::old_plan::{OldPlanRecord, OldRoom};
use crate::format::parts::{PartId, StateId};
use crate::format::view::{bytes, num, nums, object, or_null, qcolor, qstr, text};
use crate::js::json::Map;
use crate::model::body_common::describe_part;
use crate::model::build::{make_door, make_landing_gear, DoorOptions, MakeLandingGearOpts};
use crate::model::commands::{self as co, AttrPatch};
use crate::model::{old_plan as op, pads};
use crate::ops::Ops;
use crate::wire::{SohError, Value};

/// The trailer of the vertex argument `i` is.
fn trailer(a: &[Value], i: usize) -> Res<&[u8]> {
    raw(get(map(at(a, i))?, "extra"))
}
/// That vertex with another trailer, or as it was.
fn vertex(a: &[Value], new: Option<Vec<u8>>) -> Res<Value> {
    let mut m = map(at(a, 0))?.clone();
    if let Some(t) = new {
        m.insert("extra".to_owned(), bytes(&t));
    }
    Ok(Value::Obj(m))
}
/// A checked patch as the TypeScript core has it: what it sets, and the names of what it clears.
fn patch_value(p: &AttrPatch) -> Value {
    let byte = |x: Option<Option<u8>>| x.map(|x| x.map(num));
    // The numbers are kept as doubles there and rounded here, so the harness's are f32s.
    let float = |x: Option<Option<f32>>| x.map(|x| x.map(num));
    let all = [
        ("colorTheme", byte(p.color_theme)),
        ("texIndex", byte(p.tex_index)),
        ("opacity", float(p.opacity)),
        ("paint", p.paint.as_ref().map(|c| c.as_ref().map(qcolor))),
        ("reflectivity", float(p.reflectivity)),
        ("selfIllumination", float(p.self_illumination)),
        ("shine", float(p.shine)),
        ("surfaceEffect", byte(p.surface_effect)),
    ];
    let cleared = all.iter().filter(|(_, v)| matches!(v, Some(None))).map(|(k, _)| text(*k)).collect();
    object([("set", object(all.into_iter().filter_map(|(k, v)| v.flatten().map(|v| (k, v))))), ("clear", Value::List(cleared))])
}
/// The caller's patch that a checked one, `{ set, clear }`, came from.
fn patch_of(v: &Value) -> Res<AttrPatch> {
    let m = obj(v)?;
    let mut p: Map = obj(get(m, "set"))?.clone();
    for k in items(get(m, "clear"))? {
        p.insert(word(k)?.to_owned(), Value::Null);
    }
    co::check_face_patch(&p, "x")
}
fn record(r: &OldPlanRecord) -> Value {
    let raw_or_null = |b: Option<&[u8]>| or_null(b, bytes);
    let doors = r.door_parts.iter().map(|(a, b)| nums(&[f64::from(*a), f64::from(*b)])).collect();
    object([
        ("ver", num(r.ver)),
        ("ship", raw_or_null(r.ship)),
        ("offset", vec(&r.offset)),
        ("doorParts", Value::List(doors)),
        ("roomNames", Value::List(r.room_names.iter().map(|n: &Option<QStr>| qstr(n)).collect())),
        ("roomAccess", raw_or_null(r.room_access)),
        ("compact", r.compact.js()),
        ("hullVolume", num(r.hull_volume)),
        ("hullMin", vec(&r.hull_min)),
        ("hullMax", vec(&r.hull_max)),
        ("modelMin", vec(&r.model_min)),
        ("modelMax", vec(&r.model_max)),
        ("roomSunlit", raw_or_null(r.room_sunlit)),
        ("roomLight", raw_or_null(r.room_light)),
        ("looksOnly", r.looks_only.js()),
    ])
}
fn room(r: &OldRoom) -> Value {
    let points = r.points.iter().map(|p| object([("x", num(p[0])), ("y", num(p[1]))])).collect();
    object([("deck", num(r.deck)), ("type", num(r.kind)), ("points", Value::List(points))])
}
fn plan(p: Result<Option<op::OldPlan<'_>>, SohError>) -> Res<Value> {
    let Some(p) = p? else { return Ok(Value::Null) };
    Ok(object([
        ("part", part_value(p.part)?),
        ("record", record(&p.record)),
        ("rooms", or_null(p.rooms, |l| Value::List(l.iter().map(room).collect()))),
        ("hullVolume", num(p.hull_volume)),
    ]))
}

pub fn register(b: &mut Bindings) {
    a_ops!(b,
        "h:commands.facesOf" => |a| Ok(mesh_value(&co::faces_of(&design(a, 0)?, arg::<PartId>(a, 1)?, arg_opt::<StateId>(a, 2)?)?)),
        "h:pads.readPads" => |a| Ok(vecs(&pads::read_pads(&part_at(a, 0)?))),
        "h:pads.setPads" => |a| part_value(&pads::set_pads(&part_at(a, 0)?, &arg::<Vec<_>>(a, 1)?)?),
    );
}

#[cfg(feature = "harness")]
pub fn register_harness(ops: &mut Ops) {
    h_ops!(ops,
        "h:build.makeDoor" => |a| {
            let o = DoorOptions {
                group: option(a, 2, "group", String::of)?,
                switch1: option(a, 2, "switch1", Js::of)?,
                switch2: option(a, 2, "switch2", Js::of)?,
                access: option(a, 2, "access", f64::of)?,
                stop: option(a, 2, "stop", String::of)?,
                ..DoorOptions::default()
            };
            part_value(&make_door(arg(a, 0)?, &faces(a, 1)?, &o)?)
        },
        "h:build.makeLandingGear" => |a| part_value(&make_landing_gear(arg(a, 0)?, &faces(a, 1)?, &MakeLandingGearOpts { group: option(a, 2, "group", String::of)? })?),
        "h:commands.MAX_PARTS" => |_| out(co::max_parts()),
        "h:commands.MAX_NEW_PART_ID" => |_| out(co::max_new_part_id()),
        "h:commands.GLOW_MIN" => |_| out(co::GLOW_MIN),
        "h:commands.describePart" => |a| out(describe_part(&*part_at(a, 0)?)),
        "h:commands.checkPartRoundTrip" => |a| co::check_part_round_trip(&part_at(a, 0)?).map(|()| Value::Undef),
        "h:commands.checkMatrix" => |a| co::check_matrix(&matrix(a, 0)?).map(|()| Value::Undef),
        "h:commands.copyPartAs" => |a| part_value(&co::copy_part_as(&part_at(a, 0)?, arg(a, 1)?, word(at(a, 2))?, arg_opt(a, 3)?.as_ref())?),
        "h:commands.checkFacePatch" => |a| Ok(patch_value(&co::check_face_patch(obj(at(a, 0))?, word(at(a, 1))?)?)),
        "h:commands.patchedAttr" => |a| Ok(bytes(&co::patched_attr(raw(at(a, 0))?, &patch_of(at(a, 1))?)?)),
        "h:commands.effectUVOf" => |a| out(co::effect_uv_of(trailer(a, 0)?)),
        "h:commands.withEffectUV" => |a| vertex(a, co::with_effect_uv(trailer(a, 0)?, &arg(a, 1)?)),
        "h:commands.effectIntensityOf" => |a| out(co::effect_intensity_of(trailer(a, 0)?)),
        "h:commands.withEffectIntensity" => |a| {
            let value = arg(a, 1)?;
            co::check_effect_intensity(value)?;
            vertex(a, co::with_effect_intensity(trailer(a, 0)?, value))
        },
        "h:commands.glowTrailer" => |a| Ok(or_null(co::glow_trailer(arg(a, 0)?, arg(a, 1)?, arg(a, 2)?)?, |t| bytes(&t))),
        "h:commands.glowOf" => |a| out(co::glow_of(trailer(a, 0)?)),
        "h:commands.withGlow" => |a| {
            let rgb = arg(a, 1)?;
            co::check_glow(&rgb)?;
            vertex(a, co::with_glow(trailer(a, 0)?, &rgb))
        },
        "h:commands.listSlotWritten" => |a| out(co::list_slot_written(&companion(a, 0)?, arg(a, 1)?)),
        "h:old-plan.oldPlanRecord" => |a| Ok(or_null(op::old_plan_record(&part_at(a, 0)?)?.as_ref(), record)),
        "h:old-plan.oldPlanOf" => |a| plan(op::old_plan_of(&design(a, 0)?)),
        "h:old-plan.compactOldPlan" => |a| plan(op::compact_old_plan(&design(a, 0)?)),
        "h:old-plan.planRoomLight" => |a| {
            let r = op::plan_room_light(&design(a, 0)?, word(at(a, 1))?)?;
            Ok(or_null(r, |r| object([("light", num(r.light)), ("sunlit", r.sunlit.js())])))
        },
        "h:old-plan.planAnswersRoomLookups" => |a| yes(op::plan_answers_room_lookups(&design(a, 0)?)?),
    );
}
