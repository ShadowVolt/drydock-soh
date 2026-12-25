// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The lifts of a running ship. A car doesn't travel: everyone in its room void stands at the other stop at once.

use super::doors::Aboard;
use super::given::Ms;
use super::ship::Ship;
use crate::checks::report::live;
use crate::companion::{IdMap, Text};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::DOOR;
use crate::format::parts::PartId;
use crate::geometry::state::DOOR_STUCK_OPEN;
use crate::model::bodies::{door_stop_name, lift_body};
use crate::model::mat4::{identity, invert_affine, multiply, Mat4};
use std::sync::Arc;

/// No lift of the ship moves for this long after any of them has, nor after the ship is made: one clock for the whole ship
/// (m_LiftChg, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:14100, :14419).
pub const LIFTS_WAIT_MS: Ms = 10_000;

/// A lift as the design has it.
#[derive(Clone, Debug)]
pub struct Lift {
    pub id: PartId,
    pub stops: Vec<Stop>,
}
#[derive(Clone, Debug)]
pub struct Stop {
    pub name: Text,
    /// Where the car is there (AuScLift::StopMatrixAt).
    pub place: Mat4,
    /// The door of that name; without one the stop can't be called (m_Design.TurboLiftStopDoor).
    pub door: Option<PartId>,
}

/// A call that waits (m_LiftCalls), tried again at each of the ship's seconds.
#[derive(Clone, PartialEq, Debug)]
pub struct Call {
    pub lift: PartId,
    pub stop: Text,
}

/// What CallTurboLift answers, by its numbers.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Called {
    /// 0: there already, its door open.
    There,
    /// 1
    NoDoorAtStop,
    /// 2: kept; the ten seconds aren't over.
    Waits,
    /// 3: kept; a door of it is stuck open.
    DoorStuck,
    /// 4
    Broken,
    /// 5
    Moved,
    /// 6: there already, and its door has opened.
    Opened,
    /// 7: kept; somebody stands in a door of it.
    DoorBlocked,
}

/// Every lift with its stops and their doors (AuScParts::TurboLifts and TurboLiftStops, OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:7294-7346):
/// a stop's door is the first there is with its name, in part order here and in a hash's there.
pub fn lifts_of(copy: &Arc<Design>) -> Result<Vec<Lift>, SohError> {
    let doors: Vec<(PartId, &[u16])> = live(copy).filter(|p| p.ty == DOOR).map(|p| (p.id, door_stop_name(p))).collect();
    let mut out = vec![];
    for p in live(copy) {
        let Some(body) = lift_body(p) else { continue };
        let mut stops: Vec<Stop> = vec![];
        for s in &body.stops {
            let stop = Stop {
                name: Text::from_units(&s.name),
                // Stored column by column.
                place: std::array::from_fn(|i| s.matrix[i % 4 * 4 + i / 4]),
                door: doors.iter().find(|(_, name)| **name == *s.name).map(|(id, _)| *id),
            };
            // A name stored twice is one stop, the later one (QMap::insert).
            match stops.iter_mut().find(|x| x.name == stop.name) {
                Some(x) => *x = stop,
                None => stops.push(stop),
            }
        }
        out.push(Lift { id: p.id, stops });
    }
    Ok(out)
}

/// The stop each lift stands at as the ship is made (AtStop, OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:13559-13562): the one the design stores.
///
/// A design may store none, or one the lift hasn't got. In the game the car is then where it was modeled, at no stop, until somebody calls it. Here it takes
/// the stop that is that place, else its first: geometry/voids.rs would have it at every stop at once.
pub fn stops_stored(copy: &Arc<Design>, lifts: &[Lift]) -> IdMap<Text> {
    let stored = |l: &Lift| copy.parts.held(l.id).and_then(|p| lift_body(p)).map(|b| Text::from_units(&b.current_stop)).filter(|at| l.stops.iter().any(|s| s.name == *at));
    let near = |l: &Lift| l.stops.iter().find(|s| s.place == identity()).or(l.stops.first()).map(|s| s.name.clone());
    lifts.iter().filter_map(|l| Some((l.id, stored(l).or_else(|| near(l))?))).collect()
}

