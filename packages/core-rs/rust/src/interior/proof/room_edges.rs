// SPDX-License-Identifier: MIT
//! Which edges of a room get a barrier and which don't: rooms on the outside of a hull and over one another's halls, and platforms, whose edges are open until somebody holds them.
//! That none is left open that wasn't meant to be is asked by `sound`; the ship's own checks say nothing of an open edge.

use super::far_doors::{orders, stopped};
use super::joints::sent;
use super::room_edits::{is_sound, key, made, named, part, then};
use super::rooms::{at, hull, rect};
use crate::companion::{Ceiling, OwnedJob, Slope, Text};
use crate::format::design::Design;
use crate::format::parts::Part;
use crate::geometry::movement::path_blocked;
use crate::geometry::rasterise::mesh_tris;
use crate::geometry::state::flight_state;
use crate::geometry::voids::void_containing;
use crate::interior::checks::interior_problems;
use crate::interior::edges::{chosen_edges, room_edges, Holds, RoomEdge, EDGE_BARRIER_FT};
use crate::interior::extent::part_bounds;
use crate::interior::platforms::{held_edges, height_ft, platform_of};
use crate::interior::read::propose_room;
use crate::model::edit::State;
use crate::vec3::{add, add_scaled, distance, lerp, sub, unit_div_or_same, Vec3};
use std::sync::Arc;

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

