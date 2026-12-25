// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! What a shot or a line of sight can meet (geometry/sightable.ts): each part's triangles by its type's rule.

use crate::companion::DesignState;
use crate::format::design::Design;
use crate::format::errors::{guarded, SohError};
use crate::format::part_types::*;
use crate::format::parts::{Part, StateId};
use crate::geometry::obstruction::live;
use crate::geometry::rasterise::{each_tri, part_faces, state_mesh};
use crate::geometry::rays::face_normal;
use crate::geometry::state::{door_state_in, gear_state_in, DOOR_LOCKED_CLOSED};
use crate::mesh::Mesh;
use crate::model::state_parts::DOOR_CLOSED;
use crate::planned::Makers;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

#[derive(Clone)]
pub struct SightTrianglesResult {
    pub tris: Vec<f64>,
    pub owner: Vec<i32>,
}

named! {
    /// Which of a part's faces stop a shot: its own, its own lifted off what they lie on, those of the state it is in, a turret's of three states, or none.
    pub enum StopsShots {
        Faces = "faces",
        Lifted = "lifted",
        State = "state",
        Turret = "turret",
        Never = "never",
    }
}

/// Which faces of a part of a type stop a shot (STOPS_SHOTS); a type that isn't in the game's list has none.
pub fn stops_shots(ty: u8) -> StopsShots {
    match ty {
        HULL | ROOM | WINDOW | HEADLIGHT_LENS | NAV_LIGHT_LENS | ROTATING_BEACON_LENS | STROBE_LENS | LIGHT_LENS => StopsShots::Faces,
        STATUS_ALERT | STATUS_LIFE_SUPPORT | STATUS_MISSION | STATUS_WORLD_MAP => StopsShots::Faces,
        PANEL_CAPACITOR | PANEL_FTL_DRIVE | PANEL_LIFE_SUPPORT | PANEL_MANEUVER_DRIVE | PANEL_POWER_PLANT | PANEL_SENSOR | PANEL_SHIELD | PANEL_WEAPON => StopsShots::Faces,
        STATION_COMMAND | STATION_DESIGNER | STATION_ENGINEER | STATION_FIRE_CONTROL | STATION_HELM | STATION_MEDIC | STATION_NAVIGATOR => StopsShots::Faces,
        STATION_POWER_RELAY | STATION_SENSOR | STATION_SHIELD | STATION_TRANSPORTER => StopsShots::Faces,
        EMPIRE_FLAG | EMPIRE_NAME | SHIP_NAME | CAPT_NAME | BERTH_NAME | SPACE_VEHICLE_PARKING_SPOT | SPACE_VEHICLE_LAUNCHER => StopsShots::Faces,
        BERTH_CAPT | BERTH_CREW | BERTH_OFFICER | BERTH_PASSENGER | BERTH_TROOP | GAME_TABLE | ROCKET_PARKING_SPOT => StopsShots::Faces,
        TREE | SHRUB | CAMERA | BARRIER | BUILD_ZONE => StopsShots::Faces,
        CONSOLE_COMMAND | CONSOLE_ENGINEER | CONSOLE_FIRE_CONTROL | CONSOLE_HELM | CONSOLE_MEDIC | CONSOLE_NAVIGATOR => StopsShots::Lifted,
        CONSOLE_POWER_RELAY | CONSOLE_SENSOR | CONSOLE_SHIELD | CONSOLE_TRANSPORTER => StopsShots::Lifted,
        DOOR | LANDING_GEAR => StopsShots::State,
        TURRET => StopsShots::Turret,
        _ => StopsShots::Never,
    }
}

/// How far a console's screen is drawn off its face.
pub(crate) const CONSOLE_LIFT_FT: f64 = 0.1;
/// The states of a turret whose meshes are drawn.
pub(crate) const TURRET_STATES: [StateId; 3] = [StateId(0), StateId(1), StateId(2)];

/// The mesh of the state a door or landing gear is in: a locked door's closed one when it has none of its own.
fn state_seen<'a>(p: &'a Arc<Part>, s: &DesignState) -> Result<Option<&'a Arc<Mesh>>, SohError> {
    let state = if p.ty == LANDING_GEAR { gear_state_in(p, s) } else { door_state_in(p, s) };
    let Some(state) = guarded(|| state.map(Some), None)? else { return Ok(None) };
    let closed = || if p.ty != LANDING_GEAR && state == DOOR_LOCKED_CLOSED { state_mesh(p, DOOR_CLOSED) } else { None };
    Ok(state_mesh(p, state).or_else(closed))
}

/// Every triangle of design `d` a line of sight can meet in state `s`, 9 numbers each, in part order, with its part's id.
pub fn sight_triangles(d: &Arc<Design>, s: &DesignState) -> Result<SightTrianglesResult, SohError> {
    let mut out = SightTrianglesResult { tris: vec![], owner: vec![] };
    for (_, p) in live(d) {
        let stops = stops_shots(p.ty);
        let meshes: [Option<&Arc<Mesh>>; 3] = match stops {
            StopsShots::Never => continue,
            StopsShots::Faces | StopsShots::Lifted => [part_faces(p), None, None],
            StopsShots::State => [state_seen(p, s)?, None, None],
            StopsShots::Turret => TURRET_STATES.map(|k| state_mesh(p, k)),
        };
        for m in meshes.into_iter().flatten() {
            for f in 0..m.faces() {
                let n = (stops == StopsShots::Lifted).then(|| face_normal((m, f)));
                for t in each_tri((m, f)) {
                    for v in &t {
                        out.tris.extend(match &n {
                            Some(n) => crate::vec3::add_scaled(v, n, CONSOLE_LIFT_FT),
                            None => *v,
                        });
                    }
                    out.owner.push(i32::from(p.id.0));
                }
            }
        }
    }
    Ok(out)
}
