// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! Play notes on ramps (checks/diagnostics-ramp.ts): what the game does to a person who walks up to a hull door's ramp from the ground.
//! Three, two notes and a warning (none blocks finalize), for any hull door whose open stair, or whose Open-state barrier or room void,
//! comes down to the ground:
//! - ramp-boarding-snap: walking in along the ground, the first point inside the ship has its floor more than the game's 0.25 ft ground
//!   tolerance off the ground, and the game moves the feet to it in one step;
//! - ramp-boarding-air: a step out of one of the door's hull voids joins the ship where there is no room void, and the game lets the person
//!   stand there on nothing;
//! - ramp-side-step (a warning): on the ramp, a step off the side leaves the ramp's room voids while the person still counts as aboard, so
//!   they stand on air where they are until they step back or go on far enough to drop.
//!
//! They come from Drydock's rules for boarding ramps.
//!
//! The notes are kept twice (kept.rs): all of them until a part of a kind they read changes, and each ramp's until something near it does.

// The comparisons are the original's, NaN and all.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::checks::diagnostics_collision::{live_of, once_each, s_of, told};
use crate::checks::kept::{changed, Kept, ALWAYS, WHOLE};
use crate::checks::problem::{Problem, Severity, Weight};
use crate::companion::types::{DoorsAre, GearIs};
use crate::companion::DesignState;
use crate::format::design::Design;
use crate::format::errors::{guarded, SohError};
use crate::format::part_types::*;
use crate::format::parts::{part_type_name, Part, PartBody, PartId};
use crate::geometry::ground::{block_floor, joins_onto_air};
use crate::geometry::movement::{height_above_floor, hull_box, path_blocked, solids_at};
use crate::geometry::obstruction::{barrier_gate_open, barrier_tied_part, cut_from_hull, obstruction_model, ObstructionModel, Solid};
use crate::geometry::rasterise::{part_faces, state_faces};
use crate::geometry::rays::{face_list_extents, sight_hits};
use crate::geometry::silhouette::{is_inside_plane, is_inside_silhouette, lookup_matrices, project, IsInsidePlanePlane, Silhouette};
use crate::geometry::state::{compare_associated_door_state, flight_state, landed_state};
use crate::geometry::voids::{convex_void_holds, is_inside_faces, is_inside_void, tie_of, void_containing, VoidKind};
use crate::js::jsmath::{cos, hypot2, hypot3};
use crate::js::jsnum::{js_max, js_min, js_sign, to_fixed};
use crate::js::map::JsSet;
use crate::mesh::Mesh;
use crate::model::index::Kind;
use crate::model::state_parts::{decode_door, DOOR_CLOSED, DOOR_HULL, DOOR_HULL_LIFT, DOOR_OPEN};
use crate::planned::Makers;
use crate::rev::Rev;
use crate::vec3::{add_scaled, cross, sub, Bounds, Vec2, Vec3};
use std::collections::HashSet;
use std::f64::consts::PI;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// Every id this file emits.
pub const RAMP_DIAGNOSTIC_IDS: &[&str] = &["ramp-boarding-snap", "ramp-boarding-air", "ramp-side-step"];

/// How far above the ground a ramp's lowest point may be and still come down to it (diagnostics_play.rs REACHES_GROUND_FT's, a choice).
const REACHES_GROUND_FT: f64 = 1.5;
/// d_GroundTolerance: a fall distance under this counts as on the floor (OpenShoresMain@5972fc2 src/lib/atom/entities/base/daatom.h:94).
pub const GROUND_TOLERANCE_FT: f64 = 0.25;
/// The heights a walker's origin is tried at over its feet: the walk-path height (0.5 m), 3 ft and 4.5 ft. The game's CGHeight for a person
/// (OpenShoresMain@5972fc2 src/lib/atom/entities/actors/dacreature.cpp:2207-2231, 8468-8480) isn't settled here; the join point and the lift
/// don't change with it from about 0.8 to 9 ft on the ramps measured (ramp-snap investigation, 2026-11-28). Each is 0.01 ft over a round
/// height: a walker whose origin lies on a face's plane is found on that face by the ray port's hit-at-start rule (geometry/rays.rs, after
/// IntersectRay), a false floor that a round-numbered design meets at a round height (review M-2; measure zero in the game).
const ORIGIN_FT: [f64; 3] = [1.65, 3.01, 4.51];
/// The walk in starts this far past the furthest part tied to the door (its mouth, say), and goes in 0.1 ft steps; a way out within
/// AXIS_SNAP_DEG of an axis is taken along the axis (choices).
const WALK_FROM_FT: f64 = 3.0;
const WALK_STEP_FT: f64 = 0.1;
const AXIS_SNAP_DEG: f64 = 20.0;
/// How far round the ramp's parts the air test looks (its band of padding and a step more, a choice).
const AIR_NEAR_FT: f64 = 4.0;
/// The band over the ground the air test covers: the protocol's "from the gear feet to 4 ft over them".
const AIR_BAND_FT: f64 = 4.0;
/// The air test's band starts this far over the ground: a person's middle is no lower (the ramp-snap investigation's lowest walker origin;
/// DaCreature CGHeight, OpenShoresMain@5972fc2 src/lib/atom/entities/actors/dacreature.cpp:8468-8480, isn't settled here). A choice (review M-3).
const AIR_FLOOR_FT: f64 = 0.8;
/// How far past a void's face the air test steps: just past it, a little and a step. A sliver of the collision shape (between the face and a
/// 0.5 m pixel's edge) can be thinner than a step (choices).
const AIR_STEPS_FT: [f64; 3] = [0.01, 0.05, 0.25];
/// The walks in from the side run this far apart along the ramp (further on a ramp so long that there would be more than SIDE_WALK_LINES of
/// them), and take at most SIDE_WALK_STEPS steps for a door in all (choices; a bound on check_design's time).
const SIDE_WALK_GAP_FT: f64 = 0.5;
const SIDE_WALK_LINES: f64 = 80.0;
const SIDE_WALK_STEPS: u32 = 40000;
/// What the snap note says of flight (review, V12 in space).
const FLIGHT_SNAP_NOTE: &str = "In flight the walks in come in at the ground's plane (the gear feet) only. A flier who comes in lower is lifted, as they join, by however far \
    below the ramp's foot they were: the game moves anyone in gravity up to the floor at once, and one floor can't be at every height. \
    That is the game's way; no layout removes it.";
/// How far apart the air test samples a void's faces (a choice).
const AIR_GRID_FT: f64 = 1.0;
/// The air test stops at this many steps for a door: enough to show where (a bound on check_design's time, a choice).
const AIR_MAX: usize = 40;
/// The most face samples the air test tries for a door (a bound on check_design's time, a choice: a 110 ft ramp's are thinned to about 1 in 3).
const AIR_SAMPLES: usize = 3000;

/// How far a person moves in one step, in feet. The game moves a walker each movement tick by its speed times the time since the last tick
/// (DaAtom::TickMovement, OpenShoresMain@5972fc2 src/lib/atom/entities/base/daatom.cpp:486-506, 663-666; a tick over 500 ms moves nothing,
/// 498-499), and the client ticks about every 10 ms (d_SyncInterval, OpenShoresMain@5972fc2 src/lib/client/core/aumodel.cpp:23, 340-343). A
/// person walks at (DNA speed + 1) ft/s and runs at 2.5 times that (DpBody::MovementSpeed, OpenShoresMain@5972fc2
/// src/lib/data/biology/dpbody.cpp:10837-10853); the default DNA speed is 4 (OpenShoresMain@5972fc2 src/lib/data/biology/dhdna.cpp:905), so a
/// step is 0.05 ft walking and 0.125 ft running. The check steps 0.1 ft, between the two (and shorter where that is blocked:
/// SIDE_MIN_STEP_FT); each step is tested from the last, as the game tests a move (IsPathBlocked).
pub const SIDE_STEP_FT: f64 = 0.1;
/// The shortest step tried where a full one is blocked: an eighth of one, about what a slow walker moves in a tick (DNA speed 0 walks at
/// 1 ft/s, OpenShoresMain@5972fc2 src/lib/data/biology/dhdna.cpp:905, so 0.01 ft in 10 ms). A blocker that stops a 0.1 ft step only because the
/// step crosses its middle doesn't stop a shorter one (AuScSilhouette3d::IsPathBlocked, OpenShoresMain@5972fc2 src/lib/math/auscsilhouette.cpp:114-148).
pub const SIDE_MIN_STEP_FT: f64 = SIDE_STEP_FT / 8.0;
/// A frame hitch's step: a move is speed times the time since the last tick (OpenShoresMain@5972fc2
/// src/lib/atom/entities/base/daatom.cpp:486-506), so a frame that comes late moves a person further in one step, up to 500 ms' worth (489).
/// 1 ft is about 80 ms running at the default speed (12.5 ft/s, OpenShoresMain@5972fc2 src/lib/data/biology/dpbody.cpp:10837-10853). Where every
/// short step is blocked by a shape's 2.33 ft look-ahead, a step this long can end where the look-ahead is past the shape
/// (AuScSilhouette3d::IsPathBlocked, OpenShoresMain@5972fc2 src/lib/math/auscsilhouette.cpp:114-148), so it is tried before a side walk counts
/// as stopped (review M1). Longer hitches aren't tried (a choice).
pub const SIDE_HITCH_FT: f64 = 1.0;
/// SIDE_HITCH_FT in shortest steps.
const HITCH: i64 = 80;
/// The shortest steps in a step.
const EIGHTHS: i64 = 8;
/// The most side steps taken as one move, where the move stays deep inside one of the door's convex room voids and crosses no barrier: a
/// speed-up with the same answer (see ramp_side_steps).
const SIDE_COARSE: i64 = 256;
/// How far apart along the ramp's path the side steps are tried, and the most places on one walk along it: a ramp longer than SIDE_STATIONS x
/// SIDE_STATION_FT (20 ft) is walked in longer steps, so as many (choices; a bound on check_design's time).
const SIDE_STATION_FT: f64 = 0.25;
const SIDE_STATIONS: f64 = 80.0;
/// The most side steps (or moves) the check takes for a door, in all (a bound on check_design's time, a choice).
const SIDE_STEPS: u32 = 16000;
/// The most spots the check keeps for a door: enough to say where, and on which sides (a choice).
const SIDE_MAX: usize = 100;

