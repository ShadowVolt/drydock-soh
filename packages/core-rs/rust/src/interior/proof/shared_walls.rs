// SPDX-License-Identifier: MIT
//! moveWalls (shared_walls.rs): a wall that several rooms share goes in one step, with the doors in it.

use super::joints::passes;
use super::kit::{also, at, door, gaps, links, made, room, rooms, says, ship};
use super::room_edits::is_sound;
use crate::companion::{GapReason, RoomLink, Space, Text};
use crate::interior::extent::part_bounds;
use crate::model::edit::State;
use crate::vec3::{Bounds, Vec3};
use std::sync::Arc;

const UP: Vec3 = [0.0, 0.0, 1.0];

/// A door of 3 by 7 ft in the wall between two rooms, its sill's middle at `p` and the first room to +x of it.
fn doorway(from: &str, to: &str, p: Vec3) -> String {
    format!(r#"{{"op":"addRoomLink","args":[{{"kind":"door","from":"${from}","to":"${to}","at":{:?},"outline":[{{"at":[-1.5,0]}},{{"at":[1.5,0]}},{{"at":[1.5,7]}},{{"at":[-1.5,7]}}]}}]}}"#, door(p, [1.0, 0.0, 0.0], UP))
}

/// A corridor 8 ft wide along y, its walls at x -4 and 4, and beside it to starboard three cabins 14 ft deep, each with a door to it.
fn cabins() -> State {
    let mut edits = vec![made("box", "Corridor", [8.0, 40.0, 9.0], &at([0.0; 3]))];
    for (name, y, long) in [("Cabin", -13.5, 13.0), ("Mess", -0.5, 13.0), ("Store", 13.0, 14.0)] {
        edits.push(made("box", name, [14.0, long, 9.0], &at([11.0, y, 0.0])));
        edits.push(doorway(name, "Corridor", [4.0, y, 0.0]));
    }
    ship([-40.0, -60.0, -10.0], [40.0, 60.0, 30.0], &edits)
}

fn walls(moves: &[(&str, &str, f64)]) -> String {
    let l: Vec<String> = moves.iter().map(|(room, side, by)| format!(r#"{{"room":"${room}","side":"{side}","byFt":{by}}}"#)).collect();
    format!(r#"{{"op":"moveWalls","args":[[{}]]}}"#, l.join(","))
}

/// A room's outline in the ship, as its least and most x and y.
fn plan(s: &State, name: &str) -> [f64; 4] {
    let r = room(s, name);
    let Space::Pieces(l) = &r.seen else { panic!("{name} is drawn") };
    let all = l.iter().flat_map(|p| &p.outline).map(|c| [c.at[0] + r.frame[3], c.at[1] + r.frame[7]]);
    all.fold([f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])])
}

fn near(a: &[f64], b: &[f64]) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-6)
}

fn leaf(s: &State, l: &RoomLink) -> Bounds {
    part_bounds(s.design().parts.held(l.part.unwrap()).unwrap()).unwrap()
}

/// Every door is the one it was, with its part's number, joined, and `by` along x from where it was.
fn doors_went(was: &State, now: &State, by: &[f64]) {
    let keys = |s: &State| -> Vec<Text> { rooms(s).links.iter().map(|(k, _)| k.clone()).collect() };
    assert_eq!(keys(was), keys(now));
    let pairs: Vec<(Arc<RoomLink>, Arc<RoomLink>)> = links(was).into_iter().zip(links(now)).collect();
    for ((a, b), by) in pairs.iter().zip(by) {
        assert_eq!((b.gap.is_none(), b.part), (true, a.part));
        let (p, q) = (leaf(was, a), leaf(now, b));
        assert!(near(&q.min, &[p.min[0] + by, p.min[1], p.min[2]]) && near(&q.max, &[p.max[0] + by, p.max[1], p.max[2]]), "{p:?} went to {q:?}, not by {by}");
    }
}

