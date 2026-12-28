// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! What the user can do where they stand, and what they are to be told. Facts only: the words are the page's (TEXT.preview).
//!
//! The game has two ways to a door. E and O work the leaf in the crosshair (`door_in_sight`). The switch is a button on the screen that comes up
//! when one looks at it, for the mouse (`at_the_switch`). Preview has no free mouse, so its O takes either.

use super::asks::{Asks, Where};
use super::body::{Body, In};
use super::camera::{eye, look, Camera};
use super::doors::Pressed;
use super::lifts::Called;
use super::outside::{Outside, Setting};
use super::ship::Ship;
use super::states::ShipStates;
use super::stations::works;
use super::turning::{into, out_of, place, place_into, place_out_of};
use crate::companion::{InteriorLight, Text};
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::format::units::FEET_PER_METER;
use crate::js::jsstr::case_map_units;
use crate::vec3::{add_scaled, distance, Vec3};
use std::collections::BTreeMap;

/// A door is worked from under this far (OpenShoresMain@063e763 src/lib/atom/entities/actors/daperson.cpp:4311, :5404), and measured
/// from the body's origin as well as from the eye.
pub const DOOR_REACH_FT: f64 = 10.0;
/// A switch is there for those nearer than this (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:5099).
pub const SWITCH_REACH_FT: f64 = FEET_PER_METER * 3.0;

/// Something in reach.
#[derive(Clone, PartialEq, Debug)]
pub enum Prompt {
    /// E takes hold.
    Ladder,
    /// E lets go.
    OnLadder,
    /// E sits down here.
    Station(PartId),
    /// A door that can be worked now, by `Does::Door` and `Does::Lock`. `by_use`: E works it, as its leaf is in the crosshair and nothing comes before it.
    /// Otherwise only its switch is looked at, from within 3 m (DaSc::EnumControlPanels, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:5067-5147: a square of 2 ft a side in each plane
    /// through the point).
    Door { door: PartId, open: bool, locked: bool, jammed: bool, lift: Option<PartId>, by_use: bool },
    /// In a car: its stops by name, sorted as the game's menu is, without regard to case (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:5149-5175; OpenShoresMain@063e763 src/lib/designer/core/audesignerview.cpp:16725-16766).
    Lift { lift: PartId, stops: Vec<Text>, at: Text },
    /// The room's light switch: which steps there are (EnumViewControls, OpenShoresMain@063e763 src/lib/atom/entities/actors/daperson.cpp:4744-4764).
    Lights { room: Text, brighter: bool, darker: bool },
}

/// Something that happened and is worth a line.
#[derive(Clone, PartialEq, Debug)]
pub enum Said {
    Door(PartId, Pressed),
    Lock(PartId, Option<bool>),
    /// A lift came, or is waited for.
    Lift(PartId, Called),
    /// Out of the ship, into what the setting is. `outside_hull`: the room they
    /// were in all the same, which lies out of the hull's collision shape, so that the game lets them fall out of it (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:1862-1890).
    /// `hull_void`: with that room, the hull void that takes the place out of the hull (AuScParts::IsInsideHull, OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:5335-5353).
    LeftShip { into: Setting, outside_hull: Option<Text>, hull_void: Option<PartId> },
    BackAboard,
    /// It would have hurt: a barrier hit at this speed, ft/s.
    HardHit(f64),
    /// E at a station: they come in stage 3.
    StationNotYet(PartId),
    /// The grab was refused: something is between the eye and the ladder.
    LadderBlocked,
    /// More than one room void holds the place, so the game itself may take either, by its hash's order. Once a pair of names.
    RoomsOverlap(Text, Text),
    /// They float from here on: in this room, whose gravity is set to none, or for None in the whole ship, which has gravity in space only with a working life
    /// support that has the gravity module (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:5620-5641). Once as it begins, and a room once a setting.
    Weightless(Option<Text>),
    /// The same in the whole ship, whose life support has the gravity module: it has a volume of 0, so the ship hasn't got it.
    LifeSupportEmpty,
    /// The same: it is shot to pieces.
    LifeSupportOut,
    /// The ground was asked for, and the ship has neither hull nor gear to stand on: it is in the air.
    NoGround,
    /// The setting asked for needs a room to stand in and the ship has none, so it is `now` in place of `asked` (run.rs).
    NoRoom { asked: Setting, now: Setting },
    /// All landing gear went up or down (true); None: the ship has none.
    Gear(Option<bool>),
    /// The ship would come down onto its shorter gear, and someone is in its way: it hangs there until they are gone (settle.rs). Once each time.
    HeldUp,
    /// No air to breathe in this room; said, and nothing comes of it in stage 1.
    NoAir,
}

