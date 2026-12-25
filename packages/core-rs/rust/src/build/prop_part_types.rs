// SPDX-License-Identifier: MIT
//! Which part types a prop may hold and what each does in it (build/prop-part-types.ts), and the parts a set of picked parts
//! makes a prop of.

use crate::build::kit::{box_of_parts, id_texts};
use crate::companion::doors::door_record_of;
use crate::companion::prop_library::PropParts;
use crate::companion::Companion;
use crate::format::design::Design;
use crate::format::part_types as t;
use crate::format::parts::{part_type_name, Part, PartId};
use crate::js::jsnum::to_js_string;
use crate::js::map::{JsMap, JsSet};
use crate::model::settings::part_refs;
use crate::model::state_parts::{decode_door, decode_lift, DOOR_HULL_LIFT, DOOR_LIFT};
use crate::vec3::Vec3;
use crate::planned::Makers;
use std::collections::BTreeMap;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

named! {
    /// What a part does in a prop.
    pub enum PropRole {
        Shape = "shape",
        RoomDecor = "roomDecor",
        Door = "door",
        DoorHelper = "doorHelper",
        Station = "station",
        Fitting = "fitting",
        Turret = "turret",
        // Only with a saved room.
        Room = "room",
        RoomHelper = "roomHelper",
        Lift = "lift",
        Window = "window",
        Decal = "decal",
    }
}

named! {
    /// Whether a placed copy keeps its library group or takes the room's.
    pub enum PropPartTypeGroup {
        Keep = "keep",
        Room = "room",
    }
}

/// A part type a prop may hold: its role, and whether a placed copy keeps its library group or takes the room's.
#[derive(Clone, Copy)]
pub struct PropPartType {
    pub role: PropRole,
    pub group: PropPartTypeGroup,
}

/// Hull: shape/keep; Mesh: roomDecor/room; Door: door/keep; RoomVoid: doorHelper/room; HullVoid: doorHelper/keep;
/// PathWalk: doorHelper/keep; every station and console: station/room; ROOM_FITTINGS: fitting/room; KEPT_FITTINGS:
/// fitting/keep; Turret: turret/keep.
pub fn prop_part_type(ty: u8) -> Option<PropPartType> {
    use PropPartTypeGroup::{Keep, Room};
    let (role, group) = match ty {
        t::HULL => (PropRole::Shape, Keep),
        t::MESH => (PropRole::RoomDecor, Room),
        t::DOOR => (PropRole::Door, Keep),
        t::ROOM_VOID => (PropRole::DoorHelper, Room),
        t::HULL_VOID | t::PATH_WALK => (PropRole::DoorHelper, Keep),
        // Every station and console: their modules, operators and ties come with them (the set they head is the room's).
        t::STATION_COMMAND | t::STATION_ENGINEER | t::STATION_FIRE_CONTROL | t::STATION_HELM | t::STATION_MEDIC | t::STATION_NAVIGATOR | t::STATION_POWER_RELAY
        | t::STATION_SENSOR | t::STATION_SHIELD | t::STATION_TRANSPORTER
        | t::CONSOLE_COMMAND | t::CONSOLE_ENGINEER | t::CONSOLE_FIRE_CONTROL | t::CONSOLE_HELM | t::CONSOLE_MEDIC | t::CONSOLE_NAVIGATOR | t::CONSOLE_POWER_RELAY
        | t::CONSOLE_SENSOR | t::CONSOLE_SHIELD | t::CONSOLE_TRANSPORTER => (PropRole::Station, Room),
        // Fittings that belong to the room they are placed in: service panels, status displays, berths and their names, posts,
        // tables, spots and lights.
        t::PANEL_FTL_DRIVE | t::PANEL_LIFE_SUPPORT | t::PANEL_MANEUVER_DRIVE | t::PANEL_POWER_PLANT | t::PANEL_SENSOR | t::PANEL_SHIELD | t::PANEL_WEAPON | t::PANEL_CAPACITOR
        | t::STATUS_ALERT | t::STATUS_LIFE_SUPPORT | t::STATUS_MISSION | t::STATUS_WORLD_MAP
        | t::BERTH_CAPT | t::BERTH_CREW | t::BERTH_OFFICER | t::BERTH_PASSENGER | t::BERTH_TROOP | t::BERTH_NAME
        | t::TROOP_POST | t::GAME_TABLE | t::ITEM_SPOT | t::LIGHT_BULB | t::LIGHT_LENS => (PropRole::Fitting, Room),
        // Fittings on the outside of the ship, which keep their library group: running lights and name plates.
        t::HEADLIGHT_LENS | t::NAV_LIGHT_LENS | t::ROTATING_BEACON_LENS | t::STROBE_LENS
        | t::EMPIRE_FLAG | t::EMPIRE_NAME | t::SHIP_NAME | t::CAPT_NAME => (PropRole::Fitting, Keep),
        t::TURRET => (PropRole::Turret, Keep),
        _ => return None,
    };
    Some(PropPartType { role, group })
}

