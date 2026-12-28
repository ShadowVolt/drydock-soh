// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! What a body asks of the ship round it. The body's code (motion.rs, around.rs, player.rs, ladders.rs) knows this trait and no part, no
//! mesh and no design, so it walks as well in a world of three planes, which is how its own cases are written.
//!
//! Every place is in the ship's frame, in feet.

use super::states::ShipStates;
use crate::build::crew_spots::{level_frame, point_at, quad_frame, suffix_of};
use crate::checks::data::{sc_module_system, sys};
use crate::checks::geometry_checks::{operator_loc, room_void_containing_loc, screen_center};
use crate::checks::operators::SEAT_HEIGHT_FT;
use crate::checks::report::group_name_of;
use crate::companion::{DesignState, DoorsAre, GearIs, Text};
use crate::format::binary::{QStr, Reader};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::*;
use crate::format::parts::{station_layout, Part, PartBody, PartId, StateId};
use crate::format::units::FEET_PER_METER;
use crate::geometry::movement::{barrier_parts, clip, floor_under, gravity_type_of, path_blocker_in, solids_at, stored_up, up_of};
use crate::geometry::obstruction::{cut_from_hull_in, live_of, live_parts, obstruction_model, ObstructionModel, Solid};
use crate::geometry::rasterise::{fuzzy_eq, fuzzy_zero, part_faces, state_mesh, tri_normal, FUZZ};
use crate::geometry::rays::{face_list_extents, face_normal, sight_faces, sight_faces_near};
use crate::geometry::sightable::{stops_shots, StopsShots, CONSOLE_LIFT_FT, TURRET_STATES};
use crate::geometry::silhouette::point_on_segment;
use crate::geometry::state::{compare_associated_door_state, PartStates, DOOR_CLOSED, DOOR_LOCKED_CLOSED, DOOR_OPEN};
use crate::geometry::voids::{assoc_gate_open, convex_planes, is_inside_void, tie_of, voids_of, VoidKind};
use crate::js::jsmath::{acos, atan2, cos, sin};
use crate::mesh::Columns;
use crate::mesh::Mesh;
use crate::model::bodies::path_ends;
use crate::model::body_common::body_version;
use crate::model::index::{Box3, BoxTree};
use crate::model::mat4::Mat4;
use crate::model::settings::{setting_of, SettingValue};
use crate::model::state_parts::decode_turret;
use crate::model::transform::path_end_offsets;
use crate::vec3::{add_scaled, cross, distance, dot, length, sub, unit_div_or_x, Bounds, Vec3};
use std::f64::consts::PI;
use std::sync::Arc;

/// A move that is blocked, as AuScParts::IsPathBlocked gives it, or what a look meets (`Asks::sight`).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Hit {
    /// Where the move began for everything but a barrier; on the barrier's face for one. On the face that a look meets.
    pub at: Vec3,
    /// Zero for a hull, window, door or gear, which means "no bounce" (OpenShoresMain@063e763 src/lib/math/auscsilhouette.cpp:114-153);
    /// the face's normal for a barrier (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:25671-25684).
    pub normal: Vec3,
    pub part: Option<PartId>,
}

/// The floor under a place.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Floor {
    pub height: f64,
    /// Of the last face the fall ended on: a room's turned against the fall, a barrier's as it is stored, which may be either way.
    pub normal: Vec3,
    /// The void the place is in has Zero gravity (`inGravityWell`).
    pub gravity_well: bool,
}

/// What holds a place (DaSc::InsideRoomType).
#[derive(Clone, PartialEq, Debug, Default)]
pub enum Where {
    Room {
        /// The room void, or the lift whose car it is.
        id: PartId,
        name: Text,
    },
    /// In the hull's collision shape and in no room.
    Hull,
    #[default]
    Outside,
}

/// A ladder path within reach, and how a body stands on it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Ladder {
    pub path: PartId,
    /// At the nearest point of the path's line, x across, y toward the ladder's facing, z along the line.
    pub stand: Mat4,
}

pub trait Asks {
    /// Whether the way from `from` to `to` is blocked, and by what (AuScParts::IsPathBlocked, OpenShoresMain@063e763
    /// src/lib/data/designs/auscparts.cpp:4965-5082). It opens no door: `doors::open_automatic` has run before (motion.rs).
    fn blocked(&self, s: &ShipStates, from: &Vec3, to: &Vec3) -> Result<Option<Hit>, SohError>;