/// The door whose leaf is in the crosshair, and where it was met, in the ship's frame. The game looks for miles (SightTargetInSight, OpenShoresMain@063e763 src/lib/atom/entities/actors/dacreature.cpp:3889-3923)
/// and then asks how far it was; what is over ten feet off is no door to it either way.
pub(super) fn door_in_sight(ask: &dyn Asks, s: &ShipStates, b: &Body) -> Result<Option<(PartId, Vec3)>, SohError> {
    let from = place_out_of(&b.at, &eye(b));
    let to = add_scaled(&from, &out_of(&b.at, &look(b)), DOOR_REACH_FT);
    let hit = ask.sight(s, &from, &to)?;
    Ok(hit.and_then(|h| h.part.filter(|id| s.doors.contains_key(id)).map(|id| (id, h.at))))
}

/// Whether a leaf met there is near enough to work (OpenShoresMain@063e763 src/lib/atom/entities/actors/daperson.cpp:5404, :5421).
pub(super) fn within_press(b: &Body, at: &Vec3) -> bool {
    distance(at, &place(&b.at)) < DOOR_REACH_FT
}

/// Whether the body stands near enough a switch of the door to press it.
pub(super) fn at_the_switch(s: &ShipStates, b: &Body, door: PartId) -> bool {
    let at = place(&b.at);
    s.doors.get(&door).is_some_and(|d| d.switches.iter().any(|p| distance(p, &at) < SWITCH_REACH_FT))
}

/// How far along the ray it meets the square of `half` a side about `middle`, square to `axis`.
fn meets(from: &Vec3, way: &Vec3, middle: &Vec3, axis: usize, half: f64) -> Option<f64> {
    if way[axis] == 0.0 {
        return None;
    }
    let t = (middle[axis] - from[axis]) / way[axis];
    let inside = |k: usize| (from[k] + t * way[k] - middle[k]).abs() <= half;
    (t > 0.0 && (0..3).all(|k| k == axis || inside(k))).then_some(t)
}

/// What the middle of the view is on: a door's switch, or the panel that hangs before the face of one who stands in a lift, whichever is nearer
/// (DaAtom::FindControlAtPixel, OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.cpp:3006-3128). Walls don't hide them. The camera looks, in third person too.
fn panel(s: &ShipStates, lift: Option<PartId>, b: &Body, camera: &Camera) -> Option<PartId> {
    let from = place(&camera.at);
    let way = [-camera.at[2], -camera.at[6], -camera.at[10]];
    let mut best: Option<(f64, PartId)> = None;
    let mut take = |t: Option<f64>, id: PartId| {
        if let Some(t) = t {
            if best.is_none_or(|(b, _)| t < b) {
                best = Some((t, id));
            }
        }
    };
    let at = place(&b.at);
    for (id, door) in s.doors.iter() {
        for p in door.switches.iter().filter(|p| distance(p, &at) < SWITCH_REACH_FT) {
            for axis in 0..3 {
                take(meets(&from, &way, p, axis, 1.0), *id);
            }
        }
    }
    if let Some(lift) = lift {
        let from = place_into(&b.at, &from);
        let way = into(&b.at, &way);
        let ahead = [0.0, 4.0, 0.0];
        let e = eye(b);
        take(meets(&from, &way, &ahead, 1, 2.0), lift);
        take(meets(&from, &way, &[e[0], e[1] + 4.0, e[2]], 1, 2.0), lift);
    }
    // FindControlAt, OpenShoresMain@063e763 src/lib/designer/core/audesignerview.cpp:4855-4863.
    best.filter(|(t, _)| (0.9..=10.0 * FEET_PER_METER).contains(t)).map(|(_, id)| id)
}

