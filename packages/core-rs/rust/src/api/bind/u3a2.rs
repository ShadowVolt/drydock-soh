// SPDX-License-Identifier: MIT
//! Unit 3A-2's bindings (see harness.rs): the ship's parts, their shapes, what collides, the operators and crew reach.

use super::Bindings;
use super::format::{at, Res};
use crate::api::plain_out::{arg, plain, plain_names, Plain};
use super::num as number;
use super::u3a1::{one_face, words};
use crate::checks::crew_reach as cr;
use crate::checks::delta as de;
use crate::checks::diagnostics_collision as co;
use crate::checks::diagnostics_shape as sh;
use crate::checks::operators as op;
use crate::checks::ship_parts::{check_ship_parts, PartCheckOptions};
use crate::format::view;
use crate::ops::Ops;
use crate::vec3::unit_div_or_x;
use crate::wire::Value;
use std::sync::Arc;

plain_names!(cr::ReachKind, cr::ReachHow, cr::CrewReachStationsHow);
plain! {
    cr::BerthReach { berth, kind, station, how }
    cr::CrewReachStations { berth, how }
    cr::StationFrame { origin, up }
    de::CheckDelta { added, resolved, unchanged }
    co::DoorInfo { part, box_, opening }
    co::DoorInfoOpening { middle, normal }
    co::VoidShape { gaps, non_planar }
    co::VoidPastWallResult { room, walls, corners }
    co::VoidPastWallResultCorner { p, dist }
    co::RoomVoidRoomsResult { void_part, room }
    co::RoomVoidSamples { spacing, points }
    sh::Found { faces, count, points }
}

fn num(x: f64) -> Res<Value> {
    Ok(Value::Num(x))
}
fn reach(r: &cr::CrewReach) -> Value {
    view::object([("berths", r.berths.out()), ("stations", Value::Map(r.stations.iter().map(|(k, v)| (k.out(), v.out())).collect()))])
}

pub fn register(b: &mut Bindings) {
    a_ops!(b,
        "h:delta.problemKey" => |a| Ok(de::problem_key(&arg(a, 0)?).out()),
        "h:delta.checkDelta" => |a| Ok(de::check_delta(&arg::<Vec<_>>(a, 0)?, &arg::<Vec<_>>(a, 1)?).out()),
        "h:diagnostics-shape.shapeDiagnostics" => |a| Ok(sh::shape_diagnostics(&arg(a, 0)?)?.out()),
        "h:operators.operatorNotes" => |a| Ok(op::operator_notes(&arg(a, 0)?)?.out()),
    );
}

