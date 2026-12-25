// SPDX-License-Identifier: MIT
//! Lane 1's rarer shapes: walls cut at a hull, a hull's own inside, crawlspaces, tops held down, several lights in a room, walked spaces
//! changed by hand, and edges along a corridor and on a model.

use super::joints::{facing, list_of, standing};
use super::room_edits::{is_sound, key, made, named, part, then, told, top};
use super::rooms::{at, hull, rect, room};
use super::sound;
use crate::build::hull::kernel::signed_volume;
use crate::build::room_owned::{owned_states, OwnedState};
use crate::build::rooms::group_text;
use crate::checks::diagnostics_pathing::pathing_diagnostics;
use crate::companion::{InteriorLight, OwnedJob};
use crate::format::part_types::{MESH, ROOM, ROOM_VOID};
use crate::format::parts::PartId;
use crate::geometry::movement::path_blocked;
use crate::geometry::rasterise::mesh_tris;
use crate::geometry::state::flight_state;
use crate::geometry::voids::{is_inside_void, open_edges};
use crate::interior::checks::{interior_problems, unanswered};
use crate::mesh::{Mesh, MeshBuilder};
use crate::model::commands::{replace_geometry, ReplaceGeometryOpts};
use crate::model::edit::State;
use crate::model::transform::transform_faces;
use crate::vec3::{cross, length, sub, Vec3};
use std::sync::Arc;

fn mesh_of(s: &State, id: PartId) -> Arc<Mesh> {
    s.design().parts.held(id).unwrap().meshes().next().unwrap().clone()
}

fn with_mesh(s: &State, id: PartId, m: &Arc<Mesh>) -> State {
    State::new(replace_geometry(s.design(), id, m, &ReplaceGeometryOpts::default()).unwrap().0, s.companion().clone())
}

fn shifted(m: &Arc<Mesh>, by: Vec3) -> Arc<Mesh> {
    transform_faces(m, &[1.0, 0.0, 0.0, by[0], 0.0, 1.0, 0.0, by[1], 0.0, 0.0, 1.0, by[2], 0.0, 0.0, 0.0, 1.0]).unwrap()
}

/// Its problems, but for what is only said of a ship that isn't finished: these rooms have no doors.
fn found(s: &State) -> Vec<String> {
    interior_problems(s.design(), s.companion()).unwrap().into_iter().map(|p| p.id).filter(|id| **id != *"room-no-way-in").collect()
}

// ------------------------------------------------------------------ at the hull

#[test]
fn plain_walls_stop_at_the_hull() {
    // Its sides lean together: x is at most 15 - y / 2.
    let ship = r#"{"op":"addPartOfType","args":["Hull",{"faces":{"shapes":[{"shape":"extrude","args":[[[-20,-10],[20,-10],[10,10],[-10,10]],-6,20,"z"]}]}}]}"#;
    let s = made(&[ship.to_owned(), room("Hold", &at(0.0, 0.0, 0.0), &[rect("p1", [-15.0, -8.0, 15.0, 8.0], 0.0, 10.0)])]);
    let s = then(&s, r#"{"op":"setRoom","args":["@Hold",{"atHull":"trim"}]}"#);
    is_sound("a room wider than its hull", &s);
    let m = mesh_of(&s, part(&named(&s, "Hold"), OwnedJob::Surfaces));
    assert!(m.shape.pos.view().iter().all(|p| p[0].abs() <= 15.0 - p[1] / 2.0 + 0.02), "none of it is outside");
    let area: f64 = mesh_tris(&m).map(|t| length(&cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0]))) / 2.0).sum();
    // Two floors of 480 less a corner of 4 by 8 on each side; walls of 30, 22 and twice 8 by 10.
    assert!((area - (2.0 * 448.0 + 300.0 + 220.0 + 160.0)).abs() < 0.5, "{area}");
    let taller = then(&s, r#"{"op":"reshapeRoom","args":["@Hold",{"starter":"box","size":[30,16,12]}]}"#);
    is_sound("reshaped", &taller);
}

