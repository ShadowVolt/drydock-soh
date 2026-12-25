// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! What is round a body: its room, which way is up, the floor under it, a ladder in reach, gravity and air. Worked out anew after every
//! move, when it is next asked for, and not before: a body at rest costs nothing.

use super::asks::{Asks, Floor, Where};
use super::body::{Body, In};
use super::outside::{around_outside, into_the_sea, Flight, Outside};
use super::ship::Ship;
use super::turning::{into, place};
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::format::units::HULL_SIZE_LIMIT_FT;
use crate::vec3::{dot, same_point, Vec3};

/// Nearer the floor than this is on it (d_GroundTolerance, OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.h:94).
pub const ON_GROUND_FT: f64 = 0.25;
/// People stand this far over the floor (OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.cpp:3714).
pub const OVER_FLOOR_FT: f64 = 1.0 / 12.0;

/// AuQueryEnvironment, as much as a ship and a plain world have of it.
#[derive(Clone, PartialEq, Debug)]
pub struct Around {
    pub place: Where,
    /// m_GravityNormal: the way up, in the body's own frame.
    pub up: Vec3,
    /// m_terNormal: the floor's normal, in the body's own frame; `up` where there is no floor.
    pub floor_normal: Vec3,
    /// m_FallDist: the feet over the floor, less the inch they stand up. Negative with the feet under it. 0 where there is no floor.
    pub fall: f64,
    /// m_OnGround isn't OG_None: near enough the floor, with gravity.
    pub on_ground: bool,
    /// m_OnGround is OG_Metal: a deck, or the ship's outside. Else, with `on_ground`, the bare ground. Friction asks for it.
    pub on_metal: bool,
    /// EB_Gravity. Aboard it is the ship's own pull, whatever the room's gravity type.
    pub gravity: bool,
    /// How hard, ft/s², for one outside; aboard the ship's own is asked (`Ship::gravity`).
    pub pull: f64,
    /// EB_GravityWell: the first void here has Zero gravity.
    pub gravity_well: bool,
    /// Weightless by the rules of the game's designer: in control of one's movement with nothing to hold on to (`Flight::Designer`).
    pub steady: bool,
    /// EB_InLadderWell.
    pub ladder_in_reach: bool,
    /// EB_InWater: the feet are in the sea. Never in a room.
    pub in_water: bool,
    /// EB_CGUnderwater with it: so far under that one floats there (IsCGSubmerged). Whether one swims is `swims`'s to say.
    pub submerged: bool,
    /// m_WaterDepth: from the surface to the bottom there, ft, 0 for one who isn't in the water.
    pub water_depth: f64,
    /// InDeepEnoughLiquidToSwim: at least as deep as the middle of one who stands is high. By the shore one lies in the water and creeps.
    pub deep_enough: bool,
    /// EB_MouthUnderwater with EB_InWater.
    pub mouth_under: bool,
    /// m_SeaDepth: the eye under the surface, ft, 0 where it is over it.
    pub sea_depth: f64,
    /// AltitudeMSL: the middle over the surface, ft. For one in the water alone.
    pub over_sea: f64,
    /// EB_InAtmosphere: with a planet's air round the ship or the body, whether it can be breathed or not.
    pub in_atmosphere: bool,
    /// m_fAirDensity, 0 to 1: the room's pressure (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:1051), or the air outside.
    pub air_density: f32,
}

impl Default for Around {
    /// As AuQueryEnvironment::Init leaves it (OpenShoresMain@063e763 src/lib/atom/core/auqueryenvironment.h:158-188).
    fn default() -> Around {
        Around {
            place: Where::Outside,
            up: [0.0, 0.0, 1.0],
            floor_normal: [0.0, 0.0, 1.0],
            fall: 0.0,
            on_ground: false,
            on_metal: false,
            gravity: false,
            pull: 0.0,
            gravity_well: false,
            steady: false,
            ladder_in_reach: false,
            in_water: false,
            submerged: false,
            water_depth: 0.0,
            deep_enough: false,
            mouth_under: false,
            sea_depth: 0.0,
            over_sea: 0.0,
            in_atmosphere: false,
            air_density: 0.0,
        }
    }
}

impl Around {
    /// Under water and with room to swim (OpenShoresMain@063e763 src/lib/atom/entities/actors/daperson.cpp:18414).
    pub fn swims(&self) -> bool {
        self.submerged && self.deep_enough
    }
    pub fn room_id(&self) -> Option<PartId> {
        match &self.place {
            Where::Room { id, .. } => Some(*id),
            _ => None,
        }
    }
}

