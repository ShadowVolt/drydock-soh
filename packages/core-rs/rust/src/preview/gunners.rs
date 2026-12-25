// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! Turrets that turn with their gunner, the user or one of the crew. `checks/turret_fire.rs` has all that is worked out about a turret (its pose, its muzzle, what a shot meets), and nothing of it is
//! written again here; build/TURRET.md has the words.
//!
//! **The gun has no aim of its own:** at every tick it takes the gunner's heading in the ship and the tilt of their head, with power or without (DaCreature::Tick, OpenShoresMain@063e763
//! src/lib/atom/entities/actors/dacreature.cpp:1034-1040). So it swings to where the seat faces in the tick somebody sits down, and stays as it was left when they get up. Without power it is the gunner
//! who can't turn (`stations::may_turn`).

use super::asks::{ALL_SHUT, GEAR_UP};
use super::body::Body;
use super::camera::Camera;
use super::panels::marks::{From, Mark, What};
use super::ship::Ship;
use super::turning::rotation;
use crate::checks::turret_fire::{piece_matrices, shot_at, turret_facts, Pose, ShotResult};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::model::mat4::{apply_point, apply_vector};
use crate::model::state_parts::decode_turret;
use crate::vec3::{cross, scale, unit_div_or_x, Vec3};
use std::sync::Arc;

/// DaSc::PositionTurret (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:15335-15353): the gunner's heading in the ship is the turret's turn, their head's tilt its tilt. 0 is the bow, whichever
/// way the seat faces. Both are floats there.
pub fn pose_of(gunner: &Body) -> Pose {
    Pose { turn: f64::from(rotation(&gunner.at)[2] as f32), tilt: f64::from(gunner.head) }
}

/// The turret points as its gunner does.
pub fn follow(ship: &mut Ship, turret: PartId, gunner: &Body) {
    let to = pose_of(gunner);
    if ship.works.turrets.get(&turret) != Some(&to) {
        ship.works.turrets.insert(turret, to);
    }
}

/// The view from its sight, carried round with the gun, in first person and in third (AuScTurret::TurretSightMatrix, OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:21401-21422; SetupCamera,
/// OpenShoresMain@063e763 src/lib/atom/entities/actors/dacreature.cpp:3388-3412). None for a part that is no turret.
pub fn sight(d: &Arc<Design>, turret: PartId, pose: &Pose) -> Result<Option<Camera>, SohError> {
    let Some(p) = d.parts.held(turret) else { return Ok(None) };
    let t = decode_turret(p)?;
    let [_, gun] = piece_matrices(t, pose);
    let at = apply_point(&gun, &t.gun_sight_loc.unwrap_or(t.gun_emit_loc));
    let back = unit_div_or_x(&scale(&apply_vector(&gun, &t.gun_emit_vec), -1.0));
    let x = unit_div_or_x(&apply_vector(&gun, &t.gun_axis));
    let y = unit_div_or_x(&cross(&back, &x));
    // RotateToPlane takes x and y, and z from them.
    let z = unit_div_or_x(&cross(&x, &y));
    let at = [x[0], y[0], z[0], at[0], x[1], y[1], z[1], at[1], x[2], y[2], z[2], at[2], 0.0, 0.0, 0.0, 1.0];
    // Half of the 3 ft it is given, as `Camera::near` has it.
    Ok(Some(Camera { at, near: 1.5 }))
}

/// What of the ship a shot at this pose would hit: the part, and where. None when it is clear, for a part that only holds a crew gunner's fire, and for a turret whose shots can't be worked out.
///
/// Every door counts as shut, as on the map in Systems: each other way the doors stand would need a search tree of its own, built while the user waits. So a shot out through an open hull door is
/// told as blocked by it. The first question for a ship builds the tree.
pub fn stopped_by(d: &Arc<Design>, ship: &Ship, turret: PartId, pose: &Pose) -> Result<Option<(PartId, Vec3)>, SohError> {
    if turret_facts(d, turret, 1.0)?.problem.is_some() {
        return Ok(None);
    }
    let shot = shot_at(d, turret, pose, if ship.states.gear_down() { &ALL_SHUT } else { &GEAR_UP })?;
    Ok(if shot.result == ShotResult::Hits { shot.part.zip(shot.at) } else { None })
}

/// Half as wide as the cross is, in half view heights.
const CROSS: f32 = 0.025;
const RED: [f32; 4] = [1.0, 0.25, 0.2, 1.0];

/// The red cross where the ship is in the way. Drydock's own: the game shows a gunner nothing of it.
pub fn cross_at(at: Vec3) -> [Mark; 2] {
    [CROSS, -CROSS].map(|y| Mark { from: From::Place { at, edge: 1.0 }, what: What::Line { from: [-CROSS, -y], to: [CROSS, y] }, color: RED, glows: false, ahead: 1.0, behind: 1.0 })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preview::character::Character;
    use crate::preview::figure::measures;
    use crate::preview::turning::placed;
    use std::f64::consts::PI;

    #[test]
    fn the_gun_turns_as_the_body_does_from_the_bow_and_tilts_as_the_head() {
        // Turned to port, wherever they sit.
        let mut b = Body::standing(Arc::new(measures(&Character::DEFAULT_HUMAN, true)), placed(&[4.0, -9.0, 2.0], &[0.0, 0.0, PI / 2.0]), 0);
        b.head = 0.5;
        let p = pose_of(&b);
        assert!((p.turn - PI / 2.0).abs() < 1e-6 && p.tilt == 0.5, "{p:?}");
    }
}
