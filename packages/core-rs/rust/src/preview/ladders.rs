// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! Taking hold of a ladder. Climbing it is moving with a ladder pose (forces.rs, motion.rs); letting go is standing up.

use super::asks::Ladder;
use super::body::{Body, In, Pose};
use super::camera::eye;
use super::doors::open_automatic;
use super::motion::{set_at_rest, World};
use super::turning::{place, place_out_of, rotation};
use crate::format::errors::SohError;
use crate::model::mat4::Mat4;
use crate::vec3::Vec3;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Grabbed {
    Held,
    NoneInReach,
    /// Something is between the eye and where it would be.
    Blocked,
}

/// Snaps to the nearest point of the nearest ladder in reach, facing it, unless the eye's way there is blocked, and then nothing
/// has changed (DaCreature::GrabLadderOnMyShip, OpenShoresMain@063e763 src/lib/atom/entities/actors/dacreature.cpp:7897-7950).
/// The eye's way is asked as a move is, so it opens automatic doors.
///
/// One who stands beside the ship takes hold of it just so and is aboard with that (GrabLadderOnCapsule, :7985-8056).
pub fn grab(w: &mut World<'_>, b: &mut Body) -> Result<Grabbed, SohError> {
    let ladder = w.ask.ladder(&w.ship.states, &place(&b.at))?;
    take_hold(w, b, ladder)
}

/// The same of a ladder that ends at `end`, however near another is (GrabLadderOnMyShipAt, OpenShoresMain@063e763 src/lib/atom/entities/actors/dacreature.cpp:7952-7998): the crew's way.
pub fn grab_at(w: &mut World<'_>, b: &mut Body, end: &Vec3) -> Result<Grabbed, SohError> {
    let ladder = w.ask.ladder_to(&w.ship.states, &place(&b.at), end, true)?;
    take_hold(w, b, ladder)
}

fn take_hold(w: &mut World<'_>, b: &mut Body, ladder: Option<Ladder>) -> Result<Grabbed, SohError> {
    let Some(ladder) = ladder else { return Ok(Grabbed::NoneInReach) };
    let (pose, posed, at, parent) = (b.pose, b.posed, b.at, b.parent);
    let from = place_out_of(&b.at, &eye(b));

    b.pose = Pose::Ladder;
    b.parent = In::Ship;
    put(w, b, &ladder.stand);

    let to = place_out_of(&b.at, &eye(b));
    open_automatic(&mut w.ship.states, &from, &to, w.now);
    if w.ask.blocked(&w.ship.states, &from, &to)?.is_some() {
        b.pose = pose;
        b.posed = posed;
        b.parent = parent;
        put(w, b, &at);
        return Ok(Grabbed::Blocked);
    }
    b.posed = w.now;
    set_at_rest(b);
    b.stale = true;
    Ok(Grabbed::Held)
}

/// ChangePosAndOrientNotParent (OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.cpp:9295-9317), then InvalidateEnvironment.
fn put(w: &World<'_>, b: &mut Body, at: &Mat4) {
    b.at = *at;
    b.toward = rotation(at);
    b.moved = w.now;
    b.stale = true;
}