/// The lift whose car the body is in.
pub(super) fn lift_of(ship: &Ship, b: &Body) -> Option<PartId> {
    b.room().filter(|room| ship.lifts.iter().any(|l| l.id == *room))
}

/// What is in reach now: first the one thing E does, as the game picks it (InteractPrompt, OpenShoresMain@063e763 src/lib/atom/entities/actors/daperson.cpp:4258-4355, with the Modern preset's doors first), then
/// the door or lift looked at, then the room's lights. `around` must be fresh.
///
/// `above`: the view is from above. Its middle meets no panel in a car, so the stops are offered to whoever is in one, as the keys take them from there (player.rs).
pub fn prompts(ask: &dyn Asks, ship: &Ship, _o: &Outside, b: &Body, camera: &Camera, above: bool) -> Result<Vec<Prompt>, SohError> {
    let s = &ship.states;
    let mut out = Vec::new();
    let door = |id: PartId, by_use: bool| {
        s.doors.get(&id).map(|d| Prompt::Door { door: id, open: d.is_open(), locked: d.is_locked(), jammed: d.is_jammed(), lift: d.lift, by_use })
    };

    let sighted = door_in_sight(ask, s, b)?;
    let on_ladder = b.pose.is_ladder();
    // In a seat E gets one up, before all else (:4275), which the page says by the seat itself; the door looked at has its own key still.
    let busy = on_ladder || b.pose.is_locked();
    if on_ladder {
        out.push(Prompt::OnLadder);
    }
    if let Some((id, at)) = &sighted {
        // Too far from the origin for the press, though not from the eye: the game shows a prompt that does nothing (:4311 against :5404). Here there is none.
        if within_press(b, at) {
            out.extend(door(*id, !busy));
        }
    } else if !busy {
        if let Some(id) = station(ask, s, b)? {
            // At the designer's station and at a game table E says that they can't be used (`Said::StationNotYet`), so nothing is offered.
            if ask.station_type(id).is_some_and(works) {
                out.push(Prompt::Station(id));
            }
        } else if ask.ladder(s, &place(&b.at))?.is_some() {
            out.push(Prompt::Ladder);
        }
    }

    let car = lift_of(ship, b);
    let met = panel(s, car, b, camera);
    if let Some(id) = met.filter(|id| car != Some(*id) && sighted.is_none()) {
        out.extend(door(id, false));
    }
    if let Some(id) = car.filter(|id| above || met == Some(*id)) {
        out.extend(stops(ship, id));
    }

    if let Where::Room { name, .. } = &b.around.place {
        // A room that has no switch reads as Dark (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:6967-6975), and pressing does nothing there.
        if let Some((_, light)) = ship.lights.iter().find(|(room, _)| *room == name) {
            out.push(Prompt::Lights { room: name.clone(), brighter: *light != InteriorLight::Bright, darker: *light != InteriorLight::Dark });
        }
    }
    Ok(out)
}

/// The station E would take, for one aboard. The way up is asked in the body's own frame, as the game does.
pub(super) fn station(ask: &dyn Asks, s: &ShipStates, b: &Body) -> Result<Option<PartId>, SohError> {
    match b.parent {
        In::Ship => ask.station(s, b.room(), &place(&b.at), &b.around.up),
        In::World => Ok(None),
    }
}

/// OperateTurboLift, OpenShoresMain@063e763 src/lib/designer/core/audesignerview.cpp:16725-16766: by their names in capitals; of two that are then the same, the later one stays.
fn stops(ship: &Ship, id: PartId) -> Option<Prompt> {
    let lift = ship.lifts.iter().find(|l| l.id == id)?;
    let names: BTreeMap<Vec<u16>, Text> = lift.stops.iter().map(|stop| (case_map_units(&stop.name.to_units(), true), stop.name.clone())).collect();
    Some(Prompt::Lift { lift: id, stops: names.into_values().collect(), at: ship.states.lifts.get(&id)?.clone() })
}
