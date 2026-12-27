// SPDX-License-Identifier: MIT
//! A room from a hull part into which another hull part reaches: people are stopped at that part, but not where a joint, a hallway, a platform or steps lead through it (solids.rs
//! `led_through`), and no edge of the room is held where a way goes on (edges.rs). Walked by the game's own step rule, and again after what the ways go by was changed.

use super::kit::{at, door, edit_on, made, room, rooms, ship};
use super::platforms::walk::Walks;
use crate::companion::OwnedJob;
use crate::model::change::Who;
use crate::model::document::DesignDocument;
use crate::model::edit::{Command, Cx, State};
use crate::vec3::Vec3;

const UP: Vec3 = [0.0, 0.0, 1.0];

/// A hull part 60 by 40 ft and 30 high that is all one room, and more hull parts, each a box: the first is part 2.
fn cabin(more: &[[Vec3; 2]]) -> DesignDocument {
    let box_ = |[lo, hi]: &[Vec3; 2]| format!(r#"{{"op":"addPartOfType","args":["Hull",{{"faces":{{"shapes":[{{"shape":"box","args":[{lo:?},{hi:?}]}}]}}}}]}}"#);
    let mut edits: Vec<String> = more.iter().map(box_).collect();
    edits.push(r#"{"op":"makeRoom","args":[{"inside":1},{"name":"Cabin"}]}"#.to_owned());
    let s = ship([-30.0, -20.0, -15.0], [30.0, 20.0, 15.0], &edits);
    DesignDocument::new(s.design().clone(), Some(s.companion().clone())).unwrap()
}

#[track_caller]
fn go(d: &mut DesignDocument, edit: &str) {
    let e = edit_on(d.state(), edit);
    d.apply(&Command::one(e), Who(0), &mut Cx::default()).unwrap_or_else(|why| panic!("{edit}: {}", why.message));
}

/// The barriers of the cabin: at hull parts, by their numbers, and at its edges.
fn held(s: &State) -> (Vec<String>, usize) {
    let r = room(s, "Cabin");
    let of = |job: OwnedJob| r.parts.iter().filter(|p| p.job == job && p.part.is_some()).map(|p| p.key.to_string()).collect::<Vec<_>>();
    (of(OwnedJob::Solid), of(OwnedJob::Edge).len())
}

fn platform(name: &str, size: Vec3, frame: Vec3, more: &str) -> String {
    made("box", name, size, &at(frame)).replace(&format!(r#"{{"name":"{name}"}}"#), &format!(r#"{{"name":"{name}","platform":{{"in":"$Cabin"{more}}}}}"#))
}

/// The room's space over a platform's gravity ends in the wall with the mouth, and its lowest line there is no edge to hold anybody at.
#[test]
fn no_edge_is_held_over_a_platform_at_a_mouth() {
    let mut d = cabin(&[]);
    // Outside the cabin's part the hallway needs a hull round it.
    go(&mut d, r#"{"op":"addPartOfType","args":["Hull",{"faces":{"shapes":[{"shape":"box","args":[[-130,-15,-12],[-29,15,12]]}]}}]}"#);
    go(&mut d, &made("box", "West", [14.0, 16.0, 10.0], &at([-87.0, 0.0, -5.0])));
    let (from, to) = (door([-30.0, 0.0, -5.0], [1.0, 0.0, 0.0], UP), door([-80.0, 0.0, -5.0], [-1.0, 0.0, 0.0], UP));
    go(&mut d, &format!(r#"{{"op":"addCorridor","args":[{{"join":[{from:?},{to:?}],"rooms":["$Cabin","$West"],"width":8,"height":10,"name":"Hallway"}}]}}"#));
    let joint = rooms(d.state()).links.iter().next().unwrap().0.to_string();
    go(&mut d, &platform("Stage", [32.0, 8.0, 5.0], [-14.0, 0.0, -5.0], &format!(r#","joint":"{joint}""#)));
    let open = |s: &State| {
        assert_eq!(held(s).1, 0);
        let w = Walks::of(s);
        for z in [-2.0, 1.1, 3.2] {
            w.goes(&[-50.0, 0.3, z], &[25.0, 0.3, z]);
            w.goes(&[25.0, 0.3, z], &[-50.0, 0.3, z]);
        }
    };
    open(d.state());
    go(&mut d, &format!(r#"{{"op":"moveRooms","args":[["$Stage"],{:?}]}}"#, at([2.0, 0.0, 0.0])));
    open(d.state());
    go(&mut d, r#"{"op":"refitWalked","args":["$Cabin"]}"#);
    open(d.state());
    // The platform's own edge at the mouth is open too when all of them are held.
    go(&mut d, r#"{"op":"setRoomEdge","args":["$Stage","all",false]}"#);
    let w = Walks::of(d.state());
    w.goes(&[-50.0, 0.3, -2.0], &[0.0, 0.3, -2.0]);
}