    /// What holds the place, asked 0.1 ft up, along each room's own stored up, as RoomVoidContainingLocLive is (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:6649-6780, OpenShoresMain@063e763 src/lib/data/designs/auscdesign.cpp:2765).
    /// Where rooms overlap, the first in part order: the game takes its hash's first, which can differ from run to run.
    fn room_at(&self, s: &ShipStates, at: &Vec3) -> Result<Where, SohError>;

    /// The way up for a body in `room` (the first half of AuScParts::RoomVoidHeightAboveFloor, OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:6346-6350). `own`: the room's
    /// stored up whatever its gravity type, which is asked aboard a ship with gravity, or seated, or on a ladder; else the
    /// room's only when it is Artificial, and otherwise `ship_up`.
    fn up_in(&self, s: &ShipStates, room: PartId, own: bool, ship_up: &Vec3) -> Result<Vec3, SohError>;

    /// How far down the floor is, through up to ten voids and stopped by barriers (AuScDesign::HeightAboveFloor, OpenShoresMain@063e763 src/lib/data/designs/auscdesign.cpp:2952-2998).
    /// None where the normal comes back zero: DaSc::FloorHt then says there is no floor (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:5411-5529), and a body there doesn't fall.
    fn floor(&self, s: &ShipStates, at: &Vec3, up: &Vec3) -> Result<Option<Floor>, SohError>;

    /// The nearest ladder under a meter off that nothing blocks and whose door or gear state holds (AuScParts::FindLadderToGrab,
    /// OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:7494-7545; AuScPathLadder::FindLadder, :24898-24917).
    fn ladder(&self, s: &ShipStates, at: &Vec3) -> Result<Option<Ladder>, SohError>;

    /// The nearest ladder with an end at `end`. `grab`: under a meter off with a free way to it, to take hold of (AuScParts::FindLadderToGrabAt, OpenShoresMain@063e763
    /// src/lib/data/designs/auscparts.cpp:7596-7651); else under a foot off, whatever is between: whether one is on it (IsOnLadderTo, :7441-7492).
    fn ladder_to(&self, _s: &ShipStates, _at: &Vec3, _end: &Vec3, _grab: bool) -> Result<Option<Ladder>, SohError> {
        Ok(None)
    }

    /// Whether the place is inside the hull's collision shape (DaSc::IsInOrOnHull, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:7305-7323). Unlike `room_at`, a room there doesn't
    /// come first.
    fn in_hull(&self, s: &ShipStates, at: &Vec3) -> Result<bool, SohError>;

    /// The nearest face between `from` and `to` (AuScParts::Sight, OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:8475-8488): `Hit.at` is on it, `Hit.normal` is its own, which may
    /// be either way. `Hit.part` names a door by its leaf as it stands, open or shut. `blocked` doesn't say where a hull was met.
    /// It is how the game finds a floor for one who is in no room: on a ramp's outside, on the hull, on a ladder below a hatch
    /// (OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.cpp:4204-4232, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:5487-5528). A world with no faces to look at shows none.
    fn sight(&self, _s: &ShipStates, _from: &Vec3, _to: &Vec3) -> Result<Option<Hit>, SohError> {
        Ok(None)
    }

    /// The station that E takes for one whose middle is at `at` (DaSc::CanEnterConsole's order, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:1484-1740, with AttemptConsoleEntry's reach,
    /// :1742-1792). `room`: the one they are in, for a station must be in a room of the same name; guard and citizen posts need none.
    /// `up` is `Around.up`, in the body's own frame: the game hands that one over as if it were the ship's (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:1518).
    /// Nobody sits anywhere yet, so a taken seat isn't asked about; nor is one's own berth, which the user has none of.
    fn station(&self, _s: &ShipStates, _room: Option<PartId>, _at: &Vec3, _up: &Vec3) -> Result<Option<PartId>, SohError> {
        Ok(None)
    }

    /// What part a station is.
    fn station_type(&self, _id: PartId) -> Option<u8> {
        None
    }
}

/// The finalized copy, asked.
///
/// Nothing in it depends on how the doors stand: `all_shut` has every door's solid in it, and a question leaves out those the ship
/// has open. So a door that opens costs nothing, where the checks build a model for each state. Gear has another shape and the ship another box with
/// it up, so that has a model of its own; all gear moves together, so there are no more than two.
pub struct ShipAsks {
    pub design: Arc<Design>,
    /// Doors Closed, gear Extended.
    pub all_shut: ObstructionModel,
    /// The same with the gear Retracted; None for a ship without gear.
    gear_up: Option<ObstructionModel>,
    /// The design has no hull yet. In the game nothing would hold a person there, nor stop them at a wall. Here its rooms do both, so that rooms laid
    /// out before the hull can be walked: a room counts as in the hull, and the way out of the rooms is blocked. The page says so.
    pub bare: bool,
    /// What stops a fall, tied to a door or not; obstruction.rs barrier_gate_open says which of them stop a move.
    barriers: Vec<Arc<Part>>,
    /// How far from a place its rooms are asked at most: 0.1 of the longest stored up.
    room_rise: f64,
    ladders: Vec<LadderPath>,
    seen: Seen,
    /// In the order CanEnterConsole asks them.
    seats: Vec<Seat>,
}