/// The ship's own way up, for a room that has none of its own. The game takes it from the ship's surroundings: away from the planet, which for a
/// landed ship is its z, or in space away from the star (OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.cpp:3894-3900, :3943). It is asked aboard a weightless ship alone, as with gravity each room's own up counts (auscparts.cpp:6346-6350); it pulls nobody there, so here it is the z however the ship lies.
pub(super) const SHIP_UP: Vec3 = [0.0, 0.0, 1.0];

/// DaAtom::CreateEnvironmentQuery's part for a body in a ship, in its order (OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.cpp:3627-3760, :3915-4037): room, up, floor, ladder, gravity, air. The
/// ceiling isn't asked: the game works it out and, aboard, never uses it (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:5226-5240).
///
/// In the hull and in no room there is no way up at all: `up` is zero, so nothing pulls and nothing turns the body. With gravity on it counts as on the ground
/// all the same, as `fall` stays 0 where no floor is found.
pub fn look_around(ask: &dyn Asks, ship: &Ship, o: &Outside, b: &Body) -> Result<Around, SohError> {
    let at = place(&b.at);
    let ship_gravity = ship.gravity(o) != 0.0;
    let room = ask.room_at(&ship.states, &at)?;
    // InsideRoomType, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:6782-6839; DoGetRoomUp, OpenShoresMain@063e763 src/lib/atom/entities/actors/dacreature.cpp:9552-9555.
    let own = ship_gravity || b.pose.is_locked() || b.pose.is_ladder();
    let up = match &room {
        Where::Room { id, .. } => ask.up_in(&ship.states, *id, own, &SHIP_UP)?,
        _ => [0.0; 3],
    };
    let mut a = Around { up: into(&b.at, &up), in_atmosphere: o.in_atmosphere, ..Around::default() };

    // FloorHt, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:5411-5529.
    let floor = if room != Where::Outside {
        ask.floor(&ship.states, &at, &up)?
    } else {
        // Still the ship's, though outside it: in reach of a ladder. The ship below is looked for, and nothing else is.
        let below = [at[0], at[1], at[2] - HULL_SIZE_LIMIT_FT];
        let hit = if at[2] > HULL_SIZE_LIMIT_FT { None } else { ask.sight(&ship.states, &at, &below)? };
        hit.filter(|h| !same_point(&h.normal, &[0.0; 3])).map(|h| Floor { height: at[2] - h.at[2], normal: h.normal, gravity_well: false })
    };
    let middle = b.middle_over_feet() as f64;
    match floor {
        Some(f) => {
            a.floor_normal = into(&b.at, &f.normal);
            a.fall = f.height - middle - OVER_FLOOR_FT;
            a.gravity_well = f.gravity_well;
        }
        None => a.floor_normal = a.up,
    }

    a.ladder_in_reach = ask.ladder(&ship.states, &at)?.is_some();
    if ship_gravity {
        a.gravity = true;
        a.on_ground = a.fall < ON_GROUND_FT;
        a.on_metal = a.on_ground;
    } else {
        a.steady = o.flight == Flight::Designer;
    }

    match &room {
        // DaSc::AirPressure, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:1051-1073: by the room's name.
        Where::Room { name, .. } => {
            a.air_density = match ship.air.iter().find(|(k, _)| *k == name) {
                Some((_, &p)) if p > 200 => 1.0,
                Some((_, &p)) => p as f32 / 200.0,
                None => 0.0,
            }
        }
        // "Hull" is a name the ship keeps no air under (AuScParts::RoomVoidNames, OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:7258-7280).
        Where::Hull => {}
        Where::Outside => {
            let s = o.at(&at);
            if s.in_atmosphere {
                a.air_density = s.air_density;
            }
            into_the_sea(&s, b, &mut a);
            // The ground, where it is nearer than what the ship has underfoot (OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.cpp:3991-4037).
            if let Some(ground) = s.ground {
                let fall = dot(&at, &s.up) - middle - ground;
                if fall < a.fall {
                    a.fall = fall;
                    if fall < ON_GROUND_FT {
                        a.on_ground = true;
                        a.on_metal = false;
                    }
                }
            }
        }
    }
    a.place = room;
    Ok(a)
}

/// LockEnvironmentQuery: works it out if it is stale, and that is the one place that does. Whoever changes `at`, `pose` or `parent`
/// sets `stale`, where the game calls InvalidateEnvironment, and not where it doesn't: some of its steps read old answers.
pub fn refresh(ask: &dyn Asks, ship: &Ship, o: &Outside, b: &mut Body) -> Result<(), SohError> {
    if b.stale {
        b.around = match b.parent {
            In::Ship => look_around(ask, ship, o, b)?,
            In::World => around_outside(ask, ship, o, b)?,
        };
        b.stale = false;
    }
    Ok(())
}
