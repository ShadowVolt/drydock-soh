// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! Boarding ramps (build/ramp.ts): the parts that make a hull door's open stair a ramp the
//! game boards, measured on the design with the game's own collision rules, and the crew path down it.

#![allow(clippy::neg_cmp_op_on_partial_ord, clippy::doc_lazy_continuation)]

use crate::build::clearances::clearances_ft::{PATH_HEIGHT_FT, SWITCH_HEIGHT_FT, VOID_OVERLAP_FT};
use crate::build::new_part::{add_part_of_type, NewPartOptions, PartGeometry};
use crate::build::rooms::{group_text, list_mesh, num_setting, settings, triangles_of, InTurnResult};
use crate::build::shapes::extrude;
use crate::checks::diagnostics_ramp::{ramp_air, ramp_side_step_air, RampAirStep, RampAirStepHow, RampSideStep};
use crate::checks::diagnostics_shut_door::shut_door_passages;
use crate::companion::types::{DesignState, DoorsAre, GearIs};
use crate::companion::Axis;
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::{BARRIER, DOOR, HULL, HULL_VOID, PATH_WALK, ROOM_VOID};
use crate::format::parts::{Part, PartBody, PartId};
use crate::format::units::HULL_SIZE_LIMIT_FT;
use crate::geometry::ground::{block_floor, joins_onto_air, landed_ground};
use crate::geometry::movement::hull_box;
use crate::geometry::obstruction::live_parts;
use crate::geometry::rasterise::state_faces;
use crate::geometry::rays::find_nearest_face;
use crate::geometry::silhouette::OBSTRUCT_MARGIN_FT;
use crate::geometry::state::{flight_state, landed_state};
use crate::given::TypeOrName;
use crate::js::jsmath::hypot3;
use crate::js::jsnum::{js_max, js_min, js_round, js_sign, parse_js_number, to_fixed, to_js_string};
use crate::js::map::{JsMap, JsSet};
use crate::mesh::{Mesh, MeshBuilder};
use crate::model::args::{js_text, quoted};
use crate::model::bodies::path_ends;
use crate::model::change::{merge_changes, ChangeEvent};
use crate::model::commands::{replace_geometry, set_path_ends, transform_design, ReplaceGeometryOpts};
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::mat4::scaling;
use crate::model::settings::SettingValue;
use crate::model::state_parts::{decode_door, encode_door, DOOR_CLOSED, DOOR_OPEN};
use crate::model::transform::transform_faces;
use crate::planned::Makers;
use crate::vec3::{sub, Vec2, Vec3};
use crate::wire::Value;
use std::cell::Cell;
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.add("addBoardingRamp", |a, _| Ok(Arc::new(AddBoardingRamp { hatch: a.id(0)?, spec: a.value(1)?.unwrap_or(Value::Undef) })));
    makers.add("addRampPath", |a, _| Ok(Arc::new(AddRampPath { hatch: a.id(0)?, spec: a.value(1)?.unwrap_or(Value::Undef) })));
}

/// The numbers of the protocol, each with where it comes from. Distances the game fixes
/// in absolute feet (the collision margin, a hand's height, the walk-path height) are divided by `laterScale` when the
/// design is scaled afterwards, so they come out right; the rest are the design's own and scale with it.
pub mod ramp_ft {
    /// How far the barrier (the ramp's floor) runs on below the ground, along the stair's lower slope: 3.2 ft. A choice
    /// (the Marram Light's): ground is seldom flat ("most surfaces aren't totally flat"), and the barrier is the only
    /// floor the ramp has, so it reaches well under the gear feet. Pelican's runs its invisible ramp a long way past its
    /// visible stub; Starseeker's barrier 10220 reaches 3.7 ft under its ground.
    pub const BELOW_GROUND_FT: f64 = 3.2;
    /// How far the ramp's room void's floor lies under the barrier's top: 0.3 ft. The game falls to the first void's
    /// floor and stops at the first barrier face on the way (AuScDesign::HeightAboveFloor, OpenShoresMain@5972fc2
    /// src/lib/data/designs/auscdesign.cpp:2929-2974; AuScBarrier::BlockSegment, OpenShoresMain@5972fc2
    /// src/lib/data/designs/auscparts.cpp:25492-25520), so with the void's floor under the barrier, the barrier's top is
    /// the floor everywhere on the ramp. The amount is a choice (V10's hand-fixed void, about 0.3 ft).
    pub const ROOM_FLOOR_BELOW_FT: f64 = 0.3;
    /// The room void stands this far in from the stair's sides (V10's, a choice).
    pub const ROOM_SIDE_INSET_FT: f64 = 0.05;
    /// The join plane: the mouth (the Open-state hull void) ends this far past where the barrier's top crosses the
    /// ground, so the first point a walker on the ground joins the ship at has its floor within 0.1 x the lower slope of
    /// the ground (0.09 ft at 0.9 ft a foot), well inside the game's 0.25 ft ground tolerance (d_GroundTolerance,
    /// OpenShoresMain@5972fc2 src/lib/atom/entities/base/daatom.h:94). The game lifts the feet to that floor in one tick
    /// with no step limit (OpenShoresMain@5972fc2 src/lib/atom/entities/base/daatom.cpp:623-647), so the join plane is
    /// where the floor is the ground. A choice of how far past: 0.1 ft.
    pub const JOIN_PAST_GROUND_FT: f64 = 0.1;
    /// The crew path's ground end lies this far past the join plane, in the mouth. Landed, the game takes as a crewman's
    /// entrance the path end nearest him (measured from his spot moved down to the hull's lowest z) that is outside the
    /// hull and from that lowest z to 2 m over it (AuScParts::ClosestEntrance, OpenShoresMain@5972fc2
    /// src/lib/data/designs/auscparts.cpp:7891-8034; the test on each end at OpenShoresMain@5972fc2
    /// src/lib/data/designs/auscparts.cpp:7944-7984). The end just past the join plane is outside the hull (the mouth is
    /// a hull void) and the node before it, the foot, inside. A choice of how far past: 0.05 ft. In the crew-path
    /// investigation's model, crew boarded from 150 of 304 start points with the end 0.05 ft past the join plane, 104 at
    /// 0.25 ft, and none at 0.5 ft or more.
    pub const CREW_END_PAST_JOIN_FT: f64 = 0.05;
    /// The room void ends this far past where the barrier meets the ground, outward of the join plane (so it overlaps the
    /// mouth). A choice.
    pub const ROOM_PAST_GROUND_FT: f64 = 0.2;
    /// A barrier's, hull's or gear's collision shape reaches d_ObstructMargin (2 ft, OpenShoresMain@5972fc2
    /// src/lib/data/designs/auscparts.cpp:46) round it: each silhouette's image is the part's extents grown by the margin
    /// (AuScSilhouette3d's size, OpenShoresMain@5972fc2 src/lib/math/auscsilhouette.cpp:52-54; geometry/rasterize.ts
    /// buildSilhouette). The mouth starts this much past the barrier's sides, bottom and end, plus `slackFt`, and is then
    /// grown wherever a step out of it would still join onto air.
    pub const MARGIN_FT: f64 = crate::geometry::silhouette::OBSTRUCT_MARGIN_FT;
    /// See MARGIN_FT.
    pub const SLACK_FT: f64 = 0.25;
    /// The step a walker is tested with when the mouth and the shut-state void are grown, and how far apart the samples
    /// are (choices).
    pub const STEP_FT: f64 = 0.25;
    /// See STEP_FT.
    pub const SAMPLE_FT: f64 = 0.25;
    /// The heights the mouth and the shut-state void are grown to keep clean: from the ground (or, in flight, from where
    /// blocking starts) to this far over it. 5 ft: past the investigation's walkers, whose origins were 1.64 to 4.5 ft
    /// over their feet (the walker's own height over its feet, DaCreature CGHeight, isn't settled), and the 4 ft the
    /// protocol asks to be clean. Above it only a flier in space reaches, and the growth doesn't chase it (a choice).
    pub const BAND_FT: f64 = 5.0;
    /// About how long each piece of a void is whose sides are grown on their own, in the design's feet (a choice).
    pub const PIECE_FT: f64 = 1.0;
    /// The furthest a void side is grown past its start before giving up (a bound, a choice).
    pub const MAX_GROW_FT: f64 = 6.0;
    /// The crew path's outside end lies this far inside the mouth's outer end, at least (a choice).
    pub const PATH_INSIDE_MOUTH_FT: f64 = 1.0;
    /// The side voids (R10): where a step off the ramp's side would leave its room void while the person still counts as
    /// aboard (ramp-side-step), or a walker beside the ramp would join the ship onto air (ramp-boarding-air's walks in
    /// from the side), a HullVoid tied to the Open state along that side: from the shut door's outer face to the join
    /// plane (and on into the mouth), from the mouth's bottom to the collision margin over the room void's top, reaching
    /// this far into the room void and grown out past the collision shape beside the ramp until no step out of it joins
    /// onto air. Out of the hull's collision shape, or in an active hull void, a person is out of the ship
    /// (AuScParts::IsInsideHull, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:5125-5143;
    /// DaSc::CheckChildExit, OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:1725-1752): a step off the
    /// side lets them go and they drop, as off the ramp's end. Where a step out of a side void's inner end still joins
    /// onto air under the hull (the floor's padding there, on tall gear), a heel too: HullVoids tied to Open under the
    /// hull at the ramp's top end, across the ramp and the side voids. 0.05 ft is a choice: the voids overlap, so no seam
    /// lies in neither (the room void stands roomSideInsetFt in from the floor's sides), and the ramp's walkable width
    /// stays as it was. Why not a rail (a barrier along the side): a barrier blocks a move only where it crosses one of
    /// its faces (AuScBarrier::IsPathBlocked, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:25413-25425), so
    /// its 2 ft of padding beside the ramp is ship a walker can step into from outside, onto air; and a thin one lets a
    /// short step through (the review's probes, 2026-11-30).
    pub const SIDE_OVERLAP_FT: f64 = 0.05;
}
use ramp_ft::*;

/// The most steps onto air the builder's check of its own ramp asks for, and how many times it grows the voids again (choices).
const RAMP_CHECK_MAX: usize = 40;
const RAMP_CHECK_ROUNDS: usize = 24;

named! {
    /// The axis and way a ramp runs out of the ship.
    pub enum RampOut {
        PosX = "+x",
        NegX = "-x",
        PosY = "+y",
        NegY = "-y",
    }
}

/// A boarding ramp, in its own terms.
#[derive(Clone)]
pub struct BoardingRampSpec {
    /// The axis the ramp runs along and which way is out of the ship: '-y' for a stern ramp.
    pub out: RampOut,
    /// The walking surface (the treads' line or the slope) from the sill outward: the first point is where the ramp's
    /// floor starts inside the doorway, and the last segment's slope carries on until it meets the ground and runs past
    /// it by RAMP.belowGroundFt. At least two points, each further out than the one before.
    pub surface: Vec<Vec2>,
    /// Where the ramp's room void starts inside the doorway (it should overlap the doorway's own void).
    pub room_inner: f64,
    /// The room void's top: [along, z] points from roomInner outward (the headroom down the ramp, a design choice); extended along its end segments.
    pub room_top: Vec<Vec2>,
    /// Where the shut-state hull void starts, outside the shut door: it must stop short of the door so the door still blocks (refused otherwise).
    pub shut_inner: f64,
    /// That void's top: [along, z] points from shutInner outward (the space behind the shut hatch the ramp swings into); extended along its end segments.
    pub shut_top: Vec<Vec2>,
    /// No longer used: the crew path now ends RAMP.crewEndPastJoinFt past the join plane, whatever this says.
    pub path_past_foot_ft: f64,
    /// The door's switches: [x, y, ignored z].
    pub switches: Option<BoardingRampSpecSwitches>,
    /// The ground's z; by default where the landed ship stands (geometry/ground.ts landedGround).
    pub ground: Option<f64>,
    /// The ramp's extent across (the other level axis); by default the door's.
    pub across: Option<Vec2>,
    /// The group the barrier and room void go in; by default the doorway void's.
    pub group: Option<String>,
    /// The scale the design is given afterwards (scaleShip); 1 by default.
    pub later_scale: Option<f64>,
    /// How the axes the rest is told in lie on the ship; none when they are the ship's own.
    pub turn: Option<Turn>,
}

/// A turn about z, from the ship to the axes a ramp's spec is told in: the cosine and sine of its angle. A ramp askew to the ship is laid this way
/// round because its voids are measured against the ship's collision shapes, images of half-meter pixels that a turned ship has others of.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Turn {
    pub cos: f64,
    pub sin: f64,
}

#[derive(Clone, Default)]
pub struct BoardingRampSpecSwitches {
    pub inside: Option<Vec3>,
    pub outside: Option<Vec3>,
}

/// One piece of a hull void: a profile of [along, z] over an extent across, covering along `from` to `to`.
#[derive(Clone)]
pub struct VoidPiece {
    pub from: f64,
    pub to: f64,
    pub across: Vec2,
    pub profile: Vec<Vec2>,
}

