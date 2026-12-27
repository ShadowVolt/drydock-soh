// SPDX-License-Identifier: MIT
//! The interior's own checks: all Drydock's (never the game's), none blocks Finalize. They need the companion, which
//! `check_design` doesn't take, so they are asked beside it and shown with its problems.
//!
//! Each is found in the file of the part it is about; this lists them and puts them together. A check asks again only for what
//! changed near it (checks/kept.rs, and the part boxes of model/index.rs).

#![allow(unused)]

use super::checks_curves::patch_problems;
use super::checks_light::light_problems;
use super::checks_shape::{interior_problem, shape_problems};
use super::checks_links::link_problems;
use crate::checks::problem::{Problem, Severity};
use crate::companion::{Companion, RoomRecord};
use crate::format::design::Design;
use crate::format::errors::{guarded, SohError};
use std::sync::Arc;

/// A check's id, how bad it is, and what it finds. The op a fix runs, when there is one.
pub struct InteriorCheck {
    pub id: &'static str,
    pub severity: Severity,
    pub what: &'static str,
    pub fix: Option<&'static str>,
}

const fn check(id: &'static str, severity: Severity, what: &'static str, fix: Option<&'static str>) -> InteriorCheck {
    InteriorCheck { id, severity, what, fix }
}

pub const INTERIOR_CHECKS: &[InteriorCheck] = &[
    // Lane 1
    check("walked-faces-coincide", Severity::Warning, "two faces of one walkable part lie on one another, so the game's inside test goes wrong there", Some("refitWalked")),
    check("walked-stacked", Severity::Warning, "one walkable part holds shells that touch or stand on one another", Some("refitWalked")),
    check("room-edge-open", Severity::Warning, "nothing holds people at an edge that wasn't left open", Some("setRoomEdge")),
    check("room-outgrown", Severity::Warning, "a part edited by hand no longer fits its room", Some("letDrydockKeep")),
    check("corridor-folds", Severity::Warning, "a hallway whose path folds over at a corner, bends too tightly or runs through itself", None),
    check("walked-short", Severity::Warning, "a room divided into areas whose walkable parts leave out some of it, or hold one place twice", Some("refitWalked")),
    check("trim-short", Severity::Warning, "a room trimmed to the hull whose walkable space goes on outside it", Some("refitWalked")),
    check("room-not-checked", Severity::Warning, "a room for which some checks couldn't be worked out, so that they are left out of the list", None),
    check("filled-kept", Severity::Warning, "a room from a hull part that can't be filled any more, so it keeps the space it had", None),
    // Lane 2
    check("patch-gap", Severity::Warning, "a place in a turned room that no patch holds, between two that nearly do", Some("refitWalked")),
    // Lane 3
    check("rooms-overlap", Severity::Warning, "two walkable parts that differ in group, gravity or access share a place", Some("keepInside")),
    check("rooms-apart", Severity::Warning, "a gap in no room between a room and the one it is cut out of, where people walk from one into the other", Some("refitWalked")),
    check("platform-outside", Severity::Warning, "a platform that reaches out of its room, or whose room is gone", None),
    check("rooms-gap", Severity::Warning, "a connection that couldn't follow", Some("closeGap")),
    check("floor-on-room-below", Severity::Warning, "a walked floor touches the walked top of another room: people fall through, or jump into it", None),
    check("floor-thin", Severity::Warning, "a slab the game's sight test sees through", Some("layBarrierFloor")),
    // Lane 4
    check("barrier-tied", Severity::Warning, "barriers tied to a door or landing gear, which stop nobody in the game", None),
    check("door-low", Severity::Warning, "a door lower than the game's doors", None),
    check("lift-stop-name-twice", Severity::Warning, "two lifts have a stop of one name, and the game ties each to the other's door", Some("setLiftLink")),
    check("lift-doorway-in-car", Severity::Warning, "a stop's doorway reaches into the car, so a rider there may be in either room", None),
    check("lift-doorway-idle", Severity::Warning, "someone's place is inside a lift's doorway, and holds the lift at every stop", None),
    check("remote-door-no-inside-path", Severity::Warning, "a remote door with no path tied to its Open state into the room behind it: a ship inside can't open it", None),
    check("hangar-no-gravity", Severity::Note, "a hangar in a ship with no gravity module: a landed ship moors only in an atmosphere", None),
    check("steps-not-walked", Severity::Warning, "stairs or a slope that people fall through, or that something stops them on", None),
    // Lane 5
    check("room-not-walked", Severity::Error, "a room for people with no walkable space in the ship", Some("refitWalked")),
    check("walked-off-ship", Severity::Warning, "people here leave the ship; in flight they are left behind", Some("keepAboard")),
    check("seat-arrival", Severity::Warning, "a seat in another walkable part than its last path joint: crew wait two minutes", None),
    check("floor-not-meant", Severity::Note, "a small walked floor over the room's own: people climb onto it", None),
    check("room-turned-unlit", Severity::Note, "a floor that faces another way than the ship's up, dark with no light baked into it", Some("bakeRoomLight")),
    check("launcher-door-shared", Severity::Warning, "one door in the line of two launchers: the game opens it for one", None),
    check("launcher-exit-inside", Severity::Warning, "a launcher's exit is inside the hull", None),
    check("runway-no-spot", Severity::Warning, "a runway with no space or rocket spot to bring vehicles to", None),
    check("parking-not-in-room", Severity::Warning, "a parking spot with no room over it", None),
    // Ways, and what is outside or dark (checks_ways.rs)
    check("room-no-way-in", Severity::Note, "a room for people that no door, opening, stairs, ladder, ramp or lift leads into", None),
    check("room-dark-ceiling", Severity::Note, "a room whose plain ceiling doesn't glow, with nothing else that lights it", Some("setRoom")),
    // A furnished room (checks_furnished.rs)
    check("pieces-cross", Severity::Note, "two pieces in a room that run into each other by more than 2 cm", None),
    check("wall-gap", Severity::Note, "open edges of two wall pieces that nearly meet", None),
    check("face-turned", Severity::Note, "an open sheet that shows its back to the room, where the game draws nothing", None),
];