pub(super) const ALL_SHUT: DesignState = DesignState { doors: DoorsAre::Closed, gear: GearIs::Extended, can_unlock_doors: true, apart: None };
pub(super) const GEAR_UP: DesignState = DesignState { gear: GearIs::Retracted, ..ALL_SHUT };
/// The `elevate` of RoomVoidContainingLocLive (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:6644, :6713).
const ROOM_RISE_FT: f64 = 0.1;
/// G_Zero of GRAVITY (OpenShoresMain@063e763 src/lib/util/audef.h:376-382).
const G_ZERO: u8 = 2;

/// A ladder path as it is asked, with what it is tied to.
struct LadderPath {
    part: PartId,
    ends: [Vec3; 2],
    /// m_Facing.
    facing: Vec3,
    tie: (PartId, StateId),
}

impl ShipAsks {
    /// `copy` is `finalized::RunningCopy.design`. Builds the solids and the room index, so the first tick isn't slow.
    pub fn new(copy: &Arc<Design>) -> Result<ShipAsks, SohError> {
        let all_shut = obstruction_model(copy, &ALL_SHUT)?;
        // Each of these keeps what it works out: the solids' tree, the voids' cells and their planes.
        solids_at(&all_shut, &[0.0; 3])?.next();
        let gear_up = if live_of(copy, &[LANDING_GEAR]).is_empty() { None } else { Some(obstruction_model(copy, &GEAR_UP)?) };
        if let Some(m) = &gear_up {
            solids_at(m, &[0.0; 3])?.next();
        }
        let mut room_rise = ROOM_RISE_FT;
        for (id, _, v) in voids_of(copy).meeting(&Box3::EVERYTHING) {
            v.all_places().iter().for_each(|m| {
                convex_planes(m);
            });
            if let Some(p) = copy.parts.held(*id) {
                room_rise = room_rise.max(ROOM_RISE_FT * length(&stored_up(p)));
            }
        }
        Ok(ShipAsks {
            design: copy.clone(),
            bare: live_of(copy, &[HULL]).is_empty(),
            barriers: barrier_parts(copy).0.to_vec(),
            room_rise,
            ladders: live_of(copy, &[PATH_LADDER]).into_iter().filter_map(ladder_path).collect(),
            seen: Seen::new(copy),
            seats: seats_of(copy)?,
            all_shut,
            gear_up,
        })
    }

    /// The solids as the gear stands.
    fn solids(&self, s: &ShipStates) -> &ObstructionModel {
        self.gear_up.as_ref().filter(|_| !s.gear_down()).unwrap_or(&self.all_shut)
    }

    /// Every room void that holds the place, asked as `room_at` asks and in its order: the game takes the first. It costs as much as `room_at` where no
    /// room is, and is for when the room changes.
    pub fn rooms_at(&self, s: &ShipStates, at: &Vec3) -> Result<Vec<(PartId, Text)>, SohError> {
        let mut out = vec![];
        self.each_room_void_at(s, at, &mut |id, name| {
            out.push((id, name));
            true
        })?;
        Ok(out)
    }

    /// The hull void in force that holds the place, the first in part order: inside one nobody is aboard, in a room too.
    pub fn hull_void_at(&self, s: &ShipStates, at: &Vec3) -> Result<Option<PartId>, SohError> {
        for v in self.solids(s).hull_voids.iter() {
            if is_inside_void(&self.design, v, at, s)? {
                return Ok(Some(v.id));
            }
        }
        Ok(None)
    }

    /// The first room void in part order that holds the place.
    fn room_void_at(&self, s: &ShipStates, at: &Vec3) -> Result<Option<(PartId, Text)>, SohError> {
        let mut out = None;
        self.each_room_void_at(s, at, &mut |id, name| {
            out = Some((id, name));
            false
        })?;
        Ok(out)
    }

