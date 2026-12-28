// SPDX-License-Identifier: MIT
//! A small change beside a joint leaves the joint whole, and where it can't, the answer names what came apart.

use super::hands::{ask, pulled};
use super::kit::{also, at, door, edit_on, ends, gaps, holding, links, made, moves, room, rooms, says, ship};
use super::{after, edits_of, empty_ship, moved_off, same_shape, sound};
use crate::companion::{DesignState, DoorsAre, GapReason, LinkEnd, OwnedJob, RoomLink, RoomLinkKind, Space};
use crate::format::part_types::HULL;
use crate::format::parts::Part;
use crate::geometry::state::flight_state;
use crate::interior::hands::grab::room_grab;
use crate::interior::hands::{As, GrabAsk, PullRoom, PullTo};
use crate::interior::walker::{walk_toward, WalkEnd, MIDDLE_OVER_FEET_FT};
use crate::model::change::Who;
use crate::model::document::DesignDocument;
use crate::model::edit::{Command, Cx, Edit, State};
use crate::model::mat4::{apply_point, invert_affine, Mat4};
use crate::vec3::Vec3;
use std::collections::BTreeSet;
use std::sync::Arc;

const UP: Vec3 = [0.0, 0.0, 1.0];

/// A joint `wide` by `high` feet on the middle of its foot, its +z into the first room.
fn joint(kind: &str, from: &str, to: &str, place: &Mat4, [wide, high]: [f64; 2]) -> String {
    let w = wide / 2.0;
    let to = if to == "outside" { to.to_owned() } else { format!("${to}") };
    format!(r#"{{"op":"addRoomLink","args":[{{"kind":"{kind}","from":"${from}","to":"{to}","at":{place:?},"outline":[{{"at":[-{w:?},0]}},{{"at":[{w:?},0]}},{{"at":[{w:?},{high:?}]}},{{"at":[-{w:?},{high:?}]}}]}}]}}"#)
}

fn apart(notes: &[String]) -> Vec<&String> {
    notes.iter().filter(|n| n.contains("came apart")).collect()
}

fn in_hull(edits: &[String]) -> State {
    ship([-80.0, -80.0, -30.0], [80.0, 80.0, 60.0], edits)
}

// ------------------------------------------------------------------ a hallway's end with more than one joint in it

/// A hall with a hallway 8 ft wide out of its side toward +y, open at the hall, and so many doors in that mouth beside the opening.
fn mouth(doors: usize) -> State {
    let way = r#"{"op":"addCorridor","args":[{"run":{"start":[0,0,0],"legs":[{"id":"l1","to":[0,30,0]}],"closed":false,"width":8,"height":10},"name":"Way"}]}"#.to_owned();
    let mut l = vec![made("box", "Hall", [40.0, 20.0, 10.0], &at([0.0, -10.0, 0.0])), way];
    l.extend([-2.0, 2.0].iter().take(doors).map(|x| joint("door", "Hall", "Way", &door([*x, 0.0, 0.0], [0.0, -1.0, 0.0], UP), [3.0, 7.0])));
    in_hull(&l)
}

/// Where a hallway begins and ends, in the ship.
fn from_to(s: &State, name: &str) -> [Vec3; 2] {
    let r = room(s, name);
    let Space::Run(run) = &r.seen else { panic!("no hallway") };
    [run.start, run.legs.last().unwrap().to].map(|p| apply_point(&r.frame, &p).map(|x| (x * 1e6).round() / 1e6 + 0.0))
}

/// The end goes as far as the room, however many joints are in it.
#[test]
fn a_hallways_end_goes_once_with_all_its_joints() {
    for doors in 0..=2 {
        let s = mouth(doors);
        assert_eq!(gaps(&s), vec![None; doors + 1]);
        for by in [[6.0, 0.0, 0.0], [-11.0, 0.0, 0.0], [3.0, -5.0, 0.0]] {
            let (there, notes) = says(&s, &moves("Hall", by)).unwrap();
            let what = format!("{doors} doors, the hall by {by:?}: {notes:?}");
            assert_eq!(from_to(&there, "Way"), [by, [0.0, 30.0, 0.0]], "{what}");
            assert_eq!((gaps(&there), apart(&notes).len()), (vec![None; doors + 1], 0), "{what}");
            assert_eq!(moved_off(&s, &also(&there, &moves("Hall", by.map(|x| -x)))), None, "{what}, and back");
        }
        // The wall alone, outward.
        let (there, notes) = says(&s, r#"{"op":"resizeRoom","args":["$Hall","p1.2",4]}"#).unwrap();
        assert_eq!(from_to(&there, "Way"), [[0.0, 4.0, 0.0], [0.0, 30.0, 0.0]], "{doors} doors: {notes:?}");
        assert_eq!(gaps(&there), vec![None; doors + 1], "{notes:?}");
    }
    assert_eq!(sound(&also(&mouth(1), &moves("Hall", [6.0, 0.0, 0.0]))).unwrap(), Vec::<String>::new());
}

/// Two rooms at one end of a hallway: it goes with the one that is moved, and the other one is named.
#[test]
fn a_hallway_that_leaves_a_second_room_says_so() {
    let way = r#"{"op":"addCorridor","args":[{"run":{"start":[0,0,0],"legs":[{"id":"l1","to":[0,40,0]}],"closed":false,"width":16,"height":10},"name":"Way","walled":true}]}"#.to_owned();
    let into = |name: &str, x: f64| joint("door", name, "Way", &door([x, 0.0, 0.0], [0.0, -1.0, 0.0], UP), [3.0, 7.0]);
    let s = in_hull(&[made("box", "Port", [10.0, 20.0, 10.0], &at([-6.0, -10.0, 0.0])), made("box", "Star", [10.0, 20.0, 10.0], &at([6.0, -10.0, 0.0])), way, into("Port", -4.0), into("Star", 4.0)]);
    assert_eq!(gaps(&s), [None, None]);
    let (there, notes) = says(&s, &moves("Port", [-8.0, 0.0, 0.0])).unwrap();
    assert_eq!((gaps(&there), apart(&notes).len()), (vec![None, Some(GapReason::NoWall)], 1), "{notes:?}");
    assert!(apart(&notes)[0].contains("Star and Way"), "{notes:?}");
}

// ------------------------------------------------------------------ a floor raised beside a door

/// Two rooms 10 ft high, or as high as is said, their walls `gap` ft apart, and a joint 7 ft high between them: from the one whose floor goes, or to it.
fn pair(kind: &str, first: bool, gap: f64, high: f64) -> State {
    let y = 10.0 + gap / 2.0;
    let l = if first { joint(kind, "Hall", "Next", &door([0.0, y, 0.0], [0.0, -1.0, 0.0], UP), [3.0, 7.0]) } else { joint(kind, "Next", "Hall", &door([0.0, y, 0.0], [0.0, 1.0, 0.0], UP), [3.0, 7.0]) };
    in_hull(&[made("box", "Hall", [20.0, 20.0, 10.0], &at([0.0; 3])), made("box", "Next", [20.0, 20.0, high], &at([0.0, 20.0 + gap, 0.0])), l])
}

fn floor_up(by: f64) -> String {
    format!(r#"{{"op":"resizeRoom","args":["$Hall","floor",{:?}]}}"#, -by)
}

/// The same by a new shape, a box from this height to the ceiling at 10 ft.
fn floor_at(z: f64) -> String {
    let outline = r#"[{"at":[-10,-10]},{"at":[10,-10]},{"at":[10,10]},{"at":[-10,10]}]"#;
    format!(r#"{{"op":"reshapeRoom","args":["$Hall",{{"seen":{{"kind":"pieces","pieces":[{{"id":"p1","outline":{outline},"floor":{{"z":{z:?},"x":0,"y":0}},"ceiling":{{"z":10,"x":0,"y":0}}}}]}}}}]}}"#)
}

/// How high the foot of the only joint is, at both its ends.
fn foot(s: &State) -> f64 {
    let l = links(s)[0].clone();
    let z = ends(s, &l).iter().map(|m| m[11]).collect::<Vec<_>>();
    assert!((z[0] - z[1]).abs() < 1e-9, "its two ends are at one place: {z:?}");
    z[0]
}

#[test]
fn a_door_goes_up_with_the_floor() {
    for kind in ["door", "opening"] {
        for (first, gap) in [(true, 0.0), (false, 0.0), (true, 2.0), (false, 2.0)] {
            let s = pair(kind, first, gap, 10.0);
            for (by, step) in [(0.1, false), (0.5, false), (1.0, false), (2.9, true), (3.0, true)] {
                for edit in [floor_up(by), floor_at(by)] {
                    let (there, notes) = says(&s, &edit).unwrap();
                    let what = format!("a {kind}, first {first}, {gap} ft between, {edit}: {notes:?}");
                    assert_eq!((gaps(&there), apart(&notes).len()), (vec![None], 0), "{what}");
                    assert!((foot(&there) - by).abs() < 1e-9, "{what}: at {}", foot(&there));
                    assert_eq!(notes.iter().any(|n| n.contains("more than a step")), step, "{what}");
                }
            }
            // By as little as it goes; and no lower than the other floor.
            for (edit, at) in [(floor_up(0.05), 0.05), (floor_at(0.05), 0.05), (floor_up(-1.0), 0.0), (floor_at(-1.0), 0.0)] {
                assert_eq!((gaps(&also(&s, &edit)), foot(&also(&s, &edit))), (vec![None], at), "{edit}");
            }
            // Down again with the floor it stands on, and no lower than the other one.
            let up = also(&s, &floor_up(2.0));
            assert_eq!(foot(&also(&up, &floor_up(-0.5))), 1.5);
            let back = also(&up, &floor_up(-2.0));
            assert_eq!(moved_off(&s, &back), None, "a {kind}, first {first}, there and back");
            assert_eq!(foot(&also(&up, &floor_up(-3.0))), 0.0);
        }
        assert_eq!(sound(&also(&pair(kind, true, 1.0, 10.0), &floor_up(1.0))).unwrap(), Vec::<String>::new());
    }
}

/// Under a ceiling too low for it, in either room, it stays, comes apart and is named, as before.
#[test]
fn a_door_that_fits_under_no_ceiling_comes_apart() {
    for (high, by) in [(10.0, 3.5), (8.0, 2.0)] {
        for edit in [floor_up(by), floor_at(by)] {
            let (there, notes) = says(&pair("door", true, 0.0, high), &edit).unwrap();
            assert_eq!((gaps(&there), apart(&notes).len(), foot(&there)), (vec![Some(GapReason::TooShort)], 1, 0.0), "{edit}: {notes:?}");
        }
    }
}

/// A door in a hallway's side when the hallway's floor goes up, and one to the outside.
#[test]
fn doors_beside_other_floors_go_up_too() {
    let way = |z: f64| format!(r#"{{"start":[0,0,{z:?}],"legs":[{{"id":"l1","to":[40,0,{z:?}]}}],"closed":false,"width":8,"height":{:?}}}"#, 10.0 - z);
    let side = joint("door", "Side", "Way", &door([20.0, 4.0, 0.0], [0.0, 1.0, 0.0], UP), [3.0, 7.0]);
    let s = in_hull(&[format!(r#"{{"op":"addCorridor","args":[{{"run":{},"name":"Way","walled":true}}]}}"#, way(0.0)), made("box", "Side", [20.0, 20.0, 10.0], &at([20.0, 14.0, 0.0])), side]);
    let (there, notes) = says(&s, &format!(r#"{{"op":"editCorridor","args":["$Way",{}]}}"#, way(1.0))).unwrap();
    assert_eq!((gaps(&there), foot(&there)), (vec![None], 1.0), "{notes:?}");

    let out = in_hull(&[made("box", "Hall", [20.0, 20.0, 10.0], &at([0.0, 68.0, 0.0])), joint("opening", "Hall", "outside", &door([0.0, 78.0, 0.0], [0.0, -1.0, 0.0], UP), [3.0, 7.0])]);
    let (there, notes) = says(&out, &floor_up(1.0)).unwrap();
    assert_eq!((gaps(&there), foot(&there)), (vec![None], 1.0), "{notes:?}");
    assert_eq!(sound(&there).unwrap(), Vec::<String>::new());
}

// ------------------------------------------------------------------ linked copies

/// Two linked cabins along a hall, each with its door to it, 25 ft apart.
fn cabins() -> DesignDocument {
    cabins_with("door")
}

fn cabins_with(kind: &str) -> DesignDocument {
    let s = in_hull(&[
        made("box", "Hall", [11.0, 46.0, 12.0], &at([27.0, 20.0, 0.0])),
        made("box", "Cabin", [18.0, 17.0, 12.0], &at([41.5, 20.0, 0.0])),
        joint(kind, "Hall", "Cabin", &door([32.5, 16.0, 0.0], [-1.0, 0.0, 0.0], UP), [4.0, 7.0]),
        format!(r#"{{"op":"duplicateRooms","args":[["$Cabin"],{:?},{{"linked":true}}]}}"#, at([0.0, 25.0, 0.0])),
    ]);
    DesignDocument::new(s.design().clone(), Some(s.companion().clone())).unwrap()
}

/// A step as somebody makes it, with what follows it, and what it says.
fn step(d: &mut DesignDocument, edit: &str) -> Vec<String> {
    let e = edit_on(d.state(), edit);
    d.apply(&Command::one(e), Who(0), &mut Cx::default()).unwrap_or_else(|why| panic!("{edit}: {}", why.message)).event.notes.clone()
}

/// Where the doors are along the hall.
fn doors(s: &State) -> Vec<f64> {
    links(s).iter().map(|l| ends(s, l)[0][7]).collect()
}

/// A room that slides along its wall leaves its door where it is, and its copy's door goes the same way in the copy's wall: not to where the hall has no wall for it.
#[test]
fn a_copys_door_stays_joined_when_the_room_slides() {
    let mut d = cabins();
    assert_eq!((gaps(d.state()), doors(d.state())), (vec![None, None], vec![16.0, 41.0]));
    // A foot on, which the copy's wall and the hall's both have.
    let notes = step(&mut d, &moves("Cabin", [0.0, 1.0, 0.0]));
    assert_eq!((gaps(d.state()), doors(d.state()), notes), (vec![None, None], vec![16.0, 40.0], vec![]));
    d.undo().unwrap();
    let notes = step(&mut d, &moves("Cabin", [0.0, -8.0, 0.0]));
    assert_eq!((gaps(d.state()), doors(d.state())), (vec![None, None], vec![16.0, 41.0]), "{notes:?}");
    assert_eq!(notes, ["Cabin 2 didn't get the same connection as its linked copy: a room has no wall under the opening."]);
    assert_eq!(sound(d.state()).unwrap(), Vec::<String>::new());
}

// ------------------------------------------------------------------ a floor up and down again, beside every kind of joint

/// Joints beside a floor that goes, and how it goes.
struct Beside {
    what: String,
    ship: DesignDocument,
    /// How high their feet are over it.
    sill: f64,
    /// Whether they lead to the outside: then no other floor holds them when theirs goes down.
    out: bool,
    /// The edit that takes the floor from one height so far up.
    go: Box<dyn Fn(&State, f64, f64) -> String>,
}

fn doc(s: &State) -> DesignDocument {
    DesignDocument::new(s.design().clone(), Some(s.companion().clone())).unwrap()
}

/// A joint like `joint`, its foot so high over its place.
fn sill(kind: &str, from: &str, to: &str, place: &Mat4, size: [f64; 2], up: f64) -> String {
    let mut at = *place;
    at[11] += up;
    joint(kind, from, to, &at, size)
}

fn size_of(kind: &str) -> [f64; 2] {
    if kind == "window" { [4.0, 3.0] } else { [4.0, 7.0] }
}

fn resize(name: &'static str) -> Box<dyn Fn(&State, f64, f64) -> String> {
    Box::new(move |_, _, by| format!(r#"{{"op":"resizeRoom","args":["${name}","floor",{:?}]}}"#, -by))
}

/// The floor of a room shaped by its points, 20 by 20 ft about the ship's middle.
fn points_up(name: &'static str) -> Box<dyn Fn(&State, f64, f64) -> String> {
    Box::new(move |s, z, by| {
        let id = room(s, name).parts.iter().find(|p| p.job == OwnedJob::Surfaces).unwrap().part.unwrap();
        let p = [[-10.0, -10.0, z], [10.0, -10.0, z], [10.0, 10.0, z], [-10.0, 10.0, z]];
        format!(r#"{{"op":"moveElements","args":[{},{{"points":{p:?}}},{:?}]}}"#, id.0, at([0.0, 0.0, by]))
    })
}

fn every_kind() -> Vec<Beside> {
    let mut all: Vec<Beside> = vec![];
    let mut add = |what: String, s: &State, sill: f64, go: Box<dyn Fn(&State, f64, f64) -> String>| all.push(Beside { out: what.contains("outside"), what, ship: doc(s), sill, go });
    let sills = |kind: &str| if kind == "window" { vec![2.5] } else { vec![0.0, 1.0] };
    for kind in ["door", "opening", "window"] {
        for up in sills(kind) {
            for gap in [0.0, 2.0, 4.5] {
                let l = sill(kind, "Hall", "Next", &door([0.0, 10.0 + gap / 2.0, 0.0], [0.0, -1.0, 0.0], UP), size_of(kind), up);
                let s = in_hull(&[made("box", "Hall", [20.0, 20.0, 12.0], &at([0.0; 3])), made("box", "Next", [20.0, 20.0, 12.0], &at([0.0, 20.0 + gap, 0.0])), l]);
                add(format!("{kind} {up} ft over the floor, walls {gap} ft apart"), &s, up, resize("Hall"));
                add(format!("{kind} {up} ft over the floor, walls {gap} ft apart, the far floor"), &s, up, resize("Next"));
            }
            let l = sill(kind, "Hall", "outside", &door([0.0, 78.0, 0.0], [0.0, -1.0, 0.0], UP), size_of(kind), up);
            add(format!("{kind} to the outside, {up} ft over the floor"), &in_hull(&[made("box", "Hall", [20.0, 20.0, 12.0], &at([0.0, 68.0, 0.0])), l]), up, resize("Hall"));
        }
        // In a hallway's side.
        let way = |z: f64| format!(r#"{{"start":[0,0,{z:?}],"legs":[{{"id":"l1","to":[40,0,{z:?}]}}],"closed":false,"width":8,"height":{:?}}}"#, 12.0 - z);
        let up = sills(kind)[0];
        let l = sill(kind, "Side", "Way", &door([20.0, 4.0, 0.0], [0.0, 1.0, 0.0], UP), size_of(kind), up);
        let s = in_hull(&[format!(r#"{{"op":"addCorridor","args":[{{"run":{},"name":"Way","walled":true}}]}}"#, way(0.0)), made("box", "Side", [20.0, 20.0, 12.0], &at([20.0, 14.0, 0.0])), l]);
        add(format!("{kind} in a hallway's side"), &s, up, Box::new(move |_, z, by| format!(r#"{{"op":"editCorridor","args":["$Way",{}]}}"#, way(if (z + by).abs() < 1e-9 { 0.0 } else { z + by }))));
        // A room shaped by its points, its wall upright or leaning out so far over 12 ft.
        for lean in [0.0, 4.0, 10.0] {
            let s = in_hull(&[made("box", "Hall", [20.0, 20.0, 12.0], &at([0.0; 3])), made("box", "Next", [20.0, 20.0, 12.0], &at([0.0, 24.0, 0.0])), r#"{"op":"roomToBody","args":["$Hall"]}"#.to_owned()]);
            let id = room(&s, "Hall").parts.iter().find(|p| p.job == OwnedJob::Surfaces).unwrap().part.unwrap().0;
            let s = if lean > 0.0 { also(&s, &format!(r#"{{"op":"moveElements","args":[{id},{{"points":[[-10,10,12],[10,10,12]]}},{:?}]}}"#, at([0.0, lean, 0.0]))) } else { s };
            let l = sill(kind, "Hall", "Next", &door([0.0, 10.0 + lean * (3.5 + up) / 12.0, 0.0], [0.0, -1.0, 0.0], UP), size_of(kind), up);
            add(format!("{kind} in a room by points, its wall leaning {lean} ft"), &also(&s, &l), up, points_up("Hall"));
        }
        // Linked copies, each beside the hall.
        let l = sill(kind, "Hall", "Cabin", &door([32.5, 16.0, 0.0], [-1.0, 0.0, 0.0], UP), size_of(kind), up);
        let copy = |names: &str, by: Vec3| format!(r#"{{"op":"duplicateRooms","args":[[{names}],{:?},{{"linked":true}}]}}"#, at(by));
        let s = in_hull(&[made("box", "Hall", [11.0, 46.0, 12.0], &at([27.0, 20.0, 0.0])), made("box", "Cabin", [18.0, 17.0, 12.0], &at([41.5, 20.0, 0.0])), l, copy(r#""$Cabin""#, [0.0, 25.0, 0.0])]);
        for name in ["Cabin", "Cabin 2", "Hall"] {
            add(format!("{kind}s of linked copies, the floor of {name}"), &s, up, resize(name));
        }
        // And inside a pair of rooms that has a copy.
        let l = sill(kind, "Hall", "Next", &door([0.0, 10.0, 0.0], [0.0, -1.0, 0.0], UP), size_of(kind), up);
        let s = in_hull(&[made("box", "Hall", [16.0, 20.0, 12.0], &at([0.0; 3])), made("box", "Next", [16.0, 20.0, 12.0], &at([0.0, 20.0, 0.0])), l, copy(r#""$Hall","$Next""#, [30.0, 0.0, 0.0])]);
        add(format!("{kind}s inside linked copies"), &s, up, resize("Hall 2"));
        // Both sides of the ship.
        let twin = format!(r#"{{"op":"makeRoom","args":[{{"starter":"box","size":[16,20,12],"frame":{:?}}},{{"name":"Cabin","twin":true}}]}}"#, at([20.0, 0.0, 0.0]));
        let mut s = doc(&in_hull(&[made("box", "Hall", [24.0, 20.0, 12.0], &at([0.0; 3])), twin]));
        step(&mut s, &sill(kind, "Cabin, starboard", "Hall", &door([12.0, 0.0, 0.0], [1.0, 0.0, 0.0], UP), size_of(kind), up));
        for name in ["Cabin, starboard", "Hall"] {
            add(format!("{kind}s on both sides, the floor of {name}"), s.state(), up, resize(name));
        }
    }
    all
}

/// Whether somebody walks through a joint both ways, its doors open: 4 ft before it to 5 ft behind it, and out of the ship as far as the wall goes.
fn walked(s: &State, l: &RoomLink) -> bool {
    let place = ends(s, l)[0];
    let open = DesignState { doors: DoorsAre::Open, ..*flight_state() };
    let out = l.ends.iter().any(|x| matches!(x, LinkEnd::Outside { .. }));
    // Beside the middle: a line right along the seam of a doorway's floor falls through it.
    let there = |z: f64| apply_point(&place, &[0.3, MIDDLE_OVER_FEET_FT, z]);
    let (a, b) = (there(4.0), there(if out { -1.0 } else { -5.0 }));
    let goes = |a: &Vec3, b: &Vec3| walk_toward(s.design(), a, b, &open).unwrap() == WalkEnd::Arrives;
    goes(&a, &b) && goes(&b, &a)
}

/// Whether the walls on both sides of a joint have their hole where it is: corners at all four of its own.
fn holes(s: &State, l: &RoomLink) -> bool {
    let to = invert_affine(&ends(s, l)[0]).unwrap();
    let e = rooms(s);
    l.ends.iter().all(|x| {
        let LinkEnd::Room { room, .. } = x else { return true };
        let wall = e.rooms.get(room).unwrap().parts.iter().find(|p| p.job == OwnedJob::Surfaces).unwrap().part.unwrap();
        let at: Vec<Vec3> = s.design().parts.held(wall).unwrap().meshes().flat_map(|m| m.shape.pos.view().iter().map(|p| apply_point(&to, p)).collect::<Vec<_>>()).collect();
        l.outline.iter().all(|c| at.iter().any(|p| (0..2).all(|k| (p[k] - c.at[k]).abs() < 0.01)))
    })
}

/// What is wrong with the joints when their floor is `up` over where it was: `said` is all that was told since.
fn amiss(c: &Beside, s: &State, up: f64, said: &[String]) -> Option<String> {
    let first = links(c.ship.state());
    for (i, l) in links(s).iter().enumerate() {
        if let Some(g) = l.gap {
            if apart(said).is_empty() {
                return Some(format!("joint {i} is apart ({:?}), and nothing said so", g.why));
            }
            continue;
        }
        if !holes(s, l) {
            return Some(format!("joint {i} is joined, and the hole in a wall is elsewhere"));
        }
        let window = l.kind == RoomLinkKind::Window;
        let floor = if c.out { up } else { up.max(0.0) };
        let should = if window { c.sill.max(floor) } else { c.sill + floor };
        let is = ends(s, l)[0][11];
        if (is - should).abs() > 1e-6 {
            return Some(format!("joint {i} is joined with its foot at {is:.3}, not {should:.3}"));
        }
        if !window && !walked(s, l) && !said.iter().any(|n| n.contains("more than a step")) {
            return Some(format!("joint {i} is joined, and nobody walks through"));
        }
    }
    (links(s).len() != first.len()).then(|| format!("{} joints, not {}", links(s).len(), first.len()))
}

/// What of a ship isn't as it was: its rooms and joints to the last bit, and its parts by their shape, each point within 1e-9 ft. A part made again may have another number, and a wall that was closed
/// and cut again other triangles.
fn another(a: &State, b: &State) -> Option<String> {
    let (e, f) = (rooms(a), rooms(b));
    for (k, l) in e.links.iter() {
        let Some(m) = f.links.get(k) else { return Some(format!("{k} is gone")) };
        if (l.kind, &l.ends, &l.outline, l.gap.is_some()) != (m.kind, &m.ends, &m.outline, m.gap.is_some()) {
            return Some(format!("{k} was {:?} {:?} and is {:?} {:?}", l.ends, l.gap, m.ends, m.gap));
        }
        let keys = |l: &RoomLink| l.extra.iter().flat_map(|x| x.iter()).map(|(k, _)| k.as_str().unwrap_or_default().to_owned()).collect::<BTreeSet<_>>();
        if keys(l) != keys(m) {
            return Some(format!("{k} keeps {:?}, and kept {:?}", keys(m), keys(l)));
        }
    }
    for (k, r) in e.rooms.iter() {
        if f.rooms.get(k).is_none_or(|q| q.frame != r.frame || q.seen != r.seen) {
            return Some(format!("{} has another shape", r.name));
        }
    }
    let points = |p: &Part| p.meshes().flat_map(|m| m.shape.pos.view().iter().copied().collect::<Vec<_>>()).collect::<Vec<Vec3>>();
    let one = |p: &Part, q: &Part| {
        let (x, y) = (points(p), points(q));
        p.ty == q.ty && (x.len() == y.len() && x.iter().zip(&y).all(|(u, v)| (0..3).all(|k| (u[k] - v[k]).abs() < 1e-9)) || !x.is_empty() && !y.is_empty() && same_shape(p, q))
    };
    let mut left: Vec<_> = b.design().parts.iter().collect();
    for p in a.design().parts.iter() {
        let Some(at) = left.iter().position(|q| one(p, q)) else { return Some(format!("part {} of type {} is another", p.id, p.ty)) };
        left.remove(at);
    }
    (!left.is_empty()).then(|| format!("{} parts more", left.len()))
}

/// The floor goes up by any amount, at once and in steps, and down again. On the way everybody walks through what counts as joined, a joint keeps its height over the floor, a window its place as long as
/// the floor leaves it, and what can't is apart and named. At the end the ship is what it was.
#[test]
fn joints_go_up_and_back_with_a_floor() {
    let mut wrong: Vec<String> = vec![];
    for c in every_kind() {
        if let Some(why) = amiss(&c, c.ship.state(), 0.0, &[]) {
            wrong.push(format!("{}, as made: {why}", c.what));
        }
        for steps in [&[0.1, -0.1][..], &[1.0, -1.0], &[3.0, -3.0], &[1.0, 2.0, -3.0], &[3.0, 3.0, -2.0, -4.0], &[6.0, -2.0, -4.0], &[-2.0, 2.0]] {
            // A wall that leans turns when the foot of it goes down, and what is in it with it.
            if steps[0] < 0.0 && c.what.contains("leaning") && !c.what.contains("leaning 0 ft") {
                continue;
            }
            let mut d = doc(c.ship.state());
            let (mut up, mut said) = (0.0, vec![]);
            for by in steps {
                let edit = (c.go)(d.state(), up, *by);
                said.extend(step(&mut d, &edit));
                up += by;
                if let Some(why) = amiss(&c, d.state(), up, &said) {
                    wrong.push(format!("{}, {steps:?} at {up}: {why}", c.what));
                }
            }
            if let Some(why) = another(c.ship.state(), d.state()) {
                wrong.push(format!("{}, after {steps:?}: {why}", c.what));
            }
        }
    }
    assert!(wrong.is_empty(), "{} faults:\n{}", wrong.len(), wrong.join("\n"));
}

/// A copy beside a room with a lower ceiling: its door can't go up as far as the first one's. It comes apart where it is, is named, and is joined again with the floor.
#[test]
fn a_copys_door_that_cant_go_up_is_named() {
    for kind in ["door", "opening"] {
        let s = in_hull(&[
            made("box", "Hall", [11.0, 20.0, 12.0], &at([27.0, 20.0, 0.0])),
            made("box", "Low", [11.0, 20.0, 8.0], &at([27.0, 45.0, 0.0])),
            made("box", "Cabin", [18.0, 17.0, 12.0], &at([41.5, 20.0, 0.0])),
            joint(kind, "Hall", "Cabin", &door([32.5, 20.0, 0.0], [-1.0, 0.0, 0.0], UP), [4.0, 7.0]),
            format!(r#"{{"op":"duplicateRooms","args":[["$Cabin"],{:?},{{"linked":true}}]}}"#, at([0.0, 25.0, 0.0])),
        ]);
        assert_eq!(gaps(&s), [None, None]);
        let feet = |s: &State| links(s).iter().map(|l| ends(s, l)[0][11]).collect::<Vec<_>>();
        for name in ["Cabin", "Cabin 2"] {
            let mut d = doc(&s);
            let floor = |by: f64| format!(r#"{{"op":"resizeRoom","args":["${name}","floor",{:?}]}}"#, -by);
            let notes = step(&mut d, &floor(2.0));
            assert_eq!((gaps(d.state()), feet(d.state())), (vec![None, Some(GapReason::TooShort)], vec![2.0, 0.0]), "a {kind}, {name}: {notes:?}");
            assert_eq!(apart(&notes), ["The connection between Low and Cabin 2 came apart: the wall ends inside the opening."], "a {kind}, {name}");
            // As far as it can go it goes.
            step(&mut d, &floor(-1.0));
            assert_eq!((gaps(d.state()), feet(d.state())), (vec![None, None], vec![1.0, 1.0]), "a {kind}, {name}");
            step(&mut d, &floor(-1.0));
            assert_eq!(another(&s, d.state()), None, "a {kind}, {name}");
        }
    }
}

/// A copy's joint that couldn't follow once is still the first one's: it gets what it can, each time it can't the answer says so, and it goes with the first one where it can again.
#[test]
fn a_copys_joint_that_stayed_behind_still_follows() {
    let wide = |s: &State| links(s).iter().map(|l| l.outline.iter().map(|c| c.at[0]).fold(f64::NEG_INFINITY, f64::max) * 2.0).collect::<Vec<_>>();
    // Each leaf in its opening.
    let hung = |s: &State| {
        links(s).iter().zip(doors(s)).filter_map(|(l, y)| Some((l.part?, y))).all(|(id, y)| {
            let [lo, hi] = s.design().parts.held(id).unwrap().meshes().next().unwrap().shape.pos.view().iter().map(|p| p[1]).fold([f64::INFINITY, f64::NEG_INFINITY], |[a, b], y| [a.min(y), b.max(y)]);
            ((lo + hi) / 2.0 - y).abs() < 0.1
        })
    };
    let behind = "Cabin 2 didn't get the same connection as its linked copy: a room has no wall under the opening.";
    for kind in ["door", "opening", "window"] {
        let mut d = cabins_with(kind);
        assert_eq!(step(&mut d, &moves("Cabin", [0.0, -8.0, 0.0])), [behind], "a {kind}");
        let first = |y: f64| format!(r##"{{"op":"setRoomLink","args":["#0",{{"at":{:?}}}]}}"##, door([32.5, y, 0.0], [-1.0, 0.0, 0.0], UP));
        let notes = step(&mut d, &first(15.0));
        assert_eq!((gaps(d.state()), doors(d.state()), hung(d.state()), &notes[..]), (vec![None, None], vec![15.0, 41.0], true, &[behind.to_owned()][..]), "a {kind}");
        let notes = step(&mut d, r##"{"op":"setRoomLink","args":["#0",{"outline":[{"at":[-1.5,0]},{"at":[1.5,0]},{"at":[1.5,7]},{"at":[-1.5,7]}]}]}"##);
        assert_eq!((gaps(d.state()), doors(d.state()), wide(d.state()), notes.iter().filter(|n| *n == behind).count()), (vec![None, None], vec![15.0, 41.0], vec![3.0, 3.0], 1), "a {kind}: {notes:?}");
        // Up with its floor, and down, where it stands.
        let up = |by: f64| format!(r#"{{"op":"resizeRoom","args":["$Cabin","floor",{by:?}]}}"#);
        let was = d.state().clone();
        step(&mut d, &up(-1.0));
        assert_eq!((gaps(d.state()), doors(d.state())), (vec![None, None], vec![15.0, 41.0]), "a {kind}");
        step(&mut d, &up(1.0));
        assert_eq!(another(&was, d.state()), None, "a {kind}");
        step(&mut d, r##"{"op":"removeRoomLink","args":["#0"]}"##);
        assert!(links(d.state()).is_empty(), "a {kind} deleted in one is gone in the other");
        d.undo().unwrap();
        // Where the hall has a wall for it again, it is where the first one is.
        let notes = step(&mut d, &moves("Cabin", [0.0, 8.0, 0.0]));
        assert_eq!((gaps(d.state()), doors(d.state()), hung(d.state()), notes), (vec![None, None], vec![15.0, 40.0], true, vec![]), "a {kind}");
        assert_eq!(sound(d.state()).unwrap(), Vec::<String>::new(), "a {kind}");
    }
}

/// The leaf is all that is left of a door that is apart: moved by hand, it goes once.
#[test]
fn a_door_that_is_apart_goes_as_far_as_it_is_moved() {
    let s = also(&pair("door", true, 0.0, 7.5), &floor_up(2.0));
    assert_eq!(gaps(&s), [Some(GapReason::TooShort)]);
    let there = also(&s, &format!(r##"{{"op":"setRoomLink","args":["#0",{{"at":{:?}}}]}}"##, door([2.0, 10.0, 0.0], [0.0, -1.0, 0.0], UP)));
    assert_eq!(ends(&there, &links(&there)[0]).iter().map(|m| m[3]).collect::<Vec<_>>(), [2.0, 2.0]);
}

/// A part of a floor that is pulled up by hand takes a door along as a whole one does: one that somebody set a foot over it stays a foot over it, and a window comes back to its own place.
#[test]
fn a_part_of_a_floor_takes_joints_along() {
    let outline = |y: [f64; 2]| format!(r#"[{{"at":[-10,{:?}]}},{{"at":[10,{:?}]}},{{"at":[10,{:?}]}},{{"at":[-10,{:?}]}}]"#, y[0], y[0], y[1], y[1]);
    let piece = |id: &str, y: [f64; 2]| format!(r#"{{"id":"{id}","outline":{},"floor":{{"z":0,"x":0,"y":0}},"ceiling":{{"z":12,"x":0,"y":0}}}}"#, outline(y));
    for (kind, up, at_two) in [("door", 0.0, 2.0), ("door", 1.0, 3.0), ("opening", 1.0, 3.0), ("window", 1.0, 2.0), ("window", 2.5, 2.5)] {
        let hall = format!(r#"{{"op":"makeRoom","args":[{{"seen":{{"kind":"pieces","pieces":[{},{}]}}}},{{"name":"Hall"}}]}}"#, piece("p1", [-10.0, 0.0]), piece("p2", [0.0, 10.0]));
        let l = sill(kind, "Hall", "Next", &door([0.0, 10.0, 0.0], [0.0, -1.0, 0.0], UP), size_of(kind), up);
        let s = in_hull(&[hall, made("box", "Next", [20.0, 20.0, 12.0], &at([0.0, 20.0, 0.0])), l]);
        let pull = |s: &State, by: f64| {
            let ask = GrabAsk { whole: Some(true), ..ask([0.0, 5.0, room_floor(s)], UP) };
            let g = room_grab(s.design(), s.companion(), &ask).unwrap().unwrap();
            pulled(s, &g, &PullTo { by: Some([0.0, 0.0, by]), what: Some(As::Height), ..PullTo::default() })
        };
        let high = pull(&s, 2.0);
        assert_eq!((room_floor(&high), gaps(&high)), (2.0, vec![None]), "a {kind} at {up}");
        assert!((foot(&high) - at_two).abs() < 1e-9, "a {kind} at {up} is at {}", foot(&high));
        let back = pull(&high, -2.0);
        assert!((foot(&back) - up).abs() < 1e-9 && gaps(&back) == [None], "a {kind} at {up} is back at {}", foot(&back));
    }
}

/// How a hall 19 ft long gets another floor beside its wall at y 9.
#[derive(Clone, Copy, PartialEq, Debug)]
enum By {
    Panel,
    NewShape,
    /// The half of its floor at that wall is pulled.
    Hand,
}

/// The hall, all of its floor or the half at y 9 at this height.
fn hall_at(by: By, z: f64) -> String {
    let piece = |id: &str, y: [f64; 2], z: f64| format!(r#"{{"id":"{id}","outline":[{{"at":[-10,{0:?}]}},{{"at":[10,{0:?}]}},{{"at":[10,{1:?}]}},{{"at":[-10,{1:?}]}}],"floor":{{"z":{z:?},"x":0,"y":0}},"ceiling":{{"z":20,"x":0,"y":0}}}}"#, y[0], y[1]);
    let all = if by == By::Hand { vec![piece("p1", [-10.0, 0.0], 0.0), piece("p2", [0.0, 9.0], z)] } else { vec![piece("p1", [-10.0, 9.0], z)] };
    format!(r#"{{"kind":"pieces","pieces":[{}]}}"#, all.join(","))
}

/// The hall in a hull, and beyond its wall a room from y 10 on, 14 ft high or more over a floor at `z`, of a kind whose floor isn't one of drawn pieces.
fn beside_other(other: &str, z: f64, by: By) -> State {
    let hall = format!(r#"{{"op":"makeRoom","args":[{{"seen":{}}},{{"name":"Hall"}}]}}"#, hall_at(by, 0.0));
    if other.contains("hull") {
        let hull = format!(r#"{{"op":"addPartOfType","args":["Hull",{{"faces":{{"shapes":[{{"shape":"box","args":[[-12,10,{z:?}],[12,40,20]]}}]}}}}]}}"#);
        let down = if other.contains("weightless") { "" } else { r#","gravity":[{"mode":"on","down":{"kind":"flat","dir":[0,0,-1]},"middle":"nobody","pieces":null}]"# };
        return ship([-60.0, -60.0, -40.0], [60.0, 9.5, 60.0], &[hull, format!(r#"{{"op":"makeRoom","args":[{{"inside":2}},{{"name":"Next"{down}}}]}}"#), hall]);
    }
    if other.contains("hallway") {
        let way = format!(r#"{{"op":"addCorridor","args":[{{"run":{{"start":[-20,14,{z:?}],"legs":[{{"id":"l1","to":[20,14,{z:?}]}}],"closed":false,"width":8,"height":14}},"name":"Next","walled":true}}]}}"#);
        return in_hull(&[hall, way]);
    }
    if other.contains("points") {
        return in_hull(&[hall, made("box", "Next", [20.0, 20.0, 14.0], &at([0.0, 20.0, z])), r#"{"op":"roomToBody","args":["$Next"]}"#.to_owned()]);
    }
    // A box that shows its walls inward, somebody's own part.
    let points: Vec<String> = [z, z + 14.0].iter().flat_map(|z| [[-10, 10], [10, 10], [10, 30], [-10, 30]].map(|p| format!("[{},{},{z:?}]", p[0], p[1]))).collect();
    let shell = format!(r#"{{"op":"addPartOfType","args":["Room",{{"faces":{{"shapes":[{{"shape":"mesh","args":[[{}],[[0,1,2,3],[7,6,5,4],[4,5,1,0],[5,6,2,1],[6,7,3,2],[7,4,0,3]]]}}]}}}}]}}"#, points.join(","));
    let s = in_hull(&[hall, shell]);
    let id = s.design().parts.iter().map(|p| p.id.0).max().unwrap();
    let walked = if other.contains("fitted") {
        format!(r#"{{"kind":"fit","of":[{id}],"options":{{"headroomFt":6.2336,"maxSlopeDeg":45,"insetFt":0.6562,"floorFt":0.2461,"sideFt":0.6562,"maxFaces":64}},"pieces":[]}}"#)
    } else {
        format!(r#"{{"kind":"pieces","pieces":[{{"id":"p1","outline":[{{"at":[-10,10]}},{{"at":[10,10]}},{{"at":[10,30]}},{{"at":[-10,30]}}],"floor":{{"z":{z:?},"x":0,"y":0}},"ceiling":{{"z":{:?},"x":0,"y":0}}}}]}}"#, z + 14.0)
    };
    also(&s, &format!(r#"{{"op":"makeRoom","args":[{{"seen":{{"kind":"parts","ids":[{id}]}},"walked":{walked}}},{{"name":"Next"}}]}}"#))
}

/// Beside a room of a model or of a hull's inside, whose floor its record doesn't have: the joint stands on the higher of the two floors all the same, or as high over it as somebody set it, and a window
/// at its own place, until the hall's floor comes over that. By the panel, by a new shape and by hand; and back again.
#[test]
fn joints_go_by_the_floor_of_a_model_and_of_a_hull_too() {
    let mut wrong: Vec<String> = vec![];
    for other in ["model", "model, its space fitted", "hull", "weightless hull", "hallway's side", "room by points"] {
        for (z, steps) in [(3.0, &[3.0, -3.0, -2.0, 2.0, 4.0, -4.0][..]), (0.0, &[3.0, -3.0, -2.0, 2.0]), (-3.0, &[-3.0, 3.0, -2.0, -2.0, 4.0, 3.0, -3.0])] {
            // Nobody stands on the lowest place of a space without weight, 2.35 ft over the hull.
            if other.contains("weightless") && z < 0.0 {
                continue;
            }
            let floats = other.contains("weightless");
            for by in [By::Panel, By::NewShape, By::Hand] {
                let bare = beside_other(other, z, by);
                for (kind, up, first) in [("door", 0.0, true), ("door", 0.0, false), ("door", 1.0, true), ("opening", 0.0, true), ("window", 2.5, true)] {
                    // One that somebody set over the floor of a hall stays where people float up to it.
                    if floats && up == 1.0 {
                        continue;
                    }
                    let own = f64::max(z, 0.0) + up;
                    let l = if first { sill(kind, "Hall", "Next", &door([0.0, 9.5, f64::max(z, 0.0)], [0.0, -1.0, 0.0], UP), size_of(kind), up) } else { sill(kind, "Next", "Hall", &door([0.0, 9.5, f64::max(z, 0.0)], [0.0, 1.0, 0.0], UP), size_of(kind), up) };
                    let start = also(&bare, &l);
                    let what = format!("{kind} {up} ft over the floor, first {first}, to a {other} at {z}, {by:?}");
                    if gaps(&start) != [None] || (foot(&start) - own).abs() > 1e-9 {
                        wrong.push(format!("{what}: as made {:?} at {}", gaps(&start), foot(&start)));
                        continue;
                    }
                    let mut d = doc(&start);
                    let mut floor = 0.0;
                    for step_by in steps {
                        floor += step_by;
                        let notes = match by {
                            By::Panel => step(&mut d, &floor_up(*step_by)),
                            By::NewShape => step(&mut d, &format!(r#"{{"op":"reshapeRoom","args":["$Hall",{{"seen":{}}}]}}"#, hall_at(by, floor))),
                            By::Hand => {
                                let ask = GrabAsk { whole: Some(true), ..ask([0.0, 5.0, room_floor(d.state())], UP) };
                                let grab = room_grab(d.state().design(), d.state().companion(), &ask).unwrap().unwrap();
                                let to = PullTo { by: Some([0.0, 0.0, *step_by]), what: Some(As::Height), ..PullTo::default() };
                                let pull = Edit::internal(Arc::new(PullRoom { grab, to }));
                                d.apply(&Command::one(pull), Who(0), &mut Cx::default()).unwrap_or_else(|why| panic!("{what}: {}", why.message)).event.notes.clone()
                            }
                        };
                        let s = d.state();
                        let should = if kind == "window" { own.max(floor) } else { f64::max(floor, z) + up };
                        if gaps(s) != [None] || (foot(s) - should).abs() > 1e-6 {
                            wrong.push(format!("{what}: the floor at {floor}, it is {:?} at {:.3}, not at {should}: {notes:?}", gaps(s), foot(s)));
                        } else if up == 0.0 && floor == z && !walked(s, &links(s)[0]) {
                            wrong.push(format!("{what}: both floors at {z}, and nobody walks through: {notes:?}"));
                        }
                        if floor == 0.0 {
                            wrong.extend(another(&start, s).map(|why| format!("{what}, back: {why}")));
                        }
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{} faults:\n{}", wrong.len(), wrong.join("\n"));
}

/// How high the hall's second floor is.
fn room_floor(s: &State) -> f64 {
    let Space::Pieces(l) = &room(s, "Hall").seen else { panic!("not drawn") };
    l.iter().find(|p| p.id == *"p2").unwrap().floor.z
}

// ------------------------------------------------------------------ gravity round a line in a hull with a step on its outside

/// A hull 60 ft wide and 30 high with an arm beside it that goes up again 10 ft off, so that there is a floor under a roof outside it; and all of its inside as a room.
fn armed(more: &[String]) -> State {
    let o = [[-30, -15], [44, -15], [44, 15], [40, 15], [40, -11], [30, -11], [30, 15], [-30, 15]];
    let points: Vec<String> = [-40, 40].iter().flat_map(|y| o.iter().map(move |p| format!("[{},{y},{}]", p[0], p[1]))).collect();
    let caps = [[0, 5, 6, 7], [0, 1, 4, 5], [1, 2, 3, 4]];
    let mut faces: Vec<Vec<usize>> = caps.iter().flat_map(|c| [c.to_vec(), c.iter().rev().map(|i| i + 8).collect()]).collect();
    faces.extend((0..8).map(|i| vec![i, 8 + i, 8 + (i + 1) % 8, (i + 1) % 8]));
    let hull = format!(r#"[{{"op":"addPartOfType","args":["Hull",{{"faces":{{"shapes":[{{"shape":"mesh","args":[[{}],{faces:?}]}}]}}}}]}}]"#, points.join(","));
    let inside = r#"{"op":"makeRoom","args":[{"inside":1},{"name":"Big","gravity":[{"mode":"on","down":{"kind":"flat","dir":[0,0,-1]},"middle":"nobody","pieces":null}]}]}"#.to_owned();
    std::iter::once(&inside).chain(more).fold(after(&empty_ship().unwrap(), edits_of(&hull)).unwrap(), |s, e| also(&s, e))
}

#[test]
fn gravity_round_a_line_keeps_the_space_in_any_hull() {
    let deck = r#"{"op":"makeRoom","args":[{"starter":"box","size":[8,8,7],"frame":[1,0,0,10,0,1,0,0,0,0,1,-5,0,0,0,1]},{"name":"Deck","platform":{"in":"$Big"}}]}"#.to_owned();
    for more in [vec![], vec![deck]] {
        let s = armed(&more);
        // Round the ship's middle line, in the room's frame.
        let line = apply_point(&invert_affine(&room(&s, "Big").frame).unwrap(), &[0.0; 3]);
        let round = format!(r#"{{"op":"setRoom","args":["$Big",{{"gravity":[{{"mode":"on","down":{{"kind":"line","at":{line:?},"along":[0,1,0],"to":"out"}},"middle":"weightless","pieces":null}}]}}]}}"#);
        let (s, notes) = says(&s, &round).unwrap_or_else(|why| panic!("{} platforms: {why}", more.len()));
        // On the floor, on both sides and under the ceiling, and nobody outside beside the arm.
        for p in [[-10.0, 10.0, -11.0], [-26.0, 10.0, 0.0], [26.0, 10.0, 0.0], [-10.0, 10.0, 11.0]] {
            assert!(holding(&s, &p).contains(&"Big".to_owned()), "{} platforms, nobody walks at {p:?}: {notes:?}", more.len());
        }
        assert!(holding(&s, &[35.0, 10.0, 0.0]).is_empty(), "{} platforms", more.len());
    }
}

// ------------------------------------------------------------------ hulls that an opening meets

/// Rooms fore and aft of y 0, 40 ft wide, in a hull whose sides lean together: 30 ft wide there. Trimmed to the hull or not.
fn bow(gap: f64, trimmed: bool) -> State {
    let hull = r#"[{"op":"addPartOfType","args":["Hull",{"faces":{"shapes":[{"shape":"extrude","args":[[[-20,-10],[20,-10],[10,10],[-10,10]],-6,20,"z"]}]}}]}]"#;
    let mut edits = vec![made("box", "Aft", [40.0, 8.0, 10.0], &at([0.0, -4.0 - gap / 2.0, 0.0])), made("box", "Fore", [40.0, 8.0, 10.0], &at([0.0, 4.0 + gap / 2.0, 0.0]))];
    if trimmed {
        edits.extend(["Aft", "Fore"].map(|n| format!(r#"{{"op":"setRoom","args":["${n}",{{"atHull":"trim"}}]}}"#)));
    }
    edits.iter().fold(after(&empty_ship().unwrap(), edits_of(hull)).unwrap(), |s, e| also(&s, e))
}

fn hull_faces(s: &State) -> Vec<Vec<[u64; 3]>> {
    s.design().parts.iter().filter(|p| p.ty == HULL).map(|p| p.meshes().flat_map(|m| m.shape.pos.view().iter().map(|p| p.map(f64::to_bits)).collect::<Vec<_>>()).collect()).collect()
}

/// An opening wider than the hull is there opens the two rooms into each other and leaves the skin beside them whole.
#[test]
fn a_wide_opening_between_two_rooms_leaves_the_skin() {
    for (gap, trimmed) in [(0.0, true), (1.0, true), (3.0, true), (0.0, false), (3.0, false)] {
        let s = bow(gap, trimmed);
        for (kind, wide) in [("opening", 36.0), ("opening", 31.0), ("window", 36.0), ("opening", 20.0)] {
            let (there, notes) = says(&s, &joint(kind, "Aft", "Fore", &door([0.0; 3], [0.0, -1.0, 0.0], UP), [wide, 8.0])).unwrap();
            let what = format!("a {kind} {wide} ft wide, rooms {gap} ft apart, trimmed {trimmed}: {notes:?}");
            assert_eq!(gaps(&there), [None], "{what}");
            assert!(hull_faces(&there) == hull_faces(&s), "{what}: the hull was cut");
            assert!(kind == "window" || links(&there)[0].parts.iter().any(|p| p.job == OwnedJob::Doorway && p.part.is_some()), "{what}: no way through");
        }
    }
}

/// Where the hull does stand between two rooms it is cut as ever: two parts end to end, a slab across one, and a part with a room on its outside.
#[test]
fn a_hull_between_two_rooms_is_cut() {
    let hull = |lo: Vec3, hi: Vec3| format!(r#"{{"op":"addPartOfType","args":["Hull",{{"faces":{{"shapes":[{{"shape":"box","args":[{lo:?},{hi:?}]}}]}}}}]}}"#);
    let (aft, fore) = (hull([-20.0, -20.0, -3.0], [20.0, -0.1, 13.0]), hull([-20.0, 0.1, -3.0], [20.0, 20.0, 13.0]));
    let round = hull([-20.0, -20.0, -3.0], [20.0, 20.0, 13.0]);
    let slab = hull([-20.0, -0.4, -3.0], [20.0, 0.4, 13.0]);
    let rooms = [made("box", "Aft", [30.0, 10.0, 10.0], &at([0.0, -6.0, 0.0])), made("box", "Fore", [30.0, 10.0, 10.0], &at([0.0, 6.0, 0.0]))];
    let cut = |hulls: &[&String]| -> Vec<bool> {
        let s = hulls.iter().copied().chain(&rooms).fold(empty_ship().unwrap(), |s, e| also(&s, e));
        let there = also(&s, &joint("opening", "Aft", "Fore", &door([0.0; 3], [0.0, -1.0, 0.0], UP), [6.0, 7.0]));
        assert_eq!(gaps(&there), [None]);
        hull_faces(&s).iter().zip(&hull_faces(&there)).map(|(a, b)| a != b).collect()
    };
    assert_eq!(cut(&[&aft, &fore]), [true, true]);
    assert_eq!(cut(&[&round, &slab]), [false, true]);
    assert_eq!(cut(&[&aft]), [true]);
}

/// A way out of a room in the open ends there: a hull that lies far off in its line isn't cut, and the answer says that nothing was. One round the room is, near or far, of one part or of plates.
#[test]
fn a_hull_far_off_in_the_line_of_a_way_out_is_left_alone() {
    let hull = |lo: Vec3, hi: Vec3| format!(r#"{{"op":"addPartOfType","args":["Hull",{{"faces":{{"shapes":[{{"shape":"box","args":[{lo:?},{hi:?}]}}]}}}}]}}"#);
    let out = |kind: &str| joint(kind, "Hall", "outside", &door([0.0, 15.0, 0.0], [0.0, -1.0, 0.0], UP), [6.0, 7.0]);
    let hall = made("box", "Hall", [30.0, 30.0, 10.0], &at([0.0; 3]));
    let cut = |hulls: &[String], kind: &str| -> (Vec<bool>, Vec<String>) {
        let s = hulls.iter().chain([&hall]).fold(empty_ship().unwrap(), |s, e| also(&s, e));
        let (there, notes) = says(&s, &out(kind)).unwrap();
        assert_eq!(gaps(&there), [None]);
        (hull_faces(&s).iter().zip(&hull_faces(&there)).map(|(a, b)| a != b).collect(), notes)
    };
    let block = |far: f64| hull([-20.0, 15.0 + far, -5.0], [20.0, 40.0 + far, 20.0]);
    let behind = hull([-20.0, -60.0, -5.0], [20.0, -16.0, 20.0]);
    for kind in ["opening", "door", "window"] {
        for far in [10.0, 50.0, 90.0] {
            let (all, notes) = cut(&[block(far)], kind);
            assert_eq!(all, [false], "a {kind}, a block {far} ft off");
            assert!(kind == "window" || notes.iter().any(|n| n.starts_with("There is no hull in front of the opening")), "{notes:?}");
            assert_eq!(cut(&[behind.clone(), block(far)], kind).0, [false, false], "a {kind}, between two hulls");
        }
        // Right behind the wall it is cut, whoever is round it.
        assert_eq!(cut(&[block(3.0)], kind).0, [true]);
        // The room's own hull, and nothing past it.
        assert_eq!(cut(&[hull([-60.0, -60.0, -40.0], [60.0, 60.0, 40.0]), block(80.0)], kind).0, [true, false]);
        // Plates round the room, 25 ft off.
        let plates = [
            hull([-40.0, 40.0, -30.0], [40.0, 41.0, 30.0]),
            hull([-40.0, -41.0, -30.0], [40.0, -40.0, 30.0]),
            hull([-41.0, -40.0, -30.0], [-40.0, 40.0, 30.0]),
            hull([40.0, -40.0, -30.0], [41.0, 40.0, 30.0]),
            hull([-40.0, -40.0, -31.0], [40.0, 40.0, -30.0]),
        ];
        assert_eq!(cut(&plates, kind).0, [true, false, false, false, false]);
    }
}

// ------------------------------------------------------------------ a hallway moved out of its mouths

/// Its openings go along the walls with it as long as somebody gets through. Where only a corner of its end is left on a wall, it is apart there and says so, and it is joined again when it goes back.
#[test]
fn a_hallway_moved_out_of_its_mouth_says_so() {
    let way = r#"{"op":"addCorridor","args":[{"run":{"start":[0,-20,0],"legs":[{"id":"l1","to":[0,20,0]}],"closed":false,"width":8,"height":10},"name":"Way"}]}"#.to_owned();
    let s = in_hull(&[made("box", "Hall", [20.0, 20.0, 10.0], &at([0.0, -30.0, 0.0])), made("box", "Cabin", [60.0, 20.0, 10.0], &at([0.0, 30.0, 0.0])), way]);
    assert_eq!(gaps(&s), [None, None]);
    for (aside, stays) in [(3.0, true), (8.0, true), (11.5, false), (12.5, false)] {
        let (there, notes) = says(&s, &moves("Way", [aside, 0.0, 0.0])).unwrap();
        let what = format!("{aside} ft aside: {notes:?}");
        assert_eq!(gaps(&there).iter().filter(|g| g.is_some()).count(), usize::from(!stays), "{what}");
        assert_eq!(apart(&notes), if stays { vec![] } else { vec!["The connection between Hall and Way came apart: it would be too narrow for people."] }, "{what}");
        for l in links(&there).iter().filter(|l| l.gap.is_none()) {
            assert!(l.parts.iter().any(|p| p.job == OwnedJob::Doorway && p.part.is_some()), "{what}: joined, with no way through");
        }
        assert_eq!(gaps(&also(&there, &moves("Way", [-aside, 0.0, 0.0]))), [None, None], "{what}, and back");
    }
    // The same where the wall goes and the hallway stays: the hall's side comes in to 1.5 ft of the hallway's end.
    let (there, notes) = says(&s, r#"{"op":"resizeRoom","args":["$Hall","p1.1",-12.5]}"#).unwrap();
    assert_eq!((gaps(&there).iter().filter(|g| g.is_some()).count(), apart(&notes).len()), (1, 1), "{notes:?}");
}

/// Along walls that are long enough it goes any way, and goes on as a hallway joined there: with the room at its end, and back.
#[test]
fn a_hallway_slides_along_its_rooms_as_far_as_they_go() {
    let way = r#"{"op":"addCorridor","args":[{"run":{"start":[0,-20,0],"legs":[{"id":"l1","to":[0,20,0]}],"closed":false,"width":8,"height":10},"name":"Way"}]}"#.to_owned();
    let s = in_hull(&[made("box", "Hall", [70.0, 20.0, 10.0], &at([0.0, -30.0, 0.0])), made("box", "Cabin", [70.0, 20.0, 10.0], &at([0.0, 30.0, 0.0])), way]);
    for aside in [3.0, 9.0, 11.5, 14.0, 29.0] {
        let (there, notes) = says(&s, &moves("Way", [aside, 0.0, 0.0])).unwrap();
        assert_eq!((gaps(&there), apart(&notes).len()), (vec![None, None], 0), "{aside} ft aside: {notes:?}");
        let longer = also(&there, &moves("Cabin", [0.0, 3.0, 0.0]));
        assert_eq!((gaps(&longer), from_to(&longer, "Way")), (vec![None, None], [[aside, -20.0, 0.0], [aside, 23.0, 0.0]]), "{aside} ft aside, and the cabin 3 ft off");
        assert_eq!(sound(&longer).unwrap(), Vec::<String>::new(), "{aside} ft aside");
        let (back, notes) = says(&there, &moves("Way", [-aside, 0.0, 0.0])).unwrap();
        assert_eq!((gaps(&back), from_to(&back, "Way")), (vec![None, None], from_to(&s, "Way")), "{aside} ft aside, and back: {notes:?}");
    }
}