#[test]
fn a_shared_wall_takes_its_door_along() {
    let s = cabins();
    // The corridor gets wider and each cabin gives way.
    let (now, told) = says(&s, &walls(&[("Corridor", "p1.1", 2.0), ("Cabin", "p1.3", -2.0), ("Mess", "p1.3", -2.0), ("Store", "p1.3", -2.0)])).unwrap();
    doors_went(&s, &now, &[2.0; 3]);
    assert!(near(&plan(&now, "Corridor"), &[-4.0, -20.0, 6.0, 20.0]) && near(&plan(&now, "Cabin"), &[6.0, -20.0, 18.0, -7.0]));
    assert!(!told.iter().any(|n| n.contains("came apart")), "{told:?}");
    assert_eq!(passes(&now).unwrap(), Vec::<String>::new());
    is_sound("the wall moved", &now);
    // And back: the same walls.
    let back = also(&now, &walls(&[("Corridor", "p1.1", -2.0), ("Cabin", "p1.3", 2.0), ("Mess", "p1.3", 2.0), ("Store", "p1.3", 2.0)]));
    doors_went(&s, &back, &[0.0; 3]);
    assert!(near(&plan(&back, "Corridor"), &plan(&s, "Corridor")));
}

#[test]
fn a_corridor_wall_moves_three_cabins() {
    let s = cabins();
    let went = [("Corridor", "p1.1", -1.0), ("Cabin", "p1.3", 1.0), ("Mess", "p1.3", 1.0), ("Store", "p1.3", 1.0)];
    let now = also(&s, &walls(&went));
    doors_went(&s, &now, &[-1.0; 3]);
    for name in ["Cabin", "Mess", "Store"] {
        assert!((plan(&now, name)[0] - 3.0).abs() < 1e-6 && (plan(&now, name)[2] - 18.0).abs() < 1e-6, "{name}: {:?}", plan(&now, name));
    }
    is_sound("three cabins", &now);
    // A corner: two sides of one room, each with its own neighbor, and the door in one of them goes that wall's way alone.
    let corner = also(&s, &walls(&[("Cabin", "p1.2", -2.0), ("Mess", "p1.0", 2.0), ("Cabin", "p1.1", 3.0)]));
    doors_went(&s, &corner, &[0.0; 3]);
    assert!(near(&plan(&corner, "Cabin"), &[4.0, -20.0, 21.0, -9.0]) && near(&plan(&corner, "Mess"), &[4.0, -9.0, 18.0, 6.0]));
    is_sound("a corner", &corner);
}

#[test]
fn a_door_that_loses_its_wall_becomes_a_gap() {
    let s = cabins();
    // The cabin's wall goes back by itself. Up to 6 ft the way leads on through what is between the two walls, and one gets through.
    let near_by = also(&s, &walls(&[("Cabin", "p1.3", -3.0)]));
    assert_eq!((gaps(&near_by), passes(&near_by).unwrap()), (vec![None; 3], vec![]));
    is_sound("3 ft apart", &near_by);
    // Further, there is no wall of the corridor's by the door any more.
    let (now, told) = says(&s, &walls(&[("Cabin", "p1.3", -7.0)])).unwrap();
    assert_eq!(gaps(&now), [Some(GapReason::NotACorridor), None, None]);
    assert!(told.iter().any(|n| n.contains("Cabin") && n.contains("Corridor")), "{told:?}");
    // The same as resizeRoom, which moves one side alone.
    assert!(near(&plan(&now, "Cabin"), &plan(&also(&s, r#"{"op":"resizeRoom","args":["$Cabin","p1.3",-7]}"#), "Cabin")));
    is_sound("a gap", &now);
}

#[test]
fn one_that_cant_move_stops_all() {
    let s = cabins();
    let why = says(&s, &walls(&[("Corridor", "p1.1", 15.0), ("Cabin", "p1.3", -15.0), ("Mess", "p1.3", -2.0)])).err().unwrap();
    assert!(why.contains("Cabin can't be made that small there") && why.ends_with("Nothing was changed."), "{why}");
    let why = says(&s, &walls(&[("Cabin", "p1.7", 1.0)])).err().unwrap();
    assert!(why.contains("Cabin has no side p1.7"), "{why}");
    // Both walls of a narrow room pushed the same way by more than it is wide: it is there, as wide as it was.
    let far = also(&s, &walls(&[("Mess", "p1.1", 16.0), ("Mess", "p1.3", -16.0)]));
    assert!(near(&plan(&far, "Mess"), &[20.0, -7.0, 34.0, 6.0]), "{:?}", plan(&far, "Mess"));
}

#[test]
fn a_drawn_corridor_is_refused_in_words() {
    let s = super::kit::two_rooms();
    let why = says(&s, &walls(&[("Hallway", "p1.1", 1.0)])).err().unwrap();
    assert_eq!(Some(why), says(&s, r#"{"op":"resizeRoom","args":["$Hallway","p1.1",1]}"#).err());
}
