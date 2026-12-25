// SPDX-License-Identifier: MIT
//! Unit 4C-2's bindings (see harness.rs), and what the bindings of lane 6's other units (4C-3, 4C-5, 5B-2) read and write
//! as they do: a design, a companion, part ids, a change.

use super::Bindings;
pub(super) use super::format::{at, design_of, each, field, float, int, list, map, mesh, opt, part, wrong, Res};
pub(super) use super::common::{event, told};
pub(super) use super::{mat, num as number, vec3};
use crate::build::{clearances as cl, companion_rules, crew_spots, fit, room_owned, rooms, station_sets};
use crate::companion::index::StaleEntry;
use crate::companion::types::{OwnedJob, OwnedPart, ProbeEnd, Written};
use crate::companion::{Companion, Text};
use crate::format::design::Design;
use crate::format::parts::{Part, PartId};
use crate::format::view::{self, num, nums, object, or_null, or_undef, text};
use crate::js::map::{JsMap, JsSet};
use crate::mesh::Mesh;
use crate::model::args::FromValue;
use crate::model::change::merge_changes;
use crate::ops::Ops;
use crate::vec3::Vec3;
use crate::wire::Value;
use std::sync::Arc;

// ------------------------------------------------------------------ from plain values, for lane 6's units

pub(super) fn design(a: &[Value], i: usize) -> Res<Arc<Design>> {
    design_of(at(a, i))
}
/// A companion as the oracle holds it in memory: not through the reader of files, which leaves out what a file can't say.
pub(super) fn companion_of(v: &Value) -> Res<Arc<Companion>> {
    crate::api::plain_companion::companion(std::slice::from_ref(v), 0)
}
pub(super) fn companion(a: &[Value], i: usize) -> Res<Arc<Companion>> {
    companion_of(at(a, i))
}
pub(super) fn given_companion(a: &[Value], i: usize) -> Res<Option<Arc<Companion>>> {
    opt(at(a, i), companion_of)
}
pub(super) fn id(a: &[Value], i: usize) -> Res<PartId> {
    int(at(a, i)).map(PartId)
}
pub(super) fn ids(a: &[Value], i: usize) -> Res<Vec<PartId>> {
    each(at(a, i), |v| int(v).map(PartId))
}
pub(super) fn string(a: &[Value], i: usize) -> Res<String> {
    String::from_value(at(a, i), "a text")
}
pub(super) fn yes(a: &[Value], i: usize) -> bool {
    matches!(at(a, i), Value::Bool(true))
}
pub(super) fn typed<T: FromValue>(a: &[Value], i: usize, place: &str) -> Res<T> {
    T::from_value(at(a, i), place)
}

// ------------------------------------------------------------------ to plain values, for them too

pub(super) fn id_value(id: PartId) -> Value {
    num(id.0)
}
pub(super) fn id_list(l: &[PartId]) -> Value {
    Value::List(l.iter().copied().map(id_value).collect())
}
pub(super) fn all<T>(l: &[T], f: impl FnMut(&T) -> Value) -> Value {
    Value::List(l.iter().map(f).collect())
}
pub(super) fn texts(l: &[String]) -> Value {
    all(l, |s| text(s.as_str()))
}
pub(super) fn point(p: &Vec3) -> Value {
    nums(p)
}
pub(super) fn faces(m: &Mesh) -> Value {
    view::faces(m)
}
pub(super) fn parts<'a>(l: impl IntoIterator<Item = &'a Arc<Part>>) -> Res<Value> {
    l.into_iter().map(|p| view::part(p)).collect::<Res<_>>().map(Value::List)
}
pub(super) fn key(k: &Text) -> Value {
    crate::js::json::string_value(&k.to_units())
}

// ------------------------------------------------------------------ the unit's own

