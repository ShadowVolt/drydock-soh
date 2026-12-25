// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! How the game's crew walk a route: when they run, when a joint counts as reached, and when they have arrived. Nothing of
//! Drydock's own is here, so a walk mode can move people by this file, geometry/movement.rs (a step, the floor) and
//! geometry/paths.rs (the route); how Drydock lays paths for them is paths.rs and path_plan.rs.
//!
//! A person is one point, the body's middle: no width and no height: what stops them is asked of the
//! line from one place to the next (OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.cpp:2624-2632).

use super::bays::launchers_for_door;
use crate::companion::{DesignState, DoorIs, DoorsAre};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::format::units::FEET_PER_METER;
use crate::checks::diagnostics_pathing::up_of;
use crate::checks::geometry_checks::room_void_gravity_up;
use crate::format::part_types::{DOOR, LIFT, PATH_LADDER, ROOM_VOID};
use crate::geometry::paths::path_segment_ends;
use crate::geometry::obstruction::{is_inside_hull, live_of, obstruction_model, solid_silhouette};
use crate::geometry::silhouette::silhouette_path_blocked;
use crate::geometry::state::flight_state;
use crate::model::settings::{setting_of, SettingValue};
use crate::model::state_parts::{decode_door, DOOR_AUTOMATIC, DOOR_DECOR_AUTOMATIC, DOOR_HULL, DOOR_STANDARD};
use crate::model::bodies::door_stop_name;
use crate::geometry::movement::{floor_trace, path_blocked};
use crate::geometry::voids::{is_inside_void, void_containing};
use crate::vec3::{add_scaled, clamp01, distance, dot, lerp, sub, Vec3};
use std::sync::Arc;

/// RUN_FAR_ENOUGH: a walker this far from the next joint runs, and nearer than it walks (OpenShoresMain@063e763
/// src/lib/atom/entities/actors/dasentient.cpp:47, :4284-4295).
pub const RUN_FROM_FT: f64 = 15.0;
/// How near a joint counts as reached, on foot and on a ladder (AuScRouteLoc::HasArrived, OpenShoresMain@063e763
/// src/lib/data/designs/auscroute.cpp:23-51).
pub const REACHED_FT: f64 = 2.0;
pub const REACHED_ON_LADDER_FT: f64 = 1.0;
/// How far over a place its room is read, along the room's own up (DaSc::InsideRoom, OpenShoresMain@063e763
/// src/lib/atom/entities/vehicles/dasc.cpp:6628-6646).
pub const PLACE_RISE_FT: f64 = 0.1;

/// Whether a walker runs toward a joint this far off.
pub fn runs(to_next_ft: f64) -> bool {
    to_next_ft >= RUN_FROM_FT
}

/// Whether a joint counts as reached by a body whose middle is at `middle`, `over_feet` over its feet: on foot it is measured from
/// the line between the feet and a meter over the middle, on a ladder from the middle.
pub fn has_reached(joint: &Vec3, middle: &Vec3, over_feet: f64, up: &Vec3, on_ladder: bool) -> bool {
    if on_ladder {
        let off = sub(joint, middle);
        return dot(&off, &off) < REACHED_ON_LADDER_FT * REACHED_ON_LADDER_FT;
    }
    let (feet, head) = (add_scaled(middle, up, -over_feet), add_scaled(middle, up, FEET_PER_METER));
    let (way, off) = (sub(&head, &feet), sub(joint, &feet));
    let long = dot(&way, &way);
    let t = if long > 0.0 { (dot(&off, &way) / long).clamp(0.0, 1.0) } else { 0.0 };
    let off = sub(joint, &add_scaled(&feet, &way, t));
    dot(&off, &off) < REACHED_FT * REACHED_FT
}

/// How near its switches someone has to pass for an automatic door to open.
const OPENS_FROM_FT: f64 = 2.0 * FEET_PER_METER;
/// The default person's middle over their feet.
pub const MIDDLE_OVER_FEET_FT: f64 = 3.0;
/// The heights of a middle that a way is tried with, ft. The range is ours: the default human's is 0.90 m (preview/figure.rs), and the smaller default
/// body's 2.6 to 2.8 ft by its pose (preview/recorded/default-human-female.txt). A race's size is its player's own choice in 32 steps
/// (OpenShoresMain@063e763 src/lib/data/biology/dhdna.h:210), and no floor suits them all.
pub const MIDDLES_FT: [f64; 6] = [3.0, 2.6, 2.7, 2.8, 2.9, 3.1];