/// The same for a prop that is a saved room, which may hold more: its walls and light, the parts crew find their way by, a lift with all its
/// stops in it, a window between two of its rooms, a decal on one of its parts.
pub fn saved_room_part_type(ty: u8) -> Option<PropPartType> {
    use PropPartTypeGroup::{Keep, Room};
    let (role, group) = match ty {
        t::ROOM => (PropRole::Room, Room),
        t::ROOM_VOID | t::BARRIER | t::PATH_WALK | t::PATH_LADDER => (PropRole::RoomHelper, Room),
        t::LIFT => (PropRole::Lift, Keep),
        t::WINDOW => (PropRole::Window, Room),
        t::DECAL => (PropRole::Decal, Keep),
        ty => return prop_part_type(ty),
    };
    Some(PropPartType { role, group })
}

/// Every type a prop may hold, by number.
pub fn prop_part_types() -> BTreeMap<u8, PropPartType> {
    (0..=u8::MAX).filter_map(|ty| Some((ty, prop_part_type(ty)?))).collect()
}

// Why a prop can't hold each refused type. The last three are drafts for the owner's text pass.
const JIG: &str = "it is a designer's jig, a tool for making other parts";
const IS_ROOM: &str = "a room belongs to its design; a prop placed in a room takes that room as its group";
const BUILDING: &str = "it is a building part, and props are for ships";
const NOTE: &str = "it is a designer's note, not a part of the ship";
const VOID: &str = "a void outside a door shapes the ship around it, so it stays with the design";
const LADDER: &str = "a ladder joins the design's own floors, so it stays with the design";
const IS_BARRIER: &str = "a barrier shapes how crew walk through the design, so it stays with the design";
const SURFACE: &str = "it belongs to the surface it sits on, so it stays with the design";
const WHOLE_SHIP: &str = "it is laid out against the whole ship, so it stays with the design";
const ONE_FOR_SHIP: &str = "it is placed for the ship as a whole, one at a time, so it stays with the design";

/// A literal table: every other PART_TYPES value by name, with why a prop can't hold it. Never built as a complement, so
/// a new type is in neither table until someone decides.
pub fn prop_refused_why(ty: u8) -> Option<&'static str> {
    Some(match ty {
        t::DOOR_JIG | t::WINDOW_JIG | t::LAUNCH_TUBE_JIG | t::CUTTING_JIG | t::DECAL_JIG => JIG,
        t::ROOM => IS_ROOM,
        t::WINDOW | t::DECAL => SURFACE,
        t::LANDING_GEAR | t::LIFT | t::GROUND_VEHICLE_PARKING_SPOT | t::SPACE_VEHICLE_PARKING_SPOT | t::SPACE_VEHICLE_LAUNCHER | t::POD_BAY
        | t::SPACE_VEHICLE_LANDING_SYSTEM | t::WATER_VEHICLE_PARKING_SPOT | t::ROCKET_PARKING_SPOT | t::VEHICLE_SPOT => WHOLE_SHIP,
        t::ENVIRONMENT_VOID => VOID,
        t::CAMERA | t::CONTRAIL_EMITTER => ONE_FOR_SHIP,
        t::SKETCH | t::OLD_PLAN => NOTE,
        t::PATH_LADDER => LADDER,
        t::BARRIER => IS_BARRIER,
        t::SITE | t::TREE | t::SHRUB | t::FENCE | t::CITIZEN_POST | t::LIVESTOCK_POST | t::SPACECRAFT_PARKING_SPOT | t::STATION_DESIGNER | t::BUILD_ZONE => BUILDING,
        _ => return None,
    })
}

/// Every type a prop can't hold, by number, with why.
pub fn prop_refused() -> BTreeMap<u8, &'static str> {
    (0..=u8::MAX).filter_map(|ty| Some((ty, prop_refused_why(ty)?))).collect()
}

/// The names in `types` (PART_TYPES or a superset) whose value is in neither PROP_PART_TYPES nor PROP_REFUSED: the guard.
pub fn unlisted_part_types(types: &JsMap<String, f64>) -> Vec<String> {
    let listed = |v: f64| v.fract() == 0.0 && (0.0..256.0).contains(&v) && (prop_part_type(v as u8).is_some() || prop_refused_why(v as u8).is_some());
    types.iter().filter(|(_, v)| !listed(**v)).map(|(name, _)| name.clone()).collect()
}

const LIFT_DOOR: &str = "it is a lift door, and lifts have their own tool";
const LONE_HELPER: &str = "a room void, hull void or walk path goes in a prop only with the door it is tied to";
const UNKNOWN_TYPE: &str = "it is a part type Drydock doesn't know";