/// A hull door that comes down to the ground, with what of it does.
#[derive(Clone)]
pub struct Ramp {
    pub door: Arc<Part>,
    /// The points of the open stair (or its tied barrier or room void) within REACHES_GROUND_FT of the ground.
    pub foot: Vec<Vec3>,
    /// The door's Closed mesh's middle.
    pub middle: Vec3,
    /// Hull and environment voids tied to the door.
    pub voids: Vec<Arc<Part>>,
    /// Every point of the parts tied to the door, and of its open stair.
    pub all: Vec<Vec3>,
    /// The points of the ramp itself: its open stair and the barriers and room voids tied to its Open state.
    pub core: Vec<Vec3>,
    /// The room voids tied to the door's Open state: the doorway's and the ramp's.
    pub rooms: Vec<Arc<Part>>,
}

/// Where a ramp comes down and which way it runs out, level: what the walks in and the air test start from.
#[derive(Clone)]
pub struct RampFrame {
    /// The foot's middle, level (x, y).
    pub fc: Vec2,
    /// The way out, a level unit vector (snapped to an axis within AXIS_SNAP_DEG).
    pub dx: f64,
    pub dy: f64,
    /// How far out the walks in start from the foot, and how long they are.
    pub reach: f64,
    pub walk_length: f64,
    /// The foot's extent across the way out (across = (p - fc) . (-dy, dx)).
    pub lo: f64,
    pub hi: f64,
}

impl RampFrame {
    fn along(&self, q: &Vec3) -> f64 {
        (q[0] - self.fc[0]) * self.dx + (q[1] - self.fc[1]) * self.dy
    }

    fn across(&self, q: &Vec3) -> f64 {
        (q[0] - self.fc[0]) * -self.dy + (q[1] - self.fc[1]) * self.dx
    }

    /// The point `u` along the way out and `w` across it, at height `z`.
    fn at(&self, u: f64, w: f64, z: f64) -> Vec3 {
        [self.fc[0] + self.dx * u + -self.dy * w, self.fc[1] + self.dy * u + self.dx * w, z]
    }
}

/// What the walks in along the ground find: lifts past the ground tolerance, and joins onto no floor.
#[derive(Clone)]
pub struct RampWalkIns {
    pub snaps: Vec<RampWalkInsSnap>,
    pub air_joins: Vec<RampWalkInsAirJoin>,
}

#[derive(Clone)]
pub struct RampWalkInsSnap {
    pub s: DesignState,
    pub q: Vec3,
    pub lift: f64,
}

#[derive(Clone)]
pub struct RampWalkInsAirJoin {
    pub s: DesignState,
    pub q: Vec3,
}

/// One step that joins the ship onto nothing: the state, the void it stepped out of (null from open ground), and where it lands.
#[derive(Clone)]
pub struct RampAirStep {
    pub s: DesignState,
    pub v: Option<Arc<Part>>,
    pub q: Vec3,
    /// How it was found: a step out of one of the door's hull voids, a walk in towards the foot, or a walk in from the side (a strafe).
    pub how: RampAirStepHow,
}

named! {
    /// How a step onto nothing was found.
    pub enum RampAirStepHow {
        Void = "void",
        Walk = "walk",
        Strafe = "strafe",
    }
}

/// One side step off a ramp that leaves the person hanging: aboard, in no room void.
#[derive(Clone)]
pub struct RampSideStep {
    pub s: DesignState,
    /// The person's middle over their feet (one of ORIGIN_FT).
    pub h: f64,
    /// Where they stood on the ramp's center line, in a room void tied to the door's Open state.
    pub from: Vec3,
    /// How far out from the door's middle that is, along the ramp.
    pub out: f64,
    /// Where the step ends: in the hull's collision shape and in no room void.
    pub q: Vec3,
    /// The way of the step, level: a unit vector square to the ramp's run.
    pub dir: Vec2,
    /// The solid parts whose collision shape holds `q` (why the game still counts the person as aboard).
    pub holders: Vec<PartId>,
}

// ------------------------------------------------------------------ small helpers

fn f1(x: f64) -> String {
    to_fixed(x, 1)
}

fn f2(x: f64) -> String {
    to_fixed(x, 2)
}

fn at(p: &Vec3) -> String {
    format!("({}, {}, {})", f1(p[0]), f1(p[1]), f1(p[2]))
}

/// Math.min(...xs) and Math.max(...xs).
fn least(xs: impl IntoIterator<Item = f64>) -> f64 {
    xs.into_iter().fold(f64::INFINITY, js_min)
}

fn most(xs: impl IntoIterator<Item = f64>) -> f64 {
    xs.into_iter().fold(f64::NEG_INFINITY, js_max)
}

fn shut(s: &DesignState) -> DesignState {
    DesignState { doors: DoorsAre::Closed, ..*s }
}

fn state_name(s: &DesignState) -> String {
    format!("{}{}", if s.gear == GearIs::Extended { "landed" } else { "in flight" }, if s.doors == DoorsAre::Closed { ", door shut" } else { "" })
}

/// Each text once, in the order given.
fn each_once(xs: impl Iterator<Item = String>) -> Vec<String> {
    xs.collect::<JsSet<_>>().iter().cloned().collect()
}

/// Every place of a list of `n`, each `first`-th, then the ones half way between, and so on.
fn in_passes(n: usize, first: usize) -> Vec<usize> {
    let mut tried = vec![false; n];
    let mut order = Vec::with_capacity(n);
    let mut every = first;
    while every >= 1 {
        for i in (0..n).step_by(every) {
            if !std::mem::replace(&mut tried[i], true) {
                order.push(i);
            }
        }
        every >>= 1;
    }
    order
}

/// Whether `p` is inside the hull (geometry/obstruction.rs is_inside_hull), asked only of the solids near it.
pub fn hull_at(m: &ObstructionModel, p: &Vec3) -> Result<bool, SohError> {
    Ok(solids_at(m, p)?.next().is_some() && !cut_from_hull(m, p)?)
}

/// Whether `p` is in the box of part `x`'s faces, edges included: a point outside it is outside the faces.
pub fn in_box(x: &Part, p: &Vec3) -> bool {
    part_faces(x).and_then(face_list_extents).is_some_and(|e| (0..3).all(|k| p[k] >= e.min[k] && p[k] <= e.max[k]))
}

/// The room void that holds a point.
fn room_at(d: &Arc<Design>, q: &Vec3, s: &DesignState) -> Result<Option<Arc<Part>>, SohError> {
    guarded(|| void_containing(d, q, s, Some(&[VoidKind::Room]), None), None)
}

/// The barriers of a model that stop people, in part order.
fn in_force(m: &ObstructionModel) -> Vec<Arc<Part>> {
    m.solids.iter().filter(|x| x.barrier && barrier_gate_open(&m.design, &x.part)).map(|x| x.part.clone()).collect()
}

/// The longest move of 2, 4, 8 ... SIDE_COARSE steps from place `e` (of `end`) that stays deep inside one convex void (of `only`), then halved
/// until it crosses none of `faces`; under 2 when there is none. Where a move of n steps leaves the deep inside of the void, so does any longer
/// one (it meets a line in one stretch), and where it crosses a barrier's face, so does any longer one.
fn long_move(d: &Arc<Design>, s: &DesignState, only: Option<&JsSet<u32>>, faces: &[&Arc<Mesh>], p: &Vec3, pt: &dyn Fn(i64) -> Vec3, e: i64, end: i64) -> Result<i64, SohError> {
    let (mut n, mut next) = (0, 2);
    while next <= SIDE_COARSE && e + next * EIGHTHS <= end && guarded(|| convex_void_holds(d, p, &pt(e + next * EIGHTHS), s, only), false)? {
        n = next;
        next *= 2;
    }
    while n >= 2 && faces.iter().any(|f| sight_hits(f, p, &pt(e + n * EIGHTHS))) {
        n >>= 1;
    }
    Ok(n)
}

// ------------------------------------------------------------------ the ramps