/// How a walk straight toward a joint ends.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WalkEnd {
    Arrives,
    /// Something solid is in the way at the height the body has there.
    Stopped,
    /// They come under or over the joint, too far from it for it to count: they went off an edge on the way.
    Misses,
}

/// A door across a leg that crew come up against shut.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Shut {
    pub door: PartId,
    /// A leg tied to its Open state has crew open it, a locked one too: only passengers are kept out. Not a lift's, a launcher's, or one that gives onto
    /// space.
    pub by_tie: bool,
}

/// The door that shuts an untied leg to crew: one across it that doesn't open to someone passing by. An automatic door does, from 2 m
/// off its switches; a hull, lift, launcher, manual or locked one doesn't (OpenShoresMain@063e763
/// src/lib/data/designs/auscreporthelpers.cpp:75-78, 724-750; OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:7421-7437).
/// Crew open such a door only on a path tied to it (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:8043-8045, 8065-8067;
/// OpenShoresMain@063e763 src/lib/atom/entities/actors/dasentient.cpp:4276-4281), so an untied leg through one stops them.
/// A path tied to a lift's door that ends in its car makes crew ride the lift, which is the lift's own switch to say: never tied here.
pub fn shut_door(d: &Arc<Design>, from: &Vec3, to: &Vec3) -> Result<Option<Shut>, SohError> {
    let all = shut_doors(d, from, to, flight_state())?;
    // A path is tied to one door.
    let one = all.len() == 1;
    Ok(all.first().map(|x| Shut { by_tie: x.by_tie && one, ..*x }))
}

/// Every such door, with those set by themselves in `s` as they are there: one said to be open stops nobody, and a locked one doesn't open by itself.
pub fn shut_doors(d: &Arc<Design>, from: &Vec3, to: &Vec3, s: &DesignState) -> Result<Vec<Shut>, SohError> {
    let shut = DesignState { doors: DoorsAre::Closed, ..*flight_state() };
    let mut found = vec![];
    for p in live_of(d, &[DOOR]) {
        let set = s.apart.and_then(|a| a.doors.get(&p.id));
        if matches!(set, Some(DoorIs::Open)) {
            continue;
        }
        if !solid_silhouette(d, p, &shut)?.is_some_and(|s| silhouette_path_blocked(&s, from, to)) {
            continue;
        }
        let door = decode_door(p)?;
        let near = |q: &Vec3| {
            let way = sub(to, from);
            let t = clamp01(dot(&sub(q, from), &way) / dot(&way, &way).max(1e-9));
            distance(q, &add_scaled(from, &way, t)) <= OPENS_FROM_FT
        };
        let locked = matches!(set, Some(DoorIs::Locked)) || setting_of(p, "door_locked") == Some(&SettingValue::Bool(true));
        let launcher = !launchers_for_door(d, p.id)?.is_empty();
        if matches!(door.access, DOOR_AUTOMATIC | DOOR_DECOR_AUTOMATIC) && !locked && !launcher && door.switches.iter().flatten().any(near) {
            continue;
        }
        let mut by_tie = !launcher && door_stop_name(p).is_empty() && matches!(door.access, DOOR_AUTOMATIC | DOOR_STANDARD | DOOR_HULL);
        if by_tie && door.access == DOOR_HULL {
            let m = obstruction_model(d, flight_state())?;
            let n = distance(from, to).ceil().max(1.0);
            for i in 0..=n as usize {
                by_tie = by_tie && is_inside_hull(&m, &lerp(from, to, i as f64 / n))?;
            }
        }
        found.push(Shut { door: p.id, by_tie });
    }
    Ok(found)
}

