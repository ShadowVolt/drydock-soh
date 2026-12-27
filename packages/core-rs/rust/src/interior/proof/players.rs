// SPDX-License-Identifier: MIT
//! A ship made for players of another size (interior/players.rs): kept with it, and what a hand pulls is sized by it; what is low for them is said and made all the same.

use super::hands::{ask, by, held, pulled, space, tried};
use super::kit::{made, room, UPRIGHT};
use crate::companion::{Players, Space};
use crate::interior::hands::grab::room_grab;
use crate::interior::hands::means::pull_means;
use crate::interior::hands::{As, PullTo};
use crate::interior::players::{largest, size, PlayerSizes, SetPlayers};
use crate::model::edit::{Command, Cx, Done, Edit, State};
use std::sync::Arc;

fn set(s: &State, eye_ft: Option<f64>, largest_eye_ft: Option<f64>) -> Result<Done, String> {
    Command::one(Edit::internal(Arc::new(SetPlayers { sizes: PlayerSizes { eye_ft, largest_eye_ft, largest_middle_ft: None } }))).run(s, &mut Cx::default()).map_err(|e| e.message)
}

#[test]
fn a_ship_keeps_who_it_is_for() {
    let s = space(&[made("box", "Cabin", [40.0, 40.0, 12.0], &UPRIGHT)]);
    assert_eq!((size(s.companion()), largest(s.companion())), (1.0, 1.0));
    let small = set(&s, Some(2.0), Some(7.0)).unwrap().state;
    assert_eq!(small.companion().rooms.as_ref().unwrap().players, Some(Players { eye_ft: 2.0, largest_eye_ft: Some(7.0) }));
    // The rooms that are there stay.
    assert_eq!(room(&small, "Cabin").seen, room(&s, "Cabin").seen);
    assert_eq!(set(&small, None, None).unwrap().state.companion().rooms.as_ref().unwrap().players, None);
    assert!(set(&s, Some(8.0), None).err().unwrap().contains("the game allows eye heights"));
}

#[test]
fn a_pull_begins_as_wide_as_they_need() {
    let s = space(&[made("box", "Cabin", [40.0, 40.0, 12.0], &UPRIGHT)]);
    let wide = |s: &State| {
        let g = room_grab(s.design(), s.companion(), &ask([20.0, 0.0, 4.0], [-1.0, 0.0, 0.0])).unwrap().unwrap();
        g.stretch[1] - g.stretch[0]
    };
    assert!((wide(&s) - 8.0).abs() < 1e-9);
    let small = set(&s, Some(1.68 / 0.3048 / 2.0), None).unwrap().state;
    assert!((wide(&small) - 4.0).abs() < 1e-9);
}

#[test]
fn what_is_low_is_made_and_said() {
    let s = space(&[made("box", "Cabin", [40.0, 40.0, 8.0], &UPRIGHT)]);
    let g = held(&s, "Cabin", "p1.1", Some([-4.0, 4.0]), false);
    let at = crate::interior::hands::Grab { at: [g.at[0], g.at[1], 4.0], ..g };
    // 4 ft of room over a raised floor: nobody of a human's size stands up there, and it is theirs to want.
    let done = Command::one(Edit::internal(Arc::new(crate::interior::hands::PullRoom { grab: at.clone(), to: by(&at, -6.0, 0.0) }))).run(&s, &mut Cx::default()).unwrap();
    assert!(done.told.notes.iter().any(|n| n.contains("headroom")), "{:?}", done.told.notes);
    // For players who are half as tall it is high enough, and nothing is said.
    let small = set(&s, Some(1.68 / 0.3048 / 2.0), None).unwrap().state;
    let done = Command::one(Edit::internal(Arc::new(crate::interior::hands::PullRoom { grab: at.clone(), to: by(&at, -6.0, 0.0) }))).run(&small, &mut Cx::default()).unwrap();
    assert!(!done.told.notes.iter().any(|n| n.contains("headroom")), "{:?}", done.told.notes);
    // A ledge in the same low room.
    let ledge = PullTo { what: Some(As::Ledge), ..by(&at, -6.0, 0.0) };
    assert_eq!(pull_means(s.design(), s.companion(), &at, &ledge).unwrap().why, None);
    let Space::Pieces(l) = &room(&pulled(&s, &at, &ledge), "Cabin").seen else { panic!() };
    assert_eq!(l.len(), 3);
    assert!(tried(&s, &at, &ledge).is_ok());
}