/// The hull doors that come down to the ground.
pub fn ramps_of(d: &Arc<Design>, ground: f64) -> Result<Vec<Ramp>, SohError> {
    let mut out = vec![];
    // Only voids and barriers are face lists with a tie.
    let ties: Vec<_> = live_of(d, &[ENVIRONMENT_VOID, HULL_VOID, ROOM_VOID, BARRIER]).into_iter().filter_map(|p| Some((p, tie_of(p), part_faces(p)?))).collect();
    for door in live_of(d, &[DOOR]) {
        if !matches!(door.body, PartBody::State(_)) || !guarded(|| decode_door(door).map(|b| matches!(b.access, DOOR_HULL | DOOR_HULL_LIFT)), false)? {
            continue;
        }
        let Some(closed) = guarded(|| state_faces(door, DOOR_CLOSED), None)?.filter(|m| m.shape.pos.view().iter().len() > 0) else { continue };
        let open = guarded(|| state_faces(door, DOOR_OPEN), None)?;
        let stair: Vec<Vec3> = open.iter().flat_map(|m| m.shape.pos.view().iter().copied()).collect();
        let tied: Vec<_> = ties.iter().filter(|(_, tie, _)| tie.0 == door.id).collect();
        let open_tied: Vec<_> = tied.iter().filter(|(p, tie, _)| matches!(p.ty, BARRIER | ROOM_VOID) && tie.1 == DOOR_OPEN).collect();
        let open_points = || open_tied.iter().flat_map(|(_, _, m)| m.shape.pos.view().iter().copied());
        let near = |p: &Vec3| p[2] <= ground + REACHES_GROUND_FT && p[2] >= ground - REACHES_GROUND_FT;
        let mut foot: Vec<Vec3> = stair.iter().copied().filter(near).collect();
        if foot.is_empty() {
            foot = open_points().filter(near).collect();
        }
        if foot.is_empty() {
            continue;
        }
        let corners = closed.shape.pos.view().iter();
        let middle = std::array::from_fn(|k| corners.clone().fold(0.0, |n, q| n + q[k]) / corners.len() as f64);
        out.push(Ramp {
            door: door.clone(),
            foot,
            middle,
            all: stair.iter().copied().chain(tied.iter().flat_map(|(_, _, m)| m.shape.pos.view().iter().copied())).collect(),
            core: stair.iter().copied().chain(open_points()).collect(),
            rooms: open_tied.iter().filter(|x| x.0.ty == ROOM_VOID).map(|x| x.0.clone()).collect(),
            voids: tied.iter().filter(|x| matches!(x.0.ty, HULL_VOID | ENVIRONMENT_VOID)).map(|x| x.0.clone()).collect(),
        });
    }
    Ok(out)
}

/// The frame of a ramp (see RampFrame); None when the foot lies under the door's middle.
pub fn ramp_frame(r: &Ramp) -> Option<RampFrame> {
    // The way out: from the closed door's middle towards the foot, level.
    let n = r.foot.len() as f64;
    let fc: Vec2 = std::array::from_fn(|k| r.foot.iter().fold(0.0, |a, q| a + q[k]) / n);
    let (mut dx, mut dy) = (fc[0] - r.middle[0], fc[1] - r.middle[1]);
    let len = hypot2(dx, dy);
    if !(len > 1e-6) {
        return None;
    }
    dx /= len;
    dy /= len;
    let snap = cos((AXIS_SNAP_DEG * PI) / 180.0);
    if dx.abs() >= snap {
        (dx, dy) = (js_sign(dx), 0.0);
    } else if dy.abs() >= snap {
        (dx, dy) = (0.0, js_sign(dy));
    }
    let mut fr = RampFrame { fc, dx, dy, reach: 0.0, walk_length: 0.0, lo: 0.0, hi: 0.0 };
    // From just past the furthest part tied to the door, in past the door's middle.
    fr.reach = most(r.all.iter().map(|q| fr.along(q))) + WALK_FROM_FT;
    fr.walk_length = fr.reach + len + 2.0;
    fr.lo = least(r.foot.iter().map(|q| fr.across(q)));
    fr.hi = most(r.foot.iter().map(|q| fr.across(q)));
    Some(fr)
}

// ------------------------------------------------------------------ the walks in

/// The floor a walker on the ground first joins the ship on, walking in towards the ramp along a level line at origin height h:
/// DaSc::CheckPeerJoin (OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:1755-1810) joins it at the first step from outside the
/// hull to inside it that isn't blocked; the floor is then the room's (DaAtom::CreateEnvironmentQuery, OpenShoresMain@5972fc2
/// src/lib/atom/entities/base/daatom.cpp:3298-3362), and the feet go to it in one tick (613-637). None when the walk never joins (blocked, or
/// never in the hull).
fn walk_in(d: &Arc<Design>, m: &ObstructionModel, from: Vec3, dir: Vec2, length: f64, ground: f64) -> Result<Option<(Vec3, Option<f64>)>, SohError> {
    let s = &m.state;
    let mut p = from;
    let mut t = 0.0;
    while t < length {
        let q = [p[0] + dir[0] * WALK_STEP_FT, p[1] + dir[1] * WALK_STEP_FT, p[2]];
        if hull_at(m, &q)? && !hull_at(m, &p)? {
            if path_blocked(d, &p, &q, s)? {
                return Ok(None);
            }
            let floor = match void_containing(d, &q, s, None, None)? {
                None => None,
                Some(_) => Some(q[2] - height_above_floor(d, &q, s, None)? - ground),
            };
            return Ok(Some((q, floor)));
        }
        p = q;
        t += WALK_STEP_FT;
    }
    Ok(None)
}

/// The walks in: level walks towards the foot at 20, 50 and 80 % across it and the ORIGIN_FT heights over the ground, landed and in flight. In
/// flight too they walk in at the ground's plane (the gear feet), as a flier coming in level with the ramp's foot does; a flier who comes in
/// lower is lifted by however far below it they were (see the snap note).
pub fn ramp_walk_ins(d: &Arc<Design>, fr: &RampFrame, ground: f64) -> Result<RampWalkIns, SohError> {
    let RampFrame { fc, dx, dy, reach, walk_length, lo, hi } = *fr;
    let mut out = RampWalkIns { snaps: vec![], air_joins: vec![] };
    for s in [*landed_state(), *flight_state()] {
        let m = obstruction_model(d, &s)?;
        for w in [lo + 0.2 * (hi - lo), (lo + hi) / 2.0, lo + 0.8 * (hi - lo)] {
            for h in ORIGIN_FT {
                let start = [fc[0] + dx * reach + -dy * w, fc[1] + dy * reach + dx * w, ground + h];
                match guarded(|| walk_in(d, &m, start, [-dx, -dy], walk_length, ground), None)? {
                    Some((q, None)) => out.air_joins.push(RampWalkInsAirJoin { s, q }),
                    Some((q, Some(lift))) if lift.abs() > GROUND_TOLERANCE_FT => out.snaps.push(RampWalkInsSnap { s, q, lift }),
                    _ => {}
                }
            }
        }
    }
    Ok(out)
}

// ------------------------------------------------------------------ the air test

/// The heights a person's middle is tried at in state `s`: from AIR_FLOOR_FT over the ground (in flight, the block floor if higher) to
/// AIR_BAND_FT over it.
fn band_of(d: &Arc<Design>, s: &DesignState, ground: f64) -> Result<[f64; 2], SohError> {
    let floor = if s.gear == GearIs::Extended { f64::NEG_INFINITY } else { block_floor(d, s)? };
    Ok([js_max(ground + AIR_FLOOR_FT, floor), ground + AIR_BAND_FT])
}

/// A place on a void's face, and the way out of it.
struct Sample<'r> {
    v: &'r Arc<Part>,
    /// Its state's place in the list of models.
    m: usize,
    c: Vec3,
    dir: Vec3,
}

/// A face's samples between z0 and z1: along level slices AIR_GRID_FT apart (a level face, which only a flier crosses, on a grid over it).
fn samples_of([a0, b0, c0]: [&Vec3; 3], n: &Vec3, [z0, z1]: [f64; 2], out: &mut Vec<Vec3>) {
    out.clear();
    let (e1, e2) = (sub(b0, a0), sub(c0, a0));
    if n[2].abs() > 0.9 {
        let k = js_max(1.0, (js_max(hypot3(e1[0], e1[1], e1[2]), hypot3(e2[0], e2[1], e2[2])) / AIR_GRID_FT).ceil());
        let mut i = 0.0;
        while i <= k {
            let mut j = 0.0;
            while i + j <= k {
                out.push(std::array::from_fn(|x| a0[x] + e1[x] * (i / k) + e2[x] * (j / k)));
                j += 1.0;
            }
            i += 1.0;
        }
        return;
    }
    let tri = [a0, b0, c0];
    let (low, high) = (least(tri.map(|p| p[2])), most(tri.map(|p| p[2])));
    let mut z = js_max(z0, low);
    while z <= js_min(z1, high) + 1e-9 {
        let (mut first, mut last) = (None, None);
        let mut cuts = 0;
        for e in 0..3 {
            let (pa, pb) = (tri[e], tri[(e + 1) % 3]);
            if (pa[2] - z) * (pb[2] - z) > 0.0 || pa[2] == pb[2] {
                continue;
            }
            let f = (z - pa[2]) / (pb[2] - pa[2]);
            let cut = [pa[0] + (pb[0] - pa[0]) * f, pa[1] + (pb[1] - pa[1]) * f];
            first = first.or(Some(cut));
            last = Some(cut);
            cuts += 1;
        }
        if let (true, Some(c1), Some(c2)) = (cuts >= 2, first, last) {
            let m = js_max(1.0, (hypot2(c2[0] - c1[0], c2[1] - c1[1]) / AIR_GRID_FT).ceil());
            let mut i = 0.0;
            while i <= m {
                out.push([c1[0] + ((c2[0] - c1[0]) * i) / m, c1[1] + ((c2[1] - c1[1]) * i) / m, z]);
                i += 1.0;
            }
        }
        z += AIR_GRID_FT;
    }
}