fn stale(l: &[StaleEntry]) -> Value {
    all(l, |s| object([("where", text(s.where_.name())), ("key", key(&s.key)), ("missing", id_list(&s.missing)), ("text", text(&*s.text))]))
}
fn spot(s: &crew_spots::CrewSpot) -> Value {
    object([
        ("partId", id_value(s.part_id)),
        ("kind", text(s.kind.name())),
        ("at", point(&s.at)),
        ("facing", point(&s.facing)),
        ("posture", or_null(s.posture.as_deref(), text)),
        ("facesScreen", Value::Bool(s.faces_screen)),
    ])
}
fn set(s: &station_sets::StationSet) -> Value {
    object([
        ("station", id_value(s.station)),
        ("kind", text(s.kind.name())),
        ("members", id_list(&s.members)),
        ("derived", id_list(&s.derived)),
        ("added", id_list(&s.added)),
        ("removed", id_list(&s.removed)),
        ("spot", or_null(s.spot.as_ref(), spot)),
    ])
}
fn fit_report(r: &fit::FitReport) -> Value {
    let room = |f: &fit::RoomFit| {
        object([
            ("roomId", id_value(f.room_id)),
            ("name", text(&*f.name)),
            ("outsideHull", all(&f.outside_hull, point)),
            ("headroomFt", num(f.headroom_ft)),
            ("headroomShortFt", num(f.headroom_short_ft)),
            ("tight", texts(&f.tight)),
            ("walls", or_undef(f.walls.as_deref(), id_list)),
            ("voids", or_undef(f.voids.as_deref(), id_list)),
        ])
    };
    object([("rooms", all(&r.rooms, room)), ("fits", Value::Bool(r.fits)), ("scaleToFit", or_null(r.scale_to_fit, num))])
}

