// SPDX-License-Identifier: MIT
//! Which room a platform stands in: the one that holds it, wherever it was moved, copied or placed. All of it goes by the document, since that is what has linked copies and mirror copies follow.

use super::kit::{also, at, edit_on, holding, made, moves, room, rooms, says, ship};
use super::room_edits::is_sound;
use crate::companion::{RoomRecord, Text};
use crate::interior::copies::linked_with;
use crate::interior::platforms::{host_of, platforms_in};
use crate::interior::shape::pieces_of;
use crate::interior::twins::twin_of;
use crate::model::change::Who;
use crate::model::document::DesignDocument;
use crate::model::edit::{Command, Cx, State};
use crate::vec3::Vec3;

/// No gravity, as a room's card writes it.
const FLOATS: &str = r#","gravity":[{"mode":"none","down":{"kind":"flat","dir":[0,0,-1]},"middle":"nobody","pieces":null}]"#;

fn doc(s: &State) -> DesignDocument {
    DesignDocument::new(s.design().clone(), Some(s.companion().clone())).unwrap()
}

/// One step of somebody's, room names filled in from the ship before it; what the answer says.
#[track_caller]
fn step(d: &mut DesignDocument, edit: &str) -> Vec<String> {
    let e = edit_on(d.state(), edit);
    d.apply(&Command::one(e), Who(0), &mut Cx::default()).unwrap_or_else(|why| panic!("{edit}: {}", why.message)).event.notes.clone()
}

/// The same, which undo takes back to the very bytes.
#[track_caller]
fn step_and_back(d: &mut DesignDocument, edit: &str) -> Vec<String> {
    let was = super::bytes(d.state()).unwrap();
    let notes = step(d, edit);
    let now = super::bytes(d.state()).unwrap();
    assert!(d.undo().is_some());
    assert!(super::bytes(d.state()).unwrap() == was, "{edit}: undone");
    assert!(d.redo().is_some());
    assert!(super::bytes(d.state()).unwrap() == now, "{edit}: done again");
    notes
}

fn key(s: &State, name: &str) -> Text {
    rooms(s).rooms.iter().find(|(_, r)| r.name == *name).unwrap_or_else(|| panic!("no {name}")).0.clone()
}

/// The room a platform stands in, by name.
fn stands_in(s: &State, name: &str) -> Option<String> {
    let e = rooms(s);
    let all: Vec<&Text> = e.rooms.iter().filter(|(_, r)| r.inside.contains(&key(s, name))).map(|x| x.0).collect();
    assert!(all.len() < 2, "{name} is in {all:?}");
    host_of(&e, &key(s, name)).map(|h| e.rooms.get(&h).unwrap().name.to_string())
}

fn stands_at(s: &State, name: &str) -> Vec3 {
    let m = room(s, name).frame;
    [m[3], m[7], m[11]]
}

fn wide(r: &RoomRecord) -> f64 {
    let xs: Vec<f64> = pieces_of(&r.seen)[0].outline.iter().map(|c| c.at[0]).collect();
    xs.iter().copied().fold(f64::MIN, f64::max) - xs.iter().copied().fold(f64::MAX, f64::min)
}

/// Whoever is on it is on it alone, nobody is in its slab, and it belongs to the room that holds it.
#[track_caller]
fn is_a_platform(what: &str, s: &State, name: &str, hall: &str) {
    let [x, y, z] = stands_at(s, name);
    assert_eq!(stands_in(s, name).as_deref(), Some(hall), "{what}: {name}");
    assert_eq!(holding(s, &[x + 0.3, y - 0.2, z + 1.3]), [name], "{what}: over {name}");
    assert!(holding(s, &[x + 0.3, y - 0.2, z - 0.5]).is_empty(), "{what}: in the slab of {name}");
}

