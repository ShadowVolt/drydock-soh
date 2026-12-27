// SPDX-License-Identifier: MIT
//! A ship made for players of another size (interior/players.rs): kept with it, and what a hand pulls is sized by it; what is low for them is said and made all the same.

use super::hands::{ask, by, held, pulled, space, tried};
use super::kit::{also, at, made, room, UPRIGHT};
use super::saved::read_again;
use crate::companion::{OwnedJob, Players, Space};
use crate::format::parts::Part;
use crate::interior::extent::part_bounds;
use crate::interior::hands::grab::room_grab;
use crate::interior::hands::means::pull_means;
use crate::interior::hands::{As, PullTo};
use crate::interior::players::{largest, middle_ft, size, PlayerSizes, SetPlayers, JUMP_OUT_FT};
use crate::interior::walker::MIDDLE_OVER_FEET_FT;
use crate::knowledge::eye_height::DEFAULT_EYE_FT;
use crate::model::edit::{Command, Cx, Done, Edit, State};
use std::sync::Arc;

fn set(s: &State, eye_ft: Option<f64>, largest_eye_ft: Option<f64>) -> Result<Done, String> {
    measured(s, eye_ft, largest_eye_ft, None)
}

/// With the largest one's middle, as a character file tells it.
fn measured(s: &State, eye_ft: Option<f64>, largest_eye_ft: Option<f64>, largest_middle_ft: Option<f64>) -> Result<Done, String> {
    Command::one(Edit::internal(Arc::new(SetPlayers { sizes: PlayerSizes { eye_ft, largest_eye_ft, largest_middle_ft } }))).run(s, &mut Cx::default()).map_err(|e| e.message)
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

// ------------------------------------------------------------------ the middle of a body

fn cabin() -> State {
    space(&[made("box", "Cabin", [40.0, 40.0, 12.0], &UPRIGHT)])
}

fn middle(s: &State) -> f64 {
    middle_ft(s.companion())
}

#[test]
fn the_files_middle_counts() {
    let s = cabin();
    // Of players who are all as large, and of the largest of them.
    for sizes in [(Some(7.0), None), (Some(2.0), Some(7.0))] {
        let now = measured(&s, sizes.0, sizes.1, Some(4.1)).unwrap().state;
        assert_eq!((middle(&now), middle(&read_again("players", &now))), (4.1, 4.1));
        assert_eq!(largest(now.companion()), 7.0 / DEFAULT_EYE_FT);
    }
    // One whose eyes are as high as the default human's, on shorter legs.
    let short = measured(&s, None, None, Some(2.6)).unwrap().state;
    assert_eq!((middle(&short), size(short.companion())), (2.6, 1.0));
    // Nobody's middle is over their eyes or in the floor.
    for ft in [0.0, -1.0, DEFAULT_EYE_FT, 9.0] {
        assert!(measured(&s, None, None, Some(ft)).err().unwrap().contains("between the floor and their eyes"), "{ft}");
    }
}

#[test]
fn else_three_feet_times_the_size() {
    let s = cabin();
    assert_eq!(middle(&s), MIDDLE_OVER_FEET_FT);
    let half = DEFAULT_EYE_FT / 2.0;
    let of = |eye: Option<f64>, largest: Option<f64>| middle(&set(&s, eye, largest).unwrap().state);
    assert!((of(Some(half), None) - MIDDLE_OVER_FEET_FT / 2.0).abs() < 1e-9);
    assert!((of(Some(half), Some(1.25 * DEFAULT_EYE_FT)) - 1.25 * MIDDLE_OVER_FEET_FT).abs() < 1e-9);
}

#[test]
fn a_changed_eye_height_drops_a_middle_that_is_not_its_own() {
    let s = measured(&cabin(), Some(2.0), Some(7.0), Some(4.1)).unwrap().state;
    let by_size = |eye: f64| MIDDLE_OVER_FEET_FT * eye / DEFAULT_EYE_FT;
    // The others may be of any size: the largest is the same one.
    assert_eq!(middle(&set(&s, Some(3.0), Some(7.0)).unwrap().state), 4.1);
    // Another largest one has no middle that is known, and the first one's is forgotten.
    let other = set(&s, Some(2.0), Some(6.0)).unwrap().state;
    assert!((middle(&other) - by_size(6.0)).abs() < 1e-9);
    assert!((middle(&set(&other, Some(2.0), Some(7.0)).unwrap().state) - by_size(7.0)).abs() < 1e-9);
    // For the default human nothing is left of it.
    let human = set(&s, None, None).unwrap().state;
    assert_eq!(middle(&human), MIDDLE_OVER_FEET_FT);
    assert!(human.companion().rooms.as_ref().unwrap().extra.as_ref().is_none_or(|x| x.get("largestMiddle").is_none()));
}

#[test]
fn platforms_at_jump_out_follow() {
    // Three platforms in one hall: one that a jump leaves, one with 6 ft of gravity, and one with all the hall's height.
    let stage = |name: &str, x: f64, z: f64, more: &str| made("box", name, [10.0, 10.0, 4.0], &at([x, 0.0, z])).replace(&format!(r#"{{"name":"{name}"}}"#), &format!(r#"{{"name":"{name}","platform":{{"in":"$Hall"{more}}}}}"#));
    // People float in it: where its own down is that of the platforms, gravity goes up to its top whatever is chosen.
    let float = r#"{"op":"setRoom","args":["$Hall",{"gravity":[{"mode":"none","down":{"kind":"flat","dir":[0,0,-1]},"middle":"nobody","pieces":null}]}]}"#;
    let s = space(&[made("box", "Hall", [60.0, 40.0, 30.0], &UPRIGHT), float.to_owned(), stage("Low", -18.0, 6.0, ""), stage("Six", 0.0, 6.0, r#","gravityHeight":6"#), stage("Tall", 18.0, 6.0, r#","gravityHeight":"full""#)]);
    let space_of = |s: &State, name: &str| -> Arc<Part> { room(s, name).parts.iter().find(|p| p.job == OwnedJob::Walked).and_then(|p| s.design().parts.held(p.part?).cloned()).unwrap() };
    let high = |s: &State, name: &str| part_bounds(&space_of(s, name)).map(|b| b.max[2] - 6.0).unwrap();
    assert!((high(&s, "Low") - MIDDLE_OVER_FEET_FT - JUMP_OUT_FT).abs() < 0.05, "{}", high(&s, "Low"));
    let done = measured(&s, Some(7.0), None, Some(4.1)).unwrap();
    let now = done.state;
    assert!((high(&now, "Low") - 4.1 - JUMP_OUT_FT).abs() < 0.05, "{}", high(&now, "Low"));
    for name in ["Six", "Tall"] {
        assert_eq!(high(&now, name), high(&s, name), "{name}");
    }
    let notes = &done.told.notes;
    assert!(notes.iter().any(|n| n.contains("Low") && !n.contains("Six") && !n.contains("Tall")), "{notes:?}");
    super::room_edits::is_sound("for taller players", &now);
    // The same middle again changes nothing, and says nothing of it.
    let again = measured(&now, Some(7.0), None, Some(4.1)).unwrap();
    assert!(again.told.notes.is_empty() && Arc::ptr_eq(&space_of(&again.state, "Low"), &space_of(&now, "Low")));
    // One made afterward goes by it from the start.
    let more = also(&now, &stage("Late", 0.0, 18.0, ""));
    assert!((part_bounds(&space_of(&more, "Late")).unwrap().max[2] - 18.0 - 4.1 - JUMP_OUT_FT).abs() < 0.05);
}