/// What the ramp is made of, as the builder laid it out.
#[derive(Clone)]
pub struct RampPlan {
    pub ground: f64,
    /// Where the surface meets the ground, along.
    pub foot_at: f64,
    /// The join plane, along.
    pub join_at: f64,
    pub across: Vec2,
    pub barrier: Vec<Vec2>,
    pub room: Vec<Vec2>,
    pub room_across: Vec2,
    /// The side voids (R10), in pieces along the ramp, the low side's first, then the void under the floor; empty where the ramp needs none.
    pub sides: Vec<VoidPiece>,
    /// The heel under the hull at the ramp's top end (R10), laid with the side voids, across the ramp and them, in one piece; empty without
    /// side voids.
    pub heel: Vec<VoidPiece>,
    /// The shut-state heel (R5): a HullVoid tied to the Closed state under the hull, from the floor's padding past its inner end to the shut-state void's inner end, laid where a step out of that end still joins onto air; else null.
    pub shut_heel: Option<VoidPiece>,
    /// The mouth, in pieces along the ramp (the first is the door's own hull void), each with its extent across.
    pub mouth: Vec<VoidPiece>,
    /// The shut-state hull void, in pieces the same way; then what runs in beside the shut door as far as the hull, where that is needed.
    pub shut: Vec<VoidPiece>,
    pub switches: RampPlanSwitches,
    /// The crew path's nodes from the top of the ramp out (the door's own path's inner end not included).
    pub path: Vec<Vec3>,
    /// What was grown and why, for the builder's log.
    pub log: Vec<String>,
    /// Whether the ramp as laid passes the checks' own tests: no step onto air by ramp-boarding-air's test (rampAir), no
    /// walk through the shut door by door-shut-void-passes's and no side step off the ramp onto air by ramp-side-step's
    /// (rampSideStepAir). When false, `log` says what is left and where, and the design will carry those notes.
    pub clean: bool,
    /// Where ramp-boarding-air's test still finds a step onto air, in the design's frame before laterScale (at most RAMP_CHECK_MAX).
    pub remaining: Vec<Vec3>,
    /// Where ramp-side-step's test still finds a side step off the ramp onto air, the same way (at most RAMP_CHECK_MAX).
    pub side_steps: Vec<Vec3>,
}

#[derive(Clone, Default)]
pub struct RampPlanSwitches {
    pub inside: Option<Vec3>,
    pub outside: Option<Vec3>,
}

/// Makes hull door `hatch`'s open stair a ramp the game boards, as one undoable step:
/// 1. a Barrier tied to the door's Open state as the ramp's floor: the surface, carried on along its last slope to
/// RAMP.belowGroundFt under the ground (the game finds a floor only on barrier and void faces, whatever a barrier is tied to; an open door is never
/// solid, AuScDoor::IsPathBlocked, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:11585-11594); 2. a RoomVoid
/// tied the same way down the ramp, its floor under the barrier's top, with artificial gravity, ending just    past where
/// the surface meets the ground: a walker is aboard where it is in the hull and in a room void; 3. the door's own
/// Open-state hull void (addDoorBetween's) remade as the mouth: from the join plane (just past where    the ramp's floor
/// meets the ground, so the floor a walker joins on is the ground) out past the barrier's collision    padding, beside
/// and under it, grown wherever a step out of it would still join the ship onto air; 4. a HullVoid tied to the door's
/// Closed state over the ramp's space, grown the same way, so the shut ramp's barrier    and room void (which stay in the
/// collision shape) don't stand people on air beside the shut hatch; 5. the door's switches at hand height, the outside
/// one over the ground (when `switches` says where); 6. where a step off the ramp's side would leave the room void while
/// aboard, or a walker beside the ramp would join    the ship onto air (ramp-side-step's test and ramp-boarding-air's
/// walks from the side, on the ramp laid without), a    side void on that side (RAMP.sideOverlapFt): a HullVoid tied to
/// the Open state along it, from the shut door to the    mouth, grown past the collision shape beside the ramp, so a step
/// off the side leaves the ship, and with it one under the floor, whose sides stop nobody (geometry/obstruction.rs
/// barrier_gate_open); and where a step out of an inner end of these still joins onto air under the hull, a heel there, a
/// HullVoid tied the same way. The ids of the barrier, the room void and the shut-state void are the parts
/// added, in that order; any side voids and heel are added last. Lay the crew path with addRampPath once the walk paths
/// are generated. Throws SohError, changing nothing, for a door that isn't a hull door with its doorway voids, a surface
/// that doesn't come down to the ground, or a spec field that isn't finite or lies out of range (checkSpec: within the
/// hull's and gear's extents and RAMP_INPUT_MARGIN_FT more), naming the field.
#[derive(Clone)]
pub struct AddBoardingRamp {
    pub hatch: PartId,
    /// A BoardingRampSpec as the caller gave it: its ranges are the design's, so it is read against one.
    pub spec: Value,
}

impl Op for AddBoardingRamp {
    fn label(&self) -> String {
        format!("Add a boarding ramp to door {}", self.hatch)
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let (design, change) = add_boarding_ramp(before.design(), self.hatch, &self.spec)?;
        Ok(Made::new(design, change))
    }
}

/// Lays the crew path down hull door `hatch`'s ramp, as one undoable step: the walk path tied to the door's Open state
/// (addDoorBetween's) keeps its inner end and is brought to the top of the stair, and legs tied the same way follow the
/// surface at the walk-path height (CLEARANCES.pathHeightFt) down to where it meets the ground and on to just past the
/// join plane (crewEndOf, planBoardingRamp's path). Every node lies in a void while the door is open: the ramp's room
/// void, or the mouth at the outside end. Run it after generateWalkPaths, with the spec addBoardingRamp was given. Throws
/// SohError when the door has no walk path tied to its Open state, or for a spec field addBoardingRamp would refuse.
#[derive(Clone)]
pub struct AddRampPath {
    pub hatch: PartId,
    /// As in AddBoardingRamp.
    pub spec: Value,
}

impl Op for AddRampPath {
    fn label(&self) -> String {
        format!("Lay the crew path down door {}'s ramp", self.hatch)
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let r = add_ramp_path(before.design(), self.hatch, &self.spec)?;
        Ok(Made::new(r.design, r.change.with_notes([RAMP_UNPROVEN.to_owned()])))
    }
}

/// What every way down for crew says until one was walked in the game.
pub(crate) const RAMP_UNPROVEN: &str = "Crew's way down a ramp is not yet proven in the game.";

// ------------------------------------------------------------------ the frame

#[derive(Clone, Copy)]
struct Frame {
    /// 0 for x, 1 for y.
    axis: usize,
    /// +1 when out is the axis's positive way.
    sgn: f64,
    /// How the ship lies to these axes, if not along them.
    turn: Option<Turn>,
}

impl Frame {
    fn of(out: RampOut, turn: Option<Turn>) -> Frame {
        let (axis, sgn) = match out {
            RampOut::PosX => (0, 1.0),
            RampOut::NegX => (0, -1.0),
            RampOut::PosY => (1, 1.0),
            RampOut::NegY => (1, -1.0),
        };
        Frame { axis, sgn, turn }
    }

    /// A point or a way of the ship, along this frame's axes.
    fn of_ship(self, q: &Vec3) -> Vec3 {
        self.turn.map_or(*q, |t| [t.cos * q[0] - t.sin * q[1], t.sin * q[0] + t.cos * q[1], q[2]])
    }

    /// The other way round.
    fn to_ship(self, q: &Vec3) -> Vec3 {
        self.turn.map_or(*q, |t| [t.cos * q[0] + t.sin * q[1], t.cos * q[1] - t.sin * q[0], q[2]])
    }

    /// The other level axis.
    fn across(self) -> usize {
        1 - self.axis
    }

    fn name(self) -> &'static str {
        ["x", "y"][self.axis]
    }

    /// How far `a` is out past `b`.
    fn past(self, a: f64, b: f64) -> f64 {
        self.sgn * (a - b)
    }

    fn out(self, a: f64, by: f64) -> f64 {
        a + self.sgn * by
    }

    /// A point of the ship from along, across and z.
    fn point(self, along: f64, across: f64, z: f64) -> Vec3 {
        self.to_ship(&if self.axis == 1 { [across, along, z] } else { [along, across, z] })
    }
}

/// The faces of a [along, z] profile extruded from across a0 to a1, wound so its volume has sign `sign`. A profile that
/// can't be extruded is refused naming `what` (the piece and the spec fields that shape it), not extrude's own step.
/// They lie in the ship.
fn prism(f: Frame, profile: &[Vec2], [a0, a1]: Vec2, sign: f64, what: &str) -> Result<Arc<Mesh>, SohError> {
    // extrude's profile is (u, v) in the plane across its axis: for axis 'x' (y, z); for axis 'y' (z, x).
    let faces = if f.axis == 1 {
        extrude(profile, a0, a1, Some(&Axis::X))
    } else {
        let turned: Vec<Vec2> = profile.iter().map(|[u, z]| [*z, *u]).collect();
        extrude(&turned, a0, a1, Some(&Axis::Y))
    };
    let faces = faces.map_err(|e| {
        let why = e.message.strip_prefix("can't extrude").and_then(|m| m.split_once(':')).and_then(|(_, m)| m.strip_prefix(' '));
        SohError::new(format!("{what} can't be built from the spec ({})", why.unwrap_or(&e.message)))
    })?;
    let faces = if js_sign(volume(&faces)) == sign { faces } else { flipped(&faces) };
    match f.turn {
        None => Ok(faces),
        Some(t) => transform_faces(&faces, &[t.cos, t.sin, 0.0, 0.0, -t.sin, t.cos, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]),
    }
}

fn volume(m: &Mesh) -> f64 {
    m.shape.pos.view().tris().fold(0.0, |n, [a, b, c]| {
        n + (a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0])) / 6.0
    })
}

fn flipped(m: &Arc<Mesh>) -> Arc<Mesh> {
    let (pos, nrm) = (m.shape.pos.view(), m.nrm.view());
    let mut b = MeshBuilder::new(m.corners_len() / 3, m.faces() as usize);
    for f in 0..m.faces() {
        for t in m.tris(f) {
            for c in [t * 3, t * 3 + 2, t * 3 + 1] {
                b.corner(*pos.at(c), nrm.at(c).map(|x| -x), m.uv.at(c), m.trailer(c));
            }
        }
        b.face(m.kind(f), m.attr(f), m.face_edges(f), None);
        b.as_in(m, f);
    }
    b.finish(Some(m))
}

/// z on a polyline of [along, z] at `u`, extending its end segments.
fn z_on(f: Frame, line: &[Vec2], u: f64) -> f64 {
    if let [only] = line {
        return only[1];
    }
    let k = (1..line.len()).find(|&k| f.past(line[k][0], u) >= 0.0).unwrap_or(line.len() - 1);
    let (a, b) = (line[k - 1], line[k]);
    a[1] + ((u - a[0]) / (b[0] - a[0])) * (b[1] - a[1])
}

/// Where a polyline (outward) first comes down to z, extending its last segment; along.
fn reach_down(line: &[Vec2], z: f64, what: &str) -> Result<f64, SohError> {
    let at = |a: Vec2, b: Vec2| a[0] + ((a[1] - z) / (a[1] - b[1])) * (b[0] - a[0]);
    for w in line.windows(2) {
        if w[0][1] >= z && w[1][1] <= z && w[0][1] != w[1][1] {
            return Ok(at(w[0], w[1]));
        }
    }
    let (a, b) = (line[line.len() - 2], line[line.len() - 1]);
    if b[1] < a[1] {
        return Ok(at(a, b));
    }
    Err(SohError::new(format!("{what}: the ramp's surface doesn't come down to the ground (its last segment doesn't fall)")))
}

/// Whether (u, z) is inside a polygon of [along, z].
fn in_poly(poly: &[Vec2], u: f64, z: f64) -> bool {
    let mut inside = false;
    let mut j = poly.len().wrapping_sub(1);
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[j]);
        if (a[1] > z) != (b[1] > z) && u < ((b[0] - a[0]) * (z - a[1])) / (b[1] - a[1]) + a[0] {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// The part of a [along, z] polygon between along lo and hi (lo < hi): Sutherland-Hodgman against each bound.
fn clip_along(poly: &[Vec2], lo: f64, hi: f64) -> Vec<Vec2> {
    let clip = |pts: &[Vec2], keep: &dyn Fn(f64) -> f64| -> Vec<Vec2> {
        let mut kept: Vec<Vec2> = vec![];
        for (i, a) in pts.iter().enumerate() {
            let b = &pts[(i + 1) % pts.len()];
            let (da, db) = (keep(a[0]), keep(b[0]));
            if da >= 0.0 {
                kept.push(*a);
            }
            if (da >= 0.0) != (db >= 0.0) {
                let t = da / (da - db);
                kept.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
            }
        }
        let apart = |i: usize| {
            let (p, q) = (kept[i], kept[(i + kept.len() - 1) % kept.len()]);
            (p[0] - q[0]).abs() > 1e-9 || (p[1] - q[1]).abs() > 1e-9
        };
        (0..kept.len()).filter(|&i| apart(i)).map(|i| kept[i]).collect()
    };
    clip(&clip(poly, &|u| u - lo), &|u| hi - u)
}

/// The live or omitted part of type `ty` tied to door `door`'s Open state, the first in the design's order.
fn tied_open(d: &Design, door: PartId, ty: u8) -> Option<&Arc<Part>> {
    let is = |p: &Part, name: &str, v: f64| num_setting(p, name).unwrap_or(0.0) == v;
    d.parts.iter().find(|p| p.ty == ty && is(p, "assoc_part", f64::from(door.0)) && is(p, "assoc_state", f64::from(DOOR_OPEN.0)))
}

// ------------------------------------------------------------------ the spec's ranges

/// How far past the hull's and gear's extents (landed) a ramp's inputs may reach, in the game's feet (divided by
/// laterScale in the design's): 20 ft. Past those extents grown by the game's 2 ft margin the game blocks no step at all,
/// not even at a barrier (AuScParts::IsPathBlocked, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:4961-4965,
/// 5017-5024; R6), so a ramp out there can't be boarded as built; the builder lays one that overhangs a little and says
/// so in its log. 20 ft is a choice: room for that overhang, while the builder's measuring, which samples the mouth every
/// RAMP.sampleFt, stays bounded.
const RAMP_INPUT_MARGIN_FT: f64 = 20.0;
/// The furthest the ramp's voids reach past its inputs, in the game's feet: the mouth starts RAMP.marginFt plus
/// RAMP.slackFt past the barrier, the top takes another slackFt, and each side or end grows up to RAMP.maxGrowFt twice
/// (planBoardingRamp's growth, then its check rounds). Used to keep the design within the game's size bound as built.
const RAMP_REACH_FT: f64 = MARGIN_FT + 2.0 * SLACK_FT + 2.0 * MAX_GROW_FT;

fn fmt(v: f64) -> String {
    to_js_string(parse_js_number(&to_fixed(v, 3)))
}

/// The bounds a ramp's inputs are held to, in the design's feet: the hull's and gear's extents grown by
/// RAMP_INPUT_MARGIN_FT / laterScale.
struct SpecBounds {
    k: f64,
    lo: Vec3,
    hi: Vec3,
}

/// Reads one field after another of a spec, each against the design's extents.
struct SpecReader<'a> {
    what: &'a str,
    out: RampOut,
    f: Frame,
    b: SpecBounds,
    /// How far the bounds reach past the extents.
    m: f64,
}