/// AuLiftCalls::Call, OpenShoresMain@063e763 src/lib/atom/core/auschelpers.cpp:33-40: kept once for each stop.
fn wait(ship: &mut Ship, lift: PartId, stop: &Text) {
    if !ship.calls.iter().any(|c| c.lift == lift && c.stop == *stop) {
        ship.calls.push(Call { lift, stop: stop.clone() });
    }
}

/// Sends a lift to a stop, from a door's button or from the list of stops inside the car (DaSc::CallTurboLift, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:14370-14450).
/// Moves those whose room is the lift by the two stops' matrices, stopped (MoveLift, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:17272-17320; LockLiftContents, :18622-18638): with another
/// room void over the car, somebody may be left behind. Its door opens there unless locked or a hull door.
///
/// The order is the game's: a doorway somebody stands in comes first, even for a lift that is there already; the ten seconds before a stuck door.
pub fn call_lift(ship: &mut Ship, lift: PartId, stop: &Text, people: &mut [Aboard], now: Ms) -> Result<Called, SohError> {
    // AnyTurboLiftDoorsBlockedOpen, :14493-14530.
    if ship.states.doors.values().any(|d| d.lift == Some(lift) && d.is_open() && d.is_held(people)) {
        wait(ship, lift, stop);
        return Ok(Called::DoorBlocked);
    }
    let Some(l) = ship.lifts.iter().find(|l| l.id == lift) else { return Ok(Called::NoDoorAtStop) };
    let Some((door, to)) = l.stops.iter().find(|s| s.name == *stop).and_then(|s| Some((s.door?, s.place))) else { return Ok(Called::NoDoorAtStop) };
    let Some(at) = ship.states.lifts.get(&lift) else { return Ok(Called::Broken) };
    if at == stop {
        let Some(d) = ship.states.doors.get_mut(&door).filter(|d| !d.is_open()) else { return Ok(Called::There) };
        d.open();
        ship.states.changes += 1;
        return Ok(Called::Opened);
    }
    // StopMatrixAt: the identity for a stop that isn't there (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:5280-5286).
    let from = l.stops.iter().find(|s| s.name == *at).map_or_else(identity, |s| s.place);
    if now.saturating_sub(ship.lifts_moved) < LIFTS_WAIT_MS {
        wait(ship, lift, stop);
        return Ok(Called::Waits);
    }
    // A stop whose matrix flattens the car has no way back out of it; the game would go on with numbers that mean nothing.
    let Ok(back) = invert_affine(&from) else { return Ok(Called::Broken) };

    // CloseAssociatedDoors, OpenShoresMain@063e763 src/lib/data/designs/auscreporthelpers.cpp:454-470: those that aren't stuck close all the same.
    let mut stuck = false;
    for d in ship.states.doors.values_mut().filter(|d| d.lift == Some(lift)) {
        if d.state == DOOR_STUCK_OPEN {
            stuck = true;
        } else if d.is_open() {
            d.close();
            ship.states.changes += 1;
        }
    }
    if stuck {
        wait(ship, lift, stop);
        return Ok(Called::DoorStuck);
    }

    // MoveLift.
    if let Some(d) = ship.states.doors.get_mut(&door).filter(|d| !d.is_locked() && !d.hull) {
        d.open();
    }
    ship.states.lifts.insert(lift, stop.clone());
    ship.states.changes += 1;
    ship.lifts_moved = now;
    let way = multiply(&to, &back);
    for a in people.iter_mut().filter(|a| a.room == Some(lift)) {
        a.at = multiply(&way, &a.at);
    }
    Ok(Called::Moved)
}