/// The door part `p` is tied to (its assoc_part setting); None for no part, and for settings that can't be read.
fn tied_door_of(p: &Part) -> Option<PartId> {
    part_refs(p).find(|(name, _)| *name == "assoc_part").map(|(_, id)| id).filter(|id| id.0 != 0)
}

fn describe(p: &Part) -> String {
    match part_type_name(p.ty) {
        "?" => format!("part {} (type {})", p.id, to_js_string(f64::from(p.ty))),
        name => format!("part {} ({name})", p.id),
    }
}

/// Null, or why parts `ids` of `d` can't be a prop: a part the design lacks, any type not in PROP_PART_TYPES
/// (PROP_REFUSED's words, or "a part type Drydock doesn't know" for one in neither), a doorHelper not tied to a Door
/// among `ids`, a lift door (access 2, 3). The first fault found, in the order given, names the part.
pub fn prop_parts_problem(d: &Arc<Design>, ids: &[PartId]) -> Option<String> {
    let set: JsSet<PartId> = ids.iter().copied().collect();
    for id in ids {
        let Some(p) = d.parts.held(*id) else { return Some(format!("there is no part {id}")) };
        let no = |why: &str| Some(format!("{} can't be in a prop: {why}", describe(p)));
        let Some(kind) = prop_part_type(p.ty) else { return no(prop_refused_why(p.ty).unwrap_or(UNKNOWN_TYPE)) };
        if kind.role == PropRole::DoorHelper && !tied_door_of(p).is_some_and(|door| set.has(&door) && d.parts.held(door).is_some_and(|q| q.ty == t::DOOR)) {
            return no(LONE_HELPER);
        }
        if kind.role == PropRole::Door && decode_door(p).is_ok_and(|b| b.access == DOOR_LIFT || b.access == DOOR_HULL_LIFT) {
            return no(LIFT_DOOR);
        }
    }
    None
}

// Drafts for the owner's text pass.
const HULL_VOID_ALONE: &str = "a hull void goes in a saved room only with the door it is tied to";
const LIFT_ELSEWHERE: &str = "it is a lift's door, and that lift isn't in the saved room";
const WINDOW_OUT: &str = "a window goes in a saved room only between two of its rooms; one that looks out belongs to the hull it is in";
const DECAL_OFF: &str = "a decal goes in a saved room only on a part that is in it";

fn lift_out(stop: &str) -> String {
    format!("a lift goes in a saved room only with all its stops, and its stop \"{stop}\" is outside the room")
}

/// Why part `p` can't be among the parts `set` of a saved room whose space `holds` tells, or None.
pub fn saved_room_part_problem(d: &Arc<Design>, p: &Arc<Part>, set: &JsSet<PartId>, holds: &dyn Fn(&Vec3) -> bool) -> Option<String> {
    let Some(kind) = saved_room_part_type(p.ty) else { return Some(prop_refused_why(p.ty).unwrap_or(UNKNOWN_TYPE).to_owned()) };
    let of = |ty: u8| set.iter().filter_map(|id| d.parts.held(*id)).filter(move |q| q.ty == ty);
    match kind.role {
        PropRole::DoorHelper if !tied_door_of(p).is_some_and(|door| of(t::DOOR).any(|q| q.id == door)) => Some(HULL_VOID_ALONE.to_owned()),
        PropRole::Door if decode_door(p).is_ok_and(|b| b.access == DOOR_LIFT || b.access == DOOR_HULL_LIFT) => {
            let stop = decode_door(p).ok()?.stop.clone();
            let calls = |q: &Arc<Part>| decode_lift(q).is_ok_and(|b| b.stops.iter().any(|s| s.name[..] == stop[..]));
            (!of(t::LIFT).any(calls)).then(|| LIFT_ELSEWHERE.to_owned())
        }
        PropRole::Lift => {
            // A stop's matrix is column by column, its place in the last.
            let out = decode_lift(p).ok()?.stops.iter().find(|s| !holds(&[s.matrix[12], s.matrix[13], s.matrix[14]]))?;
            Some(lift_out(&String::from_utf16_lossy(&out.name)))
        }
        PropRole::Window => {
            const BESIDE_FT: f64 = 1.5;
            let b = box_of_parts([p])?;
            let mid: Vec3 = std::array::from_fn(|k| (b.min[k] + b.max[k]) / 2.0);
            let n = *p.meshes().next()?.nrm.view().at(0);
            let sides = [BESIDE_FT, -BESIDE_FT].map(|s| holds(&std::array::from_fn(|k| mid[k] + n[k] * s)));
            (sides != [true, true]).then(|| WINDOW_OUT.to_owned())
        }
        PropRole::Decal => {
            const ON_FT: f64 = 0.1;
            let b = box_of_parts([p])?;
            let on = |q: &Arc<Part>| q.ty != t::DECAL && box_of_parts([q]).is_some_and(|x| (0..3).all(|k| b.min[k] >= x.min[k] - ON_FT && b.max[k] <= x.max[k] + ON_FT));
            (!set.iter().filter_map(|id| d.parts.held(*id)).any(on)).then(|| DECAL_OFF.to_owned())
        }
        _ => None,
    }
}