fn finite(v: Option<&Value>) -> Option<f64> {
    match v {
        Some(Value::Num(x)) if x.is_finite() => Some(*x),
        _ => None,
    }
}

fn bad_field(what: &str, field: &str, why: &str) -> SohError {
    SohError::new(format!("{what}: spec.{field} {why}"))
}

impl SpecReader<'_> {
    fn bad<T>(&self, field: &str, why: &str) -> Result<T, SohError> {
        Err(bad_field(self.what, field, why))
    }

    fn within(&self, field: &str, v: Option<&Value>, a: usize) -> Result<f64, SohError> {
        let span = || format!("{} from {} to {} (the hull's and gear's extents, landed, and {} ft more)", ["x", "y", "z"][a], fmt(self.b.lo[a]), fmt(self.b.hi[a]), fmt(self.m));
        let Some(x) = finite(v) else { return self.bad(field, &format!("must be a finite number, along {} (got {})", span(), js_text(v))) };
        if x < self.b.lo[a] || x > self.b.hi[a] {
            return self.bad(field, &format!("{} is out of range: it must lie along {}", to_js_string(x), span()));
        }
        Ok(x)
    }

    fn line(&self, field: &str, v: Option<&Value>, min: usize) -> Result<Vec<Vec2>, SohError> {
        let points = match v {
            Some(Value::List(l)) if l.len() >= min => l,
            _ => return self.bad(field, &format!("must be an array of at least {min} [along, z] point{}", if min == 1 { "" } else { "s" })),
        };
        let mut line: Vec<Vec2> = Vec::with_capacity(points.len());
        for (i, p) in points.iter().enumerate() {
            let Value::List(p) = p else { return self.bad(&format!("{field}[{i}]"), "must be an [along, z] pair") };
            let [u, z] = &p[..] else { return self.bad(&format!("{field}[{i}]"), "must be an [along, z] pair") };
            let u = self.within(&format!("{field}[{i}][0]"), Some(u), self.f.axis)?;
            let z = self.within(&format!("{field}[{i}][1]"), Some(z), 2)?;
            if line.last().is_some_and(|q| self.f.past(u, q[0]) <= 0.0) {
                return self.bad(field, &format!("must run outward: each point further out ({}) than the one before (point {i} isn't)", self.out.name()));
            }
            line.push([u, z]);
        }
        Ok(line)
    }
}

/// Checks a BoardingRampSpec's fields before any measuring: each number finite and in range, each profile an array of
/// finite [along, z] pairs running outward, inside the bounds the builder can handle. Throws SohError naming the field
/// and its allowed range. `what` begins the message. `turn`: how the spec's axes lie on the ship.
fn check_spec(d: &Arc<Design>, spec: &Value, turn: Option<Turn>, what: &str) -> Result<(BoardingRampSpec, SpecBounds), SohError> {
    let Value::Obj(o) = spec else { return Err(SohError::new(format!("{what}: the spec must be an object"))) };
    let get = |name: &str| o.get(name).filter(|v| !matches!(v, Value::Undef));
    let Some(out) = get("out").and_then(|v| if let Value::Str(s) = v { RampOut::from_name(s) } else { None }) else {
        return Err(bad_field(what, "out", &format!("must be '+x', '-x', '+y' or '-y' (got {})", quoted(get("out")))));
    };
    let f = Frame::of(out, turn);
    // The hull's and gear's extents, landed, as the R6 rule takes them (geometry/movement.ts hullBox, less its 2 ft).
    let hull = hull_box(d, landed_state())?;
    let (min, max) = (hull.min.map(|v| v + OBSTRUCT_MARGIN_FT), hull.max.map(|v| v - OBSTRUCT_MARGIN_FT));
    let e = min.iter().chain(&max).fold(f64::NEG_INFINITY, |n, v| js_max(n, v.abs()));
    // laterScale: the design must stay within the game's size bound (AuScDesign::HullSizeLimit, 800 m from the origin
    // on every axis, OpenShoresMain@5972fc2 src/lib/data/designs/auscdesign.cpp:2289-2296), both after the scale (its
    // extents times laterScale) and as built (its extents plus the ramp's inputs and voids, which reach out in the game's
    // feet divided by laterScale).
    let mut k = 1.0;
    let mut later_scale = None;
    if let Some(v) = get("laterScale") {
        let k_max = HULL_SIZE_LIMIT_FT / js_max(e, 1e-9);
        let k_min = (RAMP_INPUT_MARGIN_FT + RAMP_REACH_FT) / js_max(HULL_SIZE_LIMIT_FT - e, 1e-9);
        let range = format!("from {} to {} for this design (it must stay within the game's 800 m bound both as built and after the scale)", fmt(k_min), fmt(k_max));
        let Some(x) = finite(Some(v)).filter(|x| *x > 0.0) else {
            return Err(bad_field(what, "laterScale", &format!("must be a finite number greater than 0, {range} (got {})", js_text(Some(v)))));
        };
        if x < k_min || x > k_max {
            return Err(bad_field(what, "laterScale", &format!("{} is out of range: {range}", to_js_string(x))));
        }
        k = x;
        later_scale = Some(x);
    }
    let m = RAMP_INPUT_MARGIN_FT / k;
    // Along the spec's axes: on a ship askew to them, what holds the extents' box.
    let (min, max) = if turn.is_none() {
        (min, max)
    } else {
        let ends = [[min[0], min[1], min[2]], [max[0], min[1], min[2]], [min[0], max[1], max[2]], [max[0], max[1], max[2]]].map(|q| f.of_ship(&q));
        (std::array::from_fn(|a| least(ends.iter().map(|q| q[a]))), std::array::from_fn(|a| most(ends.iter().map(|q| q[a]))))
    };
    let r = SpecReader { what, out, f, b: SpecBounds { k, lo: min.map(|v| v - m), hi: max.map(|v| v + m) }, m };
    let surface = r.line("surface", get("surface"), 2)?;
    let room_inner = r.within("roomInner", get("roomInner"), f.axis)?;
    let room_top = r.line("roomTop", get("roomTop"), 1)?;
    let shut_inner = r.within("shutInner", get("shutInner"), f.axis)?;
    let shut_top = r.line("shutTop", get("shutTop"), 1)?;
    let Some(path_past_foot_ft) = finite(get("pathPastFootFt")).filter(|x| *x >= 0.0) else {
        return r.bad("pathPastFootFt", &format!("must be a finite number of feet, 0 or more, though it no longer sets where the crew path ends; got {}", js_text(get("pathPastFootFt"))));
    };
    let ground = get("ground").map(|v| r.within("ground", Some(v), 2)).transpose()?;
    let across = match get("across") {
        None => None,
        Some(Value::List(l)) if l.len() == 2 => {
            let lo = r.within("across[0]", l.first(), f.across())?;
            let hi = r.within("across[1]", l.get(1), f.across())?;
            if lo >= hi {
                return r.bad("across", &format!("must run from low to high (got [{}, {}])", to_js_string(lo), to_js_string(hi)));
            }
            Some([lo, hi])
        }
        Some(_) => return r.bad("across", "must be two numbers, [low, high]"),
    };
    let group = match get("group") {
        None => None,
        Some(v) => match crate::build::rooms::text_of_value(v) {
            None => return r.bad("group", "must be a group name (a string)"),
            g => g,
        },
    };
    let switches = match get("switches") {
        None => None,
        Some(Value::Obj(s)) => {
            let side = |name: &str| -> Result<Option<Vec3>, SohError> {
                match s.get(name) {
                    None | Some(Value::Undef) => Ok(None),
                    Some(Value::List(v)) if v.len() == 3 => {
                        let x = r.within(&format!("switches.{name}[0]"), v.first(), 0)?;
                        let y = r.within(&format!("switches.{name}[1]"), v.get(1), 1)?;
                        // Its z is ignored, whatever it is.
                        Ok(Some([x, y, 0.0]))
                    }
                    Some(_) => r.bad(&format!("switches.{name}"), "must be an [x, y, z] point (z is ignored)"),
                }
            };
            Some(BoardingRampSpecSwitches { inside: side("inside")?, outside: side("outside")? })
        }
        Some(_) => return r.bad("switches", "must be an object: { inside?, outside? }"),
    };
    let spec = BoardingRampSpec { out, surface, room_inner, room_top, shut_inner, shut_top, path_past_foot_ft, switches, ground, across, group, later_scale, turn };
    Ok((spec, r.b))
}

/// Checks where the spec puts the ramp's foot (where the surface meets the ground) and the barrier's end under it,
/// against the bounds (checkSpec). A surface that hardly falls meets the ground far out. The crew path's end lies just
/// past the foot (crewEndOf), so it needs no check of its own.
fn check_reach(f: Frame, spec: &BoardingRampSpec, b: &SpecBounds, ground: f64, what: &str) -> Result<(), SohError> {
    let (lo, hi) = (b.lo[f.axis], b.hi[f.axis]);
    if !(spec.surface[0][1] > ground) {
        return Err(SohError::new(format!("{what}: spec.surface must start above the ground (z {}); its first point is at z {}", fmt(ground), to_js_string(spec.surface[0][1]))));
    }
    let foot_at = reach_down(&spec.surface, ground, what)?;
    let end_at = reach_down(&spec.surface, ground - BELOW_GROUND_FT, what)?;
    for (u, of) in [(foot_at, "meets the ground".to_owned()), (end_at, format!("reaches {} ft under the ground", to_js_string(BELOW_GROUND_FT)))] {
        if !(u >= lo - 1e-9 && u <= hi + 1e-9) {
            let n = f.name();
            let bounds = format!("{n} from {} to {} (the hull's and gear's extents, landed, and {} ft more)", fmt(lo), fmt(hi), fmt(RAMP_INPUT_MARGIN_FT / b.k));
            return Err(SohError::new(format!("{what}: spec.surface falls too gently: carried on along its last segment, it {of} at {n} {}, outside {bounds}; make its last segment steeper, or end it lower", fmt(u))));
        }
    }
    Ok(())
}

/// The join plane: JOIN_PAST_GROUND_FT past the foot, in the design's feet before laterScale `k`.
fn join_of(f: Frame, foot_at: f64, k: f64) -> f64 {
    foot_at + f.sgn * (JOIN_PAST_GROUND_FT / k)
}

/// The crew path's ground end: CREW_END_PAST_JOIN_FT past the join plane. The ramp's plan and add_ramp_path both use it.
fn crew_end_of(f: Frame, foot_at: f64, k: f64) -> f64 {
    join_of(f, foot_at, k) + f.sgn * (CREW_END_PAST_JOIN_FT / k)
}

/// The Closed state's corners of a door along a frame's axes, for its extents; none for a part without one.
fn closed_points(door: &Arc<Part>, f: Frame) -> Result<Vec<Vec3>, SohError> {
    Ok(state_faces(door, DOOR_CLOSED)?.map_or_else(Vec::new, |m| m.shape.pos.view().iter().map(|q| f.of_ship(q)).collect()))
}

fn least(all: impl IntoIterator<Item = f64>) -> f64 {
    all.into_iter().fold(f64::INFINITY, js_min)
}

fn most(all: impl IntoIterator<Item = f64>) -> f64 {
    all.into_iter().fold(f64::NEG_INFINITY, js_max)
}

const NO_GROUND: &str = "the design has no hull or landing gear to stand on";

// ------------------------------------------------------------------ the plan

/// Which way across from the ramp's middle: the low side or the high.
type Side = i8;

fn side_name(n: Side) -> &'static str {
    if n > 0 { "high" } else { "low" }
}

fn side_names(all: &[Side]) -> String {
    all.iter().map(|n| side_name(*n)).collect::<Vec<_>>().join(" and the ")
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum VoidKind {
    Mouth,
    Shut,
    Side,
    Heel,
    ShutHeel,
    BesideDoor,
}

impl VoidKind {
    fn name(self) -> &'static str {
        match self {
            VoidKind::Mouth => "mouth",
            VoidKind::Shut => "shut-state void",
            VoidKind::Side => "side void",
            VoidKind::Heel => "heel",
            VoidKind::ShutHeel => "shut-state heel",
            VoidKind::BesideDoor => "shut-state void beside the door",
        }
    }
}

