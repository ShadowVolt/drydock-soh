// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The state of the doors and landing gear that geometry is evaluated in (geometry/state.ts).

use crate::companion::{DesignState as CompanionDesignState, DoorIs, DoorsAre, GearIs, Text};
use crate::format::errors::{guarded, SohError};
use crate::format::part_types::{DOOR, LANDING_GEAR};
use crate::format::parts::{Part, PartBody, PartId, StateId};
use crate::model::settings::{setting_of, SettingValue};
use crate::model::state_parts::decode_state_meshes;
use crate::planned::Makers;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

pub use crate::model::state_parts::{DOOR_CLOSED, DOOR_OPEN, GEAR_EXTENDED, GEAR_RETRACTED};

/// In flight: doors open, gear retracted, crew can unlock doors (spec §5.5b).
pub fn flight_state() -> &'static CompanionDesignState {
    &CompanionDesignState { doors: DoorsAre::Open, gear: GearIs::Retracted, can_unlock_doors: true, apart: None }
}

/// Landed: doors open, gear extended, crew can unlock doors (spec §5.5b).
pub fn landed_state() -> &'static CompanionDesignState {
    &CompanionDesignState { doors: DoorsAre::Open, gear: GearIs::Extended, can_unlock_doors: true, apart: None }
}

/// A door stuck open.
pub const DOOR_STUCK_OPEN: StateId = StateId(12);

/// A door locked shut.
pub const DOOR_LOCKED_CLOSED: StateId = StateId(13);

/// A door locked open.
pub const DOOR_LOCKED_OPEN: StateId = StateId(14);

/// A gear stuck down.
pub const GEAR_STUCK_EXTENDED: StateId = StateId(11);

/// A door's or landing gear's stored states, its stored state, and the state Finalize leaves it in.
#[derive(Clone)]
pub struct StoredStates {
    pub kind: StoredStatesKind,
    pub current: StateId,
    pub finalized: StateId,
    /// Each stored state below the kind's STATES_Count, ascending, and whether it has no faces (it draws nothing).
    pub states: Vec<StoredStatesState>,
}

named! {
    /// A door's or landing gear's stored states, its stored state, and the state Finalize leaves it in.
    pub enum StoredStatesKind {
        Door = "door",
        Gear = "gear",
    }
}

#[derive(Clone)]
pub struct StoredStatesState {
    pub state: StateId,
    pub empty: bool,
}

/// The state stored in a state part's body (its current state), or null when the body doesn't decode.
pub fn stored_state(p: &Arc<Part>) -> Result<Option<StateId>, SohError> {
    Ok(match &p.body {
        PartBody::State(s) => Some(s.current),
        _ => None,
    })
}

/// The AuScDoor::STATES value of door `door` in state `s`. One set by itself (`s.apart`) goes before what `s` says of them all.
pub fn door_state_in(door: &Arc<Part>, s: &CompanionDesignState) -> Result<StateId, SohError> {
    if let Some(is) = s.apart.and_then(|a| a.doors.get(&door.id)) {
        return Ok(match is {
            DoorIs::Open => DOOR_OPEN,
            DoorIs::Closed => DOOR_CLOSED,
            DoorIs::Locked => DOOR_LOCKED_CLOSED,
        });
    }
    let locked = !s.can_unlock_doors && setting_of(door, "door_locked") == Some(&SettingValue::Bool(true));
    let is = match s.doors {
        DoorsAre::Closed => DOOR_CLOSED,
        DoorsAre::Stored => stored_state(door)?.unwrap_or(DOOR_CLOSED),
        DoorsAre::Open if locked => finalized_state(door)?.unwrap_or(DOOR_CLOSED),
        DoorsAre::Open => DOOR_OPEN,
    };
    // A ship's doors get their lock when it is made, whatever state they were stored in (AuScParts::DoorStates and AuScDoorState::SetLock,
    // OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:7238-7241, OpenShoresMain@063e763 src/lib/data/designs/auscreporthelpers.cpp:90-104).
    Ok(match is {
        DOOR_CLOSED if locked => DOOR_LOCKED_CLOSED,
        DOOR_OPEN if locked => DOOR_LOCKED_OPEN,
        is => is,
    })
}

/// The AuScLandingGear::STATES value of gear `gear` in state `s`.
pub fn gear_state_in(gear: &Arc<Part>, s: &CompanionDesignState) -> Result<StateId, SohError> {
    Ok(match s.gear {
        GearIs::Extended => GEAR_EXTENDED,
        GearIs::Retracted => GEAR_RETRACTED,
        GearIs::Stored => stored_state(gear)?.unwrap_or(GEAR_EXTENDED),
    })
}

