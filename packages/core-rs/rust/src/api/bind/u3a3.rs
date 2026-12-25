// SPDX-License-Identifier: MIT
//! Unit 3A-3's bindings (see harness.rs): the walking checks, the doors, the ramps, the play notes, and every check in one call.

use super::Bindings;
use super::format::{at, field, map, wrong, Res};
use super::model::turret_of;
use crate::api::plain_out::{arg, plain, plain_names, shared, Plain};
use super::num as number;
use super::u3a1::words;
use crate::checks::diagnostics_door_motion as dm;
use crate::checks::diagnostics_pathing as pa;
use crate::checks::diagnostics_play as pl;
use crate::checks::diagnostics_ramp as ra;
use crate::checks::diagnostics_shut_door as sd;
use crate::checks::index as ix;
use crate::companion::types::DoorPreset;
use crate::format::view;
use crate::geometry::movement::PathBlock;
use crate::geometry::obstruction::obstruction_model;
use crate::geometry::paths as gp;
use crate::ops::Ops;
use crate::wire::Value;
use std::sync::Arc;

plain_names!(pa::RouteLegKind, pa::RouteFailureEnd, gp::LiftStopReason, ra::RampAirStepHow);
plain! {
    dm::DoorPlaySizes { hatch, interior }
    dm::DoorShortfallSize { width_ft, height_ft }
    dm::DoorShortfallResult { narrow, low }
    dm::DoorInfo { states, current, access, hull, switches, switches_drawn, blocking, open_voids, paths, open_paths }
    dm::DoorInfoState { state, empty }
    pa::TieOfResult { part, state }
    pa::Piece { id, nodes, segments, parts, exits }
    pa::RouteLeg { from, to, kind, part_id, length_ft, climb_ft }
    pa::RouteFailureTried { node, at, blocked_by }
    pa::RouteFailureGap { a, b, length_ft }
    pa::RouteFailureSwitchedOff { part_id, tied_to }
    pa::RouteFailureSwitchedOffTiedTo { part_id, state }
    pa::RouteExplanation { ok, points, legs, from_inside, to_inside, from_node, to_node, failure }
    PathBlock { at, part }
    gp::PathNode { id, at, segments }
    gp::PathSegment { part_id, a, b, ladder, assoc }
    gp::PathSegmentAssoc { part_id, state }
    gp::LiftStop { lift_id, stop, linked, reason }
    pl::WarpRecharge { recharge, standing }
    ra::Ramp { door, foot, middle, voids, all, core, rooms }
    ra::RampFrame { fc, dx, dy, reach, walk_length, lo, hi }
    ra::RampWalkIns { snaps, air_joins }
    ra::RampWalkInsSnap { s, q, lift }
    ra::RampWalkInsAirJoin { s, q }
    ra::RampAirStep { s, v, q, how }
    ra::RampSideStep { s, h, from, out, q, dir, holders }
    sd::ShutDoorPassage { door, void, from, to, state }
}
shared!(pa::RouteExplanation);

impl Plain for pa::RouteFailure {
    fn out(&self) -> Value {
        match self {
            pa::RouteFailure::NoPathEndInSight { end, tried, text } => view::object([("reason", view::text("no-path-end-in-sight")), ("end", end.out()), ("tried", tried.out()), ("text", text.out())]),
            pa::RouteFailure::NoHullExit { text } => view::object([("reason", view::text("no-hull-exit")), ("text", text.out())]),
            pa::RouteFailure::SeparatePieces { from_piece, to_piece, gap, switched_off, dropped_stops, text } => view::object([
                ("reason", view::text("separate-pieces")),
                ("fromPiece", from_piece.out()),
                ("toPiece", to_piece.out()),
                ("gap", gap.out()),
                ("switchedOff", switched_off.out()),
                ("droppedStops", dropped_stops.out()),
                ("text", text.out()),
            ]),
        }
    }
    fn read(_: &Value) -> Res<Self> {
        wrong("a value any function takes")
    }
}
fn network(n: &pa::PathNetworkResult) -> Value {
    view::object([
        ("state", n.state.out()),
        ("g", view::object([("nodes", n.g.nodes.out()), ("segments", n.g.segments.out())])),
        ("pieceOf", Value::I32s(n.piece_of.as_slice().into())),
        ("pieces", n.pieces.out()),
        ("main", n.main.out()),
        ("mainTransporters", n.main_transporters.out()),
    ])
}
fn num(x: f64) -> Res<Value> {
    Ok(Value::Num(x))
}
fn check_options(a: &[Value]) -> Res<ix::CheckOptions<'static>> {
    let Value::Obj(m) = at(a, 1) else { return Ok(ix::CheckOptions::default()) };
    Ok(ix::CheckOptions { compressor: None, shape_notes: Plain::read(field(m, "shapeNotes"))?, exact_compressed: Plain::read(field(m, "exactCompressed"))? })
}