/// One void of a laid ramp: its part, and which of the plan's pieces it is.
struct LaidPiece {
    id: PartId,
    which: VoidKind,
    i: usize,
}

struct Laid {
    design: Arc<Design>,
    change: ChangeEvent,
    pieces: Vec<LaidPiece>,
}

/// What the checks' own tests find on a ramp as laid.
struct Found {
    air: Vec<RampAirStep>,
    passages: usize,
    side: Vec<RampSideStep>,
    pieces: Vec<LaidPiece>,
}

/// How a round makes a void larger, once what a step landed past is known.
enum Grow {
    High,
    Low,
    HeelInner,
    HeelAgain,
    AllHigh(VoidKind, f64),
    AllLow(VoidKind, f64),
    AllInner(VoidKind),
    NewShutHeel(VoidPiece),
    NewBesideDoor(VoidPiece),
    /// Another piece than the one stepped out of, on the high or the low side, by so much.
    Narrower(VoidKind, usize, Side, f64),
    OuterEnd,
    Top,
}

/// The work of laying out one ramp: what is settled, and the mouth's outer end and top as they grow.
struct Laying<'a> {
    d: &'a Arc<Design>,
    f: Frame,
    spec: &'a BoardingRampSpec,
    what: &'a str,
    k: f64,
    ground: f64,
    across: Vec2,
    room_across: Vec2,
    door_out: f64,
    foot_at: f64,
    join_at: f64,
    barrier: Vec<Vec2>,
    room: Vec<Vec2>,
    pad: f64,
    low: f64,
    step: f64,
    gap: f64,
    slack: f64,
    lap: f64,
    max_grow: f64,
    /// The design the voids are measured on, scaled as it will be.
    trial: Arc<Design>,
    outer: f64,
    top: f64,
    log: Vec<String>,
}

fn boxed(from: f64, to: f64, low: f64, z: f64) -> Vec<Vec2> {
    vec![[from, low], [to, low], [to, z], [from, z]]
}

fn unscaled(q: &Vec3, k: f64) -> Vec3 {
    [q[0] / k, q[1] / k, q[2] / k]
}

fn at_least(n: usize) -> String {
    if n >= RAMP_CHECK_MAX { format!("at least {RAMP_CHECK_MAX}") } else { n.to_string() }
}

fn plural_s(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}

/// The voids' measure along of a piece from `u`: 0 on it.
fn gap_along(p: &VoidPiece, along: f64) -> f64 {
    js_max(js_max(0.0, js_min(p.from, p.to) - along), along - js_max(p.from, p.to))
}

fn mouth_of(join_at: f64, outer: f64, low: f64, top: f64) -> Vec<Vec2> {
    boxed(join_at, outer, low, top)
}

impl Laying<'_> {
    fn abs(&self, ft: f64) -> f64 {
        ft / self.k
    }

    fn mouth_profile(&self) -> Vec<Vec2> {
        mouth_of(self.join_at, self.outer, self.low, self.top)
    }

    fn shut_profile(&self) -> Result<Vec<Vec2>, SohError> {
        let (f, spec) = (self.f, self.spec);
        let (what, name) = (self.what, f.name());
        let (shut_inner, outer, low) = (spec.shut_inner, self.outer, self.low);
        if !(f.past(outer, shut_inner) > 0.0) {
            return Err(SohError::new(format!("{what}: spec.shutInner {} must lie inward of the mouth's outer end, {}", to_js_string(shut_inner), fmt(outer))));
        }
        let top = |u: f64| z_on(f, &spec.shut_top, u);
        let inner: Vec<Vec2> = spec.shut_top.iter().copied().filter(|p| f.past(p[0], shut_inner) > 0.0 && f.past(outer, p[0]) > 0.0).collect();
        for u in std::iter::once(shut_inner).chain(inner.iter().map(|p| p[0])).chain([outer]) {
            if !(top(u) > low) {
                return Err(SohError::new(format!(
                    "{what}: spec.shutTop, carried on along its end segments, must stay above the voids' bottom (z {}) out to the mouth's outer end ({name} {}, set by the foot and the collision margin); at {name} {} it is at z {}: give it a point further out, or a top that falls less",
                    fmt(low),
                    fmt(outer),
                    fmt(u),
                    fmt(top(u))
                )));
            }
        }
        let mut poly = vec![[shut_inner, low], [outer, low], [outer, top(outer)]];
        poly.extend(inner.iter().rev());
        poly.push([shut_inner, top(shut_inner)]);
        Ok(poly)
    }

    fn air(&self, s: &DesignState, p: Vec3, q: Vec3) -> Result<bool, SohError> {
        let k = self.k;
        joins_onto_air(&self.trial, s, &[p[0] * k, p[1] * k, p[2] * k], &[q[0] * k, q[1] * k, q[2] * k])
    }

    fn floor_of(&self, s: &DesignState) -> Result<f64, SohError> {
        Ok(js_max(self.ground, block_floor(&self.trial, s)? / self.k))
    }

    /// Steps out of a void's side (across `at`, n = -1 for the low side) that join onto air, over its profile between
    /// along u0 and u1.
    fn side_hits(&self, poly: &[Vec2], u0: f64, u1: f64, at: f64, n: Side, shut: bool) -> Result<usize, SohError> {
        let (f, n) = (self.f, f64::from(n));
        let mut hits = 0;
        let (ua, ub) = (js_min(u0, u1), js_max(u0, u1));
        let (z_least, z_most) = (least(poly.iter().map(|p| p[1])), most(poly.iter().map(|p| p[1])));
        let states = [landed_state(), flight_state()].map(|s| if shut { DesignState { doors: DoorsAre::Closed, ..*s } } else { *s });
        for s in &states {
            let z_floor = self.floor_of(s)?;
            let z_top = js_min(z_most, self.ground + self.abs(BAND_FT));
            let mut u = ua;
            while u <= ub + 1e-9 {
                let mut z = js_max(z_floor, z_least);
                while z <= z_top + 1e-9 {
                    // Just past the face and a step past it: the collision shape's images are half-meter pixels, so a
                    // sliver of it may lie between the two.
                    if in_poly(poly, u, z) {
                        let from = f.point(u, at - n * 0.1, z);
                        if self.air(s, from, f.point(u, at + n * 0.05, z))? || self.air(s, from, f.point(u, at + n * self.step, z))? {
                            hits += 1;
                        }
                    }
                    z += self.gap;
                }
                u += self.gap;
            }
        }
        Ok(hits)
    }

    /// Steps up out of the mouth's top that join onto air.
    fn top_hits(&self) -> Result<usize, SohError> {
        let (f, gap) = (self.f, self.gap);
        let over = self.top + self.slack;
        self.cap_hits(&mut |s, w, _| {
            let mut hits = 0;
            let mut u = js_min(self.join_at, self.outer) + gap / 2.0;
            while u < js_max(self.join_at, self.outer) {
                let from = f.point(u, w, over - 0.1);
                if self.air(s, from, f.point(u, w, over + 0.05))? || self.air(s, from, f.point(u, w, over + self.step))? {
                    hits += 1;
                }
                u += gap;
            }
            Ok(hits)
        })
    }

    /// Steps out of the mouth's outer end that join onto air.
    fn outer_hits(&self) -> Result<usize, SohError> {
        let (f, gap, outer) = (self.f, self.gap, self.outer);
        self.cap_hits(&mut |s, w, z_floor| {
            let mut hits = 0;
            let mut z = js_max(z_floor, self.low) + gap / 2.0;
            while z < js_min(self.top, self.ground + self.abs(BAND_FT)) {
                let from = f.point(f.out(outer, -0.1), w, z);
                if self.air(s, from, f.point(f.out(outer, 0.05), w, z))? || self.air(s, from, f.point(f.out(outer, self.step), w, z))? {
                    hits += 1;
                }
                z += gap;
            }
            Ok(hits)
        })
    }

    fn cap_hits(&self, at: &mut dyn FnMut(&DesignState, f64, f64) -> Result<usize, SohError>) -> Result<usize, SohError> {
        let mut hits = 0;
        let (a0, a1) = (self.across[0] - self.pad, self.across[1] + self.pad);
        for s in [landed_state(), flight_state()] {
            let z_floor = self.floor_of(s)?;
            let mut w = a0 + self.gap / 2.0;
            while w < a1 {
                hits += at(s, w, z_floor)?;
                w += self.gap;
            }
        }
        Ok(hits)
    }

    fn grow(&mut self, label: &str, hits: &dyn Fn(&Self) -> Result<usize, SohError>, widen: &dyn Fn(&mut Self)) -> Result<(), SohError> {
        let first = hits(self)?;
        let (mut n, mut by) = (first, 0.0);
        while n > 0 && by < self.max_grow {
            widen(self);
            by += self.step;
            n = hits(self)?;
        }
        if by > 0.0 || n > 0 {
            self.log.push(format!("ramp {label}: grown {} ft ({first} steps onto air before, {n} after)", to_fixed(by, 2)));
        }
        Ok(())
    }

    /// Fewer parts where the collision shape allows: two neighbors become one, as wide as the wider on each side, when
    /// `clean` says that is clean too.
    fn joined(list: &mut Vec<VoidPiece>, clean: &dyn Fn(f64, f64, &Vec2) -> Result<bool, SohError>) -> Result<(), SohError> {
        let mut merged = true;
        while merged && list.len() > 1 {
            merged = false;
            for i in 0..list.len() - 1 {
                let (a, b) = (&list[i], &list[i + 1]);
                let ac = [js_min(a.across[0], b.across[0]), js_max(a.across[1], b.across[1])];
                let (from, to) = (a.from, b.to);
                if !clean(from, to, &ac)? {
                    continue;
                }
                list.splice(i..i + 2, [VoidPiece { from, to, across: ac, profile: vec![] }]);
                merged = true;
                break;
            }
        }
        Ok(())
    }

    fn put_piece(list: &mut Vec<VoidPiece>, from: f64, to: f64, across: Vec2) {
        match list.last_mut() {
            Some(last) if last.across == across => last.to = to,
            _ => list.push(VoidPiece { from, to, across, profile: vec![] }),
        }
    }

    /// Each void's sides are grown a length of it at a time (PIECE_FT), so a void can stand wider where the collision
    /// shape beside it reaches further and stay narrow where widening it would only bare more of the hull's: a step out of
    /// a void into the hull's shape is blocked only where that shape runs on 2.3 ft past the step (AuScSilhouette3d::
    /// IsPathBlocked, OpenShoresMain@5972fc2 src/lib/math/auscsilhouette.cpp:114-148).
    fn pieces(&mut self, name: &str, poly: &[Vec2], from: f64, shut: bool) -> Result<Vec<VoidPiece>, SohError> {
        let (sgn, across, slack, step) = (self.f.sgn, self.across, self.slack, self.step);
        let length = (self.outer - from).abs();
        let n = js_max(1.0, js_round(length / PIECE_FT));
        let mut list = vec![];
        let mut i = 0.0;
        while i < n {
            let u0 = from + (sgn * length * i) / n;
            let u1 = from + (sgn * length * (i + 1.0)) / n;
            let sides = [Cell::new(0.0), Cell::new(0.0)];
            let at = [|by: f64, a: Vec2, slack: f64| a[0] - by - slack, |by: f64, a: Vec2, slack: f64| a[1] + by + slack];
            for (s, n) in [(0, -1), (1, 1)] {
                let label = format!("{name} {} side, {} to {}", side_name(n), to_fixed(u0, 1), to_fixed(u1, 1));
                let by = &sides[s];
                self.grow(&label, &|l| l.side_hits(poly, u0, u1, at[s](by.get(), across, slack), n, shut), &|_| by.set(by.get() + step))?;
            }
            Self::put_piece(&mut list, u0, u1, [at[0](sides[0].get(), across, slack), at[1](sides[1].get(), across, slack)]);
            i += 1.0;
        }
        Self::joined(&mut list, &|u0, u1, ac| Ok(self.side_hits(poly, u0, u1, ac[0], -1, shut)? == 0 && self.side_hits(poly, u0, u1, ac[1], 1, shut)? == 0))?;
        Ok(list)
    }

    /// Neighbors overlap by VOID_OVERLAP_FT, the narrower reaching into the wider (two voids that only touch leave the face
    /// between them in neither: build/clearances.ts voidOverlapFt), and each takes its part of the profile.
    fn shaped(&self, list: &[VoidPiece], poly: &[Vec2]) -> Vec<VoidPiece> {
        let narrower = |a: &VoidPiece, b: Option<&VoidPiece>| b.is_some_and(|b| a.across[0] >= b.across[0] && a.across[1] <= b.across[1]);
        let one = |(i, p): (usize, &VoidPiece)| {
            let lo = if narrower(p, i.checked_sub(1).map(|i| &list[i])) { self.f.out(p.from, -VOID_OVERLAP_FT) } else { p.from };
            let hi = if narrower(p, list.get(i + 1)) { self.f.out(p.to, VOID_OVERLAP_FT) } else { p.to };
            VoidPiece { profile: clip_along(poly, js_min(lo, hi), js_max(lo, hi)), ..p.clone() }
        };
        list.iter().enumerate().map(one).collect()
    }

    /// Where the side voids end: just past the join plane, in the mouth.
    fn side_to(&self) -> f64 {
        self.f.out(self.join_at, VOID_OVERLAP_FT)
    }

    fn side_profile(&self) -> Vec<Vec2> {
        let (f, from, to) = (self.f, self.door_out, self.side_to());
        let up = |u: f64| z_on(f, &self.spec.room_top, u) + self.pad;
        let mut poly = vec![[from, self.low], [to, self.low], [to, up(to)]];
        poly.extend(self.spec.room_top.iter().rev().filter(|p| f.past(p[0], from) > 0.0 && f.past(to, p[0]) > 0.0).map(|p| [p[0], p[1] + self.pad]));
        poly.push([from, up(from)]);
        poly
    }

    fn side_across(&self, n: Side, by: f64) -> Vec2 {
        if n > 0 {
            [self.room_across[1] - self.lap, self.across[1] + self.pad + by]
        } else {
            [self.across[0] - self.pad - by, self.room_across[0] + self.lap]
        }
    }

    fn side_pieces(&mut self, n: Side) -> Result<Vec<VoidPiece>, SohError> {
        let (sgn, from, step) = (self.f.sgn, self.door_out, self.step);
        let poly = self.side_profile();
        let far = usize::from(n > 0);
        let length = (self.side_to() - from).abs();
        let m = js_max(1.0, js_round(length / PIECE_FT));
        let mut list = vec![];
        let mut i = 0.0;
        while i < m {
            let u0 = from + (sgn * length * i) / m;
            let u1 = from + (sgn * length * (i + 1.0)) / m;
            let by = Cell::new(0.0);
            let label = format!("side void {} side, {} to {}", side_name(n), to_fixed(u0, 1), to_fixed(u1, 1));
            self.grow(&label, &|l| l.side_hits(&poly, u0, u1, l.side_across(n, by.get())[far], n, false), &|_| by.set(by.get() + step))?;
            Self::put_piece(&mut list, u0, u1, self.side_across(n, by.get()));
            i += 1.0;
        }
        Self::joined(&mut list, &|u0, u1, ac| Ok(self.side_hits(&poly, u0, u1, ac[far], n, false)? == 0))?;
        Ok(list)
    }

    fn lay_sides(&mut self, needed: &[Side]) -> Result<Vec<VoidPiece>, SohError> {
        let mut out = vec![];
        for n in [-1, 1] {
            if needed.contains(&n) {
                let list = self.side_pieces(n)?;
                out.extend(self.shaped(&list, &self.side_profile()));
            }
        }
        if !out.is_empty() {
            out.push(self.under_floor());
        }
        Ok(out)
    }

    /// The hull void under the ramp's floor, laid with the side voids: from the shut door to the mouth, between the side voids (whose inner sides
    /// reach into it), its top just inside the room void. The floor is a barrier tied to the door, which stops nobody (geometry/obstruction.rs
    /// barrier_gate_open), so a person beside the ramp walks into its body; in this void they stay out of the ship there, on the ground.
    fn under_floor(&self) -> VoidPiece {
        let (f, from, to) = (self.f, self.door_out, self.side_to());
        let below = ROOM_FLOOR_BELOW_FT - self.lap;
        let top = |u: f64| [u, z_on(f, &self.spec.surface, u) - below];
        let mut profile = vec![[from, self.low], [to, self.low], top(to)];
        profile.extend(self.spec.surface.iter().rev().filter(|p| f.past(p[0], from) > 0.0 && f.past(to, p[0]) > 0.0).map(|p| top(p[0])));
        profile.push(top(from));
        VoidPiece { from, to, across: self.room_across, profile }
    }
}