    /// Gives `take` the room voids that hold the place, in part order, for as long as it asks for more.
    fn each_room_void_at(&self, s: &ShipStates, at: &Vec3, take: &mut dyn FnMut(PartId, Text) -> bool) -> Result<(), SohError> {
        let near = Bounds { min: at.map(|x| x - self.room_rise), max: at.map(|x| x + self.room_rise) };
        for (id, _, v) in voids_of(&self.design).meeting(&Box3::around(&near)) {
            if v.kind() != VoidKind::Room {
                continue;
            }
            let Some(p) = self.design.parts.held(*id) else { continue };
            // A lift's up isn't turned with its stop here: UnProject(loc) + UnProjectVector(up) x 0.1 (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:13821-13846).
            if v.holds(&self.design, &add_scaled(at, &stored_up(p), ROOM_RISE_FT), s)? && !take(*id, Text::from_units(&room_name(p))) {
                break;
            }
        }
        Ok(())
    }

    /// `Asks::blocked`, but for a ship with no hull: a solid in the way.
    fn solid_between(&self, s: &ShipStates, from: &Vec3, to: &Vec3) -> Result<Option<Hit>, SohError> {
        let Some(b) = path_blocker_in(self.solids(s), from, to, s, &|x| is_there(x, s))? else { return Ok(None) };
        let part = Some(b.part.id);
        // AuScBarrier::IsPathBlocked looks from the move's start to the step it is at.
        let face = if b.part.ty == BARRIER { part_faces(&b.part).and_then(|m| sight_faces(m, from, &b.at)) } else { None };
        Ok(Some(face.map_or(Hit { at: *from, normal: [0.0; 3], part }, |f| Hit { at: f.loc, normal: f.normal, part })))
    }

    /// Whether a ship with no hull holds a body there (`bare`): in a room, or in reach of a ladder.
    fn rooms_hold(&self, s: &ShipStates, at: &Vec3) -> Result<bool, SohError> {
        Ok(self.room_void_at(s, at)?.is_some() || self.ladder(s, at)?.is_some())
    }

    /// The nearest ladder path under `dist` off, of those with an end at `end` if one is given. `free`: nothing is between.
    fn nearest_ladder(&self, s: &ShipStates, at: &Vec3, end: Option<&Vec3>, mut dist: f64, free: bool) -> Result<Option<Ladder>, SohError> {
        let mut found = None;
        for l in &self.ladders {
            if end.is_some_and(|e| !l.ends.iter().any(|x| fuzzy_eq(x, e))) {
                continue;
            }
            let on = point_on_segment(at, &l.ends[0], &l.ends[1]);
            let far = distance(at, &on);
            // The tie is the game's first question and the way its last; what is asked first doesn't change the answer.
            if far >= dist || !assoc_gate_open(&self.design, l.tie.0, l.tie.1, s)? || (free && self.solid_between(s, at, &on)?.is_some()) {
                continue;
            }
            dist = far;
            let along = unit_div_or_x(&sub(&l.ends[1], &l.ends[0]));
            found = Some(Ladder { path: l.part, stand: on_plane(&on, &unit_div_or_x(&cross(&l.facing, &along)), &l.facing) });
        }
        Ok(found)
    }

    /// How many ladder paths there are.
    pub fn ladder_count(&self) -> usize {
        self.ladders.len()
    }
}

impl Asks for ShipAsks {
    fn blocked(&self, s: &ShipStates, from: &Vec3, to: &Vec3) -> Result<Option<Hit>, SohError> {
        let hit = self.solid_between(s, from, to)?;
        if hit.is_none() && self.bare && !self.rooms_hold(s, to)? && self.rooms_hold(s, from)? {
            return Ok(Some(Hit { at: *from, normal: [0.0; 3], part: None }));
        }
        Ok(hit)
    }

    fn room_at(&self, s: &ShipStates, at: &Vec3) -> Result<Where, SohError> {
        if let Some((id, name)) = self.room_void_at(s, at)? {
            return Ok(Where::Room { id, name });
        }
        // The hull is asked at the place itself (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:6722).
        Ok(if self.in_hull(s, at)? { Where::Hull } else { Where::Outside })
    }

    fn up_in(&self, s: &ShipStates, room: PartId, own: bool, ship_up: &Vec3) -> Result<Vec3, SohError> {
        // The place only matters for a lift with no stop set, which a running ship has none of.
        Ok(self.design.parts.held(room).map_or(*ship_up, |p| up_of(p, s, &[0.0; 3], own, ship_up)))
    }