const JOBS: [(&str, OwnedJob); 12] = [
    ("walked", OwnedJob::Walked),
    ("surfaces", OwnedJob::Surfaces),
    ("light", OwnedJob::Light),
    ("edge", OwnedJob::Edge),
    ("sight", OwnedJob::Sight),
    ("solid", OwnedJob::Solid),
    ("doorway", OwnedJob::Doorway),
    ("path", OwnedJob::Path),
    ("lining", OwnedJob::Lining),
    ("steps", OwnedJob::Steps),
    ("use", OwnedJob::Use),
    ("aboard", OwnedJob::Aboard),
];
fn job(j: OwnedJob) -> Value {
    text(JOBS.iter().find(|(_, k)| *k == j).map_or("", |(n, _)| *n))
}
fn job_of(v: &Value) -> Res<OwnedJob> {
    let name = String::from_value(v, "a job")?;
    JOBS.iter().find(|(n, _)| *n == name).map_or_else(|| wrong("a job"), |(_, j)| Ok(*j))
}
fn written(w: &Written) -> Value {
    all(w, |area| all(area, |l| nums(l)))
}
fn written_from(v: &Value) -> Res<Written> {
    each(v, |area| each(area, |l| each(l, float)))
}
fn whose(users: bool) -> Value {
    text(if users { "user" } else { "drydock" })
}
fn owned(p: &OwnedPart) -> Value {
    let mark = |m: &crate::companion::types::SurfaceMark| object([("key", key(&m.key)), ("whose", whose(m.users)), ("written", written(&m.written)), ("looks", key(&m.looks))]);
    object([
        ("part", or_null(p.part, id_value)),
        ("job", job(p.job)),
        ("key", key(&p.key)),
        ("whose", whose(p.users)),
        ("written", or_null(p.written.as_deref(), written)),
        ("settings", key(&p.settings)),
        ("surfaces", or_undef(p.surfaces.as_ref(), |l| all(l, mark))),
    ])
}
fn owned_from(v: &Value) -> Res<OwnedPart> {
    use crate::companion::types::SurfaceMark;
    let word = |m: &crate::js::json::Map, k: &str| Text::from_value(field(m, k), k);
    let users = |m: &crate::js::json::Map| *field(m, "whose") == Value::Str("user".to_owned());
    let mark = |v: &Value| {
        let m = map(v)?;
        Ok(SurfaceMark { key: word(m, "key")?, users: users(m), written: Arc::new(written_from(field(m, "written"))?), looks: word(m, "looks")? })
    };
    let m = map(v)?;
    Ok(OwnedPart {
        part: opt(field(m, "part"), |v| int(v).map(PartId))?,
        job: job_of(field(m, "job"))?,
        key: word(m, "key")?,
        users: users(m),
        written: opt(field(m, "written"), written_from)?.map(Arc::new),
        settings: word(m, "settings")?,
        surfaces: opt(field(m, "surfaces"), |v| each(v, mark))?.map(Arc::new),
    })
}
fn owner_from(v: &Value) -> Res<room_owned::Owner> {
    let m = map(v)?;
    let others = match field(m, "others") {
        Value::Set(l) => {
            let mut s = JsSet::new();
            for v in l {
                s.add(PartId(int(v)?));
            }
            Some(s)
        }
        _ => None,
    };
    Ok(room_owned::Owner { frame: super::format::floats::<16>(field(m, "frame"))?, parts: each(field(m, "parts"), owned_from)?, others })
}
fn wanted_from(v: &Value) -> Res<room_owned::WantedPart> {
    let m = map(v)?;
    Ok(room_owned::WantedPart {
        job: job_of(field(m, "job"))?,
        key: String::from_value(field(m, "key"), "key")?,
        ty: int(field(m, "type"))?,
        faces: opt(field(m, "faces"), mesh)?,
        ends: opt(field(m, "ends"), |v| <[Vec3; 2]>::from_value(v, "ends"))?,
        facing: None,
        group: String::from_value(field(m, "group"), "group")?,
        settings: JsMap::from_value(field(m, "settings"), "settings")?,
        surfaces: opt(field(m, "surfaces"), |v| JsMap::from_value(v, "surfaces"))?,
    })
}
fn rebuild_owned(a: &mut [Value]) -> Res<Value> {
    let back = opt(at(a, 3), |o| opt(field(map(o)?, "bringBack"), |l| Vec::<String>::from_value(l, "bringBack")))?.flatten().unwrap_or_default();
    let r = room_owned::rebuild_owned(&design(a, 0)?, &owner_from(at(a, 1))?, &each(at(a, 2), wanted_from)?, &back)?;
    let kept = |k: &room_owned::KeptOwned| object([("job", job(k.job)), ("key", text(&*k.key)), ("state", text(k.state.name()))]);
    Ok(object([("design", view::whole_design(&r.design)?), ("change", event(&r.change)), ("parts", all(&r.parts, owned)), ("kept", all(&r.kept, kept))]))
}
fn owned_states(a: &mut [Value]) -> Res<Value> {
    let l = room_owned::owned_states(&design(a, 0)?, &companion(a, 1)?, &string(a, 2)?)?;
    Ok(all(&l, |s| object([("job", job(s.job)), ("key", text(&*s.key)), ("part", or_null(s.part, id_value)), ("state", text(s.state.name())), ("painted", Value::Bool(s.painted))])))
}
fn owner_of(a: &mut [Value]) -> Res<Value> {
    let o = room_owned::owner_of(&*companion(a, 0)?, &string(a, 1)?)?;
    let others = or_undef(o.others.as_ref(), |s| Value::Set(s.iter().copied().map(id_value).collect()));
    Ok(object([("frame", nums(&o.frame)), ("parts", all(&o.parts, owned)), ("others", others)]))
}
fn probe_end(a: &mut [Value]) -> Res<Value> {
    let m = map(at(a, 1))?;
    let end = match opt(field(m, "part"), |v| int(v).map(PartId))? {
        Some(id) => ProbeEnd::Part(id),
        None => ProbeEnd::At(super::format::floats::<3>(field(m, "at"))?),
    };
    Ok(or_null(companion_rules::probe_end_place(&design(a, 0)?, &end)?.as_ref(), point))
}
fn clearances() -> Value {
    use cl::clearances_ft as C;
    object([
        ("operatorSeatHeightFt", num(C::OPERATOR_SEAT_HEIGHT_FT)),
        ("operatorDistanceFt", num(C::OPERATOR_DISTANCE_FT)),
        ("operatorStandDistanceFt", num(C::OPERATOR_STAND_DISTANCE_FT)),
        ("operatorDropFt", num(C::OPERATOR_DROP_FT)),
        ("operatorStandDropFt", num(C::OPERATOR_STAND_DROP_FT)),
        ("operatorMaxDropFt", num(C::OPERATOR_MAX_DROP_FT)),
        ("patientOffsetFt", nums(&C::PATIENT_OFFSET_FT)),
        ("emitOffsetFt", nums(&C::EMIT_OFFSET_FT)),
        ("launcherExitOffsetFt", nums(&C::LAUNCHER_EXIT_OFFSET_FT)),
        ("turretBasePivotOffsetFt", nums(&C::TURRET_BASE_PIVOT_OFFSET_FT)),
        ("turretGunPivotOffsetFt", nums(&C::TURRET_GUN_PIVOT_OFFSET_FT)),
        ("turretGunEmitOffsetFt", nums(&C::TURRET_GUN_EMIT_OFFSET_FT)),
        ("turretGunnerOffsetFt", nums(&C::TURRET_GUNNER_OFFSET_FT)),
        ("voidInsetFt", num(C::VOID_INSET_FT)),
        ("voidFloorInsetFt", num(C::VOID_FLOOR_INSET_FT)),
        ("voidCeilingInsetFt", num(C::VOID_CEILING_INSET_FT)),
        ("voidMinThicknessFt", num(C::VOID_MIN_THICKNESS_FT)),
        ("voidOverlapFt", num(C::VOID_OVERLAP_FT)),
        ("headroomFt", num(C::HEADROOM_FT)),
        ("headroomGuideFt", num(C::HEADROOM_GUIDE_FT)),
        ("switchReachFt", num(C::SWITCH_REACH_FT)),
        ("pathHeightFt", num(C::PATH_HEIGHT_FT)),
        ("doorMinWidthFt", num(C::DOOR_MIN_WIDTH_FT)),
        ("doorMinHeightFt", num(C::DOOR_MIN_HEIGHT_FT)),
        ("switchHeightFt", num(C::SWITCH_HEIGHT_FT)),
        ("doorwayInsetFt", num(C::DOORWAY_INSET_FT)),
        ("hullDoorOutsideFt", num(C::HULL_DOOR_OUTSIDE_FT)),
        ("consoleClearanceFt", num(C::CONSOLE_CLEARANCE_FT)),
        ("stationDeskHeightFt", num(C::STATION_DESK_HEIGHT_FT)),
        ("doorThicknessFt", num(C::DOOR_THICKNESS_FT)),
        ("voidOpacity", num(C::VOID_OPACITY)),
    ])
}