/// Where the air test steps out of the door's hull voids: only a step across a void's surface can leave it, so each face is sampled,
/// AIR_GRID_FT apart, with the way square to it.
fn void_samples<'r>(r: &'r Ramp, bands: &[[f64; 2]; 4]) -> Vec<Sample<'r>> {
    let mut out = vec![];
    let mut samples = vec![];
    let core = |k: usize| (least(r.core.iter().map(|q| q[k])), most(r.core.iter().map(|q| q[k])));
    let core = [core(0), core(1), core(2)];
    for v in &r.voids {
        let tie = tie_of(v).1;
        let states: &[usize] = if compare_associated_door_state(tie, DOOR_OPEN) {
            &[0, 1]
        } else if compare_associated_door_state(tie, DOOR_CLOSED) {
            &[2, 3]
        } else {
            &[]
        };
        let Some(mesh) = part_faces(v) else { continue };
        let pos = mesh.shape.pos.view();
        if pos.iter().len() == 0 {
            continue;
        }
        // The void's box, cut down to the ramp's own parts (its stair, barriers and room voids) and AIR_NEAR_FT round them.
        let lo: Vec3 = std::array::from_fn(|k| js_max(least(pos.iter().map(|q| q[k])), core[k].0 - AIR_NEAR_FT));
        let hi: Vec3 = std::array::from_fn(|k| js_min(most(pos.iter().map(|q| q[k])), core[k].1 + AIR_NEAR_FT));
        for &m in states {
            let flying = m % 2 == 1;
            let (z0, z1) = (js_max(lo[2], bands[m][0]), js_min(hi[2], bands[m][1]));
            if !(z1 >= z0) {
                continue;
            }
            for t in pos.tris() {
                let [a, b, c] = t;
                let n = cross(&sub(b, a), &sub(c, a));
                let nl = hypot3(n[0], n[1], n[2]);
                if !(nl > 1e-9) {
                    continue;
                }
                let n = n.map(|x| x / nl);
                if most(t.map(|p| p[2])) < z0 || least(t.map(|p| p[2])) > z1 {
                    continue;
                }
                // On the ground a person steps level: square to the face across the level.
                let h = hypot2(n[0], n[1]);
                if !flying && !(h > 0.1) {
                    continue; // a level face: nobody on the ground steps up or down through it
                }
                let dir = if flying { n } else { [n[0] / h, n[1] / h, 0.0] };
                samples_of(t, &n, [z0, z1], &mut samples);
                let inside = |c: &&Vec3| !(c[2] < z0 || c[2] > z1 || (0..2).any(|k| c[k] < lo[k] || c[k] > hi[k]));
                out.extend(samples.iter().filter(inside).map(|c| Sample { v, m, c: *c, dir }));
            }
        }
    }
    out
}

/// The step out of a void's face at a sample that joins the ship onto nothing, if one does.
fn air_step(d: &Arc<Design>, x: &Sample<'_>, m: &ObstructionModel, barriers: &[Arc<Part>]) -> Result<Option<Vec3>, SohError> {
    let s = &m.state;
    let off = |by: f64| add_scaled(&x.c, &x.dir, by);
    // Most of a void's face has open space or a room on its far side: nothing there to join onto air. (Tested just past the face and a step
    // past it, either side.)
    let mut any = false;
    for by in [0.01, -0.01, 0.25, -0.25] {
        any = any || hull_at(m, &off(by))?;
    }
    if !any {
        return Ok(None);
    }
    // The side of the face the void is on.
    let sgn = if is_inside_void(d, x.v, &off(-0.1), s)? {
        1.0
    } else if is_inside_void(d, x.v, &off(0.1), s)? {
        -1.0
    } else {
        return Ok(None);
    };
    let p = off(-0.1 * sgn);
    if hull_at(m, &p)? {
        return Ok(None);
    }
    // Nobody stands inside the body of a barrier that stops people (one tied to a door doesn't): they would have crossed one of its faces to get there, which the barrier blocks
    // (AuScBarrier::IsPathBlocked, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:25413-25425). A void that reaches
    // into one has faces there that no one steps out of.
    if barriers.iter().any(|b| in_box(b, &p) && part_faces(b).is_some_and(|f| is_inside_faces(f, &p))) {
        return Ok(None);
    }
    // 0.05 and 0.25 ft past the face first; 0.01 ft only where neither lands in the hull (a sliver thinner than 0.05 ft).
    let joins = |by: f64| guarded(|| joins_onto_air(d, s, &p, &off(by * sgn)), false);
    let [thin, little, step] = AIR_STEPS_FT;
    let by = if joins(little)? {
        little
    } else if joins(step)? {
        step
    } else if !hull_at(m, &off(little * sgn))? && !hull_at(m, &off(step * sgn))? && joins(thin)? {
        thin
    } else {
        return Ok(None);
    };
    Ok(Some(off(by * sgn)))
}

/// The air test (ramp-boarding-air), for the note and for add_boarding_ramp, which checks its own ramp with it:
/// 1. steps out of each hull void tied to the door, in the state it is tied to, sampled along its faces AIR_GRID_FT apart between AIR_FLOOR_FT
///    over the ground (in flight, the block floor if higher) and AIR_BAND_FT over it, each square to the face, to AIR_STEPS_FT past it (level
///    on the ground, along the face's normal in flight);
/// 2. the walks in (`air_joins`) that join into no room void;
/// 3. walks in from the side (ramp_side_walks): level walks square to the ramp towards its center line, from outside its parts, along it from
///    inside the door to past its outer end, landed and in flight, door open and shut, stopping at the first step into the hull: a person who
///    walks up to the ramp's side, or along the hull past it, and joins the ship where its collision shape starts (DaSc::CheckPeerJoin,
///    OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:1755-1810) onto no room void.
///
/// At most `max` steps (AIR_MAX when left out), and at most AIR_SAMPLES face samples and SIDE_WALK_STEPS steps of the walks from the side
/// (spread evenly).
pub fn ramp_air_steps(d: &Arc<Design>, r: &Ramp, fr: &RampFrame, ground: f64, air_joins: &[RampWalkInsAirJoin], max: Option<f64>) -> Result<Vec<RampAirStep>, SohError> {
    let max = max.map_or(AIR_MAX, |m| m as usize);
    let mut out: Vec<RampAirStep> = air_joins.iter().take(max).map(|x| RampAirStep { s: x.s, v: None, q: x.q, how: RampAirStepHow::Walk }).collect();
    let room = max - out.len();
    let states = [*landed_state(), *flight_state(), shut(landed_state()), shut(flight_state())];
    let [a, b, c, e] = states.map(|s| band_of(d, &s, ground));
    let bands = [a?, b?, c?, e?];
    let [a, b, c, e] = states.map(|s| obstruction_model(d, &s));
    let models = [a?, b?, c?, e?];
    let mut air = vec![];
    // At most AIR_SAMPLES of them, spread evenly over the lot (a long ramp is sampled sparser).
    let samples = void_samples(r, &bands);
    let barriers = if samples.is_empty() { Default::default() } else { [in_force(&models[0]), in_force(&models[1]), in_force(&models[2]), in_force(&models[3])] };
    let stride = samples.len().div_ceil(AIR_SAMPLES).max(1);
    for x in samples.iter().skip(stride / 2).step_by(stride) {
        if air.len() >= room {
            break;
        }
        if let Some(q) = air_step(d, x, &models[x.m], &barriers[x.m])? {
            air.push(RampAirStep { s: states[x.m], v: Some(x.v.clone()), q, how: RampAirStepHow::Void });
        }
    }
    // The three kinds share `max`, the walks from the side keeping at least a quarter of it when they find any, so a list cut short still shows
    // each kind.
    let side = if room > 0 { ramp_side_walks(d, r, fr, ground, &models, &bands, room)? } else { vec![] };
    let keep_side = side.len().min(max.div_ceil(4).max(room - air.len()));
    air.truncate(room.saturating_sub(keep_side));
    out.append(&mut air);
    out.extend(side.into_iter().take(keep_side));
    Ok(out)
}

/// One walk in from the side: its places, in eighths of a step, and what is near it.
struct SideWalk<'m> {
    m: &'m ObstructionModel,
    /// The solids whose collision shape's box the walk crosses.
    solids: Vec<&'m Solid>,
    /// The faces of the barriers in force it may cross.
    faces: Vec<&'m Arc<Mesh>>,
    end: i64,
    /// Whether it starts on the ramp's center line.
    from_middle: bool,
}