    fn floor(&self, s: &ShipStates, at: &Vec3, up: &Vec3) -> Result<Option<Floor>, SohError> {
        let fall = floor_under(&self.design, at, s, up, &self.barriers)?;
        Ok(fall.filter(|f| f.normal != [0.0; 3]).map(|f| Floor { height: f.height, normal: f.normal, gravity_well: gravity_type_of(&f.first) == G_ZERO }))
    }

    fn ladder(&self, s: &ShipStates, at: &Vec3) -> Result<Option<Ladder>, SohError> {
        self.nearest_ladder(s, at, None, FEET_PER_METER, true)
    }

    fn ladder_to(&self, s: &ShipStates, at: &Vec3, end: &Vec3, grab: bool) -> Result<Option<Ladder>, SohError> {
        self.nearest_ladder(s, at, Some(end), if grab { FEET_PER_METER } else { 1.0 }, grab)
    }

    fn in_hull(&self, s: &ShipStates, at: &Vec3) -> Result<bool, SohError> {
        if self.bare {
            return Ok(self.room_void_at(s, at)?.is_some());
        }
        let solids = self.solids(s);
        for x in solids_at(solids, at)? {
            if is_there(x, s)? {
                return Ok(!cut_from_hull_in(solids, at, s)?);
            }
        }
        Ok(false)
    }

    fn sight(&self, s: &ShipStates, from: &Vec3, to: &Vec3) -> Result<Option<Hit>, SohError> {
        self.seen.sight(s, from, to)
    }

    fn station(&self, _s: &ShipStates, room: Option<PartId>, at: &Vec3, up: &Vec3) -> Result<Option<PartId>, SohError> {
        let room = room.and_then(|id| self.design.parts.held(id)).map(|p| room_name(p));
        let here = |x: &&Seat| x.room.as_ref().is_none_or(|n| !n.is_empty() && room.as_ref() == Some(n));
        Ok(self.seats.iter().filter(here).find(|x| x.reached(at, up)).map(|x| x.part))
    }

    fn station_type(&self, id: PartId) -> Option<u8> {
        self.design.parts.held(id).map(|p| p.ty)
    }
}

/// Whether a solid of `ShipAsks::solids` is in the ship's way now. Gear is there in the shape of its state. A door is unless it is open, whatever holds it so (AuScDoor::IsPathBlocked,
/// OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:11843-11852).
pub(super) fn is_there(x: &Solid, s: &dyn PartStates) -> Result<bool, SohError> {
    match x.part.ty {
        DOOR => Ok(!compare_associated_door_state(DOOR_OPEN, s.door(&x.part)?)),
        _ => Ok(true),
    }
}

/// GroupName of a room, which RoomVoidName gives (OpenShoresMain@063e763 src/lib/data/designs/audesign.cpp:2591-2608).
fn room_name(p: &Part) -> QStr {
    group_name_of(p).unwrap_or_else(|| Arc::from([]))
}

// ------------------------------------------------------------------ ladders

fn ladder_path(p: &Arc<Part>) -> Option<LadderPath> {
    let PartBody::Path(b) = &p.body else { return None };
    let facing = Reader { data: b, pos: path_end_offsets(p)?.facing? }.point().ok()?;
    Some(LadderPath { part: p.id, ends: *path_ends(p)?, facing, tie: tie_of(p) })
}