/// How each door, gear and lift stands where a question is asked: all a void's gate, a solid and a lift's place read of a state.
/// A `DesignState` answers for the checks. A running ship answers from its own record (preview/states.rs), which changes as it runs,
/// so its states are never kept anywhere (`StatesApart::kept` holds each it is given until the module goes).
///
/// Preview's job 1A lets the functions of voids.rs, obstruction.rs and movement.rs that take `&DesignState` take any of these
/// (preview/OUTLINE.md lists them); a caller with a `&DesignState` stays as it is.
pub trait PartStates {
    /// The AuScDoor::STATES value of a door.
    fn door(&self, door: &Arc<Part>) -> Result<StateId, SohError>;
    /// The AuScLandingGear::STATES value of a gear.
    fn gear(&self, gear: &Arc<Part>) -> Result<StateId, SohError>;
    /// The stop a lift stands at, by its name; None for one that counts at every stop.
    fn lift_stop(&self, lift: PartId) -> Option<&Text>;
}

impl PartStates for CompanionDesignState {
    fn door(&self, door: &Arc<Part>) -> Result<StateId, SohError> {
        door_state_in(door, self)
    }
    fn gear(&self, gear: &Arc<Part>) -> Result<StateId, SohError> {
        gear_state_in(gear, self)
    }
    fn lift_stop(&self, lift: PartId) -> Option<&Text> {
        self.apart.and_then(|a| a.lifts.get(&lift))
    }
}

/// A state part's State() once Parts::Finalize has run, as the report's checks see it (AuScDesign::FinalizeDesign, OpenShoresMain@ae5f268 src/lib/data/designs/auscdesign.cpp:2814-2827): a door not all the way Open is Closed ...
pub fn finalized_state(p: &Arc<Part>) -> Result<Option<StateId>, SohError> {
    Ok(stored_state(p)?.map(|st| final_of(p.ty, st)))
}

/// finalized_state's rule on a stored state of a part of a type.
fn final_of(ty: u8, st: StateId) -> StateId {
    match ty {
        DOOR if st == DOOR_OPEN => DOOR_OPEN,
        DOOR => DOOR_CLOSED,
        LANDING_GEAR if st == GEAR_RETRACTED => GEAR_RETRACTED,
        LANDING_GEAR => GEAR_EXTENDED,
        _ => st,
    }
}

/// AuScDoor's and AuScLandingGear's STATES_Count: the number of states each has (OpenShoresMain@ae5f268
/// src/lib/data/designs/auscparts.h:4518 and 4838).
const DOOR_STATES_COUNT: u8 = 15;
const GEAR_STATES_COUNT: u8 = 13;

/// What the game's designer offers in its state combo for door or landing gear `p`: the states its body stores, in order (AuScDoor::StateNames and AuScLandingGear::StateNames keep each state below STATES_Count the part has, ...
pub fn stored_states_of(p: &Arc<Part>) -> Result<Option<StoredStates>, SohError> {
    let (kind, count) = match p.ty {
        DOOR => (StoredStatesKind::Door, DOOR_STATES_COUNT),
        LANDING_GEAR => (StoredStatesKind::Gear, GEAR_STATES_COUNT),
        _ => return Ok(None),
    };
    let Some(body) = guarded(|| decode_state_meshes(p), None)? else { return Ok(None) };
    // The designer lists a state only below STATES_Count (the StateNames loops above); one past it isn't offered.
    let mut states: Vec<StoredStatesState> =
        body.meshes.iter().filter(|m| m.state.0 < count).map(|m| StoredStatesState { state: m.state, empty: m.mesh.faces() == 0 }).collect();
    states.sort_by_key(|x| x.state);
    Ok(Some(StoredStates { kind, current: body.current, finalized: final_of(p.ty, body.current), states }))
}

/// AuScPart::CompareAssociatedDoorState (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:614-624): whether a door in `doorState` is in the state a part is associated with.
pub fn compare_associated_door_state(assoc_state: StateId, door_state: StateId) -> bool {
    let open = matches!(door_state, DOOR_OPEN | DOOR_STUCK_OPEN | DOOR_LOCKED_OPEN);
    match assoc_state {
        DOOR_CLOSED => !open,
        DOOR_OPEN => open,
        _ => assoc_state == door_state,
    }
}

/// AuScPart::CompareAssociatedLandingGearState (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:626-636).
pub fn compare_associated_gear_state(assoc_state: StateId, gear_state: StateId) -> bool {
    let extended = matches!(gear_state, GEAR_EXTENDED | GEAR_STUCK_EXTENDED);
    match assoc_state {
        GEAR_EXTENDED => extended,
        GEAR_RETRACTED => !extended,
        _ => assoc_state == gear_state,
    }
}