/// `prop_parts_problem` for the parts of a saved room.
pub fn saved_room_problem(d: &Arc<Design>, ids: &[PartId], holds: &dyn Fn(&Vec3) -> bool) -> Option<String> {
    let set: JsSet<PartId> = ids.iter().copied().collect();
    ids.iter().find_map(|id| match d.parts.held(*id) {
        None => Some(format!("there is no part {id}")),
        Some(p) => saved_room_part_problem(d, p, &set, holds).map(|why| format!("{} can't be in a saved room: {why}", describe(p))),
    })
}

/// The ids each Door among `ids` brings: the parts tied to it, and the lining its record names in `c`, by door.
fn helpers_by_door(d: &Arc<Design>, ids: &[PartId], c: Option<&Arc<Companion>>) -> JsMap<PartId, Vec<PartId>> {
    let mut out: JsMap<PartId, Vec<PartId>> = ids.iter().filter(|id| d.parts.held(**id).is_some_and(|p| p.ty == t::DOOR)).map(|id| (*id, vec![])).collect();
    if out.is_empty() {
        return out;
    }
    for p in crate::build::kit::held_parts(d) {
        if let Some(list) = tied_door_of(p).filter(|door| *door != p.id).and_then(|door| out.get_mut(&door)) {
            list.push(p.id);
        }
    }
    for (door, list) in out.iter_mut() {
        let lining = c.and_then(|c| door_record_of(c, *door)).map_or_else(Vec::new, |r| r.made.lining);
        list.extend(lining.into_iter().filter(|l| d.parts.held(*l).is_some()));
    }
    out
}

/// `ids` with each Door's tied helpers (parts whose assoc_part names it) added, and the lining its door record in `c`
/// names (a builder door's lining is tied to nothing, so only the record brings it), in id order, each once.
pub fn with_door_helpers(d: &Arc<Design>, ids: &[PartId], c: Option<&Arc<Companion>>) -> Vec<PartId> {
    with_helpers(ids, &helpers_by_door(d, ids, c))
}

fn with_helpers(ids: &[PartId], helpers: &JsMap<PartId, Vec<PartId>>) -> Vec<PartId> {
    let mut all: Vec<PartId> = ids.iter().chain(helpers.values().flatten()).copied().collect();
    all.sort_unstable();
    all.dedup();
    all
}

/// Ids as a sentence lists them: "part 4", "parts 4 and 5", "parts 4, 5 and 6".
pub fn parts_list_text(ids: &[PartId]) -> String {
    match ids {
        [one] => format!("part {one}"),
        [rest @ .., last] => format!("parts {} and {last}", id_texts(rest).join(", ")),
        [] => "parts  and undefined".to_owned(),
    }
}

/// The note for the helpers a door brought into a prop: "Added the parts tied to door 12: parts 13, 14 and 15."
pub fn prop_helpers_note(door: PartId, ids: &[PartId]) -> String {
    format!("Added the parts tied to door {door}: {}.", parts_list_text(ids))
}

/// What Make Prop and Update Prop take from build (companion/prop-library.ts PropPartsOf): `ids` with each door's helpers
/// (withDoorHelpers), then propPartsProblem on them, a note for each door whose helpers were added (a helper in `ids` or
/// in `known`, the prop's members before, wasn't), and the box round the parts' faces (a state part's every state), null
/// when they have none.
pub fn prop_parts(d: &Arc<Design>, c: &Arc<Companion>, ids: &[PartId], known: Option<&[PartId]>) -> PropParts {
    let given: JsSet<PartId> = ids.iter().chain(known.unwrap_or(&[])).copied().collect();
    let helpers = helpers_by_door(d, ids, Some(c));
    let all = with_helpers(ids, &helpers);
    let mut notes = vec![];
    for (door, list) in helpers.iter() {
        let mut brought: Vec<PartId> = list.iter().filter(|id| !given.has(id)).copied().collect();
        brought.sort_unstable();
        brought.dedup();
        if !brought.is_empty() {
            notes.push(prop_helpers_note(*door, &brought));
        }
    }
    let problem = prop_parts_problem(d, &all);
    let box_ = box_of_parts(all.iter().filter_map(|id| d.parts.held(*id)));
    PropParts { ids: all, problem, notes, box_ }
}