/// AuMatrix4x4(origin, xvec, yvec): Translate, then RotateToPlane (OpenShoresMain@063e763 src/lib/math/aumatrix4x4.h:111-116, OpenShoresMain@063e763 src/lib/math/aumatrix4x4.cpp:54-69), with
/// AuPoint::GetAlignmentTransform (OpenShoresMain@063e763 src/lib/math/aupoint.cpp:224-256) and RotateAxis (OpenShoresMain@063e763 src/lib/math/aumatrix4x4.h:1147-1240). Z is turned onto the plane's normal by an angle
/// taken from its cosine, and then x by one that is 0 within a fuzz: so a ladder that leans a little is off by as much as the game's. Row by row.
fn on_plane(origin: &Vec3, x: &Vec3, y: &Vec3) -> Mat4 {
    let n = unit_div_or_x(&cross(x, y));
    let z = [0.0, 0.0, 1.0];
    // The columns.
    let mut c = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], z];
    let axis = cross(&n, &z);
    if n != z && axis != [0.0; 3] {
        let [ax, ay, az] = unit_div_or_x(&axis);
        let d = dot(&n, &z);
        let turn = if d >= 1.0 {
            0.0
        } else if d <= -1.0 {
            PI
        } else if d == 0.0 {
            PI / 2.0
        } else {
            acos(d)
        };
        let (k, s) = (cos(turn), sin(turn));
        c = [
            [(ax * ax) * (1.0 - k) + k, (ax * ay) * (1.0 - k) - (az * s), (ax * az) * (1.0 - k) + (ay * s)],
            [(ay * ax) * (1.0 - k) + (az * s), (ay * ay) * (1.0 - k) + k, (ay * az) * (1.0 - k) - (ax * s)],
            [(az * ax) * (1.0 - k) - (ay * s), (az * ay) * (1.0 - k) + (ax * s), (az * az) * (1.0 - k) + k],
        ];
    } else if dot(&n, &z) < 0.0 {
        let (k, s) = (cos(PI), sin(PI));
        c = [[1.0, 0.0, 0.0], [0.0, k, s], [0.0, -s, k]];
    }
    // UnProject through a matrix that only turns.
    let turn = arc_tangent(dot(x, &c[0]), dot(x, &c[1]));
    let (k, s) = (cos(turn), sin(turn));
    let [a, b, z] = c;
    let a2: Vec3 = std::array::from_fn(|i| a[i] * k + b[i] * s);
    let b2: Vec3 = std::array::from_fn(|i| a[i] * -s + b[i] * k);
    [a2[0], b2[0], z[0], origin[0], a2[1], b2[1], z[1], origin[1], a2[2], b2[2], z[2], origin[2], 0.0, 0.0, 0.0, 1.0]
}

/// AuPoint::ArcTangent_2D (OpenShoresMain@063e763 src/lib/math/aupoint.h:534-557).
pub(super) fn arc_tangent(x: f64, y: f64) -> f64 {
    if fuzzy_zero(y) {
        return if x >= -FUZZ { 0.0 } else { PI };
    }
    if fuzzy_zero(x) {
        return if y >= -FUZZ { PI / 2.0 } else { -PI / 2.0 };
    }
    atan2(y, x)
}

// ------------------------------------------------------------------ what a look meets

/// Every face list a look can meet, in part order, and which of them are near a line. The user's ship has one, asked by its states, and the target of a fight one of its own (fight/foe.rs), which stands as it is and
/// holds these faces and no part.
pub(super) struct Seen {
    lists: Vec<Look>,
    near: BoxTree,
    /// The planes of the lists of at most `BOX_FROM` faces. One that goes through the eye is a hit wherever its face is (AuScTri::SightP's t of 0,
    /// OpenShoresMain@063e763 src/lib/math/auscface.cpp:588-593), so for these few faces the box says nothing. A longer list the game asks by its box first.
    planes: Vec<([f64; 4], u32)>,
}

struct Look {
    part: PartId,
    faces: Arc<Mesh>,
    /// A door's or gear's: the part, and the state it is in then.
    gate: Option<(Arc<Part>, StateId)>,
    /// The box, for a list the game asks by its box first.
    bounds: Option<Bounds>,
}

/// AuScFaceList::Sight looks at its box first when it has more faces than this (OpenShoresMain@063e763 src/lib/math/auscface.cpp:6651-6661).
const BOX_FROM: u32 = 10;

impl Seen {
    fn new(d: &Arc<Design>) -> Seen {
        let mut lists: Vec<Look> = vec![];
        for p in live_parts(d) {
            let mut look = |m: &Arc<Mesh>, state: Option<StateId>| {
                if m.faces() > 0 {
                    let bounds = if m.faces() > BOX_FROM { face_list_extents(m) } else { None };
                    lists.push(Look { part: p.id, faces: m.clone(), gate: state.map(|s| (p.clone(), s)), bounds });
                }
            };
            match stops_shots(p.ty) {
                StopsShots::Never => {}
                StopsShots::Faces => part_faces(&p).into_iter().for_each(|m| look(m, None)),
                StopsShots::Lifted => part_faces(&p).into_iter().for_each(|m| look(&lifted(m), None)),
                StopsShots::Turret => TURRET_STATES.iter().filter_map(|k| state_mesh(&p, *k)).for_each(|m| look(m, None)),
                StopsShots::State => {
                    if let PartBody::State(b) = &p.body {
                        b.meshes.iter().for_each(|m| look(&m.mesh, Some(m.state)));
                    }
                }
            }
        }
        Seen::over(lists)
    }

    /// The same for a ship whose doors and gear stay as `s` has them. What isn't shown then is gone, and no part is held.
    pub(super) fn standing(d: &Arc<Design>, s: &dyn PartStates) -> Result<Seen, SohError> {
        let mut lists = vec![];
        for x in Seen::new(d).lists {
            if x.is_shown(s)? {
                lists.push(Look { gate: None, ..x });
            }
        }
        Ok(Seen::over(lists))
    }