/// Under the hull at the ramp's top end: from the floor's padding past its inner end (spec.surface's first point) to just
/// past the shut door's outer face, across the ramp and its side voids, up to just under the hull's lowest point there, the
/// doorway's room void and the ramp's room void (so it opens no hull plating and no room).
struct HeelRoom {
    from: f64,
    to: f64,
    /// What the heel stays under wherever it lies.
    under: f64,
    /// Points of the hulls over the heel's length: across, and the heel's top under each.
    hull: Vec<Vec2>,
}

impl HeelRoom {
    fn of(l: &Laying<'_>, doorway: &Part, door_low: f64, floor_at: &dyn Fn(f64) -> f64) -> HeelRoom {
        let (f, s0) = (l.f, l.spec.surface[0][0]);
        let (from, to) = (f.out(s0, -l.pad), f.out(l.door_out, l.lap));
        let doorway_low = list_mesh(doorway).map_or(f64::INFINITY, |m| least(m.shape.pos.view().iter().map(|q| q[2])));
        let under = least([doorway_low, door_low, floor_at(to), floor_at(s0)]) - l.lap;
        let (lo, hi) = (js_min(from, to), js_max(from, to));
        let mut hull = vec![];
        for p in live_parts(l.d).iter().filter(|p| p.ty == HULL) {
            let Some(m) = list_mesh(p) else { continue };
            for t in triangles_of(m) {
                sampled(&t, &mut |q| {
                    let q = f.of_ship(&q);
                    if q[f.axis] >= lo && q[f.axis] <= hi {
                        hull.push([q[f.across()], q[2] - l.lap]);
                    }
                    false
                });
            }
        }
        HeelRoom { from, to, under, hull }
    }

    fn top(&self, ac: &Vec2) -> f64 {
        self.hull.iter().filter(|q| q[0] >= ac[0] && q[0] <= ac[1]).fold(self.under, |z, q| js_min(z, q[1]))
    }

    /// The heel, across the ramp and its side voids; empty where the hull comes down too low for one.
    fn heel(&self, l: &Laying<'_>, sides: &[VoidPiece]) -> Vec<VoidPiece> {
        let ac = [
            sides.iter().fold(l.across[0] - l.pad, |n, p| js_min(n, p.across[0])),
            sides.iter().fold(l.across[1] + l.pad, |n, p| js_max(n, p.across[1])),
        ];
        let z = self.top(&ac);
        if !(z > l.low + l.step) {
            return vec![];
        }
        vec![VoidPiece { from: self.from, to: self.to, across: ac, profile: boxed(self.from, self.to, l.low, z) }]
    }
}

/// Lays out a ramp for hull door `hatch` of design `d` (see BoardingRampSpec and addBoardingRamp), measuring the mouth
/// and the shut-state void against the design's collision shape as it stands: add the ramp after the hull, the rooms, the
/// doors and the landing gear. Pure. Throws SohError for a door that isn't a hull door with its doorway voids.
pub fn plan_boarding_ramp(d: &Arc<Design>, hatch: PartId, spec: &Value) -> Result<RampPlan, SohError> {
    Ok(planned(d, hatch, spec, None)?.0)
}