#[test]
fn plain_walls_stop_at_a_hull_with_drydocks_own_hole_in_it() {
    let ship = r#"{"op":"addPartOfType","args":["Hull",{"faces":{"shapes":[{"shape":"extrude","args":[[[-20,-10],[20,-10],[10,10],[-10,10]],-6,20,"z"]}]}}]}"#;
    let s = made(&[ship.to_owned(), room("Hold", &at(0.0, 0.0, 0.0), &[rect("p1", [-15.0, -8.0, 15.0, 8.0], 0.0, 10.0)])]);
    let s = then(&s, r#"{"op":"setRoom","args":["@Hold",{"atHull":"trim"}]}"#);
    let way = format!(r#"{{"op":"addEntrance","args":[{{"room":"@Hold","at":{},"outline":{}}},{{"by":"none"}}]}}"#, facing([0.0, 1.0], [0.0, -9.0, 0.0]), standing(4.0, 7.5));
    let s = then(&s, &way);
    assert!(!open_edges(&mesh_of(&s, PartId(1))).is_empty(), "the way out is cut through a hull of one skin");
    let inside = |s: &State, what: &str| {
        let m = mesh_of(s, part(&named(s, "Hold"), OwnedJob::Surfaces));
        let far = m.shape.pos.view().iter().map(|p| p[0].abs() - (15.0 - p[1] / 2.0)).fold(f64::NEG_INFINITY, f64::max);
        assert!(far <= 0.02, "{what}: its walls reach {far} ft out of the hull");
    };
    inside(&s, "with the way out");
    inside(&then(&s, r#"{"op":"reshapeRoom","args":["@Hold",{"starter":"box","size":[30,16,12]}]}"#), "made again");
    // The hull's inside can still be lined, and nobody is walled in by it.
    let line = r#"{"op":"makeRoom","args":[{"seen":{"kind":"hull","ids":[1],"at":[0,0,15]}},{"name":"Belly","line":true}]}"#;
    let lined = then(&s, line);
    // The lining is the Mesh part that goes down to the hull's own floor; the way out has a jamb of its own.
    let low = |id: PartId| mesh_of(&lined, id).shape.pos.view().iter().any(|p| p[2] < -5.0);
    let walls = lined.design().parts.iter().find(|p| p.ty == MESH && low(p.id)).unwrap().id;
    let rim = open_edges(&mesh_of(&lined, walls));
    assert!(!rim.is_empty() && rim.iter().flat_map(|e| [e.a, e.b]).all(|p| p[0].abs() < 2.01 && p[1] < -9.9 && p[2] > -0.01 && p[2] < 7.51), "open at the way out, which is cut through it, and nowhere else: {} edges", rim.len());
}

#[test]
fn a_hulls_own_inside_is_a_room_and_can_be_lined() {
    let ship = hull("[-20,-20,-6]", "[20,20,20]");
    let inside = |line: bool, z: f64| format!(r#"{{"op":"makeRoom","args":[{{"seen":{{"kind":"hull","ids":[1],"at":[0,0,3]}},"walked":{{"kind":"pieces","pieces":[{}]}}}},{{"name":"Belly","line":{line}}}]}}"#, rect("p1", [-18.0, -18.0, 18.0, 18.0], z, 18.0));
    let bare = made(std::slice::from_ref(&ship));
    assert!(told(&bare, &inside(false, -6.0)).iter().any(|n| n.contains("take the light from outside")));
    let s = then(&bare, &inside(false, -6.0));
    is_sound("the hull's inside", &s);
    let lined = then(&bare, &inside(true, -5.95));
    is_sound("lined", &lined);
    let walls = lined.design().parts.iter().find(|p| p.ty == MESH).unwrap().id;
    let m = mesh_of(&lined, walls);
    assert!((signed_volume(&m) + 39.9 * 39.9 * 25.9).abs() < 0.1, "a box 0.05 ft inside the hull's, seen from inside: {}", signed_volume(&m));
    assert_eq!(mesh_of(&lined, PartId(1)).shape.pos.view().iter().collect::<Vec<_>>(), mesh_of(&bare, PartId(1)).shape.pos.view().iter().collect::<Vec<_>>(), "the hull is as it was");
}

// ------------------------------------------------------------------ low

fn crawl(size: &str, crew: bool) -> String {
    format!(r#"{{"op":"makeRoom","args":[{{"starter":"box","size":{size}}},{{"name":"Duct","crawl":true,"crew":{crew}}}]}}"#)
}

#[test]
fn a_crawlspace_keeps_the_height_its_people_need() {
    let ship = made(&[hull("[-30,-30,-6]", "[30,30,20]")]);
    let s = then(&ship, &crawl("[8,20,2.95]", true));
    is_sound("for crew", &s);
    assert!((top(&s, "Duct") - 3.5).abs() < 1e-6, "{}", top(&s, "Duct"));
    assert!(told(&ship, &crawl("[8,20,2.95]", true)).iter().any(|n| n.contains("their heads show through") && n.contains("2.95 ft")));
    // A path along it: the game's own check speaks of the low ceiling, and the record answers it.
    let walk = r#"{"op":"addPartOfType","args":["PathWalk",{"from":[0,-6,1.5],"to":[0,6,1.5]}]}"#;
    let ids = |s: &State| {
        let all = pathing_diagnostics(s.design()).unwrap();
        let low = |l: &[crate::checks::problem::Problem]| l.iter().filter(|p| p.id == "low-headroom").count();
        (low(&all), low(&unanswered(s.design(), s.companion(), all.clone()).unwrap()))
    };
    let with = then(&s, walk);
    assert_eq!(ids(&with), (1, 0));
    let plain = then(&with, r#"{"op":"setRoom","args":["@Duct",{"crawl":false}]}"#);
    assert_eq!(ids(&plain), (1, 1), "an ordinary room that low is told");

    let s = then(&ship, &crawl("[8,20,2.2]", false));
    is_sound("for players", &s);
    assert!((top(&s, "Duct") - 2.0).abs() < 1e-6, "{}", top(&s, "Duct"));
    assert!(told(&ship, &crawl("[8,20,1.5]", false)).iter().any(|n| n.contains("1.5") && n.contains("players")));
    is_sound("lower than anyone", &then(&ship, &crawl("[8,20,1.5]", false)));
}

#[test]
fn tops_head_to_head_give_way_and_a_changed_one_does_not() {
    let below = room("Cabin", &at(0.0, 0.0, 0.0), &[rect("p1", [0.0, -6.0, 14.0, 6.0], 0.0, 11.0)]);
    let over = room("Attic", &list_of(&[1.0, 0.0, 0.0, 0.0, 0.0, -1.0, 0.0, 0.0, 0.0, 0.0, -1.0, 22.3, 0.0, 0.0, 0.0, 1.0]), &[rect("p1", [0.0, -6.0, 14.0, 6.0], 0.0, 11.0)]);
    let s = made(&[hull("[-20,-20,-6]", "[30,20,40]"), below.clone()]);
    let both = then(&s, &over);
    is_sound("head to head", &both);
    let low = mesh_of(&both, part(&named(&both, "Attic"), OwnedJob::Walked)).shape.pos.view().iter().map(|p| p[2]).fold(f64::INFINITY, f64::min);
    let (a, b) = (top(&both, "Cabin"), low);
    assert!((b - a - 1.0).abs() < 1e-6 && ((11.0 - a) - (b - 11.3)).abs() < 1e-6, "1 ft between, each as much: {a} {b}");
    // One the user shaped stays.
    let id = part(&named(&s, "Cabin"), OwnedJob::Walked);
    let m = shifted(&mesh_of(&s, id), [0.0, 0.0, 0.2]);
    let both = then(&with_mesh(&s, id, &m), &over);
    assert_eq!(mesh_of(&both, id).shape.pos.view().iter().collect::<Vec<_>>(), m.shape.pos.view().iter().collect::<Vec<_>>());
    assert!(!named(&both, "Attic").parts.is_empty());
}

// ------------------------------------------------------------------ lights

#[test]
fn each_light_area_has_a_part_and_a_walked_part_of_its_own() {
    let pieces = [rect("p1", [0.0, 0.0, 20.0, 16.0], 0.0, 10.0), rect("p2", [20.0, 0.0, 34.0, 16.0], 0.0, 10.0), rect("p3", [0.0, 0.0, 10.0, 16.0], 11.5, 20.0), rect("p4", [10.0, 0.0, 20.0, 16.0], 9.0, 20.0)];
    let light = |more: &str| format!(r#"{{"op":"setRoom","args":["@Lounge",{{"light":[{{"group":"Lounge","light":"Bright","sunlit":true,"pieces":null}}{more}]}}]}}"#);
    let areas = r#",{"group":"Den","light":"Dim","sunlit":false,"pieces":["p2"]},{"group":"Loft","light":"Dark","sunlit":false,"pieces":["p3"]}"#;
    let one = made(&[hull("[-10,-10,-6]", "[45,30,30]"), room("Lounge", &at(0.0, 0.0, 0.0), &pieces)]);
    is_sound("one light", &one);
    let s = then(&one, &light(areas));
    is_sound("three lights", &s);
    let group_at = |s: &State, p: Vec3| -> Vec<String> {
        let d = s.design();
        d.parts.iter().filter(|v| v.ty == ROOM_VOID && is_inside_void(d, v, &p, flight_state()).unwrap()).map(|v| group_text(v)).collect()
    };
    let at = |s: &State| [[6.0, 8.0, 2.963], [28.0, 8.0, 2.963], [5.0, 8.0, 14.4]].map(|p| group_at(s, p));
    let l = |x: &str| vec![x.to_owned()];
    assert_eq!(at(&s), [l("Lounge"), l("Den"), l("Loft")]);
    let rooms = |s: &State| s.design().parts.iter().filter(|p| p.ty == ROOM).count();
    assert_eq!((rooms(&one), rooms(&s)), (1, 3));
    assert_eq!(named(&s, "Lounge").light[1].light, InteriorLight::Dim);
    let bare = then(&s, r#"{"op":"setRoom","args":["@Lounge",{"surfaces":{"floor":"none","walls":"none","ceiling":"none"}}]}"#);
    is_sound("three lights and nothing to see", &bare);
    assert_eq!((rooms(&bare), at(&bare)), (3, [l("Lounge"), l("Den"), l("Loft")]));
    let back = then(&s, &light(""));
    is_sound("one light again", &back);
    assert_eq!(rooms(&back), 1);
    is_sound("the pieces the areas named are gone", &then(&s, r#"{"op":"reshapeRoom","args":["@Lounge",{"starter":"box","size":[20,16,10]}]}"#));
}

// ------------------------------------------------------------------ what the answer says

#[test]
fn pieces_that_only_touch_and_high_steps_are_told() {
    let ship = made(&[hull("[-10,-10,-6]", "[50,50,30]")]);
    let pair = |b: [f64; 4], z: f64| room("Pair", &at(0.0, 0.0, 0.0), &[rect("p1", [0.0, 0.0, 16.0, 16.0], 0.0, 10.0), rect("p2", b, z, z + 10.0)]);
    let says = |e: &str, text: &str| told(&ship, e).iter().any(|n| n.contains(text));
    // Touching at a corner, they can't share a shell.
    let apart = pair([16.0, 16.0, 32.0, 32.0], 0.0);
    is_sound("touching at a corner", &then(&ship, &apart));
    assert!(says(&apart, "2 separate parts"));
    // 1 m is over a body's middle, 0.8 m isn't.
    for (z, high) in [(3.2808, true), (2.6247, false)] {
        let e = pair([16.0, 0.0, 32.0, 16.0], z);
        is_sound(&format!("a step of {z} ft"), &then(&ship, &e));
        assert_eq!((says(&e, "People can't step up that far"), says(&e, "separate")), (high, false), "{z}");
    }
}

// ------------------------------------------------------------------ changed by hand

#[test]
fn what_no_longer_fits_and_shells_in_one_part_are_told() {
    let s = made(&[hull("[-40,-40,-6]", "[40,40,30]"), r#"{"op":"makeRoom","args":[{"starter":"box","size":[12,16,10]},{"name":"Cabin"}]}"#.to_owned()]);
    let id = part(&named(&s, "Cabin"), OwnedJob::Surfaces);
    let m = mesh_of(&s, id);
    // The wall at x 6 pushed out.
    let mut b = MeshBuilder::new(0, 0);
    for f in 0..m.faces() {
        let wall = m.shape.pos.view().iter_of(m.corners(f)).all(|p| p[0] == 6.0);
        for c in m.corners(f) {
            let p = m.shape.pos.view().at(c);
            b.corner(if wall { [6.7, p[1], p[2]] } else { *p }, *m.nrm.view().at(c), m.uv.at(c), m.trailer(c));
        }
        b.face(m.kind(f), m.attr(f), &[], None);
    }
    let s2 = with_mesh(&s, id, &b.finish(None));
    assert_eq!(found(&s2), Vec::<String>::new(), "it was made to fit this room");
    let s2 = then(&s2, r#"{"op":"reshapeRoom","args":["@Cabin",{"starter":"box","size":[12,16,13]}]}"#);
    assert_eq!(found(&s2), ["room-outgrown"]);
    is_sound("handed back", &then(&s2, r#"{"op":"letDrydockKeep","args":["@Cabin","surfaces","wall p1.1"]}"#));

    let id = part(&named(&s, "Cabin"), OwnedJob::Walked);
    let m = mesh_of(&s, id);
    let mut b = MeshBuilder::new(0, 0);
    b.copy_faces(&m, 0..m.faces());
    b.copy_faces(&shifted(&m, [3.0, 2.0, 1.0]), 0..m.faces());
    let twice = with_mesh(&s, id, &b.finish(None));
    assert!(found(&twice).contains(&"walked-stacked".to_owned()), "{:?}", found(&twice));
    assert!(owned_states(twice.design(), twice.companion(), &key(&twice, "Cabin")).unwrap().iter().any(|x| x.state == OwnedState::Edited));
    is_sound("fitted again", &then(&twice, r#"{"op":"refitWalked","args":["@Cabin"]}"#));
}

// ------------------------------------------------------------------ edges elsewhere

fn rails(s: &State, name: &str) -> Vec<String> {
    let mut out: Vec<String> = named(s, name).parts.iter().filter(|p| p.job == OwnedJob::Edge && p.part.is_some()).map(|p| p.key.to_string()).collect();
    out.sort();
    out
}

/// A hull's top at z 0, and a block on it far off, so that the ship's box reaches over it.
fn top_of_a_hull() -> Vec<String> {
    vec![hull("[-40,-30,-10]", "[40,30,0]"), hull("[-40,20,0]", "[40,30,20]")]
}

#[test]
fn a_corridor_on_a_hull_has_rails_round_it() {
    let run = format!(r#"{{"op":"makeRoom","args":[{{"seen":{{"kind":"run","run":{{"start":[0,0,0],"legs":[{{"id":"l1","to":[20,0,0]}},{{"id":"l2","to":[20,16,0]}}],"closed":false,"width":6,"height":9}}}},"frame":{}}},{{"name":"Pier","corridor":true,"surfaces":{{"floor":"plain","walls":"none","ceiling":"none"}}}}]}}"#, at(-10.0, -20.0, 0.0));
    let s = made(&[top_of_a_hull(), vec![run]].concat());
    is_sound("a pier", &s);
    // The game takes the walked space into the hull it stands on, as three outlines at right angles: the inner corner of the bend is solid.
    assert_eq!(rails(&s, "Pier"), ["l1.right", "l1.start", "l2.end", "l2.right"]);
    let open = then(&s, r#"{"op":"setRoomEdge","args":["@Pier","l1.start",true]}"#);
    is_sound("one end open", &open);
    assert_eq!(rails(&open, "Pier").len(), 3);
}

/// A closed box 2 m high: its walked space ends under its ceiling, not 3.2 m over its floor in whatever stands on it.
#[test]
fn a_walked_space_fitted_to_a_low_box_stays_in_it() {
    let shape = r#"{"op":"addPartOfType","args":["Mesh",{"faces":{"shapes":[{"shape":"box","args":[[-8,-20,1],[8,-4,7.6]]}]}}]}"#.to_owned();
    let fit = r#"{"op":"makeRoom","args":[{"seen":{"kind":"parts","ids":[3]},"walked":{"kind":"fit","of":[3],"options":{"headroomFt":6.2336,"maxSlopeDeg":45,"insetFt":0.6562,"floorFt":0.2461,"sideFt":0.6562,"maxFaces":64},"pieces":[]}},{"name":"Den"}]}"#.to_owned();
    let s = made(&[top_of_a_hull(), vec![shape, fit]].concat());
    let b = crate::interior::extent::part_bounds(s.design().parts.held(part(&named(&s, "Den"), OwnedJob::Walked)).unwrap()).unwrap();
    assert!(b.min[2] < 1.5 && b.max[2] > 6.5 && b.max[2] < 7.6, "{:?} to {:?}", b.min, b.max);
}

#[test]
fn a_walked_space_fitted_between_two_slabs_is_railed() {
    let platform = r#"{"op":"addPartOfType","args":["Mesh",{"faces":{"shapes":[{"shape":"box","args":[[-8,-20,0],[8,-4,1]]},{"shape":"box","args":[[-8,-20,11],[8,-4,12]]}]}}]}"#.to_owned();
    let fit = r#"{"op":"makeRoom","args":[{"seen":{"kind":"parts","ids":[3]},"walked":{"kind":"fit","of":[3],"options":{"headroomFt":6.2336,"maxSlopeDeg":45,"insetFt":0.6562,"floorFt":0.2461,"sideFt":0.6562,"maxFaces":64},"pieces":[]}},{"name":"Stage"}]}"#.to_owned();
    let s = made(&[top_of_a_hull(), vec![platform, fit]].concat());
    is_sound("a platform", &s);
    let shut = |a: Vec3, b: Vec3| path_blocked(s.design(), &a, &b, flight_state()).unwrap();
    // Some sides are held by the hull, which the game takes the walked space into, 2 ft wider than it is and by pixels of half a meter.
    assert!(rails(&s, "Stage").len() >= 3, "{:?}", rails(&s, "Stage"));
    for out in [[10.0, -12.0, 4.0], [-10.0, -12.0, 4.0], [0.0, -22.0, 4.0], [0.0, -2.0, 4.0]] {
        assert!(shut([0.0, -12.0, 4.0], out), "{out:?}");
    }
    assert!(!shut([0.0, -12.0, 4.0], [4.0, -9.0, 4.0]));
    assert_eq!(sound(&then(&s, &format!(r#"{{"op":"moveRooms","args":[["@Stage"],{}]}}"#, at(5.0, 0.0, 0.0)))).unwrap(), Vec::<String>::new());
}

#[test]
fn rooms_stay_whole_across_hulls_by_default() {
    // Same tapered hull as plain_walls_stop_at_the_hull, without opting into trim: the room keeps its full 30x16x10 floor and walls.
    let ship = r#"{"op":"addPartOfType","args":["Hull",{"faces":{"shapes":[{"shape":"extrude","args":[[[-20,-10],[20,-10],[10,10],[-10,10]],-6,20,"z"]}]}}]}"#;
    let s = made(&[ship.to_owned(), room("Hold", &at(0.0, 0.0, 0.0), &[rect("p1", [-15.0, -8.0, 15.0, 8.0], 0.0, 10.0)])]);
    let m = mesh_of(&s, part(&named(&s, "Hold"), OwnedJob::Surfaces));
    assert!(m.shape.pos.view().iter().any(|p| p[0].abs() > 14.9 && p[1] > 7.9), "room corners stay intact by default");
    let area: f64 = mesh_tris(&m).map(|t| length(&cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0]))) / 2.0).sum();
    // Full 30x16 floor + ceiling (960) + 2*(30+16)*10 walls (920) = 1880.
    assert!((area - 1880.0).abs() < 0.5, "expected full room surface area 1880, got {area}");
}

#[test]
fn room_cut_mode_booleans_crossing_hull_and_heals_live() {
    // A hull beam cutting across the middle of a room, plus a larger enclosing outer hull that should stay untouched.
    let beam = hull("[-20,-3,-4]", "[20,3,4]");
    let outer = hull("[-40,-40,-12]", "[40,40,24]");
    let s = made(&[beam, outer, room("Hall", &at(0.0, 0.0, 0.0), &[rect("p1", [-8.0, -8.0, 8.0, 8.0], 0.0, 10.0)])]);
    let beam_id = PartId(1);
    let outer_id = PartId(2);
    let beam_orig = mesh_of(&s, beam_id);
    let outer_orig = mesh_of(&s, outer_id);
    let orig_vol = signed_volume(&beam_orig);

    // Switch room to live Cut mode: carves the crossing beam, leaves the wholly-enclosing outer hull untouched.
    let cut = then(&s, r#"{"op":"setRoom","args":["@Hall",{"atHull":"cut"}]}"#);
    let beam_cut = mesh_of(&cut, beam_id);
    assert!(open_edges(&beam_cut).is_empty(), "cut hull stays closed");
    assert!(signed_volume(&beam_cut) < orig_vol - 100.0, "beam volume should shrink where room cut through it ({} vs {})", signed_volume(&beam_cut), orig_vol);
    assert_eq!(mesh_of(&cut, outer_id).faces(), outer_orig.faces(), "wholly enclosing outer hull is untouched");

    // Moving the room heals the old pocket and cuts at the new spot.
    let moved = then(&cut, &format!(r#"{{"op":"moveRooms","args":[["@Hall"],{}]}}"#, at(4.0, 0.0, 0.0)));
    let beam_moved = mesh_of(&moved, beam_id);
    assert!(open_edges(&beam_moved).is_empty(), "moved cut hull stays closed");
    assert!((signed_volume(&beam_moved) - signed_volume(&beam_cut)).abs() < 1.0, "shifted cut removes same volume");

    // Duplicating the cut hull heals the room cutout on the copy while leaving the original cut.
    let duped = then(&moved, &format!(r#"{{"op":"duplicatePart","args":[{},{}]}}"#, beam_id.0, at(0.0, 50.0, 0.0)));
    let copy_id = duped.design().parts.iter().find(|p| p.ty == crate::format::part_types::HULL && p.id != beam_id && p.id != outer_id).unwrap().id;
    assert_eq!(mesh_of(&duped, copy_id).faces(), beam_orig.faces(), "duplicated hull has room cut healed");
    assert!((signed_volume(&mesh_of(&duped, copy_id)) - orig_vol).abs() < 0.1);

    // Switching back to Whole heals the beam back to its exact original mesh.
    let whole = then(&moved, r#"{"op":"setRoom","args":["@Hall",{"atHull":"whole"}]}"#);
    let beam_healed = mesh_of(&whole, beam_id);
    assert_eq!(beam_healed.faces(), beam_orig.faces(), "switching back to whole restores exact face count");
    assert!((signed_volume(&beam_healed) - orig_vol).abs() < 0.01, "switching back to whole restores exact volume");

    // Removing a room in Cut mode also heals the hull cleanly.
    let removed = then(&cut, r#"{"op":"removeRoom","args":["@Hall"]}"#);
    let beam_after_del = mesh_of(&removed, beam_id);
    assert_eq!(beam_after_del.faces(), beam_orig.faces(), "removing room restores original hull faces");
    assert!((signed_volume(&beam_after_del) - orig_vol).abs() < 0.01);
}