/// Every problem of the interior, in the list's order, then by part.
pub fn interior_problems(d: &Arc<Design>, c: &Arc<Companion>) -> Result<Vec<Problem>, SohError> {
    type Lane = fn(&Arc<Design>, &Arc<Companion>) -> Result<Vec<Problem>, SohError>;
    let steps: Lane = |d, c| super::steps::steps_problems(d, c);
    let lanes: [Lane; 9] = [shape_problems, patch_problems, light_problems, place_problems, link_problems, steps, people_problems, super::checks_ways::way_problems, super::checks_furnished::furnished_problems];
    let mut all: Vec<Problem> = vec![];
    for lane in lanes {
        let mut found = vec![];
        or_say(None, &mut found, |out| { out.extend(lane(d, c)?); Ok(()) })?;
        // Several of them may stumble over the same room.
        found.retain(|p| p.id != UNCHECKED || !all.iter().any(|q| q.id == p.id && q.title == p.title));
        all.extend(found);
    }
    Ok(all)
}

const UNCHECKED: &str = "room-not-checked";

/// Runs some checks of one room, or without a room some of them all. What can't be worked out is left out and said so: the list is of use without it, and no room takes those of the others along.
/// Only a fault of the call itself is passed on.
pub(super) fn or_say(room: Option<&RoomRecord>, out: &mut Vec<Problem>, checks: impl FnOnce(&mut Vec<Problem>) -> Result<(), SohError>) -> Result<(), SohError> {
    let mut why = None;
    guarded(|| checks(out).inspect_err(|e| why = Some(e.message.trim_end_matches(" Nothing was changed.").trim_end_matches('.').to_owned())), ())?;
    if let Some(why) = why {
        out.push(interior_problem(
            UNCHECKED,
            room.map_or_else(|| "Some rooms couldn't be checked in full.".to_owned(), |r| format!("{} couldn't be checked in full.", r.name)),
            format!("Drydock couldn't work this out: {why}. Some problems may be missing from the list."),
            "Move or change the room a little, and it is checked again.",
            room.map_or_else(Vec::new, |r| r.parts.iter().filter_map(|p| p.part).collect()),
            room.map_or_else(Vec::new, |r| vec![[r.frame[3], r.frame[7], r.frame[11]]]),
        ));
    }
    Ok(())
}

// One function a lane. When a lane writes its own it moves to a file of the lane's (checks_shape.rs, ...) and is called from there.

pub use super::checks_places::place_problems;
pub use super::checks_people::people_problems;

/// The problems of `check_design` that the record answers, taken out: a low ceiling in a crawlspace. What is left is shown with
/// `interior_problems`.
pub fn unanswered(d: &Arc<Design>, c: &Arc<Companion>, found: Vec<Problem>) -> Result<Vec<Problem>, SohError> {
    Ok(super::checks_shape::unanswered(d, c, found))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A room that can't be worked out is named, with what was found before, and a fault of the call is passed on.
    #[test]
    fn one_room_takes_no_others_along() {
        let mut out = vec![];
        let found = || interior_problem("rooms-gap", "One before it.".to_owned(), String::new(), "", vec![], vec![]);
        or_say(None, &mut out, |out| { out.push(found()); Err(SohError::new("it is too thin. Nothing was changed.")) }).unwrap();
        or_say(None, &mut out, |out| { out.push(found()); Ok(()) }).unwrap();
        assert_eq!(out.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), ["rooms-gap", UNCHECKED, "rooms-gap"]);
        assert!(out[1].detail.contains("work this out: it is too thin. Some"), "{}", out[1].detail);
        assert_eq!(or_say(None, &mut out, |_| Err(SohError::arg("wrong"))).unwrap_err().kind, "ArgError");
    }
}