#[cfg(feature = "harness")]
pub fn register_harness(ops: &mut Ops) {
    h_ops!(ops,
        "h:crew-reach.STATION_REACH_FT" => |_| num(cr::STATION_REACH_FT),
        "h:crew-reach.SPAWN_RISE_FT" => |_| num(cr::SPAWN_RISE_FT),
        "h:crew-reach.gameUnit" => |a| Ok(unit_div_or_x(&arg(a, 0)?).out()),
        "h:crew-reach.levelStationFrame" => |a| Ok(cr::level_station_frame(&arg(a, 0)?, &arg(a, 1)?, &arg(a, 2)?).out()),
        "h:crew-reach.consoleFrame" => |a| match at(a, 0) {
            Value::Undef => Ok(Value::Null),
            f => Ok(cr::console_frame((&*one_face(f)?, 0)).out()),
        },
        "h:crew-reach.stationDistance2D2" => |a| num(cr::station_distance_2d2(&arg(a, 0)?, &arg(a, 1)?)),
        "h:crew-reach.closeEnoughToSit" => |a| Ok(cr::close_enough_to_sit(&arg(a, 0)?, &arg(a, 1)?).out()),
        "h:crew-reach.crewReach" => |a| Ok(reach(&*cr::crew_reach(&arg(a, 0)?)?)),
        "h:delta.NUDGE_FT" => |_| num(de::NUDGE_FT),
        "h:diagnostics-collision.COLLISION_DIAGNOSTIC_IDS" => |_| Ok(words(co::COLLISION_DIAGNOSTIC_IDS)),
        "h:diagnostics-collision.PAST_WALL_TOLERANCE_FT" => |_| num(co::PAST_WALL_TOLERANCE_FT),
        "h:diagnostics-collision.SAMPLE_CAP" => |_| Ok(co::SAMPLE_CAP.out()),
        "h:diagnostics-collision.ROOM_MIN_THICKNESS_FT" => |_| num(crate::geometry::walls::ROOM_MIN_THICKNESS_FT),
        "h:diagnostics-collision.MESH_WALLS" => |_| Ok(view::object([("enabled", co::mesh_walls().enabled.out())])),
        "h:diagnostics-collision.HULL_LIT_GROUPS" => |_| Ok(co::hull_lit_groups().out()),
        "h:diagnostics-collision.label" => |a| Ok(co::label(&*arg::<Arc<_>>(a, 0)?, arg::<Option<_>>(a, 1)?.unwrap_or(false)).out()),
        "h:diagnostics-collision.doorOf" => |a| Ok(co::door_of(&arg(a, 0)?)?.out()),
        "h:diagnostics-collision.shellGaps" => |a| Ok(co::shell_gaps(&arg(a, 0)?).out()),
        "h:diagnostics-collision.voidShape" => |a| Ok(co::void_shape(&arg(a, 0)?)?.out()),
        "h:diagnostics-collision.voidPastWall" => |a| Ok(co::void_past_wall(&arg(a, 0)?, arg(a, 1)?)?.out()),
        "h:diagnostics-collision.roomVoidRooms" => |a| Ok(co::room_void_rooms(&arg(a, 0)?)?.out()),
        "h:diagnostics-collision.collisionDiagnostics" => |a| Ok(co::collision_diagnostics(&arg(a, 0)?)?.out()),
        "h:diagnostics-collision.voidGapRanges" => |a| Ok(Value::Map(co::void_gap_ranges(&arg(a, 0)?)?.iter().map(|(k, v)| (k.out(), v.out())).collect())),
        "h:diagnostics-collision.roomVoidSamples" => |a| Ok(co::room_void_samples(&arg(a, 0)?, &arg(a, 1)?, &arg(a, 2)?)?.out()),
        "h:diagnostics-shape.SHAPE_DIAGNOSTIC_IDS" => |_| Ok(words(&sh::SHAPE_DIAGNOSTIC_IDS)),
        "h:diagnostics-shape.SLIVER_ALTITUDE_FT" => |_| num(sh::SLIVER_ALTITUDE_FT),
        "h:diagnostics-shape.SLIVER_ASPECT" => |_| num(sh::SLIVER_ASPECT),
        "h:diagnostics-shape.T_JUNCTION_TOL_FT" => |_| num(sh::T_JUNCTION_TOL_FT),
        "h:diagnostics-shape.TRI_FACE_BYTES" => |_| num(crate::checks::memory::TRI_FACE_BYTES),
        "h:diagnostics-shape.isSliver" => |a| Ok(sh::is_sliver(number(a, 0)?, number(a, 1)?).out()),
        "h:diagnostics-shape.tJunctions" => |a| Ok(sh::t_junctions(&arg(a, 0)?).out()),
        "h:diagnostics-shape.triangleBudget" => |a| Ok(sh::triangle_budget(&arg(a, 0)?)?.out()),
        "h:operators.SEAT_HEIGHT_FT" => |_| num(op::SEAT_HEIGHT_FT),
        "h:operators.EYE_FT" => |_| Ok(view::object([("seated", op::EYE_SEATED_FT.out()), ("standing", op::EYE_STANDING_FT.out())])),
        "h:operators.OPERATOR_NOTE_IDS" => |_| Ok(words(&op::OPERATOR_NOTE_IDS)),
        "h:operators.isSeatedPosture" => |a| Ok(op::is_seated_posture(number(a, 0)?).out()),
        "h:ship-parts.checkShipParts" => |a| {
            let r = check_ship_parts(&arg(a, 0)?, &*arg::<Arc<_>>(a, 1)?, arg(a, 2)?, &PartCheckOptions::default())?;
            Ok(view::object([("problems", r.problems.out())]))
        },
    );
}
