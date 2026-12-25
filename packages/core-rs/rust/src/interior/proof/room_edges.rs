// SPDX-License-Identifier: MIT
//! Which edges of a room get a barrier and which don't: rooms on the outside of a hull and over one another's halls. That none is left
//! open is the check `room-edge-open`, which `sound` asks.

use super::joints::sent;
use super::room_edits::{is_sound, key, made, named, part, then};
use super::rooms::{at, hull, rect};
use crate::companion::{OwnedJob, Text};
use crate::geometry::movement::path_blocked;
use crate::geometry::state::flight_state;
use crate::interior::edges::{room_edges, Holds};
use crate::model::edit::State;

/// A room with a plain floor alone, so its walked space ends where it is drawn.
fn open_room(name: &str, z: f64, pieces: &[String]) -> String {
    let pieces = pieces.join(",");
    format!(r#"{{"op":"makeRoom","args":[{{"seen":{{"kind":"pieces","pieces":[{pieces}]}},"frame":{}}},{{"name":"{name}","surfaces":{{"floor":"plain","walls":"none","ceiling":"none"}}}}]}}"#, at(0.0, 0.0, z))
}

fn holds(s: &State, name: &str) -> Vec<(String, Holds)> {
    let mut out: Vec<(String, Holds)> = room_edges(s.design(), s.companion(), &Text::from(key(s, name).as_str())).unwrap().into_iter().map(|e| (e.key, e.holds)).collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out.dedup();
    out
}

fn sheets(s: &State, name: &str) -> Vec<String> {
    let mut out: Vec<String> = named(s, name).parts.iter().filter(|p| p.job == OwnedJob::Edge && p.part.is_some()).map(|p| p.key.to_string()).collect();
    out.sort();
    out
}

/// A hull's top at z 0 with a block standing on it from y 10 on. The game takes a room's own void into the hull it touches and lets nobody
/// step past the middle of a hull's shape (OpenShoresMain@063e763 src/lib/math/auscsilhouette.cpp, IsPathBlocked), so no edge of the
/// cases lies over the hull's middle, which would hold it.
fn deck() -> Vec<String> {
    vec![hull("[-45,-50,-10]", "[40,30,0]"), hull("[-45,10,0]", "[40,30,20]")]
}

#[test]
fn a_walkway_on_a_hull_has_a_rail_on_its_open_sides() {
    let s = made(&[deck(), vec![open_room("Walkway", 0.0, &[rect("p1", [-10.0, 0.0, 10.0, 10.0], 0.0, 9.0)])]].concat());
    is_sound("a walkway", &s);
    assert_eq!(sheets(&s, "Walkway"), ["p1.0", "p1.1", "p1.3"]);
    let h = |k: &str, h: Holds| (k.to_owned(), h);
    assert_eq!(holds(&s, "Walkway"), [h("p1.0", Holds::Barrier), h("p1.1", Holds::Barrier), h("p1.2", Holds::Hull), h("p1.3", Holds::Barrier)]);
    // Left open on purpose, and held again.
    let open = then(&s, r#"{"op":"setRoomEdge","args":["@Walkway","p1.0",true]}"#);
    assert_eq!((sheets(&open, "Walkway"), holds(&open, "Walkway")[0].1), (vec!["p1.1".to_owned(), "p1.3".to_owned()], Holds::Open));
    is_sound("one side open", &open);
    let shut = then(&open, r#"{"op":"setRoomEdge","args":["@Walkway","p1.0",false]}"#);
    assert_eq!(sheets(&shut, "Walkway"), ["p1.0", "p1.1", "p1.3"]);
    let why = sent(&s, &[r#"{"op":"setRoomEdge","args":["@Walkway","p1.9",true]}"#.to_owned()]).err().unwrap().message;
    assert!(why.contains("its edges are p1.0, p1.1, p1.2 and p1.3") && why.ends_with("Nothing was changed."), "{why}");
    // A barrier the user deleted stays out, the edge is told, and it comes back when it is handed back.
    let id = named(&s, "Walkway").parts.iter().find(|p| p.job == OwnedJob::Edge && p.key == "p1.1").unwrap().part.unwrap();
    let less = then(&then(&s, &format!(r#"{{"op":"deletePart","args":[{id}]}}"#)), r#"{"op":"setRoom","args":["@Walkway",{"access":1}]}"#);
    assert_eq!((sheets(&less, "Walkway"), holds(&less, "Walkway")[1].1), (vec!["p1.0".to_owned(), "p1.3".to_owned()], Holds::No));
    is_sound("handed back", &then(&less, r#"{"op":"letDrydockKeep","args":["@Walkway","edge","p1.1"]}"#));
}

#[test]
fn a_slanting_rail_blocks_only_where_it_stands() {
    let corner = r#"{"id":"p1","outline":[{"at":[-10,-10]},{"at":[10,-10]},{"at":[-10,10]}],"floor":{"z":0,"x":0,"y":0},"ceiling":{"z":9,"x":0,"y":0}}"#;
    let s = made(&[deck(), vec![open_room("Corner", 0.0, &[corner.to_owned()])]].concat());
    is_sound("a corner", &s);
    let goes = |a: [f64; 3], b: [f64; 3]| !path_blocked(s.design(), &a, &b, flight_state()).unwrap();
    // Over the slant, and within the box round it on the walked side.
    assert_eq!((goes([-0.5, -0.5, 3.0], [0.5, 0.5, 3.0]), goes([-6.0, -6.0, 3.0], [-3.0, -3.0, 3.0]), goes([-8.0, 5.0, 3.0], [-8.0, -5.0, 3.0])), (false, true, true));
}

#[test]
fn a_gallery_over_a_hall_is_railed_and_a_step_down_is_not() {
    let hall = open_room("Hall", 0.0, &[rect("p1", [0.0, 0.0, 30.0, 20.0], 0.0, 21.0)]);
    for (z, rail) in [(12.0, true), (2.0, false)] {
        let gallery = open_room("Gallery", z, &[rect("p1", [30.0, 0.0, 38.0, 20.0], 0.0, 8.0)]);
        // Whichever is made first, the other learns of it.
        for order in [[&hall, &gallery], [&gallery, &hall]] {
            let s = made(&[hull("[-10,-10,-10]", "[50,30,40]"), order[0].clone(), order[1].clone()]);
            let what = format!("a gallery {z} ft up");
            is_sound(&what, &s);
            assert_eq!(sheets(&s, "Gallery"), if rail { vec!["p1.3"] } else { vec![] }, "{what}");
            assert_eq!(sheets(&s, "Hall"), Vec::<String>::new(), "{what}");
            let west = holds(&s, "Gallery")[3].1;
            assert_eq!(west, if rail { Holds::Barrier } else { Holds::GoesOn }, "{what}");
            let blocked = path_blocked(s.design(), &[30.5, 10.0, z + 3.0], &[29.5, 10.0, z + 3.0], flight_state()).unwrap();
            assert_eq!(blocked, rail, "{what}");
        }
    }
}

#[test]
fn a_rail_leaves_the_way_on_free() {
    // Beside its open side a floor a foot lower, a landing as high as it is, and a pit of 6 ft.
    let s = made(&[
        hull("[-10,-10,-10]", "[50,30,40]"),
        open_room("Gallery", 12.0, &[rect("p1", [30.0, 0.0, 38.0, 20.0], 0.0, 8.0)]),
        open_room("Pit", 0.0, &[rect("p1", [22.0, 0.0, 30.0, 6.0], 11.0, 20.0), rect("p2", [22.0, 14.0, 30.0, 20.0], 6.0, 20.0)]),
        open_room("Landing", 12.0, &[rect("p1", [22.0, 8.0, 30.0, 12.0], 0.0, 8.0)]),
    ]);
    let blocked = |y: f64| path_blocked(s.design(), &[30.5, y, 15.0], &[29.5, y, 15.0], flight_state()).unwrap();
    assert_eq!((holds(&s, "Gallery")[3].1, blocked(10.0), blocked(16.0), blocked(4.0)), (Holds::GoesOn, false, true, false));
    let rail = s.design().parts.held(part(&named(&s, "Gallery"), OwnedJob::Edge)).unwrap().meshes().next().unwrap().clone();
    let ys: Vec<f64> = rail.shape.pos.view().iter().map(|p| p[1]).collect();
    assert!(ys.iter().all(|y| *y > 13.9), "only where the fall is: {ys:?}");
}

/// Where people could fall and were held, they are held under every new outline.
#[test]
fn a_new_outline_opens_no_edge_that_was_guarded() {
    let s = made(&[deck(), vec![open_room("Walkway", 0.0, &[rect("p1", [-10.0, 0.0, 10.0, 10.0], 0.0, 9.0)])]].concat());
    // The west side open; then two corners more before it.
    let open = then(&s, r#"{"op":"setRoomEdge","args":["@Walkway","p1.3",true]}"#);
    let drawn = |west: f64| format!(r#"{{"op":"reshapeRoom","args":["@Walkway",{{"seen":{{"kind":"pieces","pieces":[{{"id":"p1","outline":[{{"at":[{west},0]}},{{"at":[-4,0]}},{{"at":[-4,-3]}},{{"at":[4,-3]}},{{"at":[4,0]}},{{"at":[10,0]}},{{"at":[10,10]}},{{"at":[{west},10]}}],"floor":{{"z":0,"x":0,"y":0}},"ceiling":{{"z":9,"x":0,"y":0}}}}]}}}}]}}"#);
    let now = then(&open, &drawn(-10.0));
    is_sound("the open side is another number", &now);
    assert_eq!(named(&now, "Walkway").open_edges, [Text::from("p1.7")]);
    // The side that has the number now is held, here by the hull beside it.
    let is = |k: &str| holds(&now, "Walkway").into_iter().find(|x| x.0 == k).unwrap().1;
    assert_eq!((is("p1.7"), matches!(is("p1.3"), Holds::Barrier | Holds::Hull)), (Holds::Open, true));
    // Where that side isn't there any more, all is guarded, and the answer says so.
    let moved = then(&open, &drawn(-14.0));
    is_sound("the open side is gone", &moved);
    assert_eq!(named(&moved, "Walkway").open_edges, Vec::<Text>::new());
    let notes = super::room_edits::told(&open, &drawn(-14.0));
    assert!(notes.iter().any(|n| n.contains("p1.3") && n.contains("guards the edges there again")), "{notes:?}");
    // The same for a barrier the user took away.
    let id = named(&s, "Walkway").parts.iter().find(|p| p.job == OwnedJob::Edge && p.key == "p1.3").unwrap().part.unwrap();
    let less = then(&then(&s, &format!(r#"{{"op":"deletePart","args":[{id}]}}"#)), &drawn(-10.0));
    assert!(!sheets(&less, "Walkway").contains(&"p1.7".to_owned()), "{:?}", sheets(&less, "Walkway"));
    assert!(matches!(holds(&less, "Walkway").into_iter().find(|x| x.0 == "p1.3").unwrap().1, Holds::Barrier | Holds::Hull));
}

/// A walked space without a drawing has its edges named by their place, in whole feet, which a scale doesn't keep.
#[test]
fn an_edge_left_open_stays_so_when_the_ship_is_scaled() {
    let s = made(&[deck(), vec![open_room("Walkway", 0.0, &[rect("p1", [-10.0, 0.0, 10.0, 7.0], 0.0, 9.0)])]].concat());
    let space = part(&named(&s, "Walkway"), OwnedJob::Walked);
    let bare = crate::model::edit::State::new(s.design().clone(), std::sync::Arc::new(crate::companion::Companion::default()));
    let rails: Vec<String> = s.design().parts.iter().filter(|p| p.ty == crate::format::part_types::BARRIER).map(|p| format!(r#"{{"op":"deletePart","args":[{}]}}"#, p.id)).collect();
    let bare = rails.iter().fold(bare, |s, op| then(&s, op));
    let s = then(&bare, &format!(r#"{{"op":"adoptRoom","args":[[{space}]]}}"#));
    let e = s.companion().rooms.clone().unwrap();
    let (key, r) = e.rooms.iter().next().unwrap();
    let name = r.name.to_string();
    // Read as open where nothing held it.
    let is = |s: &State, what: Holds| -> Vec<String> { holds(s, &name).into_iter().filter(|x| x.1 == what).map(|x| x.0).collect() };
    let one = holds(&s, &name).into_iter().find(|x| matches!(x.1, Holds::No | Holds::Open)).unwrap().0;
    assert!(one.starts_with("at "), "{one}");
    let s = then(&s, &format!(r#"{{"op":"setRoomEdge","args":["{key}","{one}",true]}}"#));
    let now = then(&s, r#"{"op":"scaleShip","args":[1.37]}"#);
    // What `room-edge-open` would tell of.
    assert!(is(&s, Holds::No).is_empty() && !is(&now, Holds::Open).is_empty() && is(&now, Holds::No).is_empty(), "{:?} {:?}", holds(&s, &name), holds(&now, &name));
}
