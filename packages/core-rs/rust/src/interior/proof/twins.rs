// SPDX-License-Identifier: MIT
//! Pairs of rooms that follow each other (twins.rs), one case for each thing that can change on one of them. All of it goes by the document, since
//! that is what has the other follow, once a step.

use super::joints::passes;
use super::kit::{at, door, edit_on, links, made, rooms, says, ship};
use super::room_edits::is_sound;
use super::saved::read_again;
use crate::companion::{Companion, OwnedJob, RoomLink, RoomRecord, Space, Text};
use crate::interior::extent::part_bounds;
use crate::interior::twins::twin_of;
use crate::model::change::Who;
use crate::model::document::DesignDocument;
use crate::model::edit::{Command, Cx, State};
use crate::vec3::{distance, Vec3};
use std::sync::Arc;

const UP: Vec3 = [0.0, 0.0, 1.0];
const A: &str = "Cabin, starboard";
const B: &str = "Cabin, port";

fn doc(s: &State) -> DesignDocument {
    DesignDocument::new(s.design().clone(), Some(s.companion().clone())).unwrap()
}

/// Edits as one step of somebody's, the room and link names filled in from the ship before it; what the answer says.
fn step(d: &mut DesignDocument, edits: &[&str]) -> Vec<String> {
    let l = edits.iter().map(|e| edit_on(d.state(), e)).collect();
    let made = d.apply(&Command::list(l, "Step").unwrap(), Who(0), &mut Cx::default()).unwrap_or_else(|why| panic!("{edits:?}: {}", why.message));
    made.event.notes.clone()
}

