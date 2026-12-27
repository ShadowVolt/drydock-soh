// SPDX-License-Identifier: MIT
//! A room from a hull part into which another hull part reaches: people are stopped at that part, but not where a joint, a hallway, a platform or steps lead through it (solids.rs
//! `led_through`), and no edge of the room is held where a way goes on (edges.rs). Walked by the game's own step rule, and again after what the ways go by was changed.

use super::bytes;
use super::far_doors::{orders, stopped};
use super::kit::{at, door, edit_on, gaps, links, made, room, rooms, ship};
use super::platforms::walk::Walks;
use crate::companion::{LinkEnd, OwnedJob};
use crate::geometry::rasterise::mesh_tris;
use crate::geometry::state::flight_state;
use crate::model::change::Who;
use crate::model::document::DesignDocument;
use crate::model::edit::{Command, Cx, State};
use crate::model::mat4::scaling;
use crate::vec3::Vec3;

const UP: Vec3 = [0.0, 0.0, 1.0];

/// A hull part 60 by 40 ft and 30 high that is all one room, and more hull parts, each a box: the first is part 2.
fn cabin(more: &[[Vec3; 2]]) -> DesignDocument {
    cabin_with(more, "")
}

fn cabin_with(more: &[[Vec3; 2]], how: &str) -> DesignDocument {
    let box_ = |[lo, hi]: &[Vec3; 2]| format!(r#"{{"op":"addPartOfType","args":["Hull",{{"faces":{{"shapes":[{{"shape":"box","args":[{lo:?},{hi:?}]}}]}}}}]}}"#);
    let mut edits: Vec<String> = more.iter().map(box_).collect();
    edits.push(format!(r#"{{"op":"makeRoom","args":[{{"inside":1}},{{"name":"Cabin"{how}}}]}}"#));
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

/// Reaches 25 ft into the cabin, with a room in it that a hallway joins to the cabin: its mouth opens in this part, 25 ft before the part ends.
const MAIN: [Vec3; 2] = [[-130.0, -15.0, -12.0], [-5.0, 15.0, 12.0]];

fn with_hallway() -> DesignDocument {
    // A second part crosses the cabin overhead at the far end, where nobody is led.
    let mut d = cabin(&[MAIN, [[18.0, -40.0, 8.0], [22.0, 40.0, 12.0]]]);
    assert_eq!(held(d.state()).0, ["2.0", "3.0"]);
    go(&mut d, &made("box", "West", [14.0, 16.0, 10.0], &at([-87.0, 0.0, -5.0])));
    let (from, to) = (door([-30.0, 0.0, -5.0], [1.0, 0.0, 0.0], UP), door([-80.0, 0.0, -5.0], [-1.0, 0.0, 0.0], UP));
    go(&mut d, &format!(r#"{{"op":"addCorridor","args":[{{"join":[{from:?},{to:?}],"rooms":["$Cabin","$West"],"width":8,"height":10,"name":"Hallway"}}]}}"#));
    assert_eq!(gaps(d.state()), [None; 2]);
    d
}

/// Out of the hallway into the cabin and on past the end of the part, and back: where one walks, and over the gravity of a platform there.
#[track_caller]
fn leads_through(what: &str, s: &State) {
    println!("{what}: {:?}", held(s));
    let w = Walks::of(s);
    for z in [-2.0, 1.1, 3.2] {
        for y in [0.3, -1.7, 1.9] {
            w.goes(&[-50.0, y, z], &[25.0, y, z]);
            w.goes(&[25.0, y, z], &[-50.0, y, z]);
        }
    }
    // The part nobody is led through stops people as before.
    assert_eq!(held(s), (vec!["3.0".to_owned()], 0), "{what}");
    w.stopped(&[13.0, 0.3, 10.0], &[25.0, 0.3, 10.0]);
}

#[test]
fn a_hallway_and_a_platform_through_a_hull_part() {
    let mut d = with_hallway();
    leads_through("a mouth in the part", d.state());
    let joint = rooms(d.state()).links.iter().next().unwrap().0.to_string();
    let more = format!(r#","joint":"{joint}""#);
    go(&mut d, &platform("Stage", [32.0, 8.0, 5.0], [-14.0, 0.0, -5.0], &more));
    leads_through("with a platform", d.state());
    for (what, edit) in [
        ("the platform moved", format!(r#"{{"op":"moveRooms","args":[["$Stage"],{:?}]}}"#, at([3.0, 0.0, 0.0]))),
        ("the cabin made again", r#"{"op":"refitWalked","args":["$Cabin"]}"#.to_owned()),
        ("the part longer", format!(r#"{{"op":"transformParts","args":[[2],{:?}]}}"#, at([4.0, 0.0, 0.0]))),
        ("the cabin's part longer", format!(r#"{{"op":"transformParts","args":[[1],{:?}]}}"#, scaling(&[1.0, 1.2, 1.0]))),
    ] {
        go(&mut d, &edit);
        leads_through(what, d.state());
    }
    // With nothing left that leads there, people are stopped at the part again.
    go(&mut d, r#"{"op":"removeRoom","args":["$Stage"]}"#);
    go(&mut d, r#"{"op":"removeRoom","args":["$Hallway"]}"#);
    assert_eq!(held(d.state()).0, ["2.0", "3.0"]);
}

/// A hallway out of the cabin with a platform at its mouth, through a second hull part or in the open.
fn with_a_stage(more: &[[Vec3; 2]], how: &str) -> DesignDocument {
    let mut d = cabin_with(more, how);
    go(&mut d, r#"{"op":"addCorridor","args":[{"run":{"start":[-30,0,-5],"legs":[{"id":"l1","to":[-90,0,-5]}],"closed":false,"width":8,"height":10},"name":"Hallway"}]}"#);
    go(&mut d, &platform("Stage", [32.0, 8.0, 5.0], [-14.0, 0.0, -5.0], r##","joint":"#0""##));
    d
}

/// What the only joint opens into beside the hallway, None where it is apart, and whether the lowest and the highest body walk through it and back, whatever the order of the parts.
fn led(s: &State) -> (Option<String>, bool) {
    let l = links(s)[0].clone();
    let into = l.ends.iter().filter_map(|x| if let LinkEnd::Room { room, .. } = x { Some(rooms(s).rooms.get(room)?.name.to_string()) } else { None }).find(|n| n != "Hallway");
    let ships = orders(s.design());
    let walks = [2.95_f64, 3.15].into_iter().all(|h| {
        let [a, b] = [[-38.0, 0.3, -5.0 + h], [-18.0, 0.3, -5.0 + h]];
        ships.iter().all(|d| stopped(d, &a, &b, 0.02, flight_state()).is_none() && stopped(d, &b, &a, 0.02, flight_state()).is_none())
    });
    (into.filter(|_| l.gap.is_none()), walks)
}

/// The cabin's part goes up or down with the platform in it, and the hallway stays: it can be walked, or it is apart and that is said. So it is when the platform goes by itself.
#[test]
fn a_mouth_whose_platform_goes_up_or_down() {
    let into = |x: &str| Some(x.to_owned());
    let gravity = r#","gravity":[{"mode":"on","down":{"kind":"flat","dir":[0,0,-1]},"middle":"nobody","pieces":null}]"#;
    for (more, how) in [(vec![MAIN], ""), (vec![], ""), (vec![MAIN], gravity)] {
        // In a room with gravity all that is over the platform is the platform's.
        let low = if how.is_empty() { "Cabin" } else { "Stage" };
        let whole = [(-3.3, into(low)), (-2.0, into(low)), (-1.0, into("Stage")), (1.0, into("Stage")), (2.0, None), (3.3, None), (5.0, into("Cabin"))];
        for alone in [false, true] {
            let mut d = with_a_stage(&more, how);
            assert_eq!(led(d.state()), (into("Stage"), true));
            let start = bytes(d.state()).unwrap();
            for (up, wanted) in &whole {
                let what = format!("{} hull parts{how}, up by {up}, the platform alone: {alone}", more.len() + 1);
                let step = |z: f64| if alone { format!(r#"{{"op":"moveRooms","args":[["$Stage"],{:?}]}}"#, at([0.0, 0.0, z])) } else { format!(r#"{{"op":"transformParts","args":[[1],{:?}]}}"#, at([0.0, 0.0, z])) };
                let e = edit_on(d.state(), &step(*up));
                let told = d.apply(&Command::one(e), Who(0), &mut Cx::default()).unwrap_or_else(|why| panic!("{what}: {}", why.message)).event.notes.clone();
                assert_eq!(led(d.state()), (wanted.clone(), wanted.is_some()), "{what}: {told:?}");
                assert_eq!(told.iter().any(|t| t.contains("came apart")), wanted.is_none(), "{what}: {told:?}");
                // Moved back it is as it was, and undone the ship is.
                go(&mut d, &step(-up));
                assert_eq!(led(d.state()), (into("Stage"), true), "{what}, and back");
                assert!(d.undo().is_some() && d.undo().is_some() && bytes(d.state()).unwrap() == start, "{what}: undone, it is another ship");
            }
        }
    }
}

/// Apart for a platform's sake, the two are joined again when it is deleted, and no wall is left across the hallway's end.
#[test]
fn a_mouth_is_open_again_when_the_platform_before_it_goes() {
    for up in [2.0, 3.3] {
        let mut d = with_a_stage(&[MAIN], "");
        let walled = |s: &State| {
            let r = room(s, "Hallway");
            let seen = r.parts.iter().filter(|p| p.job == OwnedJob::Surfaces).filter_map(|p| s.design().parts.held(p.part?));
            let across = seen.flat_map(|p| p.meshes()).filter(|m| mesh_tris(m).any(|t| t.iter().all(|q| (q[0] + 30.0).abs() < 0.02))).count();
            across > 0
        };
        assert!(!walled(d.state()));
        go(&mut d, &format!(r#"{{"op":"transformParts","args":[[1],{:?}]}}"#, at([0.0, 0.0, up])));
        assert!(led(d.state()) == (None, false) && walled(d.state()), "up by {up}");
        go(&mut d, r#"{"op":"removeRoom","args":["$Stage"]}"#);
        assert_eq!((led(d.state()), walled(d.state())), ((Some("Cabin".to_owned()), true), false), "up by {up}");
    }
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

/// An opening to space inside a collar of another hull part, and stairs between two platforms through a beam.
#[test]
fn a_way_out_and_stairs_through_a_hull_part() {
    let mut d = cabin(&[[[20.0, -10.0, -10.0], [31.0, 10.0, 10.0]]]);
    assert_eq!(held(d.state()).0, ["2.0"]);
    let out = door([30.0, 0.0, -5.0], [-1.0, 0.0, 0.0], UP);
    go(&mut d, &format!(r#"{{"op":"addRoomLink","args":[{{"kind":"opening","from":"$Cabin","to":"outside","at":{out:?},"outline":[{{"at":[-3,0]}},{{"at":[3,0]}},{{"at":[3,8]}},{{"at":[-3,8]}}]}}]}}"#));
    assert!(held(d.state()).0.is_empty());
    let (inner, far) = ([0.0, 0.3, -1.1], [35.0, 0.3, -1.1]);
    for (from, to) in [(inner, far), (far, inner)] {
        assert!(orders(d.state().design()).iter().all(|d| stopped(d, &from, &to, 0.02, flight_state()).is_none()));
    }

    let mut d = cabin(&[[[-3.0, -40.0, -4.0], [1.0, 40.0, 0.0]]]);
    go(&mut d, &platform("Low", [10.0, 10.0, 5.0], [-14.0, 0.0, -8.0], ""));
    go(&mut d, &platform("High", [10.0, 10.0, 5.0], [14.0, 0.0, 2.0], ""));
    assert_eq!(held(d.state()).0, ["2.0"]);
    go(&mut d, r#"{"op":"addSteps","args":[{"kind":"stairs","from":{"room":"$Low","at":[-9,0,-8]},"to":{"room":"$High","at":[9,0,2]},"width":5}]}"#);
    assert!(held(d.state()).0.is_empty());
    let w = Walks::of(d.state());
    let way: [Vec3; 4] = [[-14.0, 0.3, -5.0], [-9.0, 0.3, -5.0], [9.0, 0.3, 5.0], [14.0, 0.3, 5.0]];
    way.windows(2).for_each(|l| w.goes(&l[0], &l[1]));
    way.windows(2).rev().for_each(|l| w.goes(&l[1], &l[0]));
}