/// Each of the ship's seconds: the calls that wait, the oldest of each lift, once (DaSc::OperateLifts, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:15369-15383, :11663-11667;
/// AuLiftCalls::PendingCalls, OpenShoresMain@063e763 src/lib/atom/core/auschelpers.cpp:70-85). One that has to wait again goes to the end. What came of each.
pub fn run_calls(ship: &mut Ship, people: &mut [Aboard], now: Ms) -> Result<Vec<(PartId, Called)>, SohError> {
    let mut pending: Vec<Call> = vec![];
    let mut later = vec![];
    for c in std::mem::take(&mut ship.calls) {
        let first = !pending.iter().any(|p| p.lift == c.lift);
        if first { pending.push(c) } else { later.push(c) }
    }
    ship.calls = later;
    let mut came = vec![];
    for c in pending {
        // `people` has each one's room from before the first of them: one taken along is in the same car still.
        came.push((c.lift, call_lift(ship, c.lift, &c.stop, people, now)?));
    }
    Ok(came)
}

#[cfg(test)]
mod tests {
    //! A lift of two stops 20 ft apart, a door at each, and one automatic door elsewhere.
    use super::super::doors::{close_automatic, open_automatic, press_door, press_lock, Door, Pressed};
    use super::super::ship::Power;
    use super::super::states::ShipStates;
    use super::*;
    use crate::format::parts::StateId;
    use crate::geometry::state::{DOOR_CLOSED, DOOR_LOCKED_CLOSED, DOOR_LOCKED_OPEN, DOOR_OPEN};
    use crate::model::mat4::translation;
    use std::collections::BTreeMap;

    const LIFT_ID: PartId = PartId(1);
    const LOW: PartId = PartId(2);
    const HIGH: PartId = PartId(3);
    const CABIN: PartId = PartId(4);
    /// The room void tied to the open cabin door, and to the lift's lower one.
    const CABIN_WAY: PartId = PartId(5);
    const LOW_WAY: PartId = PartId(6);

    fn door(lift: Option<PartId>, stop: &str, z: f64, doorway: PartId) -> Door {
        Door { state: DOOR_CLOSED, hull: false, doorway: [doorway].into(), decor: false, manual: false, lift, stop: stop.into(), switches: [[0.0, 0.0, z]; 2], opened: None }
    }

    fn ship() -> Ship {
        let stop = |name: &str, z, door| Stop { name: name.into(), place: translation(&[0.0, 0.0, z]), door: Some(door) };
        let mut states = ShipStates::default();
        states.doors.insert(LOW, door(Some(LIFT_ID), "Low", 0.0, LOW_WAY));
        states.doors.insert(HIGH, door(Some(LIFT_ID), "High", 20.0, PartId(7)));
        states.doors.insert(CABIN, door(None, "", 0.0, CABIN_WAY));
        states.lifts.insert(LIFT_ID, "Low".into());
        Ship {
            states,
            lifts: vec![Lift { id: LIFT_ID, stops: vec![stop("Low", 0.0, LOW), stop("High", 20.0, HIGH)] }],
            calls: vec![],
            lifts_moved: 0,
            lights: BTreeMap::new(),
            air: BTreeMap::new(),
            power: Power { capacitor: 0.0, plant_on: false, is_new: false, assumed: false, life_support: false, gravity_module: false },
            works: crate::preview::works::Works::none(),
            user_at: None,
            user_as: None,
            mass: 1.0,
            next_second: 1000,
        }
    }

    fn someone(x: f64, z: f64, room: PartId) -> Aboard {
        Aboard { at: translation(&[x, 0.0, z]), middle_over_feet: 3.0, room: Some(room), keeps_doors_open: true }
    }

    fn state(s: &Ship, door: PartId) -> StateId {
        s.states.doors[&door].state
    }

    #[test]
    fn a_lift_waits_ten_seconds_and_takes_only_those_in_its_car() {
        let mut s = ship();
        let mut people = [someone(1.0, 3.0, LIFT_ID), someone(1.0, 3.0, PartId(9))];
        assert_eq!(press_door(&mut s, HIGH, &mut people, 9_999).unwrap(), Pressed::Lift(Called::Waits));
        assert_eq!(s.calls.len(), 1);
        assert_eq!(run_calls(&mut s, &mut people, 9_999).unwrap(), [(LIFT_ID, Called::Waits)]);
        assert_eq!(run_calls(&mut s, &mut people, 10_000).unwrap(), [(LIFT_ID, Called::Moved)]);
        assert!(s.calls.is_empty());
        assert_eq!((people[0].at[11], people[1].at[11]), (23.0, 3.0));
        assert_eq!((state(&s, HIGH), state(&s, LOW)), (DOOR_OPEN, DOOR_CLOSED));
        assert_eq!(call_lift(&mut s, LIFT_ID, &"High".into(), &mut people, 10_010).unwrap(), Called::There);
        assert_eq!(call_lift(&mut s, LIFT_ID, &"Attic".into(), &mut people, 10_010).unwrap(), Called::NoDoorAtStop);
    }