fn planned(d: &Arc<Design>, hatch: PartId, given: &Value, turn: Option<Turn>) -> Result<(RampPlan, BoardingRampSpec), SohError> {
    let what = &format!("can't lay a boarding ramp for door {hatch}");
    let no = |s: String| SohError::new(format!("{what}: {s}"));
    let Some(door) = d.parts.held(hatch).filter(|p| p.ty == DOOR && matches!(p.body, PartBody::State(_))) else {
        return Err(no(format!("part {hatch} is not a door")));
    };
    let (spec, bounds) = check_spec(d, given, turn, what)?;
    let f = Frame::of(spec.out, turn);
    let k = bounds.k;
    let abs = |ft: f64| ft / k;
    let ground = match spec.ground {
        Some(g) => g,
        None => landed_ground(d)?.ok_or_else(|| no(NO_GROUND.to_owned()))?,
    };
    check_reach(f, &spec, &bounds, ground, what)?;
    let cpts = closed_points(door, f)?;
    if cpts.is_empty() {
        return Err(no("the door has no Closed state".to_owned()));
    }
    let ax = f.across();
    let across = spec.across.unwrap_or_else(|| [least(cpts.iter().map(|p| p[ax])), most(cpts.iter().map(|p| p[ax]))]);
    let sill = least(cpts.iter().map(|p| p[2]));
    // R5: the shut-state void starts outside the shut door. A void tied to the Closed state that reaches into the shut
    // door lets a walker through it: the game tests a step against the door only where the step is in no active void
    // (AuScParts::IsPathBlocked, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:5049-5082;
    // checks/diagnostics-shut-door.ts).
    let along = cpts.iter().map(|p| p[f.axis]);
    let door_out = if f.sgn > 0.0 { most(along) } else { least(along) };
    if !(f.past(spec.shut_inner, door_out) > 0.0) {
        return Err(no(format!(
            "shutInner {} is inside the shut door, which runs out to {} along {}: the shut-state void must start outside the shut door, or the door won't stop anyone with it shut",
            to_js_string(spec.shut_inner),
            fmt(door_out),
            f.name()
        )));
    }
    // The barrier: the surface, carried on along its last slope to BELOW_GROUND_FT under the ground, closed by an upright
    // face at the sill and a flat bottom.
    let foot_at = reach_down(&spec.surface, ground, what)?;
    let bottom = ground - BELOW_GROUND_FT;
    let end_at = reach_down(&spec.surface, bottom, what)?;
    let s0 = spec.surface[0];
    let mut barrier: Vec<Vec2> = spec.surface.iter().copied().filter(|p| f.past(end_at, p[0]) > 0.0 && p[1] > bottom).collect();
    barrier.extend([[end_at, bottom], [s0[0], bottom]]);
    // The room void: from roomInner to just past the foot, its floor ROOM_FLOOR_BELOW_FT under the surface, its top roomTop.
    let inner = spec.room_inner;
    let room_outer = f.out(foot_at, ROOM_PAST_GROUND_FT);
    let floor_at = |u: f64| z_on(f, &spec.surface, u) - ROOM_FLOOR_BELOW_FT;
    let top_at = |u: f64| z_on(f, &spec.room_top, u);
    let between = |p: &&Vec2| f.past(p[0], inner) > 0.0 && f.past(room_outer, p[0]) > 0.0;
    let tops: Vec<Vec2> = spec.room_top.iter().filter(between).copied().collect();
    let floors: Vec<Vec2> = spec.surface.iter().filter(between).copied().collect();
    if !(f.past(room_outer, inner) > 0.0) {
        return Err(no(format!("spec.roomInner {} must lie inward of where the room void ends, {} (just past the foot)", to_js_string(inner), fmt(room_outer))));
    }
    for u in std::iter::once(inner).chain(tops.iter().chain(&floors).map(|p| p[0])).chain([room_outer]) {
        if !(top_at(u) > floor_at(u)) {
            return Err(no(format!(
                "spec.roomTop must stay above the room void's floor ({} ft under spec.surface) from roomInner to the foot; at {} {} it is at z {}, the floor at {}",
                to_js_string(ROOM_FLOOR_BELOW_FT),
                f.name(),
                fmt(u),
                fmt(top_at(u)),
                fmt(floor_at(u))
            )));
        }
    }
    let mut room = vec![[inner, floor_at(inner)]];
    room.extend(floors.iter().map(|p| [p[0], p[1] - ROOM_FLOOR_BELOW_FT]));
    room.extend([[room_outer, floor_at(room_outer)], [room_outer, top_at(room_outer)]]);
    room.extend(tops.iter().rev());
    room.push([inner, top_at(inner)]);
    let room_across = [across[0] + ROOM_SIDE_INSET_FT, across[1] - ROOM_SIDE_INSET_FT];
    let join_at = join_of(f, foot_at, k);
    // The mouth: from the join plane out past the barrier's padded end and the crew path's outside end, from under the
    // barrier's padded bottom up past the room void's padded top, beside the barrier past its padding; then grown.
    let pad = abs(MARGIN_FT + SLACK_FT);
    let crew_end = crew_end_of(f, foot_at, k);
    let (past_floor, past_crew) = (f.out(end_at, pad), f.out(crew_end, PATH_INSIDE_MOUTH_FT));
    let mut l = Laying {
        d,
        f,
        spec: &spec,
        what,
        k,
        ground,
        across,
        room_across,
        door_out,
        foot_at,
        join_at,
        barrier,
        room,
        pad,
        low: bottom - abs(MARGIN_FT + 2.0 * SLACK_FT),
        step: abs(STEP_FT),
        gap: abs(SAMPLE_FT),
        slack: abs(SLACK_FT),
        lap: abs(SIDE_OVERLAP_FT),
        max_grow: abs(MAX_GROW_FT),
        trial: d.clone(),
        outer: if f.past(past_floor, past_crew) > 0.0 { past_floor } else { past_crew },
        top: top_at(room_outer),
        log: vec![],
    };
    // The shut-state void's top checked against its bottom before any measuring (this refuses, naming spec.shutTop).
    l.shut_profile()?;
    // Measure on the design with the ramp's barrier and room void in place (they shape the collision model) and the door's
    // own hull void out of the way. The design is measured as it will be: scaled by laterScale (the collision margins don't
    // scale, the parts do).
    // Which sides need a side void (R10): the ramp laid without them, with a mouth the collision margin and slack wider than
    // the barrier each side and no shut-state void, walked with ramp-side-step's test and with ramp-boarding-air's walks in
    // from the side, as it will be (scaled by laterScale). A side with a step off the ramp onto air, or a join onto air
    // beside the ramp short of the join plane, gets one; a ramp whose sides already stop both (the hull's own shape beside
    // it, say) gets none. The final check below can still add one.
    let mid_across = (across[0] + across[1]) / 2.0;
    let mut needed: Vec<Side> = vec![];
    let add = |all: &mut Vec<Side>, n: Side| {
        if !all.contains(&n) {
            all.push(n);
        }
    };
    let side_of_dir = |x: &RampSideStep| -> Side { if f.of_ship(&[x.dir[0], x.dir[1], 0.0])[ax] > 0.0 { 1 } else { -1 } };
    let side_of_point = |q: &Vec3| -> Side { if q[ax] >= mid_across { 1 } else { -1 } };
    let beside_ramp = |q: &Vec3| f.past(join_at, q[f.axis]) > 0.0;
    let strafe_beside = |x: &RampAirStep| {
        let q = f.of_ship(&unscaled(&x.q, k));
        (x.how == RampAirStepHow::Strafe && beside_ramp(&q)).then(|| side_of_point(&q))
    };
    let across_name = ["x", "y"][ax];
    {
        let mouth = vec![VoidPiece { from: join_at, to: l.outer, across: [across[0] - pad, across[1] + pad], profile: l.mouth_profile() }];
        let probe = Pieces { mouth, ..Pieces::default() }.plan(&l);
        let laid = lay_ramp(d, hatch, f, &probe, &spec)?;
        let t = later_scaled(laid.design, k)?;
        let g = landed_ground(&t)?.unwrap_or(ground * k);
        let steps = ramp_side_step_air(&t, hatch, g, Some(RAMP_CHECK_MAX as f64))?;
        let joins: Vec<Side> = ramp_air(&t, hatch, g, Some(RAMP_CHECK_MAX as f64))?.iter().filter_map(strafe_beside).collect();
        steps.iter().map(side_of_dir).chain(joins.iter().copied()).for_each(|n| add(&mut needed, n));
        if !needed.is_empty() {
            let mut why = vec![];
            if !steps.is_empty() {
                why.push(format!("{} side step{} off the ramp onto air", at_least(steps.len()), plural_s(steps.len())));
            }
            if !joins.is_empty() {
                why.push(format!("{} join{} onto air walking up to it from the side", joins.len(), plural_s(joins.len())));
            }
            let mut sorted = needed.clone();
            sorted.sort_unstable();
            l.log.push(format!("ramp: a hull void beside the ramp on the {} {across_name} side{}: without, {}", side_names(&sorted), if needed.len() > 1 { "s" } else { "" }, why.join(" and ")));
        }
    }
    l.trial = trial_design(d, door, f, &l)?;
    l.grow("mouth top", &|l| l.top_hits(), &|l| l.top += l.step)?;
    l.grow("mouth outer end", &|l| l.outer_hits(), &|l| l.outer = l.f.out(l.outer, l.step))?;
    // Outside the hull's extents (hulls and gear, grown by 2 ft) the game blocks no step at all, not even at a barrier
    // (AuScParts::IsPathBlocked, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:4961-4965, 5017-5024): a ramp
    // reaching past them can be walked into from anywhere there, so say so.
    for s in [landed_state(), flight_state()] {
        let b = hull_box(&l.trial, s)?;
        let ends = [f.point(end_at, across[0], bottom), f.point(f.out(foot_at, -1.0), across[1], ground)];
        if ends.iter().any(|p| (0..2).any(|i| p[i] * k < b.min[i] || p[i] * k > b.max[i])) {
            let gear = if s.gear == GearIs::Extended { "extended" } else { "retracted" };
            l.log.push(format!("ramp: the ramp reaches past the hull's extents grown by 2 ft with the gear {gear}, where the game blocks no step, not even at the barrier: give the hull something over it"));
        }
    }
    let profile = l.mouth_profile();
    let mut mouth = l.pieces("mouth", &profile, join_at, false)?;
    let profile = l.shut_profile()?;
    let mut shut = l.pieces("shut-state void", &profile, spec.shut_inner, true)?;
    l.top += l.slack;
    let mut p = Pieces { mouth: l.shaped(&mouth, &l.mouth_profile()), shut: l.shaped(&shut, &l.shut_profile()?), ..Pieces::default() };
    // The switches at hand height (SWITCH_HEIGHT_FT): inside over the door's sill, outside over the ground.
    let hand = abs(SWITCH_HEIGHT_FT);
    let sw = spec.switches.clone().unwrap_or_default();
    p.switches = RampPlanSwitches { inside: sw.inside.map(|s| f.to_ship(&[s[0], s[1], sill + hand])), outside: sw.outside.map(|s| f.to_ship(&[s[0], s[1], ground + hand])) };
    p.path = crew_nodes(f, &spec, k, foot_at, &across, ground);
    // The side voids and the heel (R10, SIDE_OVERLAP_FT), on the sides that need them: from the shut door's outer face to
    // the join plane and on into the mouth, from the mouth's bottom to the collision margin over the room void's top,
    // reaching into the room void; each side grown out a length of it at a time (PIECE_FT), as the mouth's are, until no
    // step out of it joins onto air.
    let (doorway, _) = doorway_voids(d, door)?;
    let under = HeelRoom::of(&l, doorway, sill, &floor_at);
    p.sides = l.lay_sides(&needed)?;
    // The ramp as laid, checked with the checks' own tests: ramp-boarding-air (steps out of the voids, walks in and walks up
    // to the ramp from the side), door-shut-void-passes and ramp-side-step, on the design as it will be (scaled by
    // laterScale). Where the air test still finds a step, the void side, outer end, top or heel end it lands past is grown a
    // step and the ramp checked again, up to MAX_GROW_FT past where the growth above left it. A join onto air beside the
    // ramp, or a side step off it, on a side with no side void gives that side one, and the voids are laid again. What can't
    // be cleaned is logged, with where, and returned: the builder never says clean where its checks would disagree.
    let check = |l: &Laying<'_>, p: &Pieces| -> Result<Found, SohError> {
        let laid = lay_ramp(d, hatch, f, &p.plan(l), &spec)?;
        let t = later_scaled(laid.design, k)?;
        let g = landed_ground(&t)?.unwrap_or(ground * k);
        let doors: JsSet<u32> = std::iter::once(u32::from(hatch.0)).collect();
        Ok(Found {
            air: ramp_air(&t, hatch, g, Some(RAMP_CHECK_MAX as f64))?,
            passages: shut_door_passages(&t, Some(1.0), Some(&doors))?.len(),
            side: ramp_side_step_air(&t, hatch, g, Some(RAMP_CHECK_MAX as f64))?,
            pieces: laid.pieces,
        })
    };
    // Which way across a side void lies from the ramp's middle; 0 for the void under the floor, which lies on both.
    let side_sign = |p: &VoidPiece| -> Side {
        if p.across[0] < mid_across && p.across[1] > mid_across {
            0
        } else if p.across[0] >= mid_across {
            1
        } else {
            -1
        }
    };
    // Beside the shut door the shut-state void may run in as far as the hull, where nothing but the padding of the ramp's floor holds a person: the
    // hull's own shape, an image of half-meter pixels, can end short of there on a wall askew to them. From the door's own side out to the void's,
    // so never into the leaf (R5); to the outermost place of the hull there.
    let door_across = [least(cpts.iter().map(|p| p[ax])), most(cpts.iter().map(|p| p[ax]))];
    let beside_door = |l: &Laying<'_>, void: &VoidPiece, n: Side| -> Option<VoidPiece> {
        let across = if n > 0 { [door_across[1] + l.lap, void.across[1]] } else { [void.across[0], door_across[0] - l.lap] };
        if !(across[1] - across[0] > l.lap) {
            return None;
        }
        let from = f.point(spec.shut_inner, 0.0, 0.0);
        let inward = sub(&f.point(f.out(spec.shut_inner, -1.0), 0.0, 0.0), &from);
        let mut inner: Option<f64> = None;
        for m in live_parts(d).iter().filter(|p| p.ty == HULL).filter_map(|p| list_mesh(p)) {
            for i in 0..=8 {
                for h in 0..=10 {
                    let at = f.point(spec.shut_inner, across[0] + (across[1] - across[0]) * f64::from(i) / 8.0, ground + abs(BAND_FT) * (f64::from(h) + 0.5) / 11.0);
                    let Some(hit) = find_nearest_face(m, &at, &inward) else { continue };
                    let u = f.of_ship(&hit.loc)[f.axis];
                    inner = Some(inner.map_or(u, |x| if f.past(u, x) > 0.0 { u } else { x }));
                }
            }
        }
        let inner = inner.filter(|u| (l.lap..=abs(MARGIN_FT)).contains(&f.past(spec.shut_inner, *u)))?;
        let to = f.out(spec.shut_inner, l.lap);
        Some(VoidPiece { from: inner, to, across, profile: boxed(inner, to, l.low, z_on(f, &spec.shut_top, spec.shut_inner)) })
    };
    let mut may_beside_door = true;
    let nearest = |list: &[VoidPiece], dist: &dyn Fn(&VoidPiece) -> f64| (0..list.len()).fold(0, |b, j| if dist(&list[j]) < dist(&list[b]) { j } else { b });
    let mut grown: JsMap<String, f64> = JsMap::new();
    let mut found = check(&l, &p)?;
    for pass in 0..2 {
        for _ in 0..RAMP_CHECK_ROUNDS {
            if found.air.is_empty() {
                break;
            }
            let mut done: JsSet<String> = JsSet::new();
            for hit in &found.air {
                let q = f.of_ship(&unscaled(&hit.q, k));
                let (along, acr, z) = (q[f.axis], q[ax], q[2]);
                let shut_hit = hit.s.doors == DoorsAre::Closed;
                let by_id = hit.v.as_ref().and_then(|v| found.pieces.iter().rfind(|x| x.id == v.id)).map(|x| match x.which {
                    // The plan has those beside the door after the shut-state void's own.
                    VoidKind::Shut if x.i >= shut.len() => (VoidKind::BesideDoor, x.i - shut.len()),
                    which => (which, x.i),
                });
                let (which, i) = by_id.unwrap_or_else(|| {
                    if !shut_hit && beside_ramp(&q) && p.sides.iter().any(|v| side_sign(v) == side_of_point(&q)) {
                        // Beside the ramp, on a side with a side void: the heel when inward of the door, else the nearest
                        // piece along.
                        if !p.heel.is_empty() && f.past(door_out, along) > 0.0 {
                            return (VoidKind::Heel, 0);
                        }
                        let dist = |v: &VoidPiece| if side_sign(v) == side_of_point(&q) { gap_along(v, along) } else { f64::INFINITY };
                        return (VoidKind::Side, nearest(&p.sides, &dist));
                    }
                    let (which, list) = if shut_hit { (VoidKind::Shut, &shut) } else { (VoidKind::Mouth, &mouth) };
                    (which, nearest(list, &|v| gap_along(v, along)))
                });
                let v = match which {
                    VoidKind::Mouth => &mouth[i],
                    VoidKind::Shut => &shut[i],
                    VoidKind::Side => &p.sides[i],
                    VoidKind::Heel => &p.heel[i],
                    VoidKind::ShutHeel => p.shut_heel.as_ref().expect("a shut heel was laid"),
                    VoidKind::BesideDoor => &p.beside_door[i],
                };
                let name = which.name();
                // Out of the end of a wide piece, along the ramp, a step lands beside the narrower one there. That one passed its own test, as a step
                // sideways is blocked by what lies further on, and this step isn't. So it is the narrower one that has to be as wide.
                let beside_narrower = |kinds: &[VoidKind]| -> Option<(String, Grow)> {
                    let n = side_of_point(&q);
                    kinds.iter().find_map(|kind| {
                        let list = match kind {
                            VoidKind::Mouth => &mouth,
                            VoidKind::Shut => &shut,
                            _ => &p.sides,
                        };
                        list.iter().enumerate().find_map(|(j, x)| {
                            if gap_along(x, along) > 1e-9 || (*kind == VoidKind::Side && side_sign(x) != n) {
                                return None;
                            }
                            let (past, by) = if n > 0 { (acr >= x.across[1] - 0.02, v.across[1] - x.across[1]) } else { (acr <= x.across[0] + 0.02, x.across[0] - v.across[0]) };
                            let key = || format!("{}, {} to {} {} side", kind.name(), to_fixed(x.from, 1), to_fixed(x.to, 1), side_name(n));
                            (past && by > 1e-9).then(|| (key(), Grow::Narrower(*kind, j, n, by)))
                        })
                    })
                };
                let spot = format!("{name}, {} to {}", to_fixed(v.from, 1), to_fixed(v.to, 1));
                let (key, how) = match which {
                    // Only a side void's outer side grows: its inner side is in the room void. The void under the floor grows on a side with
                    // no side void. A step out of its inner end lands under the hull, the heel's business.
                    VoidKind::Side => {
                        let n = side_sign(v);
                        if n >= 0 && acr >= v.across[1] - 0.02 {
                            (format!("{spot} high side"), Grow::High)
                        } else if n <= 0 && acr <= v.across[0] + 0.02 {
                            (format!("{spot} low side"), Grow::Low)
                        } else if f.past(door_out, along) >= -0.05 && !p.heel.is_empty() {
                            ("heel inner end".to_owned(), Grow::HeelInner)
                        } else if f.past(door_out, along) >= -0.05 && z < under.top(&v.across) {
                            ("heel".to_owned(), Grow::HeelAgain)
                        } else if let Some(x) = beside_narrower(&[VoidKind::Side, VoidKind::Mouth]) {
                            x
                        } else {
                            continue;
                        }
                    }
                    // The heel's pieces grow out together: its outer sides, and the inner end of the piece across the whole width.
                    VoidKind::Heel | VoidKind::ShutHeel => {
                        let all = if which == VoidKind::Heel { &p.heel[..] } else { std::slice::from_ref(v) };
                        let (hi, lo) = (most(all.iter().map(|x| x.across[1])), least(all.iter().map(|x| x.across[0])));
                        if acr >= hi - 0.02 {
                            (format!("{name} high side"), Grow::AllHigh(which, hi))
                        } else if acr <= lo + 0.02 {
                            (format!("{name} low side"), Grow::AllLow(which, lo))
                        } else if f.past(all[0].from, along) >= -0.05 {
                            (format!("{name} inner end"), Grow::AllInner(which))
                        } else {
                            // Its top: under the hull, not grown.
                            continue;
                        }
                    }
                    // Out of the shut-state void's inner end, which stays short of the shut door (R5), under the hull: a heel there.
                    VoidKind::Shut if i == 0 && f.past(spec.shut_inner, along) >= -0.05 && p.shut_heel.is_none() => {
                        let zt = under.top(&v.across);
                        if zt > z + 0.05 {
                            let to = f.out(spec.shut_inner, l.lap);
                            ("shut-state heel".to_owned(), Grow::NewShutHeel(VoidPiece { from: under.from, to, across: v.across, profile: boxed(under.from, to, l.low, zt) }))
                        } else {
                            // The hull comes down in front of it: no room for a heel, but there may be some beside the door.
                            let n = side_of_point(&q);
                            if !may_beside_door || p.beside_door.iter().any(|x| side_sign(x) == n) {
                                continue;
                            }
                            let Some(x) = beside_door(&l, v, n).filter(|x| acr > x.across[0] && acr < x.across[1]) else { continue };
                            (format!("beside the shut door, {} side", side_name(n)), Grow::NewBesideDoor(x))
                        }
                    }
                    // As wide as the shut-state void they run in from, and wider with it. Their inner end is at the hull.
                    VoidKind::BesideDoor => {
                        let spot = format!("{}, {} to {}", VoidKind::Shut.name(), to_fixed(shut[0].from, 1), to_fixed(shut[0].to, 1));
                        match side_sign(v) {
                            1 if acr >= v.across[1] - 0.02 => (format!("{spot} high side"), Grow::Narrower(VoidKind::Shut, 0, 1, l.step)),
                            -1 if acr <= v.across[0] + 0.02 => (format!("{spot} low side"), Grow::Narrower(VoidKind::Shut, 0, -1, l.step)),
                            _ => continue,
                        }
                    }
                    VoidKind::Mouth | VoidKind::Shut => {
                        if acr >= v.across[1] - 0.02 {
                            (format!("{spot} high side"), Grow::High)
                        } else if acr <= v.across[0] + 0.02 {
                            (format!("{spot} low side"), Grow::Low)
                        } else if f.past(along, l.outer) >= -0.05 {
                            ("outer end".to_owned(), Grow::OuterEnd)
                        } else if which == VoidKind::Mouth && z >= l.top - 0.05 {
                            ("mouth top".to_owned(), Grow::Top)
                        } else if let Some(x) = beside_narrower(if which == VoidKind::Mouth { &[VoidKind::Mouth, VoidKind::Side] } else { &[VoidKind::Shut] }) {
                            x
                        } else {
                            // The join plane, the shut-state void's inner end or its top: not grown (R3, R5).
                            continue;
                        }
                    }
                };
                let by = grown.get(&key).copied().unwrap_or(0.0);
                if done.has(&key) || by + l.step > l.max_grow + 1e-9 {
                    continue;
                }
                let step = if let Grow::Narrower(_, _, _, wider) = how { js_min(js_max(wider, l.step), l.max_grow - by) } else { l.step };
                done.add(key.clone());
                grown.set(key, by + step);
                match how {
                    Grow::High | Grow::Low => {
                        let list = match which {
                            VoidKind::Mouth => &mut mouth,
                            VoidKind::Shut => &mut shut,
                            _ => &mut p.sides,
                        };
                        if matches!(how, Grow::High) { list[i].across[1] += step } else { list[i].across[0] -= step }
                    }
                    Grow::Narrower(kind, j, n, _) => {
                        let x = match kind {
                            VoidKind::Mouth => &mut mouth[j],
                            VoidKind::Shut => &mut shut[j],
                            _ => &mut p.sides[j],
                        };
                        if n > 0 { x.across[1] += step } else { x.across[0] -= step }
                    }
                    Grow::HeelInner => p.heel[0].from = f.out(p.heel[0].from, -step),
                    Grow::HeelAgain => p.heel = under.heel(&l, &p.sides),
                    Grow::AllHigh(w, hi) => p.heels(w).iter_mut().filter(|x| x.across[1] == hi).for_each(|x| x.across[1] += step),
                    Grow::AllLow(w, lo) => p.heels(w).iter_mut().filter(|x| x.across[0] == lo).for_each(|x| x.across[0] -= step),
                    Grow::AllInner(w) => {
                        let x = &mut p.heels(w)[0];
                        x.from = f.out(x.from, -step);
                    }
                    Grow::NewShutHeel(v) => p.shut_heel = Some(v),
                    Grow::NewBesideDoor(v) => p.beside_door.push(v),
                    Grow::OuterEnd => {
                        l.outer = f.out(l.outer, step);
                        for list in [&mut mouth, &mut shut] {
                            if let Some(last) = list.last_mut() {
                                last.to = l.outer;
                            }
                        }
                    }
                    Grow::Top => l.top += step,
                }
            }
            if done.is_empty() {
                break;
            }
            p.mouth = l.shaped(&mouth, &l.mouth_profile());
            p.shut = l.shaped(&shut, &l.shut_profile()?);
            let sides = l.side_profile();
            for v in p.sides.iter_mut().filter(|v| side_sign(v) != 0) {
                v.profile = clip_along(&sides, js_min(v.from, v.to), js_max(v.from, v.to));
            }
            for h in p.heel.iter_mut().chain(&mut p.shut_heel) {
                h.profile = boxed(h.from, h.to, l.low, h.profile[2][1]);
            }
            for x in &mut p.beside_door {
                if side_sign(x) > 0 { x.across[1] = shut[0].across[1] } else { x.across[0] = shut[0].across[0] }
            }
            found = check(&l, &p)?;
            if found.passages > 0 && !p.beside_door.is_empty() {
                // The shut door comes first.
                may_beside_door = false;
                p.beside_door.clear();
                for n in [1, -1] {
                    grown.delete(&format!("beside the shut door, {} side", side_name(n)));
                }
                found = check(&l, &p)?;
            }
        }
        // The sides with a join onto air beside the ramp, or a side step off it, and no side void yet.
        let mut more: Vec<Side> = vec![];
        found.side.iter().map(side_of_dir).chain(found.air.iter().filter_map(strafe_beside)).filter(|n| !needed.contains(n)).for_each(|n| add(&mut more, n));
        if more.is_empty() || pass > 0 {
            break;
        }
        needed.extend(&more);
        l.log.push(format!(
            "ramp: a hull void beside the ramp on the {} {across_name} side too: the voids as first laid still left a join onto air beside the ramp, or a side step off it",
            side_names(&more)
        ));
        p.sides = l.lay_sides(&needed)?;
        p.heel = vec![];
        found = check(&l, &p)?;
    }
    let mut log = std::mem::take(&mut l.log);
    if grown.delete(&"heel".to_owned()).is_some() {
        log.push("ramp: a heel under the hull at the ramp's top: steps out of the side voids' inner ends still joined onto air under the hull".to_owned());
    }
    if grown.delete(&"shut-state heel".to_owned()).is_some() {
        log.push("ramp: a heel under the hull tied to the shut state too: steps out of the shut-state void's inner end, which stays short of the shut door (R5), still joined onto air".to_owned());
    }
    let beside: Vec<Side> = [-1, 1].into_iter().filter(|n| grown.delete(&format!("beside the shut door, {} side", side_name(*n))).is_some()).collect();
    if !beside.is_empty() {
        log.push(format!("ramp: a hull void tied to the shut state beside the shut door on the {} {across_name} side{}, in to the hull: steps out of the shut-state void's inner end still joined onto air there", side_names(&beside), if beside.len() > 1 { "s" } else { "" }));
    }
    if !grown.is_empty() {
        let all: Vec<String> = grown.iter().map(|(key, by)| format!("{key} {} ft", to_fixed(*by, 2))).collect();
        log.push(format!("ramp: grown further where the checks' own tests still found steps onto air: {}", all.join(", ")));
    }
    let remaining: Vec<Vec3> = found.air.iter().map(|x| unscaled(&x.q, k)).collect();
    let spots = |qs: &[Vec3]| qs.iter().take(4).map(|q| format!("({})", q.map(|v| to_fixed(v, 2)).join(", "))).collect::<Vec<_>>().join(", ");
    if let Some(first) = found.air.first() {
        let how = match first.how {
            RampAirStepHow::Void => format!("out of hull void {}", first.v.as_ref().map_or_else(|| "undefined".to_owned(), |v| v.id.to_string())),
            RampAirStepHow::Walk => "on the walk in".to_owned(),
            RampAirStepHow::Strafe => "walking up to the ramp from the side".to_owned(),
        };
        log.push(format!(
            "ramp: NOT clean: the ramp-boarding-air note's test still finds {} step{} onto air (the first {how}, {}{}), at {} and so on, before the scale; the design will carry that note",
            at_least(found.air.len()),
            plural_s(found.air.len()),
            if first.s.gear == GearIs::Extended { "landed" } else { "in flight" },
            if first.s.doors == DoorsAre::Closed { ", door shut" } else { "" },
            spots(&remaining)
        ));
    }
    if found.passages > 0 {
        log.push(format!("ramp: NOT clean: with door {hatch} shut, its shut-state void lets a walker through it (door-shut-void-passes): start the void further out (shutInner)"));
    }
    let side_steps: Vec<Vec3> = found.side.iter().map(|x| unscaled(&x.q, k)).collect();
    if !side_steps.is_empty() {
        log.push(format!(
            "ramp: NOT clean: the ramp-side-step warning's test still finds {} side step{} off the ramp onto air{}, at {} and so on, before the scale; the design will carry that warning",
            at_least(side_steps.len()),
            plural_s(side_steps.len()),
            if found.side.iter().all(|x| x.s.gear != GearIs::Extended) { ", all in flight" } else { "" },
            spots(&side_steps)
        ));
    }
    // R4, R5 and R10 keep growing a void until it's clean, with no stop at the visible hull (review M-5): say where a void
    // now reaches into a hull's faces, which a walker in it can press into.
    let shut_heel: Vec<VoidPiece> = p.shut_heel.iter().cloned().collect();
    for (name, list) in [("mouth", &p.mouth), ("shut-state void", &p.shut), ("side voids", &p.sides), ("heel", &p.heel), ("shut-state heel", &shut_heel)] {
        if list.is_empty() {
            continue;
        }
        let into: Vec<String> = hulls_inside(d, f, list).iter().map(PartId::to_string).collect();
        if !into.is_empty() {
            let (reach, it) = if name == "side voids" { ("reach", "them") } else { ("reaches", "it") };
            log.push(format!("ramp: the {name} {reach} into the faces of hull {}: with {it} in force, a walker can press into that plating", into.join(", ")));
        }
    }
    let clean = found.air.is_empty() && found.passages == 0 && side_steps.is_empty();
    let plan = RampPlan { log, clean, remaining, side_steps, ..p.plan(&l) };
    Ok((plan, spec))
}

