// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! What belongs flat on the floor and stands on edge, half under it: berths, posts, consoles, parking spots and launchers. Earlier builds
//! of Drydock laid them so for Claude, with the frame of a wall screen and its middle on the floor.
//!
//! The game takes the way of whoever or whatever is there from the quad alone, its normal being their up, and never asks for gravity:
//! a berth's sleeper (AuScBerth::OperatorStation, OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:19551-19563; a player who spawns
//! aboard, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:15206-15216), a post's occupant (auscparts.cpp:18391-18403), a
//! console's operator (:17308-17349), a parked vehicle (:18820-18829) and a launcher's craft (:19460-19471).
//!
//! That works for a design as well: somebody can sleep upright in a tube, and a silo can throw straight up. So a quad on edge is told only when
//! its middle is on the floor, which puts half of what it holds under it, and a launcher only when its way out ends in the hull besides. A
//! runway on edge is never told: craft are brought in from along it, whichever way that is, and nobody stands there
//! (AuScSpaceVehicleLandingSystem::LandingSystemPosition, :21948-21958).

use crate::build::crew_spots::{gravity_up_at, quad_frame, QuadFrame};
use crate::checks::diagnostics_collision::{live_of, told};
use crate::checks::problem::{Problem, Severity, Weight};
use crate::checks::report::launch_line;
use crate::format::design::Design;
use crate::format::errors::{guarded, SohError};
use crate::format::part_types::*;
use crate::format::parts::Part;
use crate::geometry::movement::height_above_floor;
use crate::geometry::obstruction::{is_inside_hull, obstruction_model};
use crate::geometry::state::flight_state;
use crate::model::mat4::Mat4;
use crate::model::old_plan::plan_answers_room_lookups;
use crate::planned::Makers;
use crate::vec3::{add_scaled, cross, dot, sub, unit_div_or_x, Vec3};
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

pub const ON_EDGE: &str = "laid-on-edge";

/// On edge: the quad's normal is more than 60 degrees off up. A choice; a slope isn't meant.
const LEANS: f64 = 0.5;
/// How far the middle may be from the floor and still be on it, from how high over it the floor is looked for, and how far under it the quad
/// has to reach. Choices.
const AT_FLOOR_FT: f64 = 0.5;
const LOOK_FT: f64 = 1.0;
const UNDER_FT: f64 = 0.5;
/// How far over the floor it is laid, as a new one is (packages/core-rs/src/api/interior.ts OVER_FLOOR_FT).
const OVER_FLOOR_FT: f64 = 0.05;

/// What of the ship lies on the floor, but for a runway.
const TYPES: [u8; 6] = [GROUND_VEHICLE_PARKING_SPOT, SPACE_VEHICLE_PARKING_SPOT, WATER_VEHICLE_PARKING_SPOT, ROCKET_PARKING_SPOT, VEHICLE_SPOT, SPACE_VEHICLE_LAUNCHER];

fn types() -> Vec<u8> {
    (CONSOLE_COMMAND..=CONSOLE_TRANSPORTER).chain(BERTH_CAPT..=BERTH_TROOP).chain([TROOP_POST, CITIZEN_POST, LIVESTOCK_POST]).chain(TYPES).collect()
}

/// A quad that stands on edge in the floor.
struct Stood {
    frame: QuadFrame,
    up: Vec3,
    /// Its middle on the floor.
    floor: Vec3,
}