/// A room 40 by 30 ft, its floor's middle at a place.
fn hall(name: &str, p: Vec3, high: f64, more: &str) -> String {
    made("box", name, [40.0, 30.0, high], &at(p)).replace(&format!(r#"{{"name":"{name}"}}"#), &format!(r#"{{"name":"{name}"{more}}}"#))
}

/// A platform 10 ft square.
fn stage(name: &str, room: &str, p: Vec3, more: &str) -> String {
    made("box", name, [10.0, 10.0, 7.0], &at(p)).replace(&format!(r#"{{"name":"{name}"}}"#), &format!(r#"{{"name":"{name}","platform":{{"in":"${room}"{more}}}}}"#))
}

fn copied(name: &str, by: Vec3, linked: bool) -> String {
    format!(r#"{{"op":"duplicateRooms","args":[["${name}"],{:?},{{"linked":{linked}}}]}}"#, at(by))
}

fn aboard(edits: &[String]) -> State {
    ship([-150.0; 3], [150.0; 3], edits)
}

/// Hall and Other side by side, Other less high, and a platform in the first.
fn two_halls(more: &str) -> State {
    aboard(&[hall("Hall", [-30.0, 0.0, 0.0], 24.0, more), hall("Other", [30.0, 0.0, 0.0], 18.0, more), stage("Stage", "Hall", [-30.0, 0.0, 8.0], "")])
}

#[test]
fn moved_into_another_room_it_is_that_rooms() {
    for more in ["", FLOATS] {
        let s = two_halls(more);
        let mut d = doc(&s);
        let notes = step_and_back(&mut d, &moves("Stage", [60.0, 0.0, 1.0]));
        assert!(notes.iter().any(|n| n == "Stage stands in Other now."), "{notes:?}");
        assert!(!notes.iter().any(|n| n.contains("outside") || n.contains("obody can")), "{notes:?}");
        let there = d.state().clone();
        is_a_platform("moved over", &there, "Stage", "Other");
        assert_eq!(holding(&there, &[-30.0, 0.0, 7.5]), ["Hall"], "the hall has the place again");
        assert_eq!(room(&there, "Stage").light[0].group, room(&there, "Other").light[0].group);
        is_sound("moved over", &there);
        // And back it is the first one's, as it was.
        step(&mut d, &moves("Stage", [-60.0, 0.0, -1.0]));
        is_a_platform("moved back", d.state(), "Stage", "Hall");
        assert_eq!(holding(d.state(), &[30.0, 0.0, 8.5]), ["Other"]);
        // Its own room keeps it as long as it holds some of it, and one that is in no room stays that room's, which is said.
        step(&mut d, &moves("Stage", [23.0, 0.0, 0.0]));
        assert_eq!(stands_in(d.state(), "Stage").as_deref(), Some("Hall"));
        let notes = step(&mut d, &moves("Stage", [0.0, 60.0, 0.0]));
        assert_eq!(stands_in(d.state(), "Stage").as_deref(), Some("Hall"));
        assert!(notes.iter().any(|n| n.contains("nobody can stand on it")), "{notes:?}");
        // Out of nowhere it is the room's that it comes to.
        step(&mut d, &moves("Stage", [37.0, -60.0, 0.0]));
        is_a_platform("out of nowhere", d.state(), "Stage", "Other");
        is_sound("out of nowhere", d.state());
    }
}

/// From wall to wall it takes the walls of the room it comes to.
#[test]
fn a_whole_floor_goes_by_its_middle() {
    let s = aboard(&[hall("Hall", [-50.0, 0.0, 0.0], 24.0, FLOATS), made("box", "Small", [16.0, 12.0, 20.0], &at([30.0, 0.0, 0.0])), stage("Stage", "Hall", [-50.0, 0.0, 8.0], r#","whole":true"#)]);
    let mut d = doc(&s);
    step_and_back(&mut d, &moves("Stage", [80.0, 0.0, 0.0]));
    is_a_platform("moved over", d.state(), "Stage", "Small");
    assert!((wide(&room(d.state(), "Stage")) - 16.0).abs() < 0.01, "{}", wide(&room(d.state(), "Stage")));
    is_sound("moved over", d.state());
}

#[test]
fn copied_into_another_room_it_is_that_rooms() {
    for linked in [false, true] {
        let mut d = doc(&two_halls(""));
        let notes = step_and_back(&mut d, &copied("Stage", [60.0, 0.0, 0.0], linked));
        assert!(notes.is_empty(), "{notes:?}");
        is_a_platform("copied", d.state(), "Stage", "Hall");
        is_a_platform("copied", d.state(), "Stage 2", "Other");
        is_sound("copied", d.state());
        // In no room there is nothing to stand on, and that is said.
        let notes = step(&mut d, &copied("Stage", [0.0, 60.0, 0.0], linked));
        assert!(notes.iter().any(|n| n.starts_with("Nobody can stand on Stage 3 there")), "{notes:?}");
    }
    // A row of them through both.
    let mut d = doc(&two_halls(""));
    step_and_back(&mut d, r#"{"op":"arrayRooms","args":[["$Stage"],{"line":{"count":3,"step":[30,0,0]}}]}"#);
    is_a_platform("in a row", d.state(), "Stage", "Hall");
    is_a_platform("in a row", d.state(), "Stage 3", "Other");
}

/// How high a platform's space goes is its room's to say, so a linked copy follows in a room of another height, or higher up in the same one.
#[test]
fn linked_platforms_follow_in_rooms_of_unlike_height() {
    for by in [[60.0, 0.0, 0.0], [60.0, 0.0, 5.0], [12.0, 0.0, 6.0]] {
        let mut d = doc(&two_halls(""));
        step(&mut d, &copied("Stage", by, true));
        step_and_back(&mut d, r#"{"op":"resizeRoom","args":["$Stage","p1.1",3]}"#);
        for name in ["Stage", "Stage 2"] {
            assert!((wide(&room(d.state(), name)) - 13.0).abs() < 1e-6, "{by:?}: {name} is {} ft wide", wide(&room(d.state(), name)));
        }
        is_sound("one of them wider", d.state());
    }
}

/// Of two linked halls one gives its platform to another room: the other keeps its own, and the two halls follow each other as before.
#[test]
fn a_platform_that_leaves_a_linked_hall() {
    let mut d = doc(&two_halls(""));
    step(&mut d, &copied("Hall", [0.0, 60.0, 0.0], true));
    assert_eq!(stands_in(d.state(), "Stage 2").as_deref(), Some("Hall 2"));
    let notes = step_and_back(&mut d, &moves("Stage", [60.0, 0.0, 0.0]));
    assert!(notes.iter().any(|n| n.starts_with("Stage is no longer linked")), "{notes:?}");
    is_a_platform("moved over", d.state(), "Stage", "Other");
    is_a_platform("the other's", d.state(), "Stage 2", "Hall 2");
    assert_eq!(stands_at(d.state(), "Stage 2"), [-30.0, 60.0, 8.0]);
    is_sound("moved over", d.state());
    assert_eq!(linked_with(d.state().companion(), &key(d.state(), "Hall")), [key(d.state(), "Hall 2")]);
    step(&mut d, r#"{"op":"resizeRoom","args":["$Hall","p1.1",3]}"#);
    assert!((wide(&room(d.state(), "Hall 2")) - 43.0).abs() < 1e-6, "{}", wide(&room(d.state(), "Hall 2")));
    is_a_platform("the halls wider", d.state(), "Stage 2", "Hall 2");
    // Back in the first it comes into the second as well, as whatever is brought into one of them.
    step_and_back(&mut d, &moves("Stage", [-72.0, 0.0, 0.0]));
    let e = rooms(d.state());
    assert_eq!(["Hall", "Hall 2"].map(|n| platforms_in(&e, &key(d.state(), n)).len()), [1, 2]);
    is_sound("brought back", d.state());
}

/// The hall's mirror copy, its platform and the room beside it are to port what they are to starboard.
#[test]
fn a_mirror_copy_goes_into_the_room_on_its_side() {
    let twin = r#","twin":true"#;
    let s = aboard(&[hall("Hall", [90.0, 0.0, 0.0], 24.0, twin), hall("Other", [30.0, 0.0, 0.0], 18.0, twin), stage("Stage", "Hall, starboard", [90.0, 0.0, 8.0], "").replace(r#"{"name":"Stage","#, r#"{"name":"Stage","twin":true,"#)]);
    let mut d = doc(&s);
    step_and_back(&mut d, &moves("Stage, starboard", [-60.0, 0.0, 1.0]));
    for side in ["starboard", "port"] {
        is_a_platform("moved over", d.state(), &format!("Stage, {side}"), &format!("Other, {side}"));
    }
    assert!(twin_of(&rooms(d.state()), &key(d.state(), "Stage, port")).unwrap().is_some());
    is_sound("moved over", d.state());
    // With a room on one side alone the two stay a pair, each in what there is on its side.
    let one = aboard(&[hall("Hall", [90.0, 0.0, 0.0], 24.0, twin), hall("Other", [30.0, 0.0, 0.0], 18.0, ""), hall("Low", [-30.0, 0.0, 4.0], 12.0, ""), stage("Stage", "Hall, starboard", [90.0, 0.0, 8.0], "").replace(r#"{"name":"Stage","#, r#"{"name":"Stage","twin":true,"#)]);
    let mut d = doc(&one);
    step(&mut d, &moves("Stage, starboard", [-60.0, 0.0, 0.0]));
    is_a_platform("rooms of unlike height", d.state(), "Stage, starboard", "Other");
    is_a_platform("rooms of unlike height", d.state(), "Stage, port", "Low");
    assert!(twin_of(&rooms(d.state()), &key(d.state(), "Stage, port")).unwrap().is_some());
}

/// All of the inside of a hull part, with a room that stands in it, is cut round that room: there a platform is the inner room's, and beside it the outer one's.
#[test]
fn into_a_room_within_its_room_and_out_of_it() {
    let s = aboard(&[r#"{"op":"makeRoom","args":[{"inside":1},{"name":"Bay"}]}"#.to_owned(), hall("Hall", [0.0; 3], 24.0, ""), stage("Stage", "Bay", [60.0, 0.0, 8.0], "")]);
    let mut d = doc(&s);
    is_a_platform("made", d.state(), "Stage", "Bay");
    step_and_back(&mut d, &moves("Stage", [-60.0, 0.0, 0.0]));
    is_a_platform("into the hall", d.state(), "Stage", "Hall");
    is_sound("into the hall", d.state());
    step_and_back(&mut d, &moves("Stage", [0.0, 60.0, 0.0]));
    is_a_platform("out of it", d.state(), "Stage", "Bay");
    is_sound("out of it", d.state());
}

/// Two platforms can't be in one place, whichever rooms they come from.
#[test]
fn onto_another_ones_place_it_is_refused() {
    let s = also(&two_halls(""), &stage("Shelf", "Other", [30.0, 2.0, 8.0], ""));
    for edit in [moves("Stage", [60.0, 0.0, 0.0]), copied("Stage", [60.0, 0.0, 0.0], false)] {
        let why = says(&s, &edit).err().unwrap_or_else(|| panic!("{edit} went through"));
        assert!(why.contains("would share a place with Shelf"), "{why}");
    }
    is_a_platform("over the other", &also(&s, &moves("Stage", [60.0, 0.0, 7.0])), "Stage", "Other");
}