/// The crew path's nodes, at the generator's height over the walking surface: from the top of the stair to where it meets
/// the ground, then on to just past the join plane (crew_end_of).
fn crew_nodes(f: Frame, spec: &BoardingRampSpec, k: f64, foot_at: f64, across: &Vec2, ground: f64) -> Vec<Vec3> {
    let (h, mid) = (PATH_HEIGHT_FT / k, (across[0] + across[1]) / 2.0);
    let mut nodes: Vec<Vec3> = spec.surface[1..].iter().filter(|p| f.past(foot_at, p[0]) > 0.0).map(|p| f.point(p[0], mid, p[1] + h)).collect();
    nodes.extend([f.point(foot_at, mid, ground + h), f.point(crew_end_of(f, foot_at, k), mid, ground + h)]);
    nodes
}

/// The voids of a plan as they grow, each with its profile, and the rest the plan is given once.
#[derive(Default)]
struct Pieces {
    mouth: Vec<VoidPiece>,
    shut: Vec<VoidPiece>,
    sides: Vec<VoidPiece>,
    heel: Vec<VoidPiece>,
    shut_heel: Option<VoidPiece>,
    /// Beside the shut door, from the shut-state void's inner end in to the hull: one a side at most.
    beside_door: Vec<VoidPiece>,
    switches: RampPlanSwitches,
    path: Vec<Vec3>,
}

impl Pieces {
    fn heels(&mut self, which: VoidKind) -> &mut [VoidPiece] {
        if which == VoidKind::Heel { &mut self.heel } else { self.shut_heel.as_mut_slice() }
    }

    fn plan(&self, l: &Laying<'_>) -> RampPlan {
        RampPlan {
            ground: l.ground,
            foot_at: l.foot_at,
            join_at: l.join_at,
            across: l.across,
            barrier: l.barrier.clone(),
            room: l.room.clone(),
            room_across: l.room_across,
            sides: self.sides.clone(),
            heel: self.heel.clone(),
            shut_heel: self.shut_heel.clone(),
            mouth: self.mouth.clone(),
            shut: [&self.shut[..], &self.beside_door[..]].concat(),
            switches: self.switches.clone(),
            path: self.path.clone(),
            log: vec![],
            clean: false,
            remaining: vec![],
            side_steps: vec![],
        }
    }
}

/// The design scaled by `k` as it will be; the same one at 1.
fn later_scaled(d: Arc<Design>, k: f64) -> Result<Arc<Design>, SohError> {
    if k == 1.0 { Ok(d) } else { Ok(transform_design(&d, &scaling(&[k, k, k]))?.0) }
}