pub fn register(b: &mut Bindings) {
    a_ops!(b,
        "h:diagnostics-door-motion.DOOR_MOTION_DIAGNOSTIC_IDS" => |_| Ok(words(dm::DOOR_MOTION_DIAGNOSTIC_IDS)),
        "h:diagnostics-door-motion.DOOR_PLAY_SIZES" => |_| Ok(dm::door_play_sizes().out()),
        "h:diagnostics-door-motion.doorInfo" => |a| Ok(dm::door_info(&arg(a, 0)?, arg(a, 1)?)?.out()),
        "h:diagnostics-pathing.pathNetwork" => |a| Ok(network(&pa::path_network(&arg(a, 0)?, &arg(a, 1)?)?)),
        "h:diagnostics-pathing.explainRoute" => |a| Ok(pa::explain_route(&arg(a, 0)?, &arg(a, 1)?, &arg(a, 2)?, arg::<Option<_>>(a, 3)?.as_ref())?.out()),
        "h:diagnostics-play.holdAccessNote" => |a| Ok(pl::hold_access_note(&arg(a, 0)?, &*arg::<Arc<_>>(a, 1)?)?.out()),
        "h:index.checkDesign" => |a| Ok(ix::check_design(&arg(a, 0)?, &check_options(a)?)?.out()),
        "h:index.allChecks" => |a| Ok(ix::all_checks(&arg(a, 0)?, &check_options(a)?)?.out()),
        "h:index.explainProblem" => |a| Ok(ix::explain_problem(&arg(a, 0)?).out()),
    );
}