pub fn register(b: &mut Bindings) {
    a_ops!(b,
        "h:clearances.CLEARANCES" => |_| Ok(clearances()),
        "h:clearances.DEFAULT_QUAD_SIZE_FT" => |_| Ok(object(cl::default_quad_size_ft().iter().map(|(k, v)| (k.name(), nums(v))))),
        "h:companion-rules.probeEndPlace" => probe_end,
        "h:crew-spots.crewSpots" => |a| Ok(all(&crew_spots::crew_spots(&design(a, 0)?, opt(at(a, 1), |v| int(v).map(PartId))?)?, spot)),
        "h:fit.fitReport" => |a| Ok(fit_report(&fit::fit_report(&design(a, 0)?)?)),
        "h:room-owned.ownedStates" => owned_states,
        "h:station-sets.SET_REACH_FT" => |_| Ok(num(station_sets::set_reach_ft())),
        "h:station-sets.SET_PART_MAX_FT" => |_| Ok(num(station_sets::SET_PART_MAX_FT)),
        "h:station-sets.stationSets" => |a| { let r = station_sets::station_sets(&design(a, 0)?, given_companion(a, 1)?.as_ref())?; Ok(object([("sets", all(&r.sets, set)), ("stale", stale(&r.stale))])) },
        "h:station-sets.stationSetOf" => |a| Ok(or_null(station_sets::station_set_of(&design(a, 0)?, id(a, 1)?, given_companion(a, 2)?.as_ref())?.as_ref(), set)),
        "h:station-sets.turretSetSides" => |a| {
            let r = station_sets::turret_set_sides(&design(a, 0)?, id(a, 1)?, given_companion(a, 2)?.as_ref())?;
            Ok(or_null(r, |s| object([("screen", id_list(&s.screen)), ("gunner", id_list(&s.gunner))])))
        },
    );
}