fn stood(d: &Arc<Design>, p: &Arc<Part>) -> Result<Option<Stood>, SohError> {
    let Some(frame) = quad_frame(p).filter(|q| q.o.iter().chain(&q.x).chain(&q.y).all(|x| x.is_finite())) else { return Ok(None) };
    let up = unit_div_or_x(&gravity_up_at(d, &frame.o)?);
    if dot(&frame.z, &up).abs() > LEANS {
        return Ok(None);
    }
    let corners = p.meshes().next().map(|m| m.shape.pos.view().iter().map(|v| dot(&sub(v, &frame.o), &up)).fold(0.0, f64::min));
    if corners.is_none_or(|low| low > -UNDER_FT) {
        return Ok(None);
    }
    let over = guarded(|| height_above_floor(d, &add_scaled(&frame.o, &up, LOOK_FT), flight_state(), Some(&up)), f64::INFINITY)? - LOOK_FT;
    if !(over.abs() <= AT_FLOOR_FT) {
        return Ok(None);
    }
    if let Some([_, exit]) = launch_line(p) {
        if !is_inside_hull(&obstruction_model(d, flight_state())?, &exit)? {
            return Ok(None);
        }
    }
    Ok(Some(Stood { floor: add_scaled(&frame.o, &up, -over), frame, up }))
}

/// The turn that lays such a part flat where it is, facing the way its face did, as `at` was meant; None for one that doesn't stand so.
pub(crate) fn laid_flat(d: &Arc<Design>, p: &Arc<Part>) -> Result<Option<Mat4>, SohError> {
    if !types().contains(&p.ty) {
        return Ok(None);
    }
    let Some(Stood { frame: q, up, floor }) = stood(d, p)? else { return Ok(None) };
    let level = |v: &Vec3| unit_div_or_x(&add_scaled(v, &up, -dot(v, &up)));
    // A quad on its side has its head level already; one that stands looks along its normal.
    let ahead = if dot(&q.y, &up).abs() < LEANS { level(&q.y) } else { level(&q.z) };
    let across = cross(&ahead, &up);
    let to = add_scaled(&floor, &up, OVER_FLOOR_FT);
    let mut m: Mat4 = [0.0; 16];
    m[15] = 1.0;
    for i in 0..3 {
        for j in 0..3 {
            m[i * 4 + j] = across[i] * q.x[j] + ahead[i] * q.y[j] + up[i] * q.z[j];
        }
        m[i * 4 + 3] = to[i] - (0..3).map(|j| m[i * 4 + j] * q.o[j]).sum::<f64>();
    }
    Ok(Some(m))
}

/// What becomes of what the game puts there, in words, and how bad that is.
fn says(ty: u8) -> (&'static str, &'static str, Weight) {
    match ty {
        BERTH_CAPT..=BERTH_TROOP => ("Berth", "A player who starts aboard here is put along it, on end and half under the floor.", Weight::Shows),
        TROOP_POST | CITIZEN_POST | LIVESTOCK_POST => ("Post", "Whoever has this post is tipped over with it, half under the floor.", Weight::Shows),
        CONSOLE_COMMAND..=CONSOLE_TRANSPORTER => ("Console", "Whoever works at it sits tipped over with it, in the floor.", Weight::Shows),
        SPACE_VEHICLE_LAUNCHER => ("Launcher", "It throws its craft straight up or down, into the hull.", Weight::Breaks),
        _ => ("Parking spot", "A vehicle that parks here is tipped over with it, half under the floor.", Weight::Breaks),
    }
}

/// One finding for each part that stands on edge in the floor. A ship from the old designer finds its rooms by its plan, which isn't asked here.
pub(crate) fn on_edge(d: &Arc<Design>) -> Result<Vec<Problem>, SohError> {
    let mut out = vec![];
    let parts = live_of(d, &types());
    if parts.is_empty() || plan_answers_room_lookups(d)? {
        return Ok(out);
    }
    for p in parts {
        let Some(s) = stood(d, p)? else { continue };
        let (what, why, weight) = says(p.ty);
        let problem = told(
            ON_EDGE,
            Severity::Warning,
            format!("{what} {} stands on edge in the floor.", p.id),
            format!("{why} The game takes the way they lie, stand or park from this part alone. Earlier builds of Drydock put it so for Claude."),
            "Lay it flat on the floor.",
            &[p.id],
            vec![s.floor],
        );
        out.push(problem.weighing(weight));
    }
    Ok(out)
}