/// Points on a triangle about every 0.5 ft (its corners and a grid over it, at most 60 a side), until `at` says enough.
fn sampled([a, b, c]: &[Vec3; 3], at: &mut dyn FnMut(Vec3) -> bool) -> bool {
    let long = js_max(hypot3(b[0] - a[0], b[1] - a[1], b[2] - a[2]), hypot3(c[0] - a[0], c[1] - a[1], c[2] - a[2]));
    let n = js_max(1.0, js_min(60.0, (long / 0.5).ceil()));
    let count = n as u32;
    for i in 0..=count {
        for j in 0..=count - i {
            let (s, t) = (f64::from(i) / n, f64::from(j) / n);
            if at([0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * s + (c[k] - a[k]) * t)) {
                return true;
            }
        }
    }
    false
}

/// The hull parts of `d` whose faces have points inside one of the void pieces (more than 0.01 ft in from its sides and
/// ends): each triangle near a piece is sampled about every 0.5 ft.
fn hulls_inside(d: &Arc<Design>, f: Frame, list: &[VoidPiece]) -> Vec<PartId> {
    let ax = f.across();
    let inside = |p: Vec3| {
        let (u, w) = (p[f.axis], p[ax]);
        list.iter().any(|v| {
            u > js_min(v.from, v.to) + 0.01 && u < js_max(v.from, v.to) - 0.01 && w > v.across[0] + 0.01 && w < v.across[1] - 0.01 && in_poly(&v.profile, u, p[2])
        })
    };
    let (lo, hi) = (least(list.iter().map(|v| v.across[0])), most(list.iter().map(|v| v.across[1])));
    let (ulo, uhi) = (least(list.iter().map(|v| js_min(v.from, v.to))), most(list.iter().map(|v| js_max(v.from, v.to))));
    let clear = |t: &[Vec3; 3], a: usize, lo: f64, hi: f64| most(t.iter().map(|p| p[a])) < lo || least(t.iter().map(|p| p[a])) > hi;
    let reached = |p: &&Arc<Part>| {
        p.ty == HULL && list_mesh(p).is_some_and(|m| triangles_of(m).map(|t| t.map(|q| f.of_ship(&q))).any(|t| !clear(&t, ax, lo, hi) && !clear(&t, f.axis, ulo, uhi) && sampled(&t, &mut |q| inside(q))))
    };
    live_parts(d).iter().filter(reached).map(|p| p.id).collect()
}

/// The settings that tie a part to a state of door `hatch`.
fn tie(hatch: PartId, state: crate::format::parts::StateId) -> [(&'static str, SettingValue); 2] {
    [("assoc_part", SettingValue::Num(f64::from(hatch.0))), ("assoc_state", SettingValue::Num(f64::from(state.0)))]
}

fn with_gravity([a, b]: [(&'static str, SettingValue); 2]) -> JsMap<String, SettingValue> {
    settings([a, b, ("gravity", SettingValue::Num(1.0))])
}

type Edited = Result<(Arc<Design>, ChangeEvent), SohError>;

fn add_faces(d: &Arc<Design>, ty: u8, faces: Arc<Mesh>, set: &JsMap<String, SettingValue>, group: &NewPartOptions) -> Edited {
    add_part_of_type(d, &TypeOrName::Type(f64::from(ty)), &PartGeometry::Faces { faces }, Some(set), group)
}

/// The ramp's voids and floor added to `d` as `plan` lays them (addBoardingRamp's steps 1 to 4 and 6), with the id each
/// void piece got: the barrier, the room void, the shut-state pieces, the mouth's further pieces (the first is the door's
/// own hull void, remade), then the side voids and the heel.
fn lay_ramp(d: &Arc<Design>, hatch: PartId, f: Frame, plan: &RampPlan, spec: &BoardingRampSpec) -> Result<Laid, SohError> {
    let door = d.parts.held(hatch).ok_or_else(|| SohError::new(format!("can't lay a boarding ramp for door {hatch}: part {hatch} is not a door")))?;
    let (doorway, hull) = doorway_voids(d, door)?;
    let sign = room_sign(doorway);
    let group = spec.group.clone().unwrap_or_else(|| group_text(doorway));
    let group = NewPartOptions { group: Some(group).filter(|g| !g.is_empty()), ..NewPartOptions::default() };
    let none = NewPartOptions::default();
    let what = format!("can't lay a boarding ramp for door {hatch}");
    let mouth_what = format!("{what}: the mouth (spec.roomTop at the foot, spec.surface, spec.ground)");
    let (open, closed) = (settings(tie(hatch, DOOR_OPEN)), settings(tie(hatch, DOOR_CLOSED)));
    let mut r = InTurnResult::start(d)
        .step(|d| add_faces(d, BARRIER, prism(f, &plan.barrier, plan.across, 1.0, &format!("{what}: the ramp's floor (spec.surface, spec.ground, spec.across)"))?, &open, &group))?
        .step(|d| {
            let faces = prism(f, &plan.room, plan.room_across, sign, &format!("{what}: the ramp's room void (spec.roomInner, spec.roomTop, spec.surface)"))?;
            add_faces(d, ROOM_VOID, faces, &with_gravity(tie(hatch, DOOR_OPEN)), &group)
        })?
        .step(|d| replace_geometry(d, hull.id, &prism(f, &plan.mouth[0].profile, plan.mouth[0].across, sign, &mouth_what)?, &ReplaceGeometryOpts::default()))?;
    let mut which = vec![];
    let rest: [(VoidKind, &[VoidPiece], usize, &JsMap<String, SettingValue>, String); 5] = [
        (VoidKind::Shut, &plan.shut, 0, &closed, format!("{what}: the shut-state void (spec.shutInner, spec.shutTop)")),
        (VoidKind::Mouth, &plan.mouth, 1, &open, mouth_what.clone()),
        (VoidKind::Side, &plan.sides, 0, &open, format!("{what}: a side void (spec.roomTop, spec.surface, spec.ground)")),
        (VoidKind::Heel, &plan.heel, 0, &open, format!("{what}: the heel under the hull (spec.surface, spec.roomInner)")),
        (VoidKind::ShutHeel, plan.shut_heel.as_slice(), 0, &closed, format!("{what}: the shut-state heel under the hull (spec.surface, spec.shutInner)")),
    ];
    for (kind, list, skip, set, named) in &rest {
        for (i, p) in list.iter().enumerate().skip(*skip) {
            r = r.step(|d| add_faces(d, HULL_VOID, prism(f, &p.profile, p.across, sign, named)?, set, &none))?;
            which.push((*kind, i));
        }
    }
    // The parts added: the barrier, the room void, then the hull voids in the order of `which`.
    let added = r.change.ids.as_ref().map_or(&[][..], |ids| &ids.added);
    let mut pieces = vec![LaidPiece { id: hull.id, which: VoidKind::Mouth, i: 0 }];
    pieces.extend(which.into_iter().zip(added.iter().skip(2)).map(|((which, i), id)| LaidPiece { id: *id, which, i }));
    Ok(Laid { design: r.design, change: r.change, pieces })
}

fn room_sign(doorway: &Part) -> f64 {
    js_sign(list_mesh(doorway).map_or(0.0, |m| volume(m)))
}

/// The door's doorway room void and hull void, tied to its Open state (as addDoorBetween makes them).
fn doorway_voids<'a>(d: &'a Design, door: &Part) -> Result<(&'a Arc<Part>, &'a Arc<Part>), SohError> {
    match (tied_open(d, door.id, ROOM_VOID), tied_open(d, door.id, HULL_VOID)) {
        (Some(room), Some(hull)) => Ok((room, hull)),
        _ => Err(SohError::new(format!(
            "can't lay a boarding ramp for door {}: it has no doorway room void and hull void tied to its Open state (addDoorBetween with {{ hull: true }} makes them)",
            door.id
        ))),
    }
}

/// The design with the ramp's barrier and room void added and the door's hull void emptied to a sliver far off, scaled by
/// `k` as it will be, to measure on.
fn trial_design(d: &Arc<Design>, door: &Part, f: Frame, l: &Laying<'_>) -> Result<Arc<Design>, SohError> {
    let (doorway, hull) = doorway_voids(d, door)?;
    let sign = room_sign(doorway);
    let none = NewPartOptions::default();
    let what = l.what;
    let r = InTurnResult::start(d)
        .step(|d| add_faces(d, BARRIER, prism(f, &l.barrier, l.across, 1.0, &format!("{what}: the ramp's floor (spec.surface, spec.ground, spec.across)"))?, &settings(tie(door.id, DOOR_OPEN)), &none))?
        .step(|d| {
            let faces = prism(f, &l.room, l.room_across, sign, &format!("{what}: the ramp's room void (spec.roomInner, spec.roomTop, spec.surface)"))?;
            add_faces(d, ROOM_VOID, faces, &with_gravity(tie(door.id, DOOR_OPEN)), &none)
        })?
        .step(|d| replace_geometry(d, hull.id, &prism(f, &[[0.0, -9000.0], [1.0, -9000.0], [1.0, -8999.0]], [-9000.0, -8999.0], sign, "a ramp piece")?, &ReplaceGeometryOpts::default()))?;
    later_scaled(r.design, l.k)
}

// ------------------------------------------------------------------ the commands

/// `AddBoardingRamp` on a design.
pub fn add_boarding_ramp(d: &Arc<Design>, hatch: PartId, spec: &Value) -> Edited {
    add_boarding_ramp_askew(d, hatch, spec, None)
}

/// The same with a spec told along other axes than the ship's.
pub fn add_boarding_ramp_askew(d: &Arc<Design>, hatch: PartId, spec: &Value, turn: Option<Turn>) -> Edited {
    let (plan, spec) = planned(d, hatch, spec, turn)?;
    let laid = lay_ramp(d, hatch, Frame::of(spec.out, turn), &plan, &spec)?;
    let (mut design, mut change) = (laid.design, laid.change);
    if plan.switches.inside.is_some() || plan.switches.outside.is_some() {
        let (Some(p), Some(place)) = (design.parts.held(hatch), design.parts.place_of(hatch)) else {
            return Err(SohError::new(format!("can't lay a boarding ramp for door {hatch}: part {hatch} is not a door")));
        };
        let PartBody::State(body) = &p.body else { return Err(SohError::new(format!("can't lay a boarding ramp for door {hatch}: part {hatch} is not a door"))) };
        let mut b = decode_door(p)?.clone();
        b.switches = [plan.switches.inside.or(b.switches[0]), plan.switches.outside.or(b.switches[1])];
        let next = Arc::new(encode_door(p, body.current, body.meshes.clone(), &b)?);
        design = design.with_parts(design.parts.with_replaced(&[(place, next)]));
        change = merge_changes(&change, &ChangeEvent::parts(vec![], vec![], vec![hatch]));
    }
    Ok((design, change.with_notes(plan.log)))
}

/// `AddRampPath` on a design.
pub fn add_ramp_path(d: &Arc<Design>, hatch: PartId, spec: &Value) -> Result<InTurnResult, SohError> {
    add_ramp_path_askew(d, hatch, spec, None)
}

/// The same with a spec told along other axes than the ship's.
pub fn add_ramp_path_askew(d: &Arc<Design>, hatch: PartId, spec: &Value, turn: Option<Turn>) -> Result<InTurnResult, SohError> {
    let what = &format!("can't lay the crew path down door {hatch}'s ramp");
    let no = |s: String| SohError::new(format!("{what}: {s}"));
    let door = d.parts.held(hatch).ok_or_else(|| no(format!("there is no part {hatch}")))?;
    let shut = if door.ty == DOOR && matches!(door.body, PartBody::State(_)) { state_faces(door, DOOR_CLOSED)? } else { None };
    if shut.is_none_or(|m| m.shape.pos.view().iter().len() == 0) {
        return Err(no(format!("part {hatch} is not a door with a Closed state")));
    }
    let (spec, bounds) = check_spec(d, spec, turn, what)?;
    let f = Frame::of(spec.out, turn);
    let cpts = closed_points(door, f)?;
    let ground = match spec.ground {
        Some(g) => g,
        None => landed_ground(d)?.ok_or_else(|| no(NO_GROUND.to_owned()))?,
    };
    check_reach(f, &spec, &bounds, ground, what)?;
    let walk = tied_open(d, hatch, PATH_WALK).ok_or_else(|| no("no walk path is tied to its Open state".to_owned()))?;
    let ends = path_ends(walk).ok_or_else(|| no(format!("walk path {} has no ends", walk.id)))?;
    let inner = if f.past(f.of_ship(&ends[0])[f.axis], f.of_ship(&ends[1])[f.axis]) < 0.0 { ends[0] } else { ends[1] };
    // The path's nodes need only the surface and the ground, not the measured voids.
    let ax = f.across();
    let across = spec.across.unwrap_or_else(|| [least(cpts.iter().map(|p| p[ax])), most(cpts.iter().map(|p| p[ax]))]);
    let foot_at = reach_down(&spec.surface, ground, what)?;
    let nodes = crew_nodes(f, &spec, bounds.k, foot_at, &across, ground);
    let set = settings(tie(hatch, DOOR_OPEN));
    let group = NewPartOptions { group: Some(group_text(walk)).filter(|g| !g.is_empty()), ..NewPartOptions::default() };
    let mut r = InTurnResult::start(d).step(|d| set_path_ends(d, walk.id, &[inner, nodes[0]]))?;
    for w in nodes.windows(2) {
        let leg = PartGeometry::FromTo { from: w[0], to: w[1], facing: None };
        r = r.step(|d| add_part_of_type(d, &TypeOrName::Type(f64::from(PATH_WALK)), &leg, Some(&set), &group))?;
    }
    Ok(r)
}