#[cfg(feature = "harness")]
pub fn register_harness(ops: &mut Ops) {
    h_ops!(ops,
        "h:clearances.STATION_POSTURE" => |_| Ok(object(cl::station_posture::ALL.iter().map(|(k, v)| (*k, num(*v))))),
        "h:clearances.QUAD_SIZE_BY_TYPE_FT" => |_| Ok(Value::Obj(cl::quad_size_by_type_ft().iter().map(|(k, v)| (k.clone(), nums(v))).fold(Default::default(), |mut m: crate::js::json::Map, (k, v)| { m.insert(k, v); m }))),
        "h:companion-rules.companionStaleEntries" => |a| Ok(stale(&companion_rules::companion_stale_entries(&design(a, 0)?, &companion(a, 1)?)?)),
        "h:crew-spots.gravityUpAt" => |a| Ok(point(&crew_spots::gravity_up_at(&design(a, 0)?, &vec3(a, 1)?)?)),
        "h:fit.hullSkinWinding" => |a| { let (on, w) = fit::hull_skin_winding(&design(a, 0)?, &vec3(a, 1)?, yes(a, 2)); Ok(object([("on", Value::Bool(on)), ("w", num(w))])) },
        "h:fit.insideHullSkin" => |a| Ok(Value::Bool(fit::inside_hull_skin(&design(a, 0)?, &vec3(a, 1)?, yes(a, 2)))),
        "h:room-owned.writtenOf" => |a| Ok(written(&room_owned::written_of(&*mesh(at(a, 0))?, &mat(a, 1)?))),
        "h:room-owned.matchesWritten" => |a| Ok(Value::Bool(room_owned::matches_written(&*mesh(at(a, 0))?, &mat(a, 1)?, &written_from(at(a, 2))?))),
        "h:room-owned.settingsText" => |a| Ok(text(room_owned::settings_text(&part(at(a, 0))?, &mat(a, 1)?))),
        "h:room-owned.sameSettings" => |a| Ok(Value::Bool(room_owned::same_settings(&string(a, 0)?, &string(a, 1)?))),
        "h:room-owned.looksOf" => |a| Ok(text(room_owned::looks_of(&*mesh(at(a, 0))?))),
        "h:room-owned.sameLooks" => |a| Ok(Value::Bool(room_owned::same_looks(&string(a, 0)?, &string(a, 1)?))),
        "h:room-owned.ownerOf" => owner_of,
        "h:room-owned.rebuildOwned" => rebuild_owned,
        "h:rooms.mergeChanges" => |a| Ok(event(&merge_changes(&told(at(a, 0))?, &told(at(a, 1))?))),
        "h:rooms.roomVoidsOf" => |a| parts(&rooms::room_voids_of(&design(a, 0)?, id(a, 1)?)?),
        "h:rooms.roomShell" => |a| {
            let shell = rooms::room_shell(&design(a, 0)?, id(a, 1)?)?;
            Ok(object([("walls", all(&shell.walls, |w| object([("part", id_value(w.part)), ("face", num(w.face)), ("plane", point(&w.plane)), ("normal", point(&w.normal))])))]))
        },
    );
}