impl SideWalk<'_> {
    fn in_shape(&self, q: &Vec3) -> bool {
        self.solids.iter().any(|x| is_inside_silhouette(&x.silhouette, q))
    }

    /// Whether a point that a solid's shape holds is in the hull.
    fn aboard(&self, q: &Vec3, fallback: bool) -> Result<bool, SohError> {
        guarded(|| cut_from_hull(self.m, q).map(|cut| !cut), fallback)
    }

    /// How far the walk goes straight on, to just short of the first collision shape's box on the way: nothing before it is in any shape.
    fn start(&self, a: &Vec3, b: &Vec3) -> i64 {
        let end = self.end as f64;
        let mut first = end;
        for x in &self.solids {
            let Bounds { min, max } = x.silhouette.extents();
            let (mut t0, mut t1) = (0.0, 1.0);
            for k in 0..3 {
                if !(t0 <= t1) {
                    break;
                }
                let dk = b[k] - a[k];
                if dk.abs() < 1e-12 {
                    if a[k] <= min[k] || a[k] >= max[k] {
                        t1 = -1.0;
                    }
                    continue;
                }
                let (ta, tb) = ((min[k] - a[k]) / dk, (max[k] - a[k]) / dk);
                t0 = js_max(t0, js_min(ta, tb));
                t1 = js_min(t1, js_max(ta, tb));
            }
            if t0 <= t1 {
                first = js_min(first, t0 * end);
            }
        }
        ((first / EIGHTHS as f64).floor() as i64 * EIGHTHS - EIGHTHS).max(0)
    }

    /// Where the walk joins the ship onto nothing; None where it ends otherwise.
    fn join(&self, d: &Arc<Design>, pt: &dyn Fn(i64) -> Vec3, taken: &mut u32) -> Result<Option<Vec3>, SohError> {
        let (s, end) = (&self.m.state, self.end);
        let mut e = self.start(&pt(0), &pt(end));
        let mut p = pt(e);
        let mut p_in = self.in_shape(&p);
        let mut in_void = false;
        let mut aboard = p_in && self.aboard(&p, true)?;
        if aboard && self.from_middle {
            return Ok(None); // on the ramp itself: a step off its side is ramp-side-step's
        }
        while e < end && *taken < SIDE_WALK_STEPS {
            *taken += 1;
            // In a void, a stretch of up to SIDE_COARSE steps deep inside one convex void and across no barrier's face is one move, as on the
            // ramp (ramp_side_steps): nothing on it is blocked, and any step into the hull on it lands in that void (a hull void: none does; a
            // room void: onto a floor).
            if in_void {
                let n = long_move(d, s, None, &self.faces, &p, pt, e, end)?;
                if n >= 2 {
                    e += n * EIGHTHS;
                    p = pt(e);
                    p_in = self.in_shape(&p);
                    aboard = p_in && self.aboard(&p, false)?;
                    continue;
                }
            }
            // A step neither end of which is in any collision shape can't be blocked; nor can one that ends in an active void (where the game
            // tests no solid but barriers, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:5049-5082) and crosses no barrier's face.
            let e1 = end.min(e + EIGHTHS);
            let q0 = pt(e1);
            let q_in = self.in_shape(&q0);
            in_void = q_in && guarded(|| void_containing(d, &q0, s, None, None), None)?.is_some();
            let mut to = ((!p_in && !q_in) || (in_void && !self.faces.iter().any(|f| sight_hits(f, &p, &q0)))).then_some((e1, q0, q_in));
            let mut len = EIGHTHS;
            while to.is_none() && len >= 1 {
                let e2 = end.min(e + len);
                let t = pt(e2);
                if guarded(|| path_blocked(d, &p, &t, s), true)? {
                    *taken += 1;
                } else {
                    to = Some((e2, t, self.in_shape(&t)));
                }
                len /= 2;
            }
            let Some((e2, q, qs)) = to else { break };
            let q_aboard = qs && self.aboard(&q, false)?;
            if q_aboard && !aboard && room_at(d, &q, s)?.is_none() {
                return Ok(Some(q));
            }
            (e, p, p_in, aboard) = (e2, q, qs, q_aboard);
        }
        Ok(None)
    }
}

/// The walks in from the side (the air test's third part): a person on the ground, or a flier level with it, walks square to the ramp, from
/// AIR_NEAR_FT outside its own parts on one side all the way across to as far outside on the other, and from its center line out to each side
/// where the center line is out of the ship (the foot, in the mouth), every SIDE_WALK_GAP_FT along it from AIR_NEAR_FT inward of the door to as
/// far past its outer end, at the ORIGIN_FT heights in the air test's band, landed and in flight, door open and shut (shut only when a hull void
/// is tied to the Closed state). It steps WALK_STEP_FT at a time, each step tested as the game tests a move, and where a step is blocked,
/// shorter, down to an eighth of one, as a slower walker creeps up to whatever stops it (ramp_side_steps does the same off the ramp). A step from
/// out of the hull into it joins the ship (DaSc::CheckPeerJoin, OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:1755-1810), and when
/// it lands in no room void the person stands on nothing (geometry/ground.rs joins_onto_air): the walk ends there. It ends too where every length
/// is blocked. Whatever makes the collision shape beside the ramp (the ramp's floor or a rail, the door, the hull's folded-in room voids) counts:
/// a barrier blocks only a move that crosses one of its faces (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:25413-25425), so its
/// padding is open to a walker from any side. A step with neither end inside any solid's collision shape is taken without the move test: nothing
/// can block it (a shape is at least 4 ft across with its padding, so a step that short can't cross its middle unseen). At most `max` steps, and
/// SIDE_WALK_STEPS steps for the door, the lines taken in spread-out passes.
fn ramp_side_walks(d: &Arc<Design>, r: &Ramp, fr: &RampFrame, ground: f64, models: &[ObstructionModel; 4], bands: &[[f64; 2]; 4], max: usize) -> Result<Vec<RampAirStep>, SohError> {
    let (ux, uy) = (-fr.dy, fr.dx); // across
    let along = || r.core.iter().map(|q| fr.along(q));
    let a0 = js_min(fr.along(&r.middle), least(along())) - AIR_NEAR_FT;
    let a1 = most(along()) + AIR_NEAR_FT;
    let (wl, wh) = (least(r.core.iter().map(|q| fr.across(q))), most(r.core.iter().map(|q| fr.across(q))));
    let wc = (wl + wh) / 2.0;
    let shut_too = r.voids.iter().any(|v| compare_associated_door_state(tie_of(v).1, DOOR_CLOSED));
    let models = if shut_too { &models[..] } else { &models[..2] };
    let mut barriers = vec![];
    for m in models {
        barriers.push(in_force(m).iter().map(|p| p.rev).collect::<HashSet<_>>());
    }
    // A walk straight along x (or y) has the same YZ (or XZ) view all the way: a shape that doesn't hold it there never does.
    let flat = if ux.abs() == 1.0 {
        Some(IsInsidePlanePlane::Yz)
    } else if uy.abs() == 1.0 {
        Some(IsInsidePlanePlane::Xz)
    } else {
        None
    };
    let gap = js_max(SIDE_WALK_GAP_FT, (a1 - a0) / SIDE_WALK_LINES);
    let lines = ((a1 - a0) / gap).floor() as usize + 1;
    let unit = WALK_STEP_FT / EIGHTHS as f64; // positions in eighths of a step
    let wide = wh - wl + 2.0 * AIR_NEAR_FT;
    let half = (wh - wl) / 2.0 + AIR_NEAR_FT;
    // In from each side, all the way across; and out from the middle to each side, where the middle is out of the ship (a person on the ramp's
    // foot, in the mouth, who strafes off it).
    let walks = [(wh + AIR_NEAR_FT, -1, wide), (wl - AIR_NEAR_FT, 1, wide), (wc, 1, half), (wc, -1, half)];
    let mut out = vec![];
    let mut taken = 0;
    for i in in_passes(lines, 16) {
        let u = a0 + i as f64 * gap;
        for ((m, band), force) in models.iter().zip(bands).zip(&barriers) {
            for z in ORIGIN_FT.map(|h| ground + h) {
                if z < band[0] || z > band[1] {
                    continue;
                }
                for (w0, way, length) in walks {
                    if out.len() >= max || taken >= SIDE_WALK_STEPS {
                        return Ok(out);
                    }
                    let pt = |e: i64| fr.at(u, w0 + (way * e) as f64 * unit, z);
                    let end = (length / unit).floor() as i64;
                    let (a, b) = (pt(0), pt(end));
                    let lo: Vec3 = std::array::from_fn(|k| js_min(a[k], b[k]) - 1e-6);
                    let hi: Vec3 = std::array::from_fn(|k| js_max(a[k], b[k]) + 1e-6);
                    let crossed = |x: &&Solid| {
                        let t = x.silhouette.extents();
                        (0..3).all(|k| t.max[k] > lo[k] && t.min[k] < hi[k]) && flat.is_none_or(|plane| is_inside_plane(&x.silhouette, &a, plane))
                    };
                    let solids: Vec<&Solid> = m.solids.iter().filter(crossed).collect();
                    if solids.is_empty() {
                        continue;
                    }
                    let faces = solids.iter().filter(|x| x.barrier && force.contains(&x.part.rev)).filter_map(|x| part_faces(&x.part)).collect();
                    let walk = SideWalk { m, solids, faces, end, from_middle: w0 == wc };
                    if let Some(q) = walk.join(d, &pt, &mut taken)? {
                        out.push(RampAirStep { s: m.state, v: None, q, how: RampAirStepHow::Strafe });
                    }
                }
            }
        }
    }
    Ok(out)
}