/// Someone standing at `from` who walks straight toward `to`, a foot at a time: level, along their own up, down to any floor below
/// them and up onto any less than their middle above their feet. Each is the game's: the way is turned to in plan alone
/// (OpenShoresMain@063e763 src/lib/atom/entities/actors/dasentient.cpp:4348-4395); the floor is DaSc::FloorHt's, through every room
/// under them, and where no void is they keep their height (OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.cpp:3702-3720,
/// OpenShoresMain@063e763 src/lib/data/designs/auscdesign.cpp:2952-2998); feet under a floor are put
/// on it at once (OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.cpp:626-653). A fall is taken as done at the step it begins.
///
/// It is crew's own walk: DaSentient::MoveToCapsuleLoc and MoveInsideCapsule (OpenShoresMain@063e763 src/lib/atom/entities/actors/dasentient.cpp:4020-4345) follow the route by
/// MoveInDirection, and the step, the floor and the fall under it are DaAtom's, one for crew and players (OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.cpp:487, 2367, 3150, 3627).
///
/// Someone in reach of a ladder doesn't fall (OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.cpp:3719-3724,
/// OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:1872-1888).
pub fn walk_toward(d: &Arc<Design>, from: &Vec3, to: &Vec3, s: &DesignState) -> Result<WalkEnd, SohError> {
    walk_toward_as(d, from, to, s, MIDDLE_OVER_FEET_FT)
}

/// Whether people of every height in `MIDDLES_FT` walk from one place to the other and back. The answer for a line that something stands in: people
/// step up onto what is under their middle, so a low step stops none, and a stair's side that one gets onto another walks into.
pub fn all_get_over(d: &Arc<Design>, a: &Vec3, b: &Vec3, s: &DesignState) -> Result<bool, SohError> {
    for middle in MIDDLES_FT {
        if walk_toward_as(d, a, b, s, middle)? != WalkEnd::Arrives || walk_toward_as(d, b, a, s, middle)? != WalkEnd::Arrives {
            return Ok(false);
        }
    }
    Ok(true)
}

/// `walk_toward` for a body whose middle is `middle` over its feet.
fn walk_toward_as(d: &Arc<Design>, from: &Vec3, to: &Vec3, s: &DesignState, middle: f64) -> Result<WalkEnd, SohError> {
    let mut up = [0.0, 0.0, 1.0];
    let mut ladders = vec![];
    for p in live_of(d, &[PATH_LADDER]) {
        ladders.extend(path_segment_ends(p)?);
    }
    let by_ladder = |p: &Vec3| -> Result<bool, SohError> {
        for [a, b] in &ladders {
            let way = sub(b, a);
            let near = add_scaled(a, &way, clamp01(dot(&sub(p, a), &way) / dot(&way, &way).max(1e-9)));
            if distance(p, &near) <= FEET_PER_METER && !path_blocked(d, p, &near, s)? {
                return Ok(true);
            }
        }
        Ok(false)
    };
    let mut settle = |p: &Vec3, held: Option<Vec3>| -> Result<(Vec3, Vec3), SohError> {
        let first = void_containing(d, p, s, None, None)?;
        if let Some(v) = first.as_ref().filter(|v| v.ty == ROOM_VOID) {
            up = up_of(v)?;
        }
        let lift = if first.is_some() { middle - floor_trace(d, p, s, Some(&up))?.h } else { 0.0 };
        // Down only where nothing holds them.
        let at = if lift < 0.0 && by_ladder(p)? { held.unwrap_or(*p) } else { add_scaled(p, &up, lift) };
        Ok((at, up))
    };
    let (mut at, mut up) = settle(from, None)?;
    for _ in 0..(2.0 * distance(from, to)).ceil() as usize + 4 {
        if has_reached(to, &at, middle, &up, false) {
            return Ok(WalkEnd::Arrives);
        }
        let way = sub(to, &at);
        let flat = add_scaled(&way, &up, -dot(&way, &up));
        let long = dot(&flat, &flat).sqrt();
        if long < 0.01 {
            break;
        }
        let next = add_scaled(&at, &flat, 1f64.min(long) / long);
        if path_blocked(d, &at, &next, s)? {
            return Ok(WalkEnd::Stopped);
        }
        (at, up) = settle(&next, Some(next))?;
    }
    Ok(WalkEnd::Misses)
}

/// The room a place is in, as an order to go there reads it (OpenShoresMain@063e763
/// src/lib/atom/entities/actors/dasentient.cpp:2923-2937). None for a place in no room.
pub fn room_of_place(d: &Arc<Design>, place: &Vec3, s: &DesignState) -> Result<Option<PartId>, SohError> {
    for v in live_of(d, &[ROOM_VOID, LIFT]) {
        if is_inside_void(d, v, &add_scaled(place, &room_void_gravity_up(d, v.id)?, PLACE_RISE_FT), s)? {
            return Ok(Some(v.id));
        }
    }
    Ok(None)
}