#[cfg(feature = "harness")]
pub fn register_harness(ops: &mut Ops) {
    h_ops!(ops,
        "h:diagnostics-door-motion.DOOR_MIN_HEIGHT_FT" => |_| num(dm::DOOR_MIN_HEIGHT_FT),
        "h:diagnostics-door-motion.VOID_INSET_FT" => |_| num(dm::VOID_INSET_FT),
        "h:diagnostics-door-motion.DOOR_NARROW_SLACK_FT" => |_| num(dm::DOOR_NARROW_SLACK_FT),
        "h:diagnostics-door-motion.DOOR_NARROW_FIX" => |_| Ok(view::text(dm::DOOR_NARROW_FIX)),
        "h:diagnostics-door-motion.doorShortfall" => |a| {
            let preset = if arg::<String>(a, 1)? == "hatch" { DoorPreset::Hatch } else { DoorPreset::Interior };
            Ok(dm::door_shortfall(&arg(a, 0)?, &preset).out())
        },
        "h:diagnostics-door-motion.doorMotionDiagnostics" => |a| Ok(dm::door_motion_diagnostics(&arg(a, 0)?)?.out()),
        "h:diagnostics-pathing.PATHING_DIAGNOSTIC_IDS" => |_| Ok(words(pa::PATHING_DIAGNOSTIC_IDS)),
        "h:diagnostics-pathing.NEAR_MISS_FT" => |_| num(pa::NEAR_MISS_FT),
        "h:diagnostics-pathing.HEADROOM_VOID_FT" => |_| num(pa::HEADROOM_VOID_FT),
        "h:diagnostics-pathing.TILTED_UP_Z" => |_| num(pa::TILTED_UP_Z),
        "h:diagnostics-pathing.COVER_TRIES" => |_| Ok(pa::COVER_TRIES.out()),
        "h:diagnostics-pathing.SWITCH_REACH_FT" => |_| num(pa::SWITCH_REACH_FT),
        "h:diagnostics-pathing.segmentHitsTri" => |a| Ok(pa::segment_hits_tri(&arg(a, 0)?, &arg(a, 1)?, &arg(a, 2)?).out()),
        "h:diagnostics-pathing.tieOf" => |a| Ok(pa::tie_of(&arg(a, 0)?)?.out()),
        "h:diagnostics-pathing.roomVoidPresent" => |a| Ok(pa::room_void_present(&arg(a, 0)?, &arg(a, 1)?, &arg(a, 2)?)?.out()),
        "h:diagnostics-pathing.pastBound" => |a| Ok(pa::past_bound(&arg(a, 0)?).out()),
        "h:diagnostics-pathing.upOf" => |a| Ok(pa::up_of(&arg(a, 0)?)?.out()),
        "h:diagnostics-pathing.pathingDiagnostics" => |a| Ok(pa::pathing_diagnostics(&arg(a, 0)?)?.out()),
        "h:diagnostics-play.PLAY_DIAGNOSTIC_IDS" => |_| Ok(words(pl::play_diagnostic_ids())),
        "h:diagnostics-play.HOLD_HOLD" => |_| num(pl::HOLD_HOLD),
        "h:diagnostics-play.WARP_CYCLE_S" => |_| num(pl::WARP_CYCLE_S),
        "h:diagnostics-play.WORST_SKEW_OUTPUT" => |_| num(pl::WORST_SKEW_OUTPUT),
        "h:diagnostics-play.warpFiring" => |a| num(pl::warp_firing(number(a, 0)?, number(a, 1)?, number(a, 2)?)),
        "h:diagnostics-play.warpRecharge" => |a| Ok(pl::warp_recharge(&*arg::<Arc<_>>(a, 0)?, &arg(a, 1)?).out()),
        "h:diagnostics-play.playDiagnostics" => |a| Ok(pl::play_diagnostics(&arg(a, 0)?, &*arg::<Arc<_>>(a, 1)?, &arg(a, 2)?)?.out()),
        "h:diagnostics-play.turretViewAgainstBase" => |a| Ok(pl::turret_view_against_base(&turret_of(map(at(a, 0))?)?).out()),
        "h:diagnostics-play.turretViewTurned" => |a| Ok(pl::turret_view_turned(&arg(a, 0)?)?.out()),
        "h:diagnostics-ramp.RAMP_DIAGNOSTIC_IDS" => |_| Ok(words(ra::RAMP_DIAGNOSTIC_IDS)),
        "h:diagnostics-ramp.GROUND_TOLERANCE_FT" => |_| num(ra::GROUND_TOLERANCE_FT),
        "h:diagnostics-ramp.SIDE_STEP_FT" => |_| num(ra::SIDE_STEP_FT),
        "h:diagnostics-ramp.SIDE_MIN_STEP_FT" => |_| num(ra::SIDE_MIN_STEP_FT),
        "h:diagnostics-ramp.SIDE_HITCH_FT" => |_| num(ra::SIDE_HITCH_FT),
        // Argument 1 is the live parts, which are the design's.
        "h:diagnostics-ramp.rampDiagnostics" => |a| Ok(ra::ramp_diagnostics(&arg(a, 0)?, number(a, 2)?)?.out()),
        "h:diagnostics-ramp.rampFrame" => |a| Ok(ra::ramp_frame(&arg(a, 0)?).out()),
        "h:diagnostics-ramp.rampWalkIns" => |a| Ok(ra::ramp_walk_ins(&arg(a, 0)?, &arg(a, 2)?, number(a, 3)?)?.out()),
        "h:diagnostics-ramp.rampAirSteps" => |a| Ok(ra::ramp_air_steps(&arg(a, 0)?, &arg(a, 1)?, &arg(a, 2)?, number(a, 3)?, &arg::<Vec<_>>(a, 4)?, arg(a, 5)?)?.out()),
        "h:diagnostics-ramp.rampAir" => |a| Ok(ra::ramp_air(&arg(a, 0)?, arg(a, 1)?, number(a, 2)?, arg(a, 3)?)?.out()),
        "h:diagnostics-ramp.rampSideSteps" => |a| Ok(ra::ramp_side_steps(&arg(a, 0)?, &arg(a, 1)?, &arg(a, 2)?, number(a, 3)?, arg(a, 4)?)?.out()),
        "h:diagnostics-ramp.rampSideStepAir" => |a| Ok(ra::ramp_side_step_air(&arg(a, 0)?, arg(a, 1)?, number(a, 2)?, arg(a, 3)?)?.out()),
        "h:diagnostics-ramp.inBox" => |a| Ok(ra::in_box(&*arg::<Arc<_>>(a, 0)?, &arg(a, 1)?).out()),
        "h:diagnostics-ramp.hullAt" => |a| {
            // The model is made again from its design and state.
            let m = map(at(a, 0))?;
            let model = obstruction_model(&Plain::read(field(m, "design"))?, &Plain::read(field(m, "state"))?)?;
            Ok(ra::hull_at(&model, &arg(a, 1)?)?.out())
        },
        "h:diagnostics-shut-door.SHUT_DOOR_DIAGNOSTIC_IDS" => |_| Ok(words(sd::SHUT_DOOR_DIAGNOSTIC_IDS)),
        "h:diagnostics-shut-door.shutDoorPassages" => |a| Ok(sd::shut_door_passages(&arg(a, 0)?, arg(a, 2)?, arg::<Option<_>>(a, 3)?.as_ref())?.out()),
        "h:diagnostics-shut-door.shutDoorDiagnostics" => |a| Ok(sd::shut_door_diagnostics(&arg(a, 0)?)?.out()),
        "h:index.SERVER_ONLY_CHECKS" => |_| Ok(ix::server_only_checks().out()),
    );
}