/// The ramp of door `door`, with its frame.
fn ramp_of(d: &Arc<Design>, door: PartId, ground: f64) -> Result<Option<(Ramp, RampFrame)>, SohError> {
    let r = ramps_of(d, ground)?.into_iter().find(|r| r.door.id == door);
    Ok(r.and_then(|r| ramp_frame(&r).map(|fr| (r, fr))))
}

/// The air test on the ramp of hull door `door` of `d` (see ramp_air_steps), with `ground` where the landed ship stands: what add_boarding_ramp
/// checks its ramp with, so its word and the note's are one. Empty when the door isn't a hull door that comes down to the ground. (`max` is
/// AIR_MAX when left out.)
pub fn ramp_air(d: &Arc<Design>, door: PartId, ground: f64, max: Option<f64>) -> Result<Vec<RampAirStep>, SohError> {
    let Some((r, fr)) = ramp_of(d, door, ground)? else { return Ok(vec![]) };
    ramp_air_steps(d, &r, &fr, ground, &ramp_walk_ins(d, &fr, ground)?.air_joins, max)
}

// ------------------------------------------------------------------ side steps off the ramp

/// A place on the ramp's path: the height of the person's middle over their feet, how far out it is, and where.
struct Station {
    /// Its state's place in the list of models.
    m: usize,
    h: f64,
    u: f64,
    p: Vec3,
}

/// The walks down and up the ramp's center line, and the places on them in one of the door's Open-state room voids.
struct PathWalk<'a> {
    d: &'a Arc<Design>,
    fr: &'a RampFrame,
    /// Where the door's middle lies across the ramp.
    wc: f64,
    ramp: &'a JsSet<u32>,
    stations: Vec<Station>,
    seen: HashSet<(usize, u64, String, String)>,
}

impl PathWalk<'_> {
    /// One step of the walk from p to the center line at u: the new place (feet on the floor found there), or None where the walk ends.
    fn step(&mut self, (i, m): (usize, &ObstructionModel), p: &Vec3, u: f64, feet: f64, h: f64, outside: bool) -> Result<Option<(Vec3, f64)>, SohError> {
        let (d, s) = (self.d, &m.state);
        let q = self.fr.at(u, self.wc, feet + h);
        if guarded(|| path_blocked(d, p, &q, s), true)? {
            return Ok(None);
        }
        if !guarded(|| hull_at(m, &q), false)? {
            return Ok(outside.then_some((q, feet)));
        }
        // On nothing on the center line itself: the air note's business.
        let Some(v) = room_at(d, &q, s)? else { return Ok(None) };
        let hf = guarded(|| height_above_floor(d, &q, s, None), 0.0)?;
        let f = if hf > 0.0 { q[2] - hf } else { feet };
        let there = self.fr.at(u, self.wc, f + h);
        if self.ramp.has(&u32::from(v.id.0)) && self.seen.insert((i, h.to_bits(), to_fixed(u, 3), to_fixed(there[2], 2))) {
            self.stations.push(Station { m: i, h, u, p: there });
        }
        Ok(Some((there, f)))
    }
}

/// The side-step test (ramp-side-step), for the note and for add_boarding_ramp, which checks its own ramp with it.
/// 1. The ramp's path: a person walks down the ramp's center line from the door's middle to the end of the room voids tied to the door's Open
///    state, and up it from the ground past the ramp's furthest part, SIDE_STATION_FT at a time (longer on a ramp over 20 ft: SIDE_STATIONS), at
///    the ORIGIN_FT heights over their feet, landed and in flight. Each step is tested as the game tests a move (AuScParts::IsPathBlocked,
///    OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:4958 on; geometry/movement.rs path_blocked), and the feet go to the floor the game
///    finds (AuScDesign::HeightAboveFloor, OpenShoresMain@5972fc2 src/lib/data/designs/auscdesign.cpp:2929-2974, through DaSc::FloorHt,
///    OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:5069-5105; lifted at once, OpenShoresMain@5972fc2
///    src/lib/atom/entities/base/daatom.cpp:623-647). The walk stops where it is blocked, where it leaves the ship (walking down), or where it
///    reaches no room void.
/// 2. At each place on the path that is in one of the door's Open-state room voids, the person steps sideways, square to the ramp's run, both
///    ways, SIDE_STEP_FT at a time (shorter where that is blocked) and level, each tested from the last. A side walk ends well when it is
///    blocked, when the person leaves the ship (DaSc::CheckChildExit, OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:1725-1753:
///    out of the hull, out of the ship), or when they step into another room void. It ends badly when the step lands in the hull
///    (AuScParts::IsInsideHull, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:5125-5143: some solid's collision shape, an open door's
///    among them, and no active hull void) and in no room void: the person stays aboard, FloorHt finds no void and so no floor, and the fall
///    distance keeps its default of 0 (OpenShoresMain@5972fc2 src/lib/atom/core/auqueryenvironment.h:170), so they hang there (probable game bug;
///    "On nothing").
///
/// At most `max` spots (SIDE_MAX when left out), and at most SIDE_STEPS side steps (or moves) for the door, the places taken spread along the ramp.
pub fn ramp_side_steps(d: &Arc<Design>, r: &Ramp, fr: &RampFrame, ground: f64, max: Option<f64>) -> Result<Vec<RampSideStep>, SohError> {
    if r.rooms.is_empty() {
        return Ok(vec![]);
    }
    let max = max.map_or(SIDE_MAX, |m| m as usize);
    let ramp: JsSet<u32> = r.rooms.iter().map(|p| u32::from(p.id.0)).collect();
    let (u0, wc) = (fr.along(&r.middle), fr.across(&r.middle));
    let u1 = most(r.rooms.iter().filter_map(|p| part_faces(p)).flat_map(|m| m.shape.pos.view().iter()).map(|q| fr.along(q)));
    let u_far = js_max(u1, most(r.all.iter().map(|q| fr.along(q)))) + WALK_FROM_FT;
    let reach = most(r.core.iter().map(|q| (fr.across(q) - wc).abs())) + AIR_NEAR_FT;
    let gap = js_max(SIDE_STATION_FT, (u1 - u0) / SIDE_STATIONS);
    let models = [obstruction_model(d, landed_state())?, obstruction_model(d, flight_state())?];

    // 1. The places on the ramp's path, walking down it and up it.
    let mut path = PathWalk { d, fr, wc, ramp: &ramp, stations: vec![], seen: HashSet::new() };
    for (i, m) in models.iter().enumerate() {
        let s = &m.state;
        let top = guarded(|| height_above_floor(d, &r.middle, s, None), 0.0)?;
        let from_door = top > 0.0 && room_at(d, &r.middle, s)?.is_some();
        for h in ORIGIN_FT {
            // Down, from the door's middle (where the doorway's room void has a floor under it).
            if from_door {
                let mut feet = r.middle[2] - top;
                let mut p = fr.at(u0, wc, feet + h);
                let mut u = u0 + gap;
                while u <= u1 + 1e-9 {
                    let Some(n) = path.step((i, m), &p, u, feet, h, false)? else { break };
                    (p, feet) = n;
                    u += gap;
                }
            }
            // Up, from the ground past the ramp's furthest part, on the same stations.
            let mut feet = ground;
            let mut u = u0 + ((u_far - u0) / gap).ceil() * gap;
            let mut p = fr.at(u, wc, feet + h);
            u -= gap;
            while u >= u0 - 1e-9 {
                let Some(n) = path.step((i, m), &p, u, feet, h, true)? else { break };
                (p, feet) = n;
                u -= gap;
            }
        }
    }

    // 2. The side steps, from each place, both ways. A stretch of up to SIDE_COARSE steps that lies deep inside one of the door's convex room
    // voids (convex_void_holds) and crosses no face of a barrier in force is taken as one move, with the same answer as its steps: every point of
    // it is in that void, where the game tests no solid but barriers (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:5049-5082), and a
    // barrier blocks only a move that crosses one of its faces (25413-25425), which no step of it does. Elsewhere the person steps SIDE_STEP_FT at
    // a time. The places are taken in passes, every 32nd, then the ones half way between, and so on, so where the walks stop at SIDE_STEPS or
    // `max` spots, the places tried are spread evenly along the ramp.
    let stations = path.stations;
    let barriers = [in_force(&models[0]), in_force(&models[1])];
    let end = (reach / SIDE_MIN_STEP_FT).ceil() as i64;
    let mut out = vec![];
    let mut taken = 0;
    for i in in_passes(stations.len(), 32) {
        if out.len() >= max || taken >= SIDE_STEPS {
            break;
        }
        let Station { m, h, u, p: from } = stations[i];
        let (m, barriers) = (&models[m], &barriers[m]);
        let (lo, hi) = (fr.at(u, wc - reach, from[2]), fr.at(u, wc + reach, from[2]));
        // The barriers in force whose faces come near this place's side walks (a move can cross only those).
        let near = |f: &&Arc<Mesh>| {
            face_list_extents(f).is_some_and(|x| {
                !(x.max[2] < from[2] - 1e-6 || x.min[2] > from[2] + 1e-6)
                    && (0..2).all(|k| x.max[k] >= js_min(lo[k], hi[k]) - 1e-6 && x.min[k] <= js_max(lo[k], hi[k]) + 1e-6)
            })
        };
        let faces: Vec<&Arc<Mesh>> = barriers.iter().filter_map(|b| part_faces(b)).filter(near).collect();
        for side in [1, -1] {
            // Where the person is, in eighths of a step out from the center line (whole numbers, so a long move and the steps it stands for land
            // on the same points).
            let pt = |e: i64| fr.at(u, wc + (side * e) as f64 * SIDE_MIN_STEP_FT, from[2]);
            if let Some(q) = side_step(d, m, &ramp, &faces, from, &pt, end, &mut taken)? {
                let holders = solids_at(m, &q)?.map(|x| x.part.id).collect();
                let way = f64::from(side as i32);
                out.push(RampSideStep { s: m.state, h, from, out: u - u0, q, dir: [-fr.dy * way + 0.0, fr.dx * way + 0.0], holders });
            }
            if out.len() >= max {
                break;
            }
        }
    }
    Ok(out)
}