    fn over(lists: Vec<Look>) -> Seen {
        let boxes = lists.iter().enumerate().filter_map(|(i, x)| Some((Box3::around(&face_list_extents(&x.faces)?), i as u32))).collect();
        let mut planes = vec![];
        for (i, x) in lists.iter().enumerate().filter(|x| x.1.bounds.is_none()) {
            for t in x.faces.shape.pos.view().tris() {
                let t = t.map(|p| *p);
                let n = tri_normal(&t);
                let q = ([n[0], n[1], n[2], dot(&t[0], &n)], i as u32);
                if planes.last() != Some(&q) {
                    planes.push(q);
                }
            }
        }
        Seen { lists, near: BoxTree::new(boxes), planes }
    }

    /// AuScParts::Sight: every part in turn, each hit shortening the line for those after it.
    pub(super) fn sight(&self, s: &dyn PartStates, from: &Vec3, to: &Vec3) -> Result<Option<Hit>, SohError> {
        let mut near = vec![];
        let line = Bounds { min: std::array::from_fn(|k| from[k].min(to[k])), max: std::array::from_fn(|k| from[k].max(to[k])) };
        self.near.meeting(&Box3::around(&line), &mut near);
        near.extend(self.planes.iter().filter(|(q, _)| q[3] - (from[0] * q[0] + from[1] * q[1] + from[2] * q[2]) == 0.0).map(|x| x.1));
        near.sort_unstable();
        near.dedup();
        let mut hit: Option<Hit> = None;
        let mut end = *to;
        for i in near {
            let x = &self.lists[i as usize];
            if x.bounds.as_ref().is_some_and(|b| clip(b, from, &end).is_none()) || !x.is_shown(s)? {
                continue;
            }
            if let Some(f) = sight_faces_near(&x.faces, from, &end) {
                end = f.loc;
                hit = Some(Hit { at: f.loc, normal: f.normal, part: Some(x.part) });
            }
        }
        Ok(hit)
    }
}

impl Look {
    /// AuScDoor::Sight and AuScLandingGear::Sight (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:12119-12138, :12767-12783): the faces of the
    /// state it is in, and of Closed for a door locked shut that has none of its own.
    fn is_shown(&self, s: &dyn PartStates) -> Result<bool, SohError> {
        let Some((part, mine)) = &self.gate else { return Ok(true) };
        if part.ty == LANDING_GEAR {
            return Ok(s.gear(part)? == *mine);
        }
        let now = s.door(part)?;
        Ok(now == *mine || now == DOOR_LOCKED_CLOSED && *mine == DOOR_CLOSED && state_mesh(part, now).is_none())
    }
}

/// A console's face off what it lies on, as AuScConsole::Sight has it (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:17319-17336).
fn lifted(m: &Arc<Mesh>) -> Arc<Mesh> {
    if m.faces() == 0 {
        return m.clone();
    }
    let n = face_normal((m, 0));
    Columns { pos: m.shape.pos.map(|q| add_scaled(q, &n, CONSOLE_LIFT_FT)), hints: None, ..Columns::of(m) }.finish(Some(m))
}

// ------------------------------------------------------------------ stations

/// A part one can sit, stand or lie at.
struct Seat {
    part: PartId,
    /// The name of the room it is in, "" for none, and then nobody gets in. None for a post, which is taken from any room.
    room: Option<QStr>,
    places: Vec<Place>,
}

/// One of a part's places: a medic station has the medic's and the patient's, a game table four.
struct Place {
    /// What ClosestStation measures to.
    near: Vec3,
    /// The place's origin, and which way is up in it.
    at: Vec3,
    up: Up,
}

enum Up {
    /// Level with the gravity one feels, facing this point (AuScStation::OperatorStation, OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:15960-15996).
    Level { facing: Vec3 },
    /// The face's own.
    Face(Vec3),
}

impl Seat {
    /// ClosestStation, then AttemptConsoleEntry's reach (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:1742-1753).
    fn reached(&self, at: &Vec3, up: &Vec3) -> bool {
        let far = |p: &Place| {
            let v = sub(&p.near, at);
            dot(&v, &v)
        };
        // Of two as near, the later (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:16622-16631, :19996-20037).
        let Some(p) = self.places.iter().reduce(|a, b| if far(a) < far(b) { a } else { b }) else { return false };
        let z = match &p.up {
            Up::Face(z) => *z,
            Up::Level { facing } => {
                let (x, y) = level_frame(&p.at, facing, up);
                unit_div_or_x(&cross(&x, &y))
            }
        };
        let v = sub(at, &p.at);
        let high = dot(&v, &z);
        let flat = add_scaled(&v, &z, -high);
        !(dot(&flat, &flat) > 3.0 * 3.0 || high < -3.0 || high > 6.0)
    }
}