/// A corridor 8 ft wide down the middle, a cabin on each side of it made as twins, and a store aft on the port side.
fn cabins() -> DesignDocument {
    let twin = format!(r#"{{"op":"makeRoom","args":[{{"starter":"box","size":[14,13,9],"frame":{:?}}},{{"name":"Cabin","twin":true}}]}}"#, at([11.0, -5.0, 0.0]));
    doc(&ship([-50.0, -60.0, -10.0], [50.0, 60.0, 30.0], &[made("box", "Corridor", [8.0, 40.0, 9.0], &at([0.0; 3])), twin]))
}

fn room(s: &State, name: &str) -> Arc<RoomRecord> {
    rooms(s).rooms.values().find(|r| r.name == *name).unwrap_or_else(|| panic!("no {name}: {:?}", rooms(s).rooms.values().map(|r| r.name.to_string()).collect::<Vec<_>>())).clone()
}

fn key(s: &State, name: &str) -> Text {
    rooms(s).rooms.iter().find(|(_, r)| r.name == *name).unwrap().0.clone()
}

fn paired(s: &State, name: &str) -> bool {
    twin_of(&rooms(s), &key(s, name)).unwrap().is_some()
}

/// The corners of a drawn room in the ship, on its floor and at its ceiling.
fn corners(s: &State, name: &str) -> Vec<Vec3> {
    let r = room(s, name);
    let Space::Pieces(l) = &r.seen else { panic!("{name} is drawn") };
    let to = |p: Vec3| crate::model::mat4::apply_point(&r.frame, &p);
    l.iter().flat_map(|p| p.outline.iter().flat_map(|c| [p.floor.z, crate::interior::shape::ceiling_at(p, &c.at)].map(|z| to([c.at[0], c.at[1], z])))).collect()
}

/// Two rooms are each other's mirror image across x = 0, by their corners alone, and no frame is mirrored.
#[track_caller]
fn mirrored(what: &str, s: &State, a: &str, b: &str) {
    let (x, y) = (corners(s, a), corners(s, b));
    let across = |p: &Vec3| [-p[0], p[1], p[2]];
    assert!(x.len() == y.len() && x.iter().all(|p| y.iter().any(|q| distance(&across(p), q) < 1e-6)), "{what}:\n{x:.2?}\n{y:.2?}");
    assert!([a, b].iter().all(|n| crate::model::mat4::determinant3(&room(s, n).frame) > 0.0));
}

fn doorway(kind: &str, from: &str, to: &str, y: f64) -> String {
    format!(r#"{{"op":"addRoomLink","args":[{{"kind":"{kind}","from":"${from}","to":"${to}","at":{:?},"outline":[{{"at":[-1.5,0]}},{{"at":[1.5,0]}},{{"at":[1.5,7]}},{{"at":[-1.5,7]}}]}}]}}"#, door([4.0, y, 0.0], [1.0, 0.0, 0.0], UP))
}

/// Where each door's leaf is: its middle, by the side of the ship.
fn leaves(s: &State) -> Vec<Vec3> {
    let mut l: Vec<Vec3> = links(s).iter().filter_map(|l: &Arc<RoomLink>| l.part).map(|id| part_bounds(s.design().parts.held(id).unwrap()).unwrap()).map(|b| crate::vec3::mid(&b.min, &b.max)).collect();
    l.sort_by(|a, b| a[0].total_cmp(&b[0]));
    l
}

#[test]
fn one_edit_makes_two_rooms_and_the_pair() {
    let d = cabins();
    let s = d.state();
    mirrored("made", s, A, B);
    assert!(paired(s, A) && paired(s, B));
    assert_eq!(twin_of(&rooms(s), &key(s, A)).unwrap(), Some(key(s, B)));
    is_sound("twins", s);
    // Another of that name takes a number, and both of it the same one; and one across the middle has no other side.
    let twin = |x: f64, y: f64| format!(r#"{{"op":"makeRoom","args":[{{"starter":"box","size":[8,8,9],"frame":{:?}}},{{"name":"Cabin","twin":true}}]}}"#, at([x, y, 0.0]));
    let (more, _) = says(s, &twin(-12.0, 20.0)).unwrap();
    assert!(room(&more, "Cabin 2, port").frame[3] < 0.0 && room(&more, "Cabin 2, starboard").frame[3] > 0.0);
    assert!(says(s, &twin(2.0, 30.0)).err().unwrap().contains("lies across the ship's middle"));
}

#[test]
fn outline_place_height_and_floor_go_to_the_other() {
    let edits = [
        // Its outer wall, which is the other's p1.3; its inner one is held by the corridor's.
        r#"{"op":"resizeRoom","args":["$Cabin, starboard","p1.1",3]}"#,
        r#"{"op":"resizeRoom","args":["$Cabin, starboard","p1.2",2]}"#,
        r#"{"op":"resizeRoom","args":["$Cabin, starboard","ceiling",-1]}"#,
        r#"{"op":"resizeRoom","args":["$Cabin, starboard","floor",0.5]}"#,
        r#"{"op":"moveRooms","args":[["$Cabin, starboard"],[1,0,0,6,0,1,0,3,0,0,1,0,0,0,0,1]]}"#,
        // A quarter turn about its own middle, and a shape of another kind.
        r#"{"op":"moveRooms","args":[["$Cabin, starboard"],[0,-1,0,10,1,0,0,-8,0,0,1,0,0,0,0,1]]}"#,
        r#"{"op":"reshapeRoom","args":["$Cabin, starboard",{"seen":{"kind":"pieces","pieces":[{"id":"p1","outline":[{"at":[-7,-6]},{"at":[7,-6]},{"at":[7,2]},{"at":[1,6]},{"at":[-7,6]}],"floor":{"z":0,"x":0,"y":0},"ceiling":{"z":9,"x":0.1,"y":0}}]}}]}"#,
    ];
    for e in edits {
        // Whichever of the two it is done to.
        let other = e.replace(A, B).replace("\"p1.1\"", "\"p1.3\"").replace("[1,0,0,6,", "[1,0,0,-6,");
        for e in [e.to_owned(), other] {
            let mut d = cabins();
            let was = d.state().clone();
            step(&mut d, &[&e]);
            mirrored(&e, d.state(), A, B);
            assert!(paired(d.state(), A), "{e}");
            assert_ne!(corners(&was, A), corners(d.state(), A), "{e}");
            is_sound(&e, d.state());
            d.undo().unwrap();
            assert!(d.state().same(&was), "one undo takes both back: {e}");
        }
    }
    // The wall away from the middle is the one that goes on both, whatever each room calls it.
    let mut d = cabins();
    step(&mut d, &[r#"{"op":"resizeRoom","args":["$Cabin, starboard","p1.1",3]}"#]);
    let x = |name: &str| corners(d.state(), name).iter().map(|p| p[0]).fold([f64::INFINITY, f64::NEG_INFINITY], |[a, b], x| [a.min(x), b.max(x)]);
    assert_eq!([x(A), x(B)], [[4.0, 21.0], [-21.0, -4.0]]);
}

#[test]
fn what_stands_in_a_room_that_moves_goes_along_on_both_sides() {
    let mut d = cabins();
    let crate_ = |x: f64, group: &str| format!(r#"{{"op":"addPartOfType","args":["Mesh",{{"faces":{{"shapes":[{{"shape":"box","args":[{:?},{:?}]}}]}}}},{{}},{{"group":"{group}"}}]}}"#, [x - 1.0, -6.0, 0.0], [x + 1.0, -4.0, 2.0]);
    step(&mut d, &[&crate_(10.0, A), &crate_(-12.0, B)]);
    let ids: Vec<_> = d.state().design().parts.iter().rev().take(2).map(|p| p.id).collect();
    let at_x = |d: &DesignDocument| ids.iter().map(|id| part_bounds(d.state().design().parts.held(*id).unwrap()).unwrap().min[0]).collect::<Vec<f64>>();
    let was = at_x(&d);
    step(&mut d, &[r#"{"op":"moveRooms","args":[["$Cabin, starboard"],[1,0,0,5,0,1,0,0,0,0,1,0,0,0,0,1]]}"#]);
    let by: Vec<f64> = at_x(&d).iter().zip(&was).map(|(a, b)| a - b).collect();
    // Each toward its own side of the ship, by what it was before and not by where its twin's things are.
    assert!((by[0] + 5.0).abs() < 1e-4 && (by[1] - 5.0).abs() < 1e-4, "{by:?}");
}

#[test]
fn a_name_goes_to_the_other_with_its_own_side() {
    let mut d = cabins();
    let name = |d: &mut DesignDocument, of: &str, to: &str| step(d, &[&format!(r#"{{"op":"setRoom","args":["${of}",{{"name":"{to}"}}]}}"#)]);
    name(&mut d, A, "Mess, starboard");
    assert!(paired(d.state(), "Mess, port") && paired(d.state(), "Mess, starboard"));
    // Without a side, and with the wrong one.
    name(&mut d, "Mess, port", "Galley");
    assert!(paired(d.state(), "Galley, port") && paired(d.state(), "Galley, starboard"));
    name(&mut d, "Galley, port", "Den, starboard");
    assert!(room(d.state(), "Den, port").frame[3] < 0.0 && room(d.state(), "Den, starboard").frame[3] > 0.0);
}

#[test]
fn doors_are_made_moved_and_deleted_on_both() {
    for kind in ["door", "opening"] {
        let mut d = cabins();
        step(&mut d, &[&doorway(kind, A, "Corridor", -5.0)]);
        let s = d.state().clone();
        let l = links(&s);
        assert!(l.len() == 2 && l.iter().all(|l| l.gap.is_none() && l.part.is_some() == (kind == "door")), "{kind}: {}", l.len());
        assert_eq!(passes(&s).unwrap(), Vec::<String>::new());
        is_sound(kind, &s);
        if kind == "door" {
            let m = leaves(&s);
            assert!(distance(&[-m[0][0], m[0][1], m[0][2]], &m[1]) < 1e-3, "{m:?}");
        }
        // Along the wall, with the room, and away.
        step(&mut d, &[&format!(r##"{{"op":"setRoomLink","args":["#0",{{"at":{:?}}}]}}"##, door([4.0, -3.0, 0.0], [1.0, 0.0, 0.0], UP))]);
        let ys = |s: &State| links(s).iter().map(|l| super::kit::ends(s, l)[0][7]).collect::<Vec<f64>>();
        assert!(ys(d.state()).iter().all(|y| (y + 3.0).abs() < 1e-6), "{:?}", ys(d.state()));
        step(&mut d, &[r##"{"op":"removeRoomLink","args":["#1"]}"##]);
        assert_eq!(links(d.state()).len(), 0, "{kind}");
        d.undo().unwrap();
        assert_eq!(links(d.state()).len(), 2);
    }
}

/// Whether the rim of an opening to the outside holds people is said once for both sides, alone or as the opening goes elsewhere, and in one step for each by itself.
#[test]
fn what_is_said_of_a_rim_goes_to_the_other_side() {
    let mut d = cabins();
    let out = |y: f64| door([18.0, y, 0.0], [-1.0, 0.0, 0.0], UP);
    let add = format!(r#"{{"op":"addRoomLink","args":[{{"kind":"opening","from":"${A}","to":"outside","at":{:?},"outline":[{{"at":[-1.5,0]}},{{"at":[1.5,0]}},{{"at":[1.5,7]}},{{"at":[-1.5,7]}}]}}]}}"#, out(-5.0));
    step(&mut d, &[&add]);
    let held = |s: &State| -> Vec<Option<bool>> { links(s).iter().map(|l| crate::interior::rim::hold_like(l)).collect() };
    assert_eq!(held(d.state()), [None, None]);
    let set = |link: u32, patch: &str| format!(r##"{{"op":"setRoomLink","args":["#{link}",{patch}]}}"##);
    step(&mut d, &[&set(0, r#"{"hold":true}"#)]);
    assert_eq!(held(d.state()), [Some(true); 2]);
    // From the other side, and with a move.
    step(&mut d, &[&set(1, r#"{"hold":false}"#)]);
    assert_eq!(held(d.state()), [Some(false); 2]);
    step(&mut d, &[&set(0, &format!(r#"{{"at":{:?},"hold":true}}"#, out(-3.0)))]);
    assert_eq!(held(d.state()), [Some(true); 2]);
    assert!(links(d.state()).iter().all(|l| (super::kit::ends(d.state(), l)[0][7] + 3.0).abs() < 1e-6));
    // Said of both in one step, each is as it was said. That one is told what it is already can't be seen, so it is asked where neither was told anything.
    let mut d = cabins();
    step(&mut d, &[&add]);
    step(&mut d, &[&set(0, r#"{"hold":false}"#), &set(1, r#"{"hold":true}"#)]);
    assert_eq!(held(d.state()), [Some(false), Some(true)]);
}

/// Two rooms made twins after their doors were there, one door from the cabin to the corridor and one the other way about: each has its place
/// looking into its own first room, also after it moved.
#[test]
fn a_door_that_names_the_corridor_first_goes_along_too() {
    let mut d = cabins();
    step(&mut d, &[r#"{"op":"unpairRooms","args":["$Cabin, port"]}"#]);
    step(&mut d, &[&doorway("door", A, "Corridor", -5.0)]);
    step(&mut d, &[&doorway("door", "Corridor", B, -5.0).replace(&format!("{:?}", door([4.0, -5.0, 0.0], [1.0, 0.0, 0.0], UP)), &format!("{:?}", door([-4.0, -5.0, 0.0], [1.0, 0.0, 0.0], UP)))]);
    step(&mut d, &[r#"{"op":"pairRooms","args":["$Cabin, starboard","$Cabin, port"]}"#]);
    let before = links(d.state());
    step(&mut d, &[&format!(r##"{{"op":"setRoomLink","args":["#0",{{"at":{:?}}}]}}"##, door([4.0, -3.0, 0.0], [1.0, 0.0, 0.0], UP))]);
    let now = links(d.state());
    assert_eq!((now.len(), now.iter().filter(|l| l.gap.is_some()).count()), (2, 0));
    for (l, m) in before.iter().zip(&now) {
        let [a, b] = [l, m].map(|l| super::kit::ends(d.state(), l)[0]);
        assert!((b[7] + 3.0).abs() < 1e-6 && (a[2] - b[2]).abs() < 1e-9, "{a:?} {b:?}");
    }
    assert_eq!(passes(d.state()).unwrap(), Vec::<String>::new());
}

#[test]
fn a_door_between_twins_and_twins_is_two_and_one_to_a_room_of_one_side_is_one() {
    let mut d = cabins();
    let mess = format!(r#"{{"op":"makeRoom","args":[{{"starter":"box","size":[10,13,9],"frame":{:?}}},{{"name":"Mess","twin":true}}]}}"#, at([23.0, -5.0, 0.0]));
    step(&mut d, &[&mess]);
    let way = |from: &str, to: &str, p: Vec3, into: Vec3| format!(r#"{{"op":"addRoomLink","args":[{{"kind":"opening","from":"${from}","to":"${to}","at":{:?},"outline":[{{"at":[-1.5,0]}},{{"at":[1.5,0]}},{{"at":[1.5,7]}},{{"at":[-1.5,7]}}]}}]}}"#, door(p, into, UP));
    step(&mut d, &[&way(A, "Mess, starboard", [18.0, -5.0, 0.0], [-1.0, 0.0, 0.0])]);
    let between = |s: &State| links(s).iter().map(|l| super::kit::ends(s, l)[0][3]).collect::<Vec<f64>>();
    assert_eq!(between(d.state()), [18.0, -18.0]);
    assert!(links(d.state()).iter().all(|l| l.gap.is_none()));
    // Forward of the starboard cabin alone.
    step(&mut d, &[&made("box", "Store", [14.0, 10.0, 9.0], &at([11.0, 6.5, 0.0]))]);
    step(&mut d, &[&way(A, "Store", [11.0, 1.5, 0.0], [0.0, -1.0, 0.0])]);
    assert_eq!(links(d.state()).len(), 3);
}

#[test]
fn deleting_one_deletes_the_other() {
    let mut d = cabins();
    let was = d.state().clone();
    let told = step(&mut d, &[r#"{"op":"removeRoom","args":["$Cabin, port"]}"#]);
    let left: Vec<String> = rooms(d.state()).rooms.values().map(|r| r.name.to_string()).collect();
    assert_eq!(left, ["Corridor"]);
    assert!(told.iter().any(|n| n == "Cabin, starboard was deleted with its mirror copy, Cabin, port."), "{told:?}");
    d.undo().unwrap();
    assert!(d.state().same(&was));
}

/// A hall on each side made as twins, and a platform in each made so too. `later`: the two halls were linked after the two platforms.
fn halls(later: bool) -> DesignDocument {
    let twin = |name: &str, size: Vec3, p: Vec3, more: &str| format!(r#"{{"op":"makeRoom","args":[{{"starter":"box","size":{size:?},"frame":{:?}}},{{"name":"{name}","twin":true{more}}}]}}"#, at(p));
    let mut d = doc(&ship([-60.0, -60.0, -20.0], [60.0, 60.0, 40.0], &[twin("Hall", [20.0, 30.0, 20.0], [25.0, 0.0, 0.0], "")]));
    step(&mut d, &[&twin("Deck", [8.0, 8.0, 7.0], [25.0, 5.0, 8.0], r#","platform":{"in":"$Hall, starboard"}"#)]);
    if later {
        step(&mut d, &[r#"{"op":"unpairRooms","args":["$Hall, port"]}"#]);
        step(&mut d, &[r#"{"op":"pairRooms","args":["$Hall, starboard","$Hall, port"]}"#]);
    }
    assert!(["Hall, port", "Deck, port"].iter().all(|n| paired(d.state(), n)));
    d
}

#[test]
fn platforms_go_once_with_the_halls_they_stand_in() {
    for later in [false, true] {
        for (edit, by) in [
            (r#"{"op":"moveRooms","args":[["$Hall, starboard"],[1,0,0,3,0,1,0,4,0,0,1,2,0,0,0,1]]}"#, [3.0, 4.0, 2.0]),
            (r#"{"op":"moveRooms","args":[["$Deck, starboard"],[1,0,0,1,0,1,0,2,0,0,1,3,0,0,0,1]]}"#, [1.0, 2.0, 3.0]),
        ] {
            let mut d = halls(later);
            let whole = edit.contains("Hall");
            // On each platform, and on the floor beside it.
            let things: Vec<(Vec3, bool)> = [1.0_f64, -1.0].iter().flat_map(|side| [([25.0 * side, 5.0, 8.5], true), ([25.0 * side, -8.0, 0.5], whole)]).collect();
            things.iter().for_each(|(p, _)| _ = step(&mut d, &[&super::following::crate_at(*p, "")]));
            let ids: Vec<_> = d.state().design().parts.iter().rev().take(4).map(|p| p.id).collect::<Vec<_>>().into_iter().rev().collect();
            let was = d.state().clone();
            step(&mut d, &[edit]);
            for (id, (p, goes)) in ids.iter().zip(&things) {
                let now = part_bounds(d.state().design().parts.held(*id).unwrap()).map(|b| crate::vec3::mid(&b.min, &b.max)).unwrap();
                let to: Vec3 = if *goes { [p[0] + by[0] * p[0].signum(), p[1] + by[1], p[2] + by[2]] } else { *p };
                assert!(distance(&now, &to) < 1e-4, "{edit}, linked later: {later}: what stood at {p:?} is at {now:.2?} and not at {to:?}");
            }
            for name in ["Hall", "Deck"] {
                mirrored(edit, d.state(), &format!("{name}, starboard"), &format!("{name}, port"));
                assert!(paired(d.state(), &format!("{name}, port")), "{edit}: {name}");
            }
            is_sound(edit, d.state());
            d.undo().unwrap();
            assert!(d.state().same(&was));
        }
    }
}

/// A hall and its platform changed in one step, each its own way: the other platform goes both ways too.
#[test]
fn a_platform_moved_on_in_the_step_that_moved_its_hall() {
    let mut d = halls(false);
    step(&mut d, &[&super::following::crate_at([-25.0, 5.0, 8.5], "")]);
    let id = d.state().design().parts.iter().last().unwrap().id;
    step(&mut d, &[r#"{"op":"moveRooms","args":[["$Hall, starboard"],[1,0,0,0,0,1,0,4,0,0,1,0,0,0,0,1]]}"#, r#"{"op":"moveRooms","args":[["$Deck, starboard"],[1,0,0,1,0,1,0,2,0,0,1,0,0,0,0,1]]}"#]);
    mirrored("both", d.state(), "Hall, starboard", "Hall, port");
    mirrored("both", d.state(), "Deck, starboard", "Deck, port");
    let b = part_bounds(d.state().design().parts.held(id).unwrap()).unwrap();
    assert!(distance(&crate::vec3::mid(&b.min, &b.max), &[-26.0, 11.0, 8.5]) < 1e-4, "{b:?}");
}

/// How high its gravity goes, and which of its edges are held.
#[test]
fn what_a_platform_is_told_goes_to_the_other() {
    use crate::interior::platforms::{held_edges, platform_of, Reach};
    let mut d = halls(false);
    let [a, b] = ["Deck, starboard", "Deck, port"];
    let reach = |d: &DesignDocument, name: &str| platform_of(&room(d.state(), name)).unwrap().reach;
    let bare = d.state().clone();
    for (one, other) in [(a, b), (b, a)] {
        step(&mut d, &[&format!(r#"{{"op":"setRoom","args":["${one}",{{"gravityHeight":5}}]}}"#)]);
        assert_eq!((reach(&d, one), reach(&d, other)), (Reach::Feet(5.0), Reach::Feet(5.0)));
        // The side away from the middle has another name on each.
        let (mine, theirs) = if one == a { ("p1.1", "p1.3") } else { ("p1.3", "p1.1") };
        step(&mut d, &[&format!(r#"{{"op":"setRoomEdge","args":["${one}","{mine}",false]}}"#)]);
        assert_eq!((held_edges(&room(d.state(), one)), held_edges(&room(d.state(), other))), (vec![Text::from(mine)], vec![Text::from(theirs)]));
        is_sound(one, d.state());
        step(&mut d, &[&format!(r#"{{"op":"setRoomEdge","args":["${one}","{mine}",true]}}"#)]);
        assert!(held_edges(&room(d.state(), other)).is_empty() && reach(&d, other) == Reach::Feet(5.0) && paired(d.state(), one));
        (0..3).for_each(|_| _ = d.undo().unwrap());
        assert!(d.state().same(&bare));
    }
}

#[test]
fn a_hall_with_platforms_is_deleted_on_both_sides() {
    for later in [false, true] {
        let mut d = halls(later);
        let was = d.state().clone();
        step(&mut d, &[r#"{"op":"removeRoom","args":["$Hall, starboard"]}"#]);
        assert_eq!(rooms(d.state()).rooms.len(), 0);
        assert!(rooms(d.state()).extra.as_ref().is_none_or(|x| x.get("twins").is_none()));
        assert_eq!(d.state().design().parts.len(), 1, "the hull alone is left");
        d.undo().unwrap();
        assert!(d.state().same(&was));
        // The platforms alone.
        step(&mut d, &[r#"{"op":"removeRoom","args":["$Deck, port"]}"#]);
        assert_eq!(rooms(d.state()).rooms.len(), 2);
        assert!(paired(d.state(), "Hall, port"));
    }
}

/// Whatever the other can't follow ends the pair, with a note that names both; what the user did stands.
#[test]
fn what_the_other_cant_follow_ends_the_pair() {
    let walls = |s: &State| room(s, A).parts.iter().find(|p| p.job == OwnedJob::Surfaces).and_then(|p| p.part).unwrap();
    let ends = |edit: &dyn Fn(&State) -> String, why: &str| {
        let mut d = cabins();
        let was = corners(d.state(), B);
        let e = edit(d.state());
        let told = step(&mut d, &[&e]);
        assert!(told.iter().any(|n| n.contains(A) && n.contains(B) && n.contains("no longer follow each other") && n.contains(why)), "{e}: {told:?}");
        assert!(!rooms(d.state()).rooms.values().any(|r| paired(d.state(), &r.name.to_string())), "{e}");
        assert_eq!(corners(d.state(), B), was, "{e}");
        d
    };
    ends(&|_| r#"{"op":"splitRoom","args":["$Cabin, starboard",[[-7,0],[7,0]]]}"#.to_owned(), "was split");
    ends(&|s| format!(r#"{{"op":"transformParts","args":[[{}],{:?}]}}"#, walls(s), at([0.0, 0.0, 0.5])), "changed by hand");
    // Into a room that stands on the other side alone.
    let mut d = cabins();
    step(&mut d, &[&made("box", "Store", [8.0, 13.0, 9.0], &at([-25.0, -5.0, 0.0]))]);
    let told = step(&mut d, &[r#"{"op":"resizeRoom","args":["$Cabin, starboard","p1.1",6]}"#]);
    assert!(told.iter().any(|n| n.contains("no longer follow each other") && n.contains("would run into Store")), "{told:?}");
    let x = |name: &str| corners(d.state(), name).iter().map(|p| p[0].abs()).fold(0.0, f64::max);
    assert_eq!([x(A), x(B)], [24.0, 18.0]);
    is_sound("one alone", d.state());
    // A step short of it, both go.
    let mut d = cabins();
    step(&mut d, &[&made("box", "Store", [8.0, 13.0, 9.0], &at([-25.0, -5.0, 0.0]))]);
    step(&mut d, &[r#"{"op":"resizeRoom","args":["$Cabin, starboard","p1.1",3]}"#]);
    mirrored("up to the store's wall", d.state(), A, B);
    assert!(paired(d.state(), A));
}

#[test]
fn both_moved_in_one_step() {
    let mut d = cabins();
    let walls = |by: [f64; 2]| format!(r#"{{"op":"moveWalls","args":[[{{"room":"$Cabin, starboard","side":"p1.1","byFt":{}}},{{"room":"$Cabin, port","side":"p1.3","byFt":{}}}]]}}"#, by[0], by[1]);
    let told = step(&mut d, &[&walls([2.0, 2.0])]);
    mirrored("both sides sent", d.state(), A, B);
    assert!(paired(d.state(), A) && told.iter().all(|n| !n.contains("follow")), "{told:?}");
    let x = corners(d.state(), A).iter().map(|p| p[0]).fold(0.0, f64::max);
    assert!((x - 20.0).abs() < 1e-9, "once, and not twice: {x}");
    // Moved apart from each other's image they are no twins any more.
    let told = step(&mut d, &[&walls([1.0, 3.0])]);
    assert!(!paired(d.state(), A) && told.iter().any(|n| n.contains("no longer follow each other")), "{told:?}");
}

#[test]
fn a_script_moves_one_and_the_other_follows() {
    let mut d = cabins();
    let told = step(&mut d, &[
        r#"{"op":"resizeRoom","args":["$Corridor","p1.2",5]}"#,
        r#"{"op":"moveRooms","args":[["$Cabin, port"],[1,0,0,-4,0,1,0,2,0,0,1,0,0,0,0,1]]}"#,
        r#"{"op":"resizeRoom","args":["$Cabin, port","p1.3",1]}"#,
    ]);
    mirrored("a script", d.state(), A, B);
    assert!(paired(d.state(), A), "{told:?}");
    assert_eq!(d.undo_label().map(|l| l.to_string()), Some("Step".to_owned()));
}

/// The list is a key of the rooms' record that a version without it writes back as it was, beside whatever else it doesn't know.
#[test]
fn an_older_drydock_keeps_the_pair() {
    let d = cabins();
    let text = super::bytes(d.state()).unwrap().1;
    let [a, b] = [A, B].map(|n| key(d.state(), n).to_string());
    assert!(text.contains(r#""twins""#), "{text}");
    let next = read_again("twins", d.state());
    assert_eq!(twin_of(&rooms(&next), &a.as_str().into()).unwrap(), Some(b.as_str().into()));
    // Read again, one still follows the other.
    let mut again = doc(&next);
    step(&mut again, &[r#"{"op":"resizeRoom","args":["$Cabin, starboard","p1.1",3]}"#]);
    mirrored("after reading", again.state(), A, B);
    // What a newer one wrote there stays there.
    let mut e = (*rooms(&next)).clone();
    let mut extra = e.extra.as_deref().cloned().unwrap();
    let Some(crate::wire::Value::List(l)) = extra.get("twins").cloned() else { panic!("no list") };
    extra.insert("twins".to_owned(), crate::wire::Value::List([l, vec![crate::wire::Value::Num(7.0)]].concat()));
    e.extra = Some(Arc::new(extra));
    let odd = State::new(next.design().clone(), Arc::new(Companion { rooms: Some(Arc::new(e)), ..(**next.companion()).clone() }));
    let (gone, _) = says(&odd, r#"{"op":"unpairRooms","args":["$Cabin, port"]}"#).unwrap();
    assert!(!paired(&gone, A) && rooms(&gone).extra.as_ref().unwrap().get("twins") == Some(&crate::wire::Value::List(vec![crate::wire::Value::Num(7.0)])));
}

#[test]
fn merging_or_deleting_mends_the_list() {
    let mut d = cabins();
    step(&mut d, &[&made("box", "Store", [14.0, 10.0, 9.0], &at([11.0, 6.5, 0.0]))]);
    // A room that is joined to the store goes from the record, and its twin stays, by itself.
    let mut joined = doc(d.state());
    let told = step(&mut joined, &[r#"{"op":"mergeRooms","args":[["$Store","$Cabin, starboard"]]}"#]);
    assert!(told.iter().any(|n| n.contains("was joined with another room")), "{told:?}");
    assert!(!paired(joined.state(), B) && rooms(joined.state()).extra.as_ref().is_none_or(|x| x.get("twins").is_none()));
    let mut gone = doc(d.state());
    step(&mut gone, &[r#"{"op":"removeRoom","args":["$Cabin, port"]}"#]);
    assert!(rooms(gone.state()).extra.as_ref().is_none_or(|x| x.get("twins").is_none()));
    is_sound("deleted", gone.state());
}

#[test]
fn undo_takes_both_back() {
    let mut d = cabins();
    let was = d.state().clone();
    step(&mut d, &[&doorway("door", A, "Corridor", -5.0)]);
    let doors = d.state().clone();
    step(&mut d, &[r#"{"op":"moveRooms","args":[["$Cabin, starboard"],[1,0,0,8,0,1,0,0,0,0,1,0,0,0,0,1]]}"#]);
    // Moved off from the corridor, the doors of both are gaps.
    assert_eq!(links(d.state()).iter().filter(|l| l.gap.is_some()).count(), 2);
    d.undo().unwrap();
    assert!(d.state().same(&doors));
    d.undo().unwrap();
    assert!(d.state().same(&was));
    d.redo().unwrap();
    assert!(d.state().same(&doors));
}

#[test]
fn two_rooms_are_paired_only_when_they_are_mirror_images() {
    let mut d = doc(&ship([-50.0, -60.0, -10.0], [50.0, 60.0, 30.0], &[made("box", "One", [14.0, 13.0, 9.0], &at([11.0, 0.0, 0.0])), made("box", "Other", [14.0, 13.0, 9.0], &at([-11.0, 0.0, 0.0])), made("box", "Third", [14.0, 12.0, 9.0], &at([-26.0, 0.0, 0.0]))]));
    let s = d.state().clone();
    assert!(says(&s, r#"{"op":"pairRooms","args":["$One","$Third"]}"#).err().unwrap().contains("aren't each other's mirror image"));
    assert!(says(&s, r#"{"op":"pairRooms","args":["$One","$One"]}"#).is_err() && says(&s, r#"{"op":"unpairRooms","args":["$One"]}"#).err().unwrap().contains("has no mirror copy"));
    step(&mut d, &[r#"{"op":"pairRooms","args":["$One","$Other"]}"#]);
    step(&mut d, &[r#"{"op":"resizeRoom","args":["$Other","p1.0",2]}"#]);
    mirrored("paired", d.state(), "One", "Other");
    step(&mut d, &[r#"{"op":"unpairRooms","args":["$One"]}"#]);
    let other = corners(d.state(), "Other");
    step(&mut d, &[r#"{"op":"resizeRoom","args":["$One","p1.0",2]}"#]);
    assert_eq!(corners(d.state(), "Other"), other);
}

/// The corners of a room of any drawing in the ship, a hallway's those of its walls: each has its mirror image in the other.
#[track_caller]
fn over_the_middle(what: &str, s: &State, a: &str, b: &str) {
    let all = crate::companion::RoomSurfaces { floor: true, walls: true, ceiling: true };
    let [x, y] = [a, b].map(|n| {
        let r = room(s, n);
        match &r.seen {
            // `space_corners` gives the two ends of a box round each place of a hallway, and their mirror images are the box's other corners.
            Space::Run(run) => crate::interior::runs::run_surfaces(run, &all).unwrap().faces.shape.pos.view().iter().map(|p| crate::model::mat4::apply_point(&r.frame, p)).collect::<Vec<Vec3>>(),
            seen => crate::interior::extent::space_corners(None, &r.frame, seen),
        }
    });
    let across = |p: &Vec3| [-p[0], p[1], p[2]];
    let all_in = |x: &[Vec3], y: &[Vec3]| !x.is_empty() && x.iter().all(|p| y.iter().any(|q| distance(&across(p), q) < 1e-4));
    assert!(all_in(&x, &y) && all_in(&y, &x), "{what}:\n{x:.2?}\n{y:.2?}");
}

#[test]
fn a_hallway_follows_its_twin_through_bends_slopes_and_twists() {
    let run = |s: f64, legs: &str| format!(r#"{{"start":[{},0,0],"legs":[{legs}],"closed":false,"width":6.5,"height":9}}"#, 10.0 * s);
    // To starboard, and the same by hand to port: x turned about, and with it each bend and roll.
    let legs = |s: f64, bulge: f64, roll: f64, up: f64| format!(r#"{{"id":"l1","to":[{},20,0]}},{{"id":"l2","to":[{},32,{up}],"bulge":{}}},{{"id":"l3","to":[{},32,{up}],"roll":{}}}"#, 10.0 * s, 22.0 * s, bulge * s, 50.0 * s, roll * s);
    let made = |name: &str, s: f64| format!(r#"{{"op":"addCorridor","args":[{{"run":{},"name":"{name}"}}]}}"#, run(s, &legs(s, -0.41421356, 0.0, 0.0)));
    let s = ship([-90.0, -60.0, -30.0], [90.0, 90.0, 40.0], &[made("Way", 1.0), made("Other", -1.0), r#"{"op":"pairRooms","args":["$Way","$Other"]}"#.to_owned()]);
    for (one, side) in [("Way", 1.0), ("Other", -1.0)] {
        for (what, l) in [("a slope", legs(side, -0.41421356, 0.0, 3.0)), ("a twist", legs(side, -0.41421356, 0.6, 0.0)), ("another bend", legs(side, -0.3, 0.0, 0.0))] {
            let mut d = doc(&s);
            step(&mut d, &[&format!(r#"{{"op":"editCorridor","args":["${one}",{}]}}"#, run(side, &l))]);
            over_the_middle(what, d.state(), "Way", "Other");
            assert!(paired(d.state(), "Way"), "{what}: {one}");
            is_sound(what, d.state());
        }
        let mut d = doc(&s);
        step(&mut d, &[&format!(r#"{{"op":"moveRooms","args":[["${one}"],{:?}]}}"#, at([3.0 * side, -4.0, 1.0]))]);
        over_the_middle("moved", d.state(), "Way", "Other");
        assert!(paired(d.state(), "Way"));
    }
}

/// The net of a room's walls as the tools take it: its Room part, and its area that faces along `way`.
fn wall_of(s: &State, name: &str, way: Vec3) -> (u16, u32) {
    let r = room(s, name);
    let part = r.parts.iter().find(|p| p.job == OwnedJob::Surfaces).and_then(|p| p.part).unwrap();
    let net = crate::interior::body_room::net_of_room(s.design(), &r).unwrap().unwrap();
    let at = |id: &u32| crate::model::mat4::apply_point(&net.frame, &net.points.iter().find(|p| p.id == *id).unwrap().at);
    let middle = |ring: &[u32]| -> f64 { ring.iter().map(|id| crate::vec3::dot(&at(id), &way)).sum::<f64>() / ring.len() as f64 };
    (part.0, net.areas.iter().max_by(|a, b| middle(&a.ring).total_cmp(&middle(&b.ring))).unwrap().id)
}

#[test]
fn a_room_shaped_by_its_points_follows_its_twin() {
    for (one, out) in [(A, 1.0), (B, -1.0)] {
        let mut d = cabins();
        step(&mut d, &[&format!(r#"{{"op":"roomToBody","args":["${one}"]}}"#)]);
        assert!([A, B].iter().all(|n| matches!(room(d.state(), n).seen, Space::Body(_))), "both are");
        over_the_middle("shaped", d.state(), A, B);
        let (id, area) = wall_of(d.state(), one, [out, 0.0, 0.0]);
        let was = d.state().clone();
        step(&mut d, &[&format!(r#"{{"op":"moveElements","args":[{id},{{"areas":[{area}]}},{:?}]}}"#, at([2.0 * out, 0.0, 1.0]))]);
        over_the_middle("its wall moved", d.state(), A, B);
        assert!(paired(d.state(), A));
        assert_ne!(rooms(&was).rooms.values().map(|r| r.seen.clone()).collect::<Vec<_>>(), rooms(d.state()).rooms.values().map(|r| r.seen.clone()).collect::<Vec<_>>());
        d.undo().unwrap();
        assert!(d.state().same(&was));
    }
}

fn internal(d: &mut DesignDocument, op: impl crate::model::edit::Op + 'static) -> Vec<String> {
    let made = d.apply(&Command::one(crate::model::edit::Edit::internal(Arc::new(op))), Who(0), &mut Cx::default()).unwrap_or_else(|why| panic!("{}", why.message));
    made.event.notes.clone()
}

/// Where people can be in a room, as a room of its own.
fn of_people(s: &State, name: &str) -> RoomRecord {
    let r = room(s, name);
    let crate::companion::Walked::Space(x) = &r.walked else { panic!("{name} has no such space of its own") };
    RoomRecord { seen: (**x).clone(), ..(*r).clone() }
}

#[test]
fn where_people_can_be_goes_to_the_other_too() {
    let across = |what: &str, s: &State| {
        let [x, y] = [A, B].map(|n| { let r = of_people(s, n); crate::interior::extent::space_corners(None, &r.frame, &r.seen) });
        assert!(x.len() == y.len() && x.iter().all(|p| y.iter().any(|q| distance(&[-p[0], p[1], p[2]], q) < 1e-4)), "{what}:\n{x:.2?}\n{y:.2?}");
        assert!(paired(s, A), "{what}");
    };
    for (one, side) in [(A, "p1.1"), (B, "p1.3")] {
        // What one sees pulled by itself: people stay where they were, on both sides.
        let mut d = cabins();
        let mut g = super::hands::held(d.state(), one, side, None, true);
        g.space = Some(crate::interior::hands::Which::Seen);
        let to = super::hands::by(&g, 3.0, 0.0);
        internal(&mut d, crate::interior::hands::PullRoom { grab: g, to });
        mirrored("seen", d.state(), A, B);
        across("seen", d.state());
        is_sound("seen", d.state());
        // And where they can be by itself.
        let was = corners(d.state(), A);
        let r = room(d.state(), one);
        let Space::Pieces(seen) = &r.seen else { panic!() };
        let mut less = seen.clone();
        less[0].outline.iter_mut().for_each(|c| c.at[1] *= 0.5);
        let shape = crate::interior::make::RoomShape::Space(crate::interior::make::SpaceShape { seen: r.seen.clone(), walked: Some(crate::companion::Walked::Space(Box::new(Space::Pieces(less)))), frame: None });
        let k = key(d.state(), one);
        internal(&mut d, crate::interior::make::ReshapeRoom { room: crate::interior::given::RoomRef::Key(k), shape, opts: Default::default() });
        across("walked", d.state());
        assert_eq!(corners(d.state(), A), was);
        is_sound("walked", d.state());
    }
}

/// Bent up, a room's frame lies in the axis of the bend. The room itself went nowhere, and neither did what stands in its twin.
#[test]
fn a_twin_that_is_bent_up_stays_where_it_is() {
    let twin = format!(r#"{{"op":"makeRoom","args":[{{"starter":"box","size":[40,13,9],"frame":{:?}}},{{"name":"Cabin","twin":true}}]}}"#, at([40.0, 0.0, 0.0]));
    let table = |x: f64, group: &str| super::following::crate_at([x, 0.0, 0.5], group);
    let mut d = doc(&ship([-150.0, -90.0, -60.0], [150.0, 90.0, 90.0], &[twin, table(40.0, A), table(-40.0, B)]));
    let tables: Vec<_> = d.state().design().parts.iter().filter(|p| p.ty == crate::format::part_types::MESH).map(|p| p.id).collect();
    let middle = |d: &DesignDocument, i: usize| part_bounds(d.state().design().parts.held(tables[i]).unwrap()).map(|b| crate::vec3::mid(&b.min, &b.max)).unwrap();
    let was = [middle(&d, 0), middle(&d, 1)];
    let g = super::hands::held(d.state(), A, "l1", None, false);
    internal(&mut d, crate::interior::hands::PullRoom { grab: g, to: crate::interior::hands::PullTo { bend_deg: Some([0.0, 60.0]), ..Default::default() } });
    over_the_middle("bent up", d.state(), A, B);
    assert!(paired(d.state(), A));
    // They stand at the middle of the floor, which stays.
    for i in 0..2 {
        assert!(distance(&middle(&d, i), &was[i]) < 0.1, "{:?} {:?}", middle(&d, i), was[i]);
    }
    is_sound("bent up", d.state());
}

#[test]
fn a_door_of_the_users_own_is_copied_to_the_other_side() {
    let mut d = cabins();
    step(&mut d, &[r#"{"op":"addPartOfType","args":["Mesh",{"faces":{"shapes":[{"shape":"box","args":[[3.9,-6.5,0],[4.1,-3.5,7]]}]}}]}"#]);
    let slab = d.state().design().parts.iter().find(|p| p.ty == crate::format::part_types::MESH).unwrap().id;
    step(&mut d, &[&format!(r#"{{"op":"makeDoorFromPart","args":[{slab}]}}"#)]);
    let doors = |s: &State| s.design().parts.iter().filter(|p| p.ty == crate::format::part_types::DOOR).map(|p| p.id).collect::<Vec<_>>();
    let own = doors(d.state());
    assert_eq!(own.len(), 1);
    step(&mut d, &[&doorway("door", A, "Corridor", -5.0).replace(r#""outline""#, &format!(r#""door":{},"outline""#, own[0].0))]);
    let l = links(d.state());
    assert!(l.len() == 2 && l.iter().all(|l| l.gap.is_none() && l.part.is_some()));
    assert!(l.iter().all(|l| crate::interior::keep::made_of(l).held.iter().all(|h| !h.shaped)), "no door of Drydock's");
    assert_eq!(doors(d.state()).len(), 2);
    let m = leaves(d.state());
    assert!(distance(&[-m[0][0], m[0][1], m[0][2]], &m[1]) < 1e-3, "{m:?}");
}

#[test]
fn a_hallway_that_stops_short_on_one_side_has_no_twin() {
    let mut d = doc(&ship([-90.0; 3], [90.0; 3], &[made("box", "Hall", [40.0, 30.0, 12.0], &at([0.0; 3])), made("box", "Store", [8.0, 20.0, 12.0], &at([-34.0, 0.0, 0.0]))]));
    let g = super::hands::held(d.state(), "Hall", "p1.1", Some([-4.0, 4.0]), false);
    let to = crate::interior::hands::PullTo { twin: Some(true), ..super::hands::by(&g, 20.0, 0.0) };
    internal(&mut d, crate::interior::hands::PullRoom { grab: g, to });
    let e = rooms(d.state());
    assert_eq!(e.rooms.len(), 4);
    assert!(e.rooms.iter().all(|(k, _)| twin_of(&e, k).unwrap().is_none()));
}