/// One walk sideways off the ramp: where it leaves the person hanging, or None where it ends well.
fn side_step(d: &Arc<Design>, m: &ObstructionModel, ramp: &JsSet<u32>, faces: &[&Arc<Mesh>], from: Vec3, pt: &dyn Fn(i64) -> Vec3, end: i64, taken: &mut u32) -> Result<Option<Vec3>, SohError> {
    let s = &m.state;
    let (mut p, mut e) = (from, 0);
    while e < end && *taken < SIDE_STEPS {
        *taken += 1;
        let n = long_move(d, s, Some(ramp), faces, &p, pt, e, end)?;
        let mut to = (n >= 2).then(|| e + n * EIGHTHS);
        // Else one step; where it is blocked, a shorter one, down to SIDE_MIN_STEP_FT: a slower walker creeps on up to whatever stops it. Blocked
        // at every length, a frame hitch's step (SIDE_HITCH_FT), which the 2.33 ft look-ahead can let past a shape that stops the short ones;
        // blocked at that too, the person is stopped there. Where the move or step ends is then judged the same way.
        let mut len = EIGHTHS;
        while to.is_none() && len >= 1 {
            if guarded(|| path_blocked(d, &p, &pt(e + len), s), true)? {
                *taken += 1;
            } else {
                to = Some(e + len);
            }
            len /= 2;
        }
        if to.is_none() && !guarded(|| path_blocked(d, &p, &pt(e + HITCH), s), true)? {
            to = Some(e + HITCH);
        }
        let Some(next) = to else { return Ok(None) };
        e = next;
        let q = pt(e);
        if !guarded(|| hull_at(m, &q), false)? {
            return Ok(None);
        }
        match room_at(d, &q, s)? {
            None => return Ok(Some(q)),
            Some(v) if !ramp.has(&u32::from(v.id.0)) => return Ok(None), // into the ship's own rooms
            Some(_) => p = q,
        }
    }
    Ok(None)
}

/// The side-step test on the ramp of hull door `door` of `d` (see ramp_side_steps), with `ground` where the landed ship stands: what
/// add_boarding_ramp checks its ramp with, so its word and the note's are one. Empty when the door isn't a hull door that comes down to the
/// ground. (`max` is SIDE_MAX when left out.)
pub fn ramp_side_step_air(d: &Arc<Design>, door: PartId, ground: f64, max: Option<f64>) -> Result<Vec<RampSideStep>, SohError> {
    let Some((r, fr)) = ramp_of(d, door, ground)? else { return Ok(vec![]) };
    ramp_side_steps(d, &r, &fr, ground, max)
}

// ------------------------------------------------------------------ the notes

/// The kinds the notes don't read: they read solids, voids, what folds into a hull's collision images, lifts and build zones.
const NOT_READ: [Kind; 7] = [Kind::Mesh, Kind::Path, Kind::Station, Kind::Crew, Kind::Turret, Kind::Light, Kind::Other];

/// The ramp play notes for one design: see the file header. `ground` is where the landed ship stands (landed_ground).
pub fn ramp_diagnostics(d: &Arc<Design>, ground: f64) -> Result<Vec<Problem>, SohError> {
    static KEPT: Kept<Arc<[Problem]>, (Rev, u64)> = Kept::new(4);
    /// Each ramp door's last notes, with what they were made for (ramp_key).
    static BY_RAMP: Kept<(Arc<[u64]>, Arc<[Problem]>)> = Kept::new(256);
    let notes = KEPT.get_or((WHOLE, ground.to_bits()), changed(d, &NOT_READ), || {
        let mut out = vec![];
        for r in ramps_of(d, ground)? {
            let key: Arc<[u64]> = ramp_key(d, &r, ground)?.into();
            let notes = match BY_RAMP.get(r.door.rev, ALWAYS).filter(|x| x.0 == key) {
                Some((_, notes)) => notes,
                None => {
                    let notes: Arc<[Problem]> = ramp_notes(d, &r, ground)?.into();
                    BY_RAMP.put(r.door.rev, ALWAYS, (key, notes.clone()));
                    notes
                }
            };
            out.extend(notes.iter().cloned());
        }
        Ok(out.into())
    })?;
    Ok(notes.to_vec())
}

/// A level way, as a player names it: +x is starboard, +y forward.
fn side_name(v: &Vec2) -> &'static str {
    if v[0].abs() >= v[1].abs() {
        if v[0] > 0.0 { "starboard (+x)" } else { "port (-x)" }
    } else if v[1] > 0.0 {
        "forward (+y)"
    } else {
        "aft (-y)"
    }
}

/// The ramp notes of one ramp (see the file header).
fn ramp_notes(d: &Arc<Design>, r: &Ramp, ground: f64) -> Result<Vec<Problem>, SohError> {
    let mut out = vec![];
    let id = r.door.id;
    let Some(fr) = ramp_frame(r) else { return Ok(out) };
    let walks = ramp_walk_ins(d, &fr, ground)?;
    out.extend(snap_note(r, &walks.snaps));
    // Air: steps out of the door's hull voids, in the state each is tied to, joins from the walk in, and walks in from the side.
    let air = ramp_air_steps(d, r, &fr, ground, &walks.air_joins, None)?;
    if let Some(first) = air.first() {
        let states = each_once(air.iter().map(|x| state_name(&x.s))).join(" and ");
        let voids = once_each(air.iter().filter_map(|x| x.v.as_ref()).map(|v| v.id));
        let ids: Vec<String> = voids.iter().map(PartId::to_string).collect();
        let mut from = vec![];
        if !ids.is_empty() {
            from.push(format!("out of hull void{} {}", s_of(ids.len()), ids.join(", ")));
        }
        if air.iter().any(|x| x.how == RampAirStepHow::Walk) {
            from.push("on the walk in along the ground".to_owned());
        }
        if air.iter().any(|x| x.how == RampAirStepHow::Strafe) {
            from.push("walking up to the ramp from the side".to_owned());
        }
        let count = if air.len() >= AIR_MAX { format!("At least {AIR_MAX} steps") } else { format!("{} step{}", air.len(), s_of(air.len())) };
        out.push(told(
            "ramp-boarding-air",
            Severity::Note,
            format!("By hull door {id}'s ramp, a person can step aboard onto nothing and stand there."),
            format!(
                "{count} from outside the ship ({}) into the ship, with the person's middle between {} and {AIR_BAND_FT} ft over the ground, \
                 land{} in the hull's collision shape where there is no room void, {states}; the first at {}. \
                 There the game counts the person as aboard but finds no floor, and leaves them standing where they are, on nothing. \
                 Landed, at ground height, standing on nothing looks like standing on the ground; it shows in space, or above the ground.",
                from.join(", "),
                f2(AIR_FLOOR_FT),
                if air.len() == 1 { "s" } else { "" },
                at(&first.q)
            ),
            "Widen the hull void past the collision padding (2 ft) of the ramp's barrier and room void where the step lands (addBoardingRamp grows its voids until no such step is left), or give that spot a room void.",
            &once_each([id].into_iter().chain(voids)),
            air.iter().take(4).map(|x| x.q).collect(),
        ));
    }
    let side = ramp_side_steps(d, r, &fr, ground, None)?;
    out.extend(side_note(d, r, &side));
    Ok(out)
}

/// The game lifts feet to the floor on every stair, so a lift this small looks like a step (a choice).
const STEP_UP_FT: f64 = 1.0;

/// The walk in's note.
fn snap_note(r: &Ramp, snaps: &[RampWalkInsSnap]) -> Option<Problem> {
    let id = r.door.id;
    let mut worst = 0;
    for (i, x) in snaps.iter().enumerate() {
        if x.lift.abs() > snaps[worst].lift.abs() {
            worst = i;
        }
    }
    let RampWalkInsSnap { q, lift, .. } = snaps.get(worst)?;
    let states = each_once(snaps.iter().map(|x| state_name(&x.s))).join(" and ");
    let up = *lift > 0.0;
    let by = f2(lift.abs());
    let voids = r.voids.iter().filter(|v| tie_of(v).1 == DOOR_OPEN).map(|v| v.id);
    Some(told(
        "ramp-boarding-snap",
        Severity::Note,
        format!("Walking up hull door {id}'s ramp, a person is {} {by} ft as they step aboard.", if up { "lifted" } else { "dropped" }),
        format!(
            "Walking in along the ground to the foot of the ramp, a person joins the ship at {}, the first point inside it: there the floor the game finds is \
             {by} ft {} the ground. The game puts their feet on that floor at once, with no limit on the height, \
             so they {} ({} of {} walks in, {states}). \
             A walker joins where it first steps into the hull, which on a ramp is where the door's Open-state hull void (the mouth) ends. \
             {FLIGHT_SNAP_NOTE}",
            at(q),
            if up { "above" } else { "below" },
            if up { "snap up" } else { "drop" },
            snaps.len(),
            ORIGIN_FT.len() * 6
        ),
        "End the mouth where the ramp's floor (its barrier's top) meets the ground, so the first point inside the ship has its floor at the ground (addBoardingRamp lays a ramp this way).",
        &once_each([id].into_iter().chain(voids)),
        [*q].into_iter().chain(snaps.iter().enumerate().filter(|x| x.0 != worst).take(3).map(|x| x.1.q)).collect(),
    )
    .weighing(if lift.abs() < STEP_UP_FT { Weight::Detail } else { Weight::Shows })
    .by(lift.abs()))
}