/// The stations of the design's report in the order they are asked: command, crew, transporters, turrets, game tables, designers, guard posts,
/// citizen posts (DaSc::CanEnterConsole, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:1518-1735; which is which, checks/report.rs). In part order where the
/// game walks a hash. The report itself isn't asked for: it measures the hull, which takes seconds.
fn seats_of(d: &Arc<Design>) -> Result<Vec<Seat>, SohError> {
    let mut out: Vec<(u8, Seat)> = vec![];
    for p in &live_parts(d) {
        let rank = match p.ty {
            STATION_COMMAND | CONSOLE_COMMAND => 0,
            STATION_ENGINEER..=STATION_TRANSPORTER | CONSOLE_ENGINEER..=CONSOLE_TRANSPORTER => {
                let module = if let Some(SettingValue::Num(x)) = setting_of(p, "module") { *x as u16 } else { 0 };
                if sc_module_system(module) == sys::TRANSPORTER { 2 } else { 1 }
            }
            TURRET => 3,
            GAME_TABLE => 4,
            STATION_DESIGNER => 5,
            TROOP_POST => 6,
            CITIZEN_POST => 7,
            _ => continue,
        };
        let room = if rank >= 6 {
            None
        } else {
            let at = if p.ty == GAME_TABLE { screen_center(p) } else { operator_loc(p)? };
            let id = at.map_or(Ok(PartId(0)), |at| room_void_containing_loc(d, &at, 0.5))?;
            Some(d.parts.held(id).filter(|_| id != PartId(0)).map_or_else(|| Arc::from([]), |v| room_name(v)))
        };
        out.push((rank, Seat { part: p.id, room, places: places_of(p)? }));
    }
    out.sort_by_key(|x| x.0);
    Ok(out.into_iter().map(|x| x.1).collect())
}

/// Where one is at a station, by its class's OperatorStation, PatientStation and ClosestStation. None for a turret with no gunner screen.
fn places_of(p: &Arc<Part>) -> Result<Vec<Place>, SohError> {
    let patient = || {
        let b = suffix_of(p);
        station_layout(p.ty, body_version(p), b).map_or(Ok(None), |s| point_at(b, s.patient))
    };
    Ok(match p.ty {
        TURRET => {
            // AuScTurret::OperatorStation, OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:21320-21352: toward the middle of the screen's box.
            let screen = state_mesh(p, TURRET_STATES[2]).and_then(face_list_extents);
            let Some(b) = screen else { return Ok(vec![]) };
            let at = decode_turret(p)?.gunner_location;
            vec![Place { near: at, at, up: Up::Level { facing: std::array::from_fn(|k| (b.min[k] + b.max[k]) / 2.0) } }]
        }
        STATION_COMMAND..=STATION_TRANSPORTER | STATION_DESIGNER => {
            let (Some(at), Some(facing)) = (operator_loc(p)?, screen_center(p)) else { return Ok(vec![]) };
            [Some(at), patient()?].into_iter().flatten().map(|at| Place { near: at, at, up: Up::Level { facing } }).collect()
        }
        _ => {
            let Some(q) = quad_frame(p) else { return Ok(vec![]) };
            let place = |near, at| Place { near, at, up: Up::Face(q.z) };
            let seat = |x: f64, y: f64| {
                let at = add_scaled(&add_scaled(&add_scaled(&q.o, &q.x, x), &q.y, y), &q.z, SEAT_HEIGHT_FT);
                place(at, at)
            };
            match p.ty {
                GAME_TABLE => vec![seat(4.0, 4.0), seat(4.0, -4.0), seat(-4.0, -4.0), seat(-4.0, 4.0)],
                TROOP_POST | CITIZEN_POST => vec![place(q.o, q.o)],
                // A console's seat is over its face, and it is the face that is measured to (OperatorLoc, OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:17284, :17343-17349, :17847-17856).
                _ => std::iter::once(place(q.o, add_scaled(&q.o, &q.z, SEAT_HEIGHT_FT))).chain(patient()?.map(|at| place(at, at))).collect(),
            }
        }
    })
}
