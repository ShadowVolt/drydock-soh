// SPDX-License-Identifier: MIT
//! Turrets (build/turret_builder.rs, checks/turret_fire.rs) as the api answers them. packages/core-rs/src/api/turret.ts has the names
//! and the shapes: a field changed here is changed there. The TypeScript core never had it, so the harness sees none of it.

use super::plain;
use super::plain_companion::companion;
use super::plain_in::{at, design_of, wrong, Res};
use super::plain_out::{arg, plain, plain_names, Plain};
use crate::build::turret_builder::{self as turret, Barrel, PointsChange, TurretDefaults, TurretDrawn, TurretFrames, TurretGunner, TurretInfo, TurretManned, TurretPick, TurretPieces, TurretPoints, TurretPose, TurretScreen, Way};
use crate::checks::turret_fire::{sweep_turret, Pose, Sweep, SweepBlocker, SweepCrew, SweepPlayer};
use crate::companion::{DesignState, DoorsAre, GearIs};
use crate::model::args::FromValue;
use crate::wire::Value;

plain_names!(Way);
plain! {
    Barrel { muzzle, dir }
    TurretPoints { base_pivot, base_axis, gun_pivot, barrel, gun_axis, sight }
    TurretPick { part, lines }
    TurretDefaults { base, gun, picks, points, volume_before, volume_after, unlinked }
    TurretPieces { base, gun, screen }
    TurretScreen { at, facing, size }
    TurretGunner { at, facing, faces_screen, posture }
    TurretDrawn { dir, way }
    TurretManned { turn, dir, way }
    TurretFrames { count, bytes }
    TurretInfo { points, pieces, gunner, screen, drawn, manned, frames, facts }
    TurretPose { starts, matrices, muzzle }
    SweepPlayer { clear, hits }
    SweepCrew { clear, stopped }
    SweepBlocker { part, share }
}

/// The map's three lists as typed arrays.
impl Plain for Sweep {
    fn out(&self) -> Value {
        crate::format::view::object([
            ("part", self.part.out()),
            ("stepDeg", self.step_deg.out()),
            ("turns", self.turns.out()),
            ("tilts", self.tilts.out()),
            ("cells", Value::Bytes(self.cells[..].into())),
            ("parts", Value::I32s(self.parts[..].into())),
            ("far", Value::F32s(self.far[..].into())),
            ("player", self.player.out()),
            ("crew", self.crew.out()),
            ("blockers", self.blockers.out()),
        ])
    }
    fn read(_: &Value) -> Res<Self> {
        wrong("anything Rust reads: a sweep is only answered")
    }
}

fn left_out(v: &Value) -> bool {
    matches!(v, Value::Undef | Value::Null)
}

pub fn turret_defaults(a: Vec<Value>) -> Res<Value> {
    let gun = if left_out(at(&a, 3)) { None } else { Some(plain::ids(at(&a, 3), "turretDefaults: gun")?) };
    Ok(turret::turret_defaults(&design_of(at(&a, 0))?, &companion(&a, 1)?, &plain::ids(at(&a, 2), "turretDefaults: ids")?, gun.as_deref())?.out())
}
pub fn changed_points(a: Vec<Value>) -> Res<Value> {
    Ok(turret::changed_points(&arg(&a, 0)?, &PointsChange::from_value(at(&a, 1), "changedTurretPoints: change")?)?.out())
}
pub fn turret_info(a: Vec<Value>) -> Res<Value> {
    Ok(turret::turret_info(&design_of(at(&a, 0))?, &companion(&a, 1)?, plain::id(at(&a, 2), "turretInfo: id")?)?.out())
}
pub fn turret_pose(a: Vec<Value>) -> Res<Value> {
    let m = plain::object(at(&a, 2), "turretPose: at")?;
    let angle = |k: &str| crate::model::args::read_field::<f64>(m, k, "turretPose: at").map(|x| x.unwrap_or(0.0));
    let pose = Pose { turn: angle("turn")?, tilt: angle("tilt")? };
    Ok(turret::turret_pose(&design_of(at(&a, 0))?, plain::id(at(&a, 1), "turretPose: id")?, &pose)?.out())
}
/// In flight with the doors shut when no state is given, 6 degrees when no step is.
pub fn turret_sweep(a: Vec<Value>) -> Res<Value> {
    let state = if left_out(at(&a, 2)) { DesignState { doors: DoorsAre::Closed, gear: GearIs::Retracted, can_unlock_doors: true, apart: None } } else { arg(&a, 2)? };
    let step = if left_out(at(&a, 3)) { 6.0 } else { plain::number(at(&a, 3), "turretSweep: stepDeg")? };
    Ok(sweep_turret(&design_of(at(&a, 0))?, plain::id(at(&a, 1), "turretSweep: id")?, &state, step, &mut |_| true)?.out())
}