/// The edges with a barrier of their own. The one in the middle of a platform is none.
fn sheets(s: &State, name: &str) -> Vec<String> {
    let mut out: Vec<String> = named(s, name).parts.iter().filter(|p| p.job == OwnedJob::Edge && p.part.is_some() && p.key != *"under").map(|p| p.key.to_string()).collect();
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
    // A barrier the user deleted stays out, the checks say nothing of it, and it comes back when it is handed back.
    let id = named(&s, "Walkway").parts.iter().find(|p| p.job == OwnedJob::Edge && p.key == "p1.1").unwrap().part.unwrap();
    let less = then(&then(&s, &format!(r#"{{"op":"deletePart","args":[{id}]}}"#)), r#"{"op":"setRoom","args":["@Walkway",{"access":1}]}"#);
    assert_eq!((sheets(&less, "Walkway"), holds(&less, "Walkway")[1].1), (vec!["p1.0".to_owned(), "p1.3".to_owned()], Holds::No));
    let told = |s: &State| -> Vec<String> { interior_problems(s.design(), s.companion()).unwrap().into_iter().map(|p| p.id).collect() };
    assert_eq!((told(&less), told(&open)), (told(&s), told(&s)), "an open edge is nothing to tell of");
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
    // The sheet people meet; what lies beyond it only makes it hold.
    let rail = s.design().parts.held(part(&named(&s, "Gallery"), OwnedJob::Edge)).unwrap().meshes().next().unwrap().clone();
    let ys: Vec<f64> = mesh_tris(&rail).filter(|t| t.iter().all(|p| (p[0] - 30.0).abs() < 0.01)).flat_map(|t| t.map(|p| p[1])).collect();
    assert!(!ys.is_empty() && ys.iter().all(|y| *y > 12.5), "only where the fall is, and a foot over the hull beside it: {ys:?}");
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
    assert!(is(&s, Holds::No).is_empty() && !is(&now, Holds::Open).is_empty() && is(&now, Holds::No).is_empty(), "{:?} {:?}", holds(&s, &name), holds(&now, &name));
}

// ------------------------------------------------------------------ platforms

/// A hall 40 by 40 ft and 30 high, in which people float or don't, with more in it. The hull's middle lies under none of the edges that are asked about.
fn hall(floats: bool, more: &[String]) -> State {
    hall_like(if floats { r#","gravity":[{"mode":"none","down":{"kind":"floor"},"middle":"nobody","pieces":null}]"# } else { "" }, more)
}

fn hall_like(opts: &str, more: &[String]) -> State {
    let hall = format!(r#"{{"op":"makeRoom","args":[{{"starter":"box","size":[40,40,30]}},{{"name":"Hall"{opts}}}]}}"#);
    made(&[vec![hull("[-40,-40,-20]", "[60,70,50]"), hall], more.to_vec()].concat())
}

/// A platform 10 ft square in the hall, 10 ft over its floor.
fn stage() -> String {
    format!(r#"{{"op":"makeRoom","args":[{{"seen":{{"kind":"pieces","pieces":[{}]}},"frame":{}}},{{"name":"Stage","platform":{{"in":"@Hall"}}}}]}}"#, rect("p1", [-5.0, -5.0, 5.0, 5.0], 0.0, 4.0), at(0.0, 0.0, 10.0))
}

fn edge(name: &str, edge: &str, open: bool) -> String {
    format!(r#"{{"op":"setRoomEdge","args":["@{name}","{edge}",{open}]}}"#)
}

fn answers(s: &State, name: &str) -> Vec<Holds> {
    holds(s, name).into_iter().map(|x| x.1).collect()
}

/// Which way off the stage somebody on it is stopped: toward -y, +x, +y and -x, whatever the order of the parts in the file.
fn stops(s: &State) -> [bool; 4] {
    // Off the round numbers: a step that ends in the very plane of a barrier goes through it, and only a test has one.
    let from = [0.0073, -0.0073, 13.0];
    let one = |d: &Arc<Design>| [[0.0, -9.0, 13.0], [9.0, 0.0, 13.0], [0.0, 9.0, 13.0], [-9.0, 0.0, 13.0]].map(|to| stopped(d, &from, &to, 0.02, flight_state()).is_some());
    let [a, b, c] = orders(s.design()).map(|d| one(&d));
    assert_eq!((a, a), (b, c), "in another order");
    a
}

#[test]
fn a_platforms_edges_are_open_until_held() {
    for floats in [true, false] {
        let what = if floats { "where people float" } else { "where they would fall" };
        let s = hall(floats, &[stage()]);
        // No check names them, or `is_sound` would say so.
        is_sound(what, &s);
        assert_eq!((answers(&s, "Stage"), sheets(&s, "Stage"), stops(&s)), (vec![Holds::Open; 4], vec![], [false; 4]), "{what}");
        let one = then(&s, &edge("Stage", "p1.1", false));
        is_sound(what, &one);
        assert_eq!((answers(&one, "Stage"), sheets(&one, "Stage")), (vec![Holds::Open, Holds::Barrier, Holds::Open, Holds::Open], vec!["p1.1".to_owned()]), "{what}");
        assert_eq!(stops(&one), [false, true, false, false], "{what}");
        // Its barrier goes as high as its gravity: as people jump, and where the room's own weighs on them as well, all the way up with that.
        let id = |s: &State| named(s, "Stage").parts.iter().find(|p| p.job == OwnedJob::Edge && p.key == "p1.1").unwrap().part.unwrap();
        let tall = |s: &State| part_bounds(s.design().parts.held(id(s)).unwrap()).map(|b| b.max[2] - b.min[2]).unwrap();
        let space = part_bounds(one.design().parts.held(named(&one, "Stage").parts.iter().find(|p| p.job == OwnedJob::Walked).unwrap().part.unwrap()).unwrap()).unwrap();
        let high = space.max[2] - space.min[2];
        assert!((high - if floats { height_ft(one.companion(), &platform_of(&named(&one, "Stage")).unwrap()).unwrap() } else { 20.0 }).abs() < 0.5, "{what}: {high} ft");
        assert!((tall(&one) - high).abs() < 0.1, "{what}: {} ft, and its gravity {high}", tall(&one));
        let full = then(&one, r#"{"op":"setRoom","args":["@Stage",{"gravityHeight":"full"}]}"#);
        assert!(tall(&full) > EDGE_BARRIER_FT + 1.0, "{what}: {} ft", tall(&full));
        // One that somebody deleted leaves the edge open, and holding it again brings it back.
        let less = then(&one, &format!(r#"{{"op":"deletePart","args":[{}]}}"#, id(&one)));
        assert_eq!(answers(&less, "Stage"), [Holds::Open; 4], "{what}");
        assert_eq!(sheets(&then(&less, &edge("Stage", "p1.1", false)), "Stage"), ["p1.1"], "{what}");
        // All at once, one of them open again, and none.
        let all = then(&one, &edge("Stage", "all", false));
        is_sound(what, &all);
        assert_eq!((answers(&all, "Stage"), stops(&all)), (vec![Holds::Barrier; 4], [true; 4]), "{what}");
        let but = then(&all, &edge("Stage", "p1.2", true));
        assert_eq!((held_edges(&named(&but, "Stage")), sheets(&but, "Stage").len()), (["p1.0", "p1.1", "p1.3"].map(Text::from).to_vec(), 3), "{what}");
        let none = then(&all, &edge("Stage", "all", true));
        assert_eq!((held_edges(&named(&none, "Stage")), sheets(&none, "Stage"), stops(&none)), (vec![], vec![], [false; 4]), "{what}");
        let why = sent(&s, &[edge("Stage", "p1.9", false)]).err().unwrap().message;
        assert!(why.contains("its edges are p1.0, p1.1, p1.2 and p1.3") && why.ends_with("Nothing was changed."), "{why}");
    }
}

/// `'all'` on a room of another kind, where the edges are held by themselves.
#[test]
fn all_edges_of_a_room_at_once() {
    let s = made(&[deck(), vec![open_room("Walkway", 0.0, &[rect("p1", [-10.0, 0.0, 10.0, 10.0], 0.0, 9.0)])]].concat());
    let open = then(&s, &edge("Walkway", "all", true));
    assert_eq!((sheets(&open, "Walkway"), answers(&open, "Walkway")), (vec![], vec![Holds::Open, Holds::Open, Holds::Hull, Holds::Open]));
    let shut = then(&open, &edge("Walkway", "all", false));
    assert_eq!((sheets(&shut, "Walkway"), named(&shut, "Walkway").open_edges.len()), (sheets(&s, "Walkway"), 0));
}

/// What somebody chose of an edge of a room and of a platform stays with that side.
#[test]
fn held_and_open_by_hand_survive_a_new_corner_a_split_and_a_copy() {
    let walkway = made(&[deck(), vec![open_room("Walkway", 0.0, &[rect("p1", [-10.0, 0.0, 10.0, 10.0], 0.0, 9.0)])]].concat());
    // The side toward +x of each, at x `x1`, from y `y0` to `y1`.
    for (name, s, [x0, y0, x1, y1], open, off) in [("Walkway", walkway, [-10.0, 0.0, 10.0, 10.0], true, -30.0), ("Stage", hall(true, &[stage()]), [-5.0, -5.0, 5.0, 5.0], false, 12.0)] {
        let s = then(&s, &edge(name, "p1.1", open));
        assert_eq!(chosen_edges(&named(&s, name)), [Text::from("p1.1")], "{name}");
        // A corner more on the side before it, so that it gets the next number.
        let drawn = format!(
            r#"{{"op":"reshapeRoom","args":["@{name}",{{"seen":{{"kind":"pieces","pieces":[{{"id":"p1","outline":[{{"at":[{x0},{y0}]}},{{"at":[0,{}]}},{{"at":[{x1},{y0}]}},{{"at":[{x1},{y1}]}},{{"at":[{x0},{y1}]}}],"floor":{{"z":0,"x":0,"y":0}},"ceiling":{{"z":9,"x":0,"y":0}}}}]}}}}]}}"#,
            y0 - 2.0
        );
        let now = then(&s, &drawn);
        assert_eq!(chosen_edges(&named(&now, name)), [Text::from("p1.2")], "{name}");
        is_sound(name, &now);
        // Cut across it: it goes on in both halves, and no other side of them is so.
        let mid = (y0 + y1) / 2.0;
        let two = then(&s, &format!(r#"{{"op":"splitRoom","args":["@{name}",[[-30,{mid}],[30,{mid}]]]}}"#));
        is_sound(name, &two);
        let halves: Vec<Text> = two.companion().rooms.as_ref().unwrap().rooms.iter().filter(|(_, r)| r.name != *"Hall").map(|(k, _)| k.clone()).collect();
        assert_eq!(halves.len(), 2, "{name}");
        let what = if open { Holds::Open } else { Holds::Barrier };
        for k in &halves {
            let on = |e: &RoomEdge| (e.a[0] - x1).abs() < 0.2 && (e.b[0] - x1).abs() < 0.2;
            let l = room_edges(two.design(), two.companion(), k).unwrap();
            assert!(l.iter().any(on) && l.iter().all(|e| (e.holds == what) == on(e)), "{name}: {:?}", l.iter().map(|e| (&e.key, e.holds)).collect::<Vec<_>>());
        }
        let copied = then(&s, &format!(r#"{{"op":"duplicateRooms","args":[["@{name}"],{}]}}"#, at(off, 0.0, 0.0)));
        let copy = named(&copied, &format!("{name} 2"));
        assert_eq!(chosen_edges(&copy), [Text::from("p1.1")], "{name}");
        assert_eq!(sheets(&copied, &format!("{name} 2")).contains(&"p1.1".to_owned()), !open, "{name}");
        is_sound(name, &copied);
    }
}

/// A platform's edges are its own matter: the room beside keeps its rail and its very parts, and a room that is no platform is held all round where people float, as before.
#[test]
fn no_other_room_changes() {
    let gallery = open_room("Gallery", 12.0, &[rect("p1", [20.0, -5.0, 28.0, 5.0], 0.0, 8.0)]);
    // No walls, or those would keep people in the gallery.
    let s = hall_like(r#","surfaces":{"floor":"plain","walls":"none","ceiling":"none"}"#, &[stage(), gallery]);
    assert_eq!(sheets(&s, "Gallery"), ["p1.3"]);
    let parts = |s: &State| -> Vec<Arc<Part>> { named(s, "Gallery").parts.iter().filter_map(|p| s.design().parts.held(p.part?).cloned()).collect() };
    let now = then(&s, &edge("Stage", "all", false));
    let (a, b) = (parts(&s), parts(&now));
    assert!(a.len() == b.len() && a.iter().zip(&b).all(|(x, y)| Arc::ptr_eq(x, y)));
    assert_eq!(holds(&now, "Gallery"), holds(&s, "Gallery"));

    let deck = [open_room("Deck", 10.0, &[rect("p1", [-5.0, -5.0, 5.0, 5.0], 0.0, 9.0)]), r#"{"op":"keepInside","args":["@Deck","@Hall"]}"#.to_owned()];
    let s = hall(true, &deck);
    assert_eq!((sheets(&s, "Deck").len(), answers(&s, "Deck")), (4, vec![Holds::Barrier; 4]));
}

/// The room that Hull Interior makes at a place in the first part, as the app makes it.
fn hull_interior(shape: &str, place: Vec3) -> State {
    let hull = format!(r#"{{"op":"addPartOfType","args":["Hull",{{"faces":{{"shapes":[{shape}]}}}}]}}"#);
    let bare = made(&[hull]);
    let p = propose_room(bare.design(), bare.companion(), &place).unwrap_or_else(|e| panic!("{shape}: {}", e.message));
    let (piece, f) = (&p.pieces[0], p.frame.unwrap());
    let slope = |s: &Slope| format!(r#"{{"z":{},"x":{},"y":{}}}"#, s.z, s.x, s.y);
    let Ceiling::Slope(top) = &piece.ceiling else { panic!("no slope") };
    let outline: Vec<String> = piece.outline.iter().map(|c| format!(r#"{{"at":{:?}}}"#, c.at)).collect();
    let piece = format!(r#"{{"id":"p1","outline":[{}],"floor":{},"ceiling":{}}}"#, outline.join(","), slope(&piece.floor), slope(top));
    let seen = format!(r#"{{"kind":"hull","ids":[{}],"at":[0,0,{}]}}"#, bare.design().parts.iter().next().unwrap().id, place[2] - f[11]);
    then(&bare, &format!(r#"{{"op":"makeRoom","args":[{{"seen":{seen},"walked":{{"kind":"pieces","pieces":[{piece}]}},"frame":{f:?}}},{{"name":"Inside","surfaces":{{"floor":"none","walls":"none","ceiling":"none"}}}}]}}"#))
}

/// Everybody who runs at the edges of a room, at the middle and near the ends of each, square to it and more and more along it, and goes on pushing: the first place where one is out of it. A tick is a hundredth of a
/// second. The largest body gains 0.0067 ft on each tick's way, up to 0.32 ft, and begins again where it is stopped (Preview, a player 7.5 ft tall).
fn runs_out(s: &State, name: &str, is_out: &dyn Fn(&Vec3) -> bool) -> Option<Vec3> {
    let d = s.design();
    let edges = room_edges(d, s.companion(), &Text::from(key(s, name).as_str())).unwrap();
    for e in edges.iter().filter(|e| distance(&e.a, &e.b) > 0.3) {
        let along = unit_div_or_same(&sub(&e.b, &e.a));
        // About its middle, and near both ends.
        let near = f64::min(0.6 / distance(&e.a, &e.b), 0.3);
        for (tall, t) in [(2.0, 0.45), (2.95, 0.45), (2.95, near), (2.95, 1.0 - near)] {
            let foot = lerp(&e.a, &e.b, t);
            let over = |out: f64| add(&foot, &[along[1] * out, -along[0] * out, tall]);
            let side = if is_out(&over(0.05)) && !is_out(&over(-0.05)) { 1.0 } else { -1.0 };
            for slant in [0.0f64, 35.0, -35.0, 65.0, -65.0, 80.0, -80.0] {
                let (sin, cos) = slant.to_radians().sin_cos();
                let way: Vec3 = [side * along[1] * cos + along[0] * sin, -side * along[0] * cos + along[1] * sin, 0.0];
                let (mut at, mut step, mut stops) = (add_scaled(&over(0.0), &way, -f64::min(2.0 / cos, 4.0)), 0.0, 0);
                if is_out(&at) {
                    continue;
                }
                for _ in 0..600 {
                    step = f64::min(step + 0.0067, 0.32);
                    let to = add_scaled(&at, &way, step);
                    if path_blocked(d, &at, &to, flight_state()).unwrap() {
                        (step, stops) = (0.0, stops + 1);
                        if stops > 60 {
                            break;
                        }
                        continue;
                    }
                    at = to;
                    if is_out(&at) {
                        return Some(at);
                    }
                }
            }
        }
    }
    None
}

/// In the game an upright sheet by itself holds people only by chance: its rule lets one step in three through, and whoever pushes on is out.
#[test]
fn nobody_runs_out_of_a_room() {
    const BALL: &str = r#"{"shape":"sphere","args":[[0,0,0],40,48,24]}"#;
    const WEDGE: &str = r#"{"shape":"mesh","args":[[[-30,-45,-8],[30,-45,-8],[12,50,-6],[-12,50,-6],[-22,-45,12],[22,-45,12],[8,40,6],[-8,40,6]],[[3,2,1,0],[4,5,6,7],[0,1,5,4],[1,2,6,5],[2,3,7,6],[3,0,4,7]]]}"#;
    const BOX: &str = r#"{"shape":"box","args":[[-20,-40,-12],[20,40,12]]}"#;
    let walkway = made(&[deck(), vec![open_room("Inside", 0.0, &[rect("p1", [-10.0, 0.0, 10.0, 10.0], 0.0, 9.0)])]].concat());
    // Its inner side lies right over the middle of the hull's shape, past which the game lets nobody step square to it.
    let bent = r#"{"id":"p1","outline":[{"at":[-10,-15]},{"at":[10,-15]},{"at":[10,0]},{"at":[0,0]},{"at":[0,15]},{"at":[-10,15]}],"floor":{"z":0,"x":0,"y":0},"ceiling":{"z":9,"x":0,"y":0}}"#;
    let bent = made(&[hull("[-20,-40,-12]", "[20,40,0]"), hull("[-20,25,0]", "[20,40,22]"), open_room("Inside", 0.05, &[bent.to_owned()])]);
    let made = [("a bent deck", bent, true), ("a ball", hull_interior(BALL, [3.0, 2.0, -20.0]), false), ("a wedge", hull_interior(WEDGE, [1.0, 2.0, 0.0]), false), ("a box", hull_interior(BOX, [1.0, 2.0, 0.0]), false), ("a walkway", walkway, true)];
    for (what, s, by_sheets) in &made {
        assert!(!by_sheets || !sheets(s, "Inside").is_empty(), "{what} has no edge barriers");
        let out = |p: &Vec3| void_containing(s.design(), p, flight_state(), None, None).unwrap().is_none();
        let at = runs_out(s, "Inside", &out);
        assert!(at.is_none(), "{what}: out at {at:?}");
    }
    // A platform that is held, where people outside it float.
    let stage = then(&hall(true, &[stage()]), &edge("Stage", "all", false));
    let at = runs_out(&stage, "Stage", &|p| p[0].abs() > 5.0 || p[1].abs() > 5.0);
    assert!(at.is_none(), "a platform: out at {at:?}");
}