/// The side steps' warning: off the ramp, out of its own room voids.
fn side_note(d: &Arc<Design>, r: &Ramp, side: &[RampSideStep]) -> Option<Problem> {
    let id = r.door.id;
    let first = side.first()?;
    let names = each_once(side.iter().map(|x| side_name(&x.dir).to_owned()));
    let places = names.iter().map(|n| {
        let outs = || side.iter().filter(|x| side_name(&x.dir) == n.as_str()).map(|x| x.out);
        let (lo, hi) = (least(outs()), most(outs()));
        let far = if hi - lo < 0.05 { format!("{} ft", f1(lo)) } else { format!("{} to {} ft", f1(lo), f1(hi)) };
        format!("to the {n} side {far} out from the door")
    });
    let places = places.collect::<Vec<_>>().join(", and ");
    let states = each_once(side.iter().map(|x| state_name(&x.s))).join(" and ");
    let holders = once_each(side.iter().flat_map(|x| x.holders.iter().copied()));
    let name = |h: &PartId| format!("{} {h}", d.parts.held(*h).map_or("part".to_owned(), |p| part_type_name(p.ty).to_ascii_lowercase()));
    let held = holders.iter().take(3).map(name).collect::<Vec<_>>().join(", ");
    let count = if side.len() >= SIDE_MAX { format!("At least {SIDE_MAX} places") } else { format!("{} place{}", side.len(), s_of(side.len())) };
    let (low, high) = (least(side.iter().map(|x| x.h)), most(side.iter().map(|x| x.h)));
    Some(told(
        "ramp-side-step",
        Severity::Warning,
        format!("On hull door {id}'s ramp, a step off the side can leave a person standing on air, still aboard."),
        format!(
            "Walking up or down the ramp, a step {places} takes a person out of the ramp's room void while they still count as aboard: \
             they're inside the collision shape of {held}{} (a hull's shape takes in the doors and room voids touching it, and an open door, which never blocks, still counts as the ship). \
             There the game finds no floor, so they stand on air where they are, and going up or down the ramp from there can be blocked. \
             To get out they can step back onto the ramp, or keep going outward until the game lets go of them and they drop (on the ships measured, after about 1.5 to 2.4 ft more; on a long open-sided ramp that is the drop off its edge). \
             {count}, {states}, with the person's middle {} ft over their feet; the first step ends at {}.",
            if holders.len() > 3 { " and more" } else { "" },
            if low != high { format!("{} to {}", f2(low), f2(high)) } else { f2(first.h) },
            at(&first.q)
        ),
        "Give each side of the ramp a hull void tied to the door's Open state, from the hull to where the ramp meets the ground, reaching just into the ramp's room void \
         and out past the collision padding beside it (2 ft and more), so a step off the side leaves the ship and the person drops, as off the ramp's end. \
         addBoardingRamp lays these where a ramp needs them, with a heel under the hull at the ramp's top. Hull along the side works too where its collision shape runs on \
         at least 2.33 ft past the step, so the step is blocked. A barrier along the side doesn't: its padding beside the ramp is ship a walker can step into from outside.",
        &once_each([id].into_iter().chain(r.rooms.iter().map(|p| p.id))),
        side.iter().take(4).map(|x| x.q).collect(),
    ))
}

// ------------------------------------------------------------------ the notes kept a ramp

/// How far round a ramp's own parts (its stair, everything tied to its door, the door's middle, the foot) and the ground the ramp tests reach: the
/// walks in start WALK_FROM_FT past the furthest part, the strafes and side steps AIR_NEAR_FT past the ramp's sides, a step's look-ahead runs
/// 2.33 ft on (OpenShoresMain@5972fc2 src/lib/math/auscsilhouette.cpp:114-148) and a hitch 1 ft. 10 ft covers them with room to spare (a choice).
const KEY_MARGIN_FT: f64 = 10.0;

/// What is_inside_silhouette answers for any point in the box: the extents along each axis, cut to the box, and for each image its matrix, its
/// size and the pixels the box falls on.
fn silhouette_in_box(t: &Arc<Silhouette>, b: &Bounds, key: &mut Vec<u64>) {
    let e = t.extents();
    for k in 0..3 {
        key.push(if e.min[k] <= b.min[k] { f64::NEG_INFINITY } else { e.min[k] }.to_bits());
        key.push(if e.max[k] >= b.max[k] { f64::INFINITY } else { e.max[k] }.to_bits());
    }
    for (plane, m) in [&t.xy, &t.xz, &t.yz].into_iter().zip(lookup_matrices(t)) {
        let img = &plane.px;
        let corners: [Vec2; 8] = std::array::from_fn(|i| project(&m, &std::array::from_fn(|k| if i >> k & 1 == 0 { b.min[k] } else { b.max[k] })));
        let reach = |k: usize, size: u32| {
            let lo = js_max(0.0, least(corners.map(|p| p[k])).floor() - 1.0);
            let hi = js_min(f64::from(size) - 1.0, most(corners.map(|p| p[k])).ceil() + 1.0);
            (lo as i64, hi as i64)
        };
        let ((x0, x1), (y0, y1)) = (reach(0, img.w), reach(1, img.h));
        key.extend(m.map(f64::to_bits));
        key.extend([u64::from(img.w), u64::from(img.h), x0 as u64, x1 as u64, y0 as u64, y1 as u64]);
        // The pixels' own bits, 64 to a number.
        let (mut word, mut n) = (0, 0);
        for y in y0..=y1 {
            for x in x0..=x1 {
                word = word << 1 | u64::from(img.get(x as u32, y as u32));
                n += 1;
                if n % 64 == 0 {
                    key.push(word);
                    word = 0;
                }
            }
        }
        key.push(word);
    }
}

/// Everything the ramp's notes read, near it: the ground, the door, in each state the hull's extents (where blocking stops) and every solid whose
/// collision shape reaches the box round the ramp (KEY_MARGIN_FT), with a hull's shape by what it holds in the box (a hull's shape takes in the
/// rooms, room voids, doors and windows touching it, so an edit far off rebuilds it without changing it there), and the voids, build zones, doors
/// and lifts there, with what they are tied to. The same key, the same notes: an edit elsewhere on the ship leaves them as they were.
fn ramp_key(d: &Arc<Design>, r: &Ramp, ground: f64) -> Result<Vec<u64>, SohError> {
    let points = || r.all.iter().chain(&r.foot).chain([&r.middle]);
    let mut b = Bounds {
        min: std::array::from_fn(|k| least(points().map(|q| q[k])) - KEY_MARGIN_FT),
        max: std::array::from_fn(|k| most(points().map(|q| q[k])) + KEY_MARGIN_FT),
    };
    b.min[2] = js_min(b.min[2], ground - KEY_MARGIN_FT);
    b.max[2] = js_max(b.max[2], ground + KEY_MARGIN_FT);
    let meets = |o: &Bounds| (0..3).all(|k| o.max[k] >= b.min[k] && o.min[k] <= b.max[k]);
    let mut key = vec![ground.to_bits(), r.door.rev.0];
    for s in [*landed_state(), *flight_state(), shut(landed_state()), shut(flight_state())] {
        let m = obstruction_model(d, &s)?;
        let hull = hull_box(d, &s)?;
        key.push(u64::MAX);
        key.extend(hull.min.iter().chain(&hull.max).map(|x| x.to_bits()));
        for x in m.solids.iter().filter(|x| meets(&x.silhouette.extents())) {
            key.push(x.part.rev.0);
            if x.barrier {
                key.push(u64::from(barrier_gate_open(d, &x.part)));
            }
            if x.part.ty == HULL {
                silhouette_in_box(&x.silhouette, &b, &mut key);
            } else {
                key.push(x.silhouette.rev.0);
            }
        }
    }
    for p in live_of(d, &[LIFT, HULL_VOID, ENVIRONMENT_VOID, ROOM_VOID, BUILD_ZONE, DOOR]) {
        let ext = part_faces(p).and_then(face_list_extents);
        if p.ty == LIFT || ext.is_none_or(|e| meets(&e)) {
            key.push(p.rev.0);
            if matches!(p.ty, HULL_VOID | ENVIRONMENT_VOID | ROOM_VOID) {
                key.push(barrier_tied_part(d, p).map_or(0, |to| to.rev.0));
            }
        }
    }
    Ok(key)
}
