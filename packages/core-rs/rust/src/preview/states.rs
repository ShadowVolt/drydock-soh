// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! How the ship's doors, gear and lifts stand now. It changes in place as the ship runs, belongs to one run, and goes with it: the
//! design is never copied for it, and nothing is kept for a state that is over (`StatesApart::kept` is for the checks alone).

use super::doors::Door;
use crate::companion::{IdMap, Text};
use crate::format::errors::SohError;
use crate::format::parts::{Part, PartId, StateId};
use crate::geometry::state::{stored_state, PartStates, DOOR_OPEN, GEAR_EXTENDED, GEAR_RETRACTED, GEAR_STUCK_EXTENDED};
use std::sync::Arc;

/// m_DoorStates, m_LandingGearStates and m_Lifts of a DaSc, walked by part id where the game walks a hash.
#[derive(Clone, Default, Debug)]
pub struct ShipStates {
    pub doors: IdMap<Door>,
    /// AuScLandingGear::STATES. Extended when a ship is made (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:14094-14098),
    /// and all of it Extended or Retracted at any time, as `gear_up_or_down` alone moves it. Nothing ever sets the two Stuck states.
    pub gear: IdMap<StateId>,
    /// The stop each lift stands at.
    pub lifts: IdMap<Text>,
    /// One more at every change of any of these, so an answer that depends on them can be kept until then.
    pub changes: u64,
}

impl ShipStates {
    /// Whether all gear is out; so it is on a ship that has none (AuLandingGearStateHash::IsAllExtended, OpenShoresMain@063e763 src/lib/data/designs/auscreporthelpers.cpp:251-261).
    pub fn gear_down(&self) -> bool {
        self.gear.values().all(|s| matches!(*s, GEAR_EXTENDED | GEAR_STUCK_EXTENDED))
    }

    /// The helm's one control for all the gear (CI_GearUpDown, OpenShoresMain@063e763 src/lib/atom/parts/dpstationhelm.cpp:1623-1638; Extend and Retract, OpenShoresMain@063e763
    /// src/lib/data/designs/auscreporthelpers.cpp:263-285): from one end to the other in no time, with no question of power or of where the ship is. Whether it is down
    /// now; None for a ship without any.
    ///
    /// Nobody is told: who stands in what a gear holds, or in its shape, finds out by their next move, as `Body::stale` isn't set here either.
    pub fn gear_up_or_down(&mut self) -> Option<bool> {
        if self.gear.is_empty() {
            return None;
        }
        let down = !self.gear_down();
        let (from, to) = if down { (GEAR_RETRACTED, GEAR_EXTENDED) } else { (GEAR_EXTENDED, GEAR_RETRACTED) };
        self.gear.values_mut().filter(|s| **s == from).for_each(|s| *s = to);
        self.changes += 1;
        Some(down)
    }
}

impl PartStates for ShipStates {
    /// A door the ship has no state for counts as open: AuScDoor::IsPathBlocked finds nothing in the hash and lets everyone by
    /// (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:11843-11852).
    fn door(&self, door: &Arc<Part>) -> Result<StateId, SohError> {
        Ok(self.doors.get(&door.id).map_or(DOOR_OPEN, |x| x.state))
    }
    /// A gear the ship has no state for is as the design stores it (AuScLandingGear::IsPathBlocked, :12651-12661).
    fn gear(&self, gear: &Arc<Part>) -> Result<StateId, SohError> {
        match self.gear.get(&gear.id) {
            Some(x) => Ok(*x),
            None => Ok(stored_state(gear)?.unwrap_or(GEAR_EXTENDED)),
        }
    }
    fn lift_stop(&self, lift: PartId) -> Option<&Text> {
        self.lifts.get(&lift)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_press_moves_all_gear_and_a_ship_without_any_stays() {
        let mut s = ShipStates { gear: [4, 9].map(|id| (PartId(id), GEAR_EXTENDED)).into(), ..ShipStates::default() };
        assert_eq!((s.gear_up_or_down(), s.gear_down()), (Some(false), false));
        assert!(s.gear.values().all(|x| *x == GEAR_RETRACTED));
        assert_eq!((s.gear_up_or_down(), s.gear_down(), s.changes), (Some(true), true, 2));
        assert_eq!((ShipStates::default().gear_up_or_down(), ShipStates::default().gear_down()), (None, true));
    }
}