    #[test]
    fn a_lift_does_not_close_on_somebody_in_its_doorway() {
        let mut s = ship();
        assert_eq!(press_door(&mut s, LOW, &mut [], 0).unwrap(), Pressed::Lift(Called::Opened));
        let mut people = [someone(0.0, 3.0, LOW_WAY)];
        assert_eq!(call_lift(&mut s, LIFT_ID, &"High".into(), &mut people, 20_000).unwrap(), Called::DoorBlocked);
        assert_eq!(state(&s, LOW), DOOR_OPEN);
        people[0].room = Some(PartId(9));
        assert_eq!(run_calls(&mut s, &mut people, 21_000).unwrap(), [(LIFT_ID, Called::Moved)]);
        assert_eq!(people[0].at[11], 3.0);
    }

    #[test]
    fn a_locked_stop_door_stays_shut_when_the_lift_comes() {
        let mut s = ship();
        assert_eq!(press_lock(&mut s, HIGH).unwrap(), Some(true));
        assert_eq!(call_lift(&mut s, LIFT_ID, &"High".into(), &mut [], 10_000).unwrap(), Called::Moved);
        assert_eq!(state(&s, HIGH), DOOR_LOCKED_CLOSED);
        // Its button opens it, and it stays locked.
        assert_eq!(press_door(&mut s, HIGH, &mut [], 10_010).unwrap(), Pressed::Lift(Called::Opened));
        assert_eq!(state(&s, HIGH), DOOR_LOCKED_OPEN);
    }

    #[test]
    fn an_automatic_door_opens_within_two_meters_and_closes_six_seconds_later_with_nobody_by() {
        let mut s = ship();
        open_automatic(&mut s.states, &[6.6, -5.0, 0.0], &[6.6, 5.0, 0.0], 0);
        assert_eq!(state(&s, CABIN), DOOR_CLOSED);
        open_automatic(&mut s.states, &[6.5, -5.0, 0.0], &[6.5, 5.0, 0.0], 0);
        assert_eq!((state(&s, CABIN), state(&s, LOW)), (DOOR_OPEN, DOOR_CLOSED));
        close_automatic(&mut s, &[], 5_990).unwrap();
        assert_eq!(state(&s, CABIN), DOOR_OPEN);
        // By the switch, then in the doorway but out of the switch's reach.
        close_automatic(&mut s, &[someone(4.9, 2.9, PartId(9))], 6_000).unwrap();
        assert_eq!(state(&s, CABIN), DOOR_OPEN);
        close_automatic(&mut s, &[someone(30.0, 2.9, CABIN_WAY)], 7_000).unwrap();
        assert_eq!(state(&s, CABIN), DOOR_OPEN);
        close_automatic(&mut s, &[someone(5.1, 2.9, PartId(9))], 8_000).unwrap();
        assert_eq!(state(&s, CABIN), DOOR_CLOSED);
    }

    #[test]
    fn a_locked_door_does_not_open_by_itself_but_closes_by_itself() {
        let mut s = ship();
        press_lock(&mut s, CABIN).unwrap();
        open_automatic(&mut s.states, &[0.0; 3], &[1.0, 0.0, 0.0], 0);
        assert_eq!(state(&s, CABIN), DOOR_LOCKED_CLOSED);
        assert_eq!(press_door(&mut s, CABIN, &mut [], 0).unwrap(), Pressed::Opened);
        close_automatic(&mut s, &[], 6_000).unwrap();
        assert_eq!(state(&s, CABIN), DOOR_LOCKED_CLOSED);
    }
}
