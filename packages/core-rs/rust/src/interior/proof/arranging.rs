// SPDX-License-Identifier: MIT
//! A case for each rule of arranging what stands in a room (arrange.rs, contact.rs).

use super::following::{crate_at, key, with};
use super::kit::{also, at, axes, door, made, room, rooms, says, ship};
use super::rooms::{lean, rect};
use super::{after, edits_of, empty_ship};
use crate::build::place_props::{LibraryInput, PlacePropsCommand};
use crate::build::prop_update::UpdatePropsCommand;
use crate::build::rooms::group_text;
use crate::checks::geometry_checks::{operator_loc, screen_center};
use crate::companion::placed_props::placed_props_of;
use crate::companion::{Companion, OwnedJob, PropLibrary, Rec, Text};
use crate::format::parts::PartId;
use crate::geometry::rasterise::{mesh_tris, tri_normal};
use crate::interior::contact::{highest_under, hit, rest, Body, Spot};
use crate::interior::contents::owners;
use crate::interior::extent::{part_bounds, turned};
use crate::interior::solids::{solidity_of, Solidity};
use crate::js::json::parse;
use crate::js::map::JsMap;
use crate::model::edit::{read_list, Budget, Command, Cx, Edit, Op, State};
use crate::model::mat4::{apply_point, invert_affine, multiply, Mat4};
use crate::vec3::{box_of, distance, dot, Bounds, Vec3};
use std::sync::Arc;

const UP: Vec3 = [0.0, 0.0, 1.0];

fn cabin(more: &[String]) -> State {
    let mut edits = vec![made("box", "Cabin", [40.0, 30.0, 14.0], &at([0.0; 3]))];
    edits.extend_from_slice(more);
    ship([-60.0, -60.0, -20.0], [90.0, 60.0, 40.0], &edits)
}

fn mesh(lo: Vec3, hi: Vec3) -> String {
    format!(r#"{{"op":"addPartOfType","args":["Mesh",{{"faces":{{"shapes":[{{"shape":"box","args":[{lo:?},{hi:?}]}}]}}}},{{}},{{"group":"Cabin"}}]}}"#)
}

fn points(s: &State, id: PartId) -> Vec<Vec3> {
    s.design().parts.held(id).unwrap().meshes().flat_map(|m| m.shape.pos.view().iter().copied().collect::<Vec<_>>()).collect()
}

/// The box round a part along a frame's axes, from its origin.
fn box_in(s: &State, id: PartId, frame: &Mat4) -> Bounds {
    let to = invert_affine(frame).unwrap();
    box_of(&points(s, id).iter().map(|p| apply_point(&to, p)).collect::<Vec<_>>()).unwrap()
}

fn bounds(s: &State, id: PartId) -> Bounds {
    part_bounds(s.design().parts.held(id).unwrap()).unwrap()
}

/// Every triangle faces the way its corners' normals say.
fn lit_right(s: &State, id: PartId) -> bool {
    let p = s.design().parts.held(id).unwrap();
    p.meshes().all(|m| mesh_tris(m).enumerate().all(|(i, t)| m.nrm.view().tri(i as u32).iter().all(|n| dot(n, &tri_normal(&t)) > 0.99)))
}

fn place_on(id: PartId, on: &str) -> String {
    format!(r#"{{"op":"placeOn","args":[[{}],{on}]}}"#, id.0)
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.005
}

#[test]
fn a_crate_stands_on_floors_walls_and_ceilings() {
    // 4 wide, 2 deep and 3 high, over the floor.
    let (s, id) = with(&cabin(&[]), &mesh([1.0, 2.0, 5.0], [5.0, 4.0, 8.0]));
    let down = also(&s, &place_on(id, r#"{"room":"$Cabin","side":"floor"}"#));
    let b = bounds(&down, id);
    assert!(near(b.min[2], 0.0) && near(b.min[0], 1.0) && near(b.max[1], 4.0) && lit_right(&down, id));
    // There already, nothing changes.
    assert!(also(&down, &place_on(id, r#"{"room":"$Cabin","side":"floor"}"#)).same(&down));
    let up = also(&s, &place_on(id, r#"{"room":"$Cabin","side":"ceiling"}"#));
    assert!(near(bounds(&up, id).max[2], 14.0) && near(bounds(&up, id).min[0], 1.0));
    // On a wall the side nearest it goes flat against it, at the height it had: from a heading 30 degrees off as well.
    let (c, k) = (30f64.to_radians().cos(), 30f64.to_radians().sin());
    let aslant = also(&s, &format!(r#"{{"op":"transformParts","args":[[{}],{:?}]}}"#, id.0, axes([c, k, 0.0], [-k, c, 0.0], UP, [0.0; 3])));
    for from in [&s, &aslant] {
        let on = (0..4).map(|i| also(from, &place_on(id, &format!(r#"{{"room":"$Cabin","side":"p1.{i}"}}"#)))).collect::<Vec<_>>();
        for w in &on {
            let b = bounds(w, id);
            assert!(near(b.min[2], 5.0) && near(b.max[2], 8.0) && lit_right(w, id), "{b:?}");
            assert!([b.min[0] + 20.0, 20.0 - b.max[0], b.min[1] + 15.0, 15.0 - b.max[1]].iter().any(|x| near(*x, 0.0)), "{b:?}");
        }
    }
}

/// Where nothing is drawn, the pointer still names a place on the room's own floor, wall or ceiling.
#[test]
fn a_place_on_a_rooms_side_takes_the_crate_there() {
    let (s, id) = with(&cabin(&[]), &mesh([1.0, 2.0, 5.0], [5.0, 4.0, 8.0]));
    let on = |side: &str, p: Vec3| bounds(&also(&s, &place_on(id, &format!(r#"{{"room":"$Cabin","side":"{side}","at":{p:?}}}"#))), id);
    // A hair under the floor and over the ceiling, as a pointer's place may be.
    let down = on("floor", [-8.0, -6.0, -1e-6]);
    assert!(near(down.min[2], 0.0) && near(down.min[0], -10.0) && near(down.max[0], -6.0) && near(down.min[1], -7.0), "{down:?}");
    let up = on("ceiling", [-8.0, -6.0, 14.0 + 1e-6]);
    assert!(near(up.max[2], 14.0) && near(up.min[0], -10.0), "{up:?}");
    // On the wall at y = 15 its back's middle is at the place itself.
    let wall = on("p1.2", [-8.0, 15.0, 6.0]);
    assert!(near(wall.max[1], 15.0) && near((wall.min[0] + wall.max[0]) / 2.0, -8.0) && near((wall.min[2] + wall.max[2]) / 2.0, 6.0), "{wall:?}");
    // The middle of the thing itself is where it goes without a place.
    assert_eq!(on("floor", [3.0, 3.0, 6.5]), bounds(&also(&s, &place_on(id, r#"{"room":"$Cabin","side":"floor"}"#)), id));
}

#[test]
fn in_a_leaning_hall_down_is_its_own_and_a_slope_keeps_the_heading() {
    let hall = after(&empty_ship().unwrap(), lean()).unwrap();
    let frame = room(&hall, "Hall").frame;
    let (s, id) = with(&hall, &crate_at(apply_point(&frame, &[-5.0, 9.0, 5.0]), ""));
    let flat = also(&s, &place_on(id, r#"{"room":"$Hall","side":"floor"}"#));
    let b = box_in(&flat, id, &frame);
    // It was upright in the ship, so it is turned with the hall and is a foot high there.
    assert!(near(b.min[2], 0.0) && near(b.max[2], 1.0) && near(b.max[1] - b.min[1], 1.0), "{b:?}");
    // The far strip of its floor slopes along its x.
    let over = also(&flat, &format!(r#"{{"op":"transformParts","args":[[{}],{:?}]}}"#, id.0, at(turned(&frame, &[0.0, 13.0, 6.0]))));
    let slope = also(&over, &place_on(id, r#"{"room":"$Hall","side":"floor"}"#));
    let k = 0.1f64.atan();
    let tilted = multiply(&frame, &axes([k.cos(), 0.0, k.sin()], [0.0, 1.0, 0.0], [-k.sin(), 0.0, k.cos()], [0.0, 0.0, 1.4]));
    let b = box_in(&slope, id, &tilted);
    assert!(near(b.min[2], 0.0) && near(b.max[2], 1.0) && near(b.max[0] - b.min[0], 1.0) && lit_right(&slope, id), "{b:?}");
    // And upright again on the level floor: the lean isn't kept.
    let back = also(&also(&slope, &format!(r#"{{"op":"transformParts","args":[[{}],{:?}]}}"#, id.0, at(turned(&frame, &[0.0, -13.0, 3.0])))), &place_on(id, r#"{"room":"$Hall","side":"floor"}"#));
    let b = box_in(&back, id, &frame);
    assert!(near(b.min[2], 0.0) && near(b.max[2], 1.0) && near(b.max[0] - b.min[0], 1.0), "{b:?}");
}

#[test]
fn on_a_round_floor_a_thing_stands_by_the_down_there() {
    let edits = [
        r#"{"op":"addPartOfType","args":["Hull",{"faces":{"shapes":[{"shape":"sphere","args":[[0,0,0],45,48,24]}]}}]}"#.to_owned(),
        format!(r#"{{"op":"makeRoom","args":[{{"starter":"box","size":[30,30,10],"frame":{:?}}},{{"name":"Den","gravity":[{{"mode":"on","down":{{"kind":"point","at":[0,0,40],"to":"out"}},"middle":"nobody","pieces":null}}]}}]}}"#, at([0.0, 0.0, -20.0])),
    ];
    let s = edits.iter().fold(empty_ship().unwrap(), |s, e| also(&s, e));
    for x in [-12.0, 0.0, 12.0] {
        let (s, id) = with(&s, &crate_at([x, 0.0, -15.0], ""));
        let to = crate::interior::arrange::up_at(s.design(), s.companion(), Some(&key(&s, "Den")), &[x, 0.0, -19.0]).unwrap();
        // Up is toward the middle, to within half a patch.
        let d = distance(&[x, 0.0, -19.0], &[0.0, 0.0, 20.0]);
        assert!(dot(&to, &[-x / d, 0.0, 39.0 / d]) > 11f64.to_radians().cos(), "{to:?}");
        let on = also(&s, &place_on(id, r#"{"room":"$Den","side":"floor"}"#));
        assert!(near(bounds(&on, id).min[2], -20.0), "{:?}", bounds(&on, id));
    }
}

/// In a ball every place of the inside is floor: what is put there has its foot on the shell and its top toward the middle.
#[test]
fn a_crate_stands_anywhere_in_a_ball() {
    let s = ship([-60.0, -60.0, -20.0], [60.0, 60.0, 80.0], &[made("ball", "Cabin", [60.0; 3], &at([0.0; 3]))]);
    let middle = [0.0, 0.0, 30.0];
    let (s, id) = with(&s, &crate_at([0.0, 0.0, 10.0], ""));
    for way in [[0.0, 0.0, -1.0], [0.6, 0.0, -0.8], [0.0, 1.0, 0.0], [-0.6, 0.0, 0.8], [0.0, 0.0, 1.0]] {
        let there: Vec3 = std::array::from_fn(|k| middle[k] + 30.0 * way[k]);
        let on = also(&s, &place_on(id, &format!(r#"{{"room":"$Cabin","side":"floor","at":{there:?}}}"#)));
        let far: Vec<f64> = points(&on, id).iter().map(|p| dot(&crate::vec3::sub(p, &middle), &way)).collect();
        let (low, high) = far.iter().fold((f64::NEG_INFINITY, f64::INFINITY), |(l, h), x| (l.max(*x), h.min(*x)));
        // The shell is of flat areas, so it is a little nearer than the round ball, and leans by less than half of one.
        assert!(low < 30.05 && low > 28.5, "{way:?}: its foot is {low} ft out");
        assert!((low - high - 1.0).abs() < 0.3, "{way:?}: {low} to {high}");
        assert!(lit_right(&on, id));
    }
}

/// A room of points, lines and areas has the floor, the walls and the ceiling it had as an outline.
#[test]
fn a_crate_stands_in_a_body_as_it_did_in_the_room_it_was() {
    let (s, id) = with(&cabin(&[]), &mesh([1.0, 2.0, 5.0], [5.0, 4.0, 8.0]));
    let body = also(&s, r#"{"op":"roomToBody","args":["$Cabin"]}"#);
    for (side, p) in [("floor", [-8.0, -6.0, 0.0]), ("ceiling", [-8.0, -6.0, 14.0])] {
        let on = |s: &State| bounds(&also(s, &place_on(id, &format!(r#"{{"room":"$Cabin","side":"{side}","at":{p:?}}}"#))), id);
        let (was, now) = (on(&s), on(&body));
        assert!((0..3).all(|k| near(was.min[k], now.min[k]) && near(was.max[k], now.max[k])), "{side}: {was:?}, {now:?}");
    }
    // Its walls have names of their own, which its sides say.
    let sides = crate::interior::arrange::room_sides(&room(&body, "Cabin")).unwrap();
    let wall = sides.iter().find(|x| x.tris.iter().flatten().all(|q| near(q[1], 15.0))).unwrap();
    let on = bounds(&also(&body, &place_on(id, &format!(r#"{{"room":"$Cabin","side":"{}","at":[-8,15,6]}}"#, wall.side))), id);
    assert!(near(on.max[1], 15.0) && near((on.min[2] + on.max[2]) / 2.0, 6.0), "{on:?}");
}

/// A room made of a model has no sides of its own by name but its floor and ceiling; on its walls a thing goes by the model's face.
#[test]
fn a_crate_stands_and_hangs_in_a_room_from_a_model() {
    // Four slabs: a floor, a ceiling and two walls, all of one part.
    let model = r#"{"op":"addPartOfType","args":["Mesh",{"faces":{"shapes":[{"shape":"box","args":[[-20,-15,-1],[20,15,0]]},{"shape":"box","args":[[-20,-15,14],[20,15,15]]},{"shape":"box","args":[[-20,15,-1],[20,16,15]]},{"shape":"box","args":[[-20,-16,-1],[20,-15,15]]}]}}]}"#;
    let (s, shell) = with(&ship([-60.0, -60.0, -20.0], [60.0, 60.0, 40.0], &[]), model);
    let s = also(&s, &format!(r#"{{"op":"makeRoom","args":[{{"seen":{{"kind":"parts","ids":[{}]}}}},{{"name":"Cabin"}}]}}"#, shell.0));
    let (s, id) = with(&s, &crate_at([3.0, 2.0, 6.0], ""));
    let on = |surface: &str| bounds(&also(&s, &place_on(id, surface)), id);
    assert!(near(on(r#"{"room":"$Cabin","side":"floor"}"#).min[2], 0.0));
    assert!(near(on(r#"{"room":"$Cabin","side":"ceiling"}"#).max[2], 14.0));
    let m = s.design().parts.held(shell).unwrap().meshes().next().unwrap().clone();
    let face = (0..m.faces()).find(|f| m.shape.pos.view().tris_of(m.tris(*f)).all(|t| t.iter().all(|p| near(p[1], 15.0)) && tri_normal(&t.map(|p| *p))[1] < 0.0)).unwrap();
    let b = on(&format!(r#"{{"part":{},"face":{face},"at":[3,15,6]}}"#, shell.0));
    assert!(near(b.max[1], 15.0) && near((b.min[2] + b.max[2]) / 2.0, 6.0), "{b:?}");
}

/// A ledge along a wall is floor as the room's is, with the wall over it.
#[test]
fn a_crate_stands_on_a_ledge_and_under_it() {
    let two = format!(r#"{{"op":"makeRoom","args":[{{"seen":{{"kind":"pieces","pieces":[{},{}]}}}},{{"name":"Cabin"}}]}}"#, rect("p1", [0.0, 0.0, 10.0, 12.0], 0.0, 14.0), rect("p2", [10.0, 0.0, 20.0, 12.0], 5.0, 14.0));
    let (s, id) = with(&ship([-20.0, -20.0, -10.0], [40.0, 40.0, 30.0], &[two]), &crate_at([5.0, 6.0, 8.0], ""));
    let on = |p: Vec3| bounds(&also(&s, &place_on(id, &format!(r#"{{"room":"$Cabin","side":"floor","at":{p:?}}}"#))), id);
    assert!(near(on([15.0, 6.0, 5.0]).min[2], 5.0));
    assert!(near(on([5.0, 6.0, 0.0]).min[2], 0.0));
}

/// Up is asked for at each move of the pointer: where a room has one way up, the quick answer is the one that looking for the nearest part gives.
#[test]
fn up_is_one_way_all_through_a_plain_room() {
    let s = cabin(&[]);
    let k = key(&s, "Cabin");
    for p in [[0.0, 0.0, 0.5], [19.9, 14.9, 13.5], [30.0, 0.0, 5.0]] {
        assert_eq!(crate::interior::arrange::up_at(s.design(), s.companion(), Some(&k), &p).unwrap(), UP);
    }
}

#[test]
fn a_base_over_a_step_rests_on_the_higher_side_and_beside_what_is_tall() {
    let two = format!(r#"{{"op":"makeRoom","args":[{{"seen":{{"kind":"pieces","pieces":[{},{}]}}}},{{"name":"Cabin"}}]}}"#, rect("p1", [0.0, 0.0, 10.0, 12.0], 0.0, 10.0), rect("p2", [10.0, 0.0, 20.0, 12.0], 0.75, 10.0));
    let s = ship([-20.0, -20.0, -10.0], [40.0, 40.0, 30.0], &[two]);
    let (s, id) = with(&s, &mesh([8.0, 4.0, 3.0], [11.0, 6.0, 4.0]));
    let on = also(&s, &place_on(id, r#"{"room":"$Cabin","side":"floor"}"#));
    assert!(near(bounds(&on, id).min[2], 0.75), "{:?}", bounds(&on, id));
    // By hand: a face at 1 ft under a corner counts, one at 3 ft is a table beside, and one that only touches the border is out.
    let up = |x: f64, z: f64| [[x, -9.0, z], [x, 9.0, z], [x + 9.0, 0.0, z]];
    assert_eq!(highest_under(&[up(1.0, 1.0), up(0.0, 3.0), up(2.0, 1.2)], [-2.0; 2], [2.0; 2], 1.5), Some(1.0));
    assert_eq!(highest_under(&[up(2.0, 1.2)], [-2.0; 2], [2.0; 2], 1.5), None);
}

#[test]
fn a_stool_stands_on_a_table_and_what_cannot_be_is_said() {
    let (s, table) = with(&cabin(&[]), &mesh([0.0, 0.0, 0.0], [6.0, 4.0, 2.5]));
    let (s, stool) = with(&s, &mesh([10.0, 0.0, 0.0], [11.0, 1.0, 1.5]));
    let m = s.design().parts.held(table).unwrap().meshes().next().unwrap().clone();
    let top = (0..m.faces()).find(|f| m.tris(*f).all(|t| m.shape.pos.view().tri(t).iter().all(|p| p[2] == 2.5))).unwrap();
    let on = |part: PartId| format!(r#"{{"part":{},"face":{top},"at":[3,2,2.5]}}"#, part.0);
    let b = bounds(&also(&s, &place_on(stool, &on(table))), stool);
    assert!(near(b.min[2], 2.5) && near(b.min[0], 2.5) && near(b.min[1], 1.5), "{b:?}");
    let why = |edit: String| says(&s, &edit).err().expect("refused");
    assert!(why(place_on(table, &on(table))).contains("can't be put on it"));
    let (far, id) = with(&s, &mesh([50.0, 0.0, 0.0], [51.0, 1.0, 1.0]));
    assert!(says(&far, &place_on(id, r#"{"room":"$Cabin","side":"floor"}"#)).err().unwrap().contains("nothing of that surface"));
    let wall = room(&s, "Cabin").parts.iter().find_map(|p| p.part).unwrap();
    assert!(why(place_on(wall, &on(table))).contains("part of Cabin itself"));
}

#[test]
fn a_stated_foot_wins_over_the_box() {
    // A box from 0 to 2 whose foot is half a foot up: what is under it goes into the floor.
    let points: Vec<Vec3> = (0..8).map(|i| [0, 1, 2].map(|k| if i >> k & 1 == 0 { 0.0 } else { 2.0 })).collect();
    let body = |foot: Option<Mat4>| Body { points: &points, tris: &[], up: UP, back: None, foot };
    let on = Spot { at: [10.0, 0.0, 5.0], normal: UP };
    let by = |foot| rest(&body(foot), &on, &UP, false, &|_| vec![]).unwrap().matrix;
    assert_eq!(by(Some(at([0.0, 0.0, 0.5]))), at([10.0, 0.0, 4.5]));
    assert_eq!(by(None), at([9.0, -1.0, 5.0]));
    // A line through a seam meets the floor all the same.
    let floor = [[[0.0, 0.0, 0.0], [0.0, 4.0, 0.0], [4.0, 4.0, 0.0]], [[4.0, 4.0, 0.0], [4.0, 0.0, 0.0], [0.0, 0.0, 0.0]]];
    assert_eq!(hit(&floor, &[2.0, 2.0, 3.0], &[0.0, 0.0, -1.0]).map(|s| (s.at, s.normal)), Some(([2.0, 2.0, 0.0], UP)));
}

/// A console with a station attached, a screen, a name, and a block that stops people.
fn desk() -> (State, [PartId; 3]) {
    let (s, console) = with(&cabin(&[]), &mesh([2.0, 3.0, 0.0], [6.0, 5.0, 3.0]));
    let use_ = |kind: &str, ty: &str, place: &str| format!(r#"{{"op":"addUse","args":["$Cabin",{{"kind":"{kind}","type":"{ty}",{place},"attachTo":{}}}]}}"#, console.0);
    let (s, station) = with(&s, &use_("seat", "StationNavigator", r#""place":{"at":[4,-0.6,0],"facing":[0,1,0],"posture":"Stand"}"#));
    let (s, screen) = with(&s, &use_("screen", "StatusAlert", &format!(r#""at":{:?}"#, door([3.0, 2.95, 2.5], [0.0, -1.0, 0.0], UP))));
    let s = also(&s, &format!(r#"{{"op":"setSolid","args":[[{}],"block"]}}"#, console.0));
    (also(&s, &format!(r#"{{"op":"setPartName","args":[{},"Desk"]}}"#, console.0)), [console, station, screen])
}

#[test]
fn a_mirrored_desk_keeps_its_station_and_what_stops_people() {
    let (s, [console, station, screen]) = desk();
    let now = also(&s, &format!(r#"{{"op":"mirrorContents","args":[[{}],{{"room":"$Cabin","axis":"x"}}]}}"#, console.0));
    let flip = |p: Vec3| [-p[0], p[1], p[2]];
    let operator = |s: &State| operator_loc(s.design().parts.held(station).unwrap()).unwrap().unwrap();
    let middle = |s: &State| screen_center(s.design().parts.held(screen).unwrap()).unwrap();
    assert!(distance(&operator(&now), &flip(operator(&s))) < 1e-9 && distance(&middle(&now), &flip(middle(&s))) < 1e-9);
    assert!([console, station, screen].iter().all(|id| lit_right(&now, *id)));
    let block = |s: &State| {
        let id = room(s, "Cabin").parts.iter().find(|p| p.key.to_string() == format!("{console}.block")).and_then(|p| p.part).unwrap();
        bounds(s, id)
    };
    assert!(near(block(&now).min[0], -6.0) && near(block(&now).max[0], -2.0), "{:?}", block(&now));
    // Flipped again, all is where it was, and it still goes as one.
    let back = also(&now, &format!(r#"{{"op":"mirrorContents","args":[[{}],{{"at":[0,0,0],"normal":[2,0,0]}}]}}"#, console.0));
    assert!(points(&back, screen).iter().zip(points(&s, screen)).all(|(a, b)| distance(a, &b) < 1e-9));
    let gone = also(&now, &format!(r#"{{"op":"transformParts","args":[[{}],{:?}]}}"#, console.0, at([0.0, 3.0, 0.0])));
    assert!((operator(&gone)[1] - operator(&now)[1] - 3.0).abs() < 1e-9);
    // Moved with the Model tools, it takes along what stops people at it.
    assert!(near(block(&gone).min[1], block(&now).min[1] + 3.0), "{:?}", block(&gone));
}

#[test]
fn a_row_and_a_ring_copy_the_whole_set() {
    let (s, [console, station, _]) = desk();
    let count = |s: &State| s.design().parts.iter().count();
    // Along the wall at y = 15: to the right as one faces it is +x.
    let side = (0..4).find(|i| {
        let to = also(&s, &place_on(console, &format!(r#"{{"room":"$Cabin","side":"p1.{i}"}}"#)));
        near(bounds(&to, console).max[1], 15.0)
    });
    let row = also(&s, &format!(r#"{{"op":"arrayContents","args":[[{}],{{"line":{{"count":3,"step":[5,0,0]}},"along":{{"room":"$Cabin","side":"p1.{}"}}}}]}}"#, console.0, side.unwrap()));
    // Three parts and a block, twice more.
    assert_eq!(count(&row), count(&s) + 8);
    let named = |n: &str| row.companion().names.iter().find(|(_, x)| **x == *n).map(|(id, _)| *id);
    for (k, n) in ["Desk", "Desk 2", "Desk 3"].iter().enumerate() {
        let id = named(n).unwrap_or_else(|| panic!("no {n}"));
        assert!(near(bounds(&row, id).min[0], 2.0 + 5.0 * k as f64), "{n}: {:?}", bounds(&row, id));
        assert_eq!(solidity_of(row.design(), row.companion(), id).unwrap(), Solidity::Block);
        assert_eq!(room(&row, "Cabin").uses.iter().filter(|u| u.to == id).count(), 2);
    }
    // Four round a place before the desks: each operator is as far from the middle, and faces it.
    let ring = also(&s, &format!(r#"{{"op":"arrayContents","args":[[{}],{{"radial":{{"count":4,"through":[4,-8,0]}}}}]}}"#, console.0));
    let at_work: Vec<Vec3> = ring.design().parts.iter().filter(|p| p.ty == s.design().parts.held(station).unwrap().ty).map(|p| operator_loc(p).unwrap().unwrap()).collect();
    assert_eq!(at_work.len(), 4);
    assert!(at_work.iter().all(|p| (distance(p, &[4.0, -8.0, 0.0]) - 7.4).abs() < 1e-9), "{at_work:?}");
    // Refused as it is read already.
    let bare = edits_of(&format!(r#"[{{"op":"arrayContents","args":[[{}],{{"radial":{{"count":4}}}}]}}]"#, console.0));
    assert!(read_list(bare, &mut Budget::default()).err().unwrap().message.contains("through"));
}

#[test]
fn a_row_of_a_placed_prop_stays_linked() {
    let (lib, crate_) = with(&empty_ship().unwrap(), &mesh([0.0; 3], [1.0, 1.0, 1.0]));
    let library = PropLibrary { id: Text::from("a-library"), next: 1.0, props: Rec::new() };
    let lib = State::new(lib.design().clone(), Arc::new(Companion { library: Some(Arc::new(library)), ..(**lib.companion()).clone() }));
    let lib = also(&lib, &format!(r#"{{"op":"makeProp","args":["Crate",[{}]]}}"#, crate_.0));
    let prop = lib.companion().library.as_ref().unwrap().props.iter().next().unwrap().0.to_string();
    let placements = parse(&format!(r#"[{{"prop":"{prop}","matrix":{:?},"roomGroup":"Cabin"}}]"#, at([2.0, 2.0, 0.0]))).unwrap();
    let place = PlacePropsCommand { lib: LibraryInput { path: "crates.SoH".into(), design: lib.design().clone(), companion: lib.companion().clone(), whole: false }, placements, linked: true };
    let s = Command::one(Edit::internal(Arc::new(place))).run(&cabin(&[]), &mut Cx::default()).unwrap_or_else(|e| panic!("{}", e.message)).state;
    let first = placed_props_of(s.companion()).placed.values().next().unwrap().parts[0].id;
    let row = also(&s, &format!(r#"{{"op":"arrayContents","args":[[{}],{{"line":{{"count":4,"step":[0,2,0]}}}}]}}"#, first.0));
    let props = placed_props_of(row.companion());
    assert_eq!((props.placed.len(), props.libraries.len()), (4, 1));
    // A prop goes by the middle of its bottom.
    for (k, pp) in props.placed.values().enumerate() {
        assert!(near(pp.frame[7], 2.0 + 2.0 * k as f64) && near(bounds(&row, pp.parts[0].id).min[1], 1.5 + 2.0 * k as f64));
    }
}

#[test]
fn things_line_up_with_the_one_that_stays_and_space_between_the_ends() {
    let mut s = cabin(&[]);
    let mut ids = vec![];
    for (x, y, wide) in [(-15.0, 0.0, 1.0), (-13.0, 2.0, 2.0), (-6.0, 4.0, 1.0), (0.0, 1.0, 3.0), (10.0, 3.0, 2.0)] {
        let (next, id) = with(&s, &mesh([x, y, 0.0], [x + wide, y + 1.0, 5.0]));
        s = next;
        ids.push(id);
    }
    let all = ids.iter().map(|i| i.0.to_string()).collect::<Vec<_>>().join(",");
    let lined = also(&s, &format!(r#"{{"op":"alignContents","args":[[{all}],"y","max",{}]}}"#, ids[1].0));
    assert!(ids.iter().all(|id| near(bounds(&lined, *id).max[1], 3.0)));
    assert_eq!(points(&lined, ids[1]), points(&s, ids[1]));
    // From -15 to 12 with 9 ft of lockers: four gaps of 4.5.
    let even = also(&s, &format!(r#"{{"op":"spaceContents","args":[[{all}],"x"]}}"#));
    assert!(ids.windows(2).all(|w| near(bounds(&even, w[1]).min[0] - bounds(&even, w[0]).max[0], 4.5)));
    assert!([ids[0], ids[4]].iter().all(|id| points(&even, *id) == points(&s, *id)));
    // With a gap the first named stays, wherever it is in the row.
    let close = also(&s, &format!(r#"{{"op":"spaceContents","args":[[{},{},{}],"x",{{"gapFt":0.5}}]}}"#, ids[2].0, ids[0].0, ids[3].0));
    assert!(near(bounds(&close, ids[0]).max[0], -6.5) && near(bounds(&close, ids[3]).min[0], -4.5) && points(&close, ids[2]) == points(&s, ids[2]));
}

/// Three named of which two are one prop: the answer says why three aren't enough.
#[test]
fn things_that_go_together_count_as_one_and_the_refusal_says_so() {
    let mut s = cabin(&[]);
    let mut ids = vec![];
    for x in [-15.0, -10.0, 0.0] {
        let (next, id) = with(&s, &mesh([x, 0.0, 0.0], [x + 1.0, 1.0, 5.0]));
        s = next;
        ids.push(id.0);
    }
    // A screen that hangs on the second.
    let (s, screen) = with(&s, r#"{"op":"addPartOfType","args":["StatusAlert",{"at":[-9.5,2,4],"facing":[0,-1,0]}]}"#);
    let s = also(&s, &format!(r#"{{"op":"attachUse","args":[{},{}]}}"#, screen.0, ids[1]));
    let refused = |s: &State, ids: &[u16]| after(s, edits_of(&format!(r#"[{{"op":"spaceContents","args":[{ids:?},"x"]}}]"#))).err().unwrap().message;
    assert!(refused(&s, &[screen.0, ids[1], ids[2]]).contains("some of these go together and count as one"));
    assert!(refused(&s, &ids[1..]).contains("name three things or more"));
}

#[test]
fn a_copied_door_belongs_to_no_lift() {
    let (s, block) = with(&cabin(&[]), &mesh([2.0, 3.0, 0.0], [6.0, 3.5, 7.0]));
    let (s, door) = with(&s, &format!(r#"{{"op":"makeDoorFromPart","args":[{}]}}"#, block.0));
    let s = also(&s, &format!(r#"{{"op":"setPartSettings","args":[{},{{"door_stop":"Deck 2"}}]}}"#, door.0));
    let two = also(&s, &format!(r#"{{"op":"arrayContents","args":[[{}],{{"line":{{"count":2,"step":[0,5,0]}}}}]}}"#, door.0));
    let stops: Vec<String> = two.design().parts.iter().filter(|p| p.ty == crate::format::part_types::DOOR).map(|p| String::from_utf16_lossy(crate::model::bodies::door_stop_name(p))).collect();
    assert_eq!(stops, ["Deck 2", ""]);
}

#[test]
fn a_leaning_room_lines_things_up_along_its_own_axes() {
    let hall = after(&empty_ship().unwrap(), lean()).unwrap();
    let frame = room(&hall, "Hall").frame;
    let (s, a) = with(&hall, &crate_at(apply_point(&frame, &[-10.0, 4.0, 1.0]), ""));
    let (s, b) = with(&s, &crate_at(apply_point(&frame, &[-4.0, 8.0, 3.0]), ""));
    let now = also(&s, &format!(r#"{{"op":"alignContents","args":[[{},{}],"z","min"]}}"#, a.0, b.0));
    let (x, y) = (box_in(&now, a, &frame), box_in(&now, b, &frame));
    assert!(near(x.min[2], y.min[2]) && near(y.min[0], box_in(&s, b, &frame).min[0]), "{x:?} {y:?}");
}

#[test]
fn what_is_put_in_another_room_is_that_rooms() {
    let (s, [console, station, _]) = desk();
    let s = also(&s, &made("box", "Mess", [20.0, 20.0, 10.0], &at([50.0, 0.0, 0.0])));
    let there = also(&s, &format!(r#"{{"op":"transformParts","args":[[{}],{:?}]}}"#, console.0, at([46.0, 0.0, 2.0])));
    let now = also(&there, &place_on(console, r#"{"room":"$Mess","side":"floor"}"#));
    let mess = key(&now, "Mess");
    let own = owners(now.design(), now.companion()).unwrap();
    for id in [console, station] {
        assert_eq!(own.get(&id).map(|x| &x.0), Some(&mess));
        assert_eq!(group_text(now.design().parts.held(id).unwrap()), "Mess");
    }
    assert!(room(&now, "Cabin").uses.is_empty() && room(&now, "Mess").uses.len() == 2);
    assert_eq!(solidity_of(now.design(), now.companion(), console).unwrap(), Solidity::Block);
    assert!(rooms(&now).rooms.values().all(|r| r.parts.iter().filter(|p| p.key.to_string().ends_with(".block")).count() == usize::from(r.name == *"Mess")));
    assert!(near(bounds(&now, console).min[2], 0.0));
}

#[test]
fn a_thing_joined_into_another_still_stops_people_and_nothing_is_left_of_it() {
    let (s, [console, ..]) = desk();
    let (s, chair) = with(&s, &mesh([2.0, 7.0, 0.0], [4.0, 9.0, 3.0]));
    let barriers = |s: &State| room(s, "Cabin").parts.iter().filter(|p| p.job == OwnedJob::Solid || p.users).map(|p| p.key.to_string()).collect::<Vec<_>>();
    let now = also(&s, &format!(r#"{{"op":"joinParts","args":[{},[{}]]}}"#, chair.0, console.0));
    assert_eq!(solidity_of(now.design(), now.companion(), chair).unwrap(), Solidity::Shape);
    assert!(!barriers(&now).is_empty() && barriers(&now).iter().all(|k| k.starts_with(&format!("{chair}."))), "{:?}", barriers(&now));
    // With the part that has it, it goes.
    let gone = also(&now, &format!(r#"{{"op":"deletePart","args":[{}]}}"#, chair.0));
    assert_eq!(barriers(&gone), Vec::<String>::new());
    // The one it goes into keeps its own way.
    let other = also(&s, &format!(r#"{{"op":"joinParts","args":[{},[{}]]}}"#, console.0, chair.0));
    assert_eq!(solidity_of(other.design(), other.companion(), console).unwrap(), Solidity::Block);
}

#[test]
fn an_update_that_drops_a_piece_of_a_prop_drops_what_stopped_people_at_it() {
    let (lib, [low, high]) = {
        let (s, a) = with(&empty_ship().unwrap(), &mesh([0.0; 3], [1.0, 1.0, 1.0]));
        let (s, b) = with(&s, &mesh([0.0, 0.0, 1.0], [1.0, 1.0, 2.0]));
        (s, [a, b])
    };
    let library = PropLibrary { id: Text::from("a-library"), next: 1.0, props: Rec::new() };
    let lib = State::new(lib.design().clone(), Arc::new(Companion { library: Some(Arc::new(library)), ..(**lib.companion()).clone() }));
    let lib = also(&lib, &format!(r#"{{"op":"makeProp","args":["Crate",[{},{}]]}}"#, low.0, high.0));
    let input = |s: &State| LibraryInput { path: "crates.SoH".into(), design: s.design().clone(), companion: s.companion().clone(), whole: false };
    let done = |s: &State, op: Arc<dyn Op>| Command::one(Edit::internal(op)).run(s, &mut Cx::default()).unwrap_or_else(|e| panic!("{}", e.message)).state;
    let prop = lib.companion().library.as_ref().unwrap().props.iter().next().unwrap().0.to_string();
    let placements = parse(&format!(r#"[{{"prop":"{prop}","matrix":{:?},"roomGroup":"Cabin"}}]"#, at([2.0, 2.0, 0.0]))).unwrap();
    let s = done(&cabin(&[]), Arc::new(PlacePropsCommand { lib: input(&lib), placements, linked: true }));
    let id = placed_props_of(s.companion()).placed.values().next().unwrap().parts.iter().map(|p| p.id).max_by(|a, b| bounds(&s, *a).min[2].total_cmp(&bounds(&s, *b).min[2])).unwrap();
    let solid = also(&s, &format!(r#"{{"op":"setSolid","args":[[{}],"block"]}}"#, id.0));
    let less = also(&lib, &format!(r#"{{"op":"deletePart","args":[{}]}}"#, high.0));
    let key = placed_props_of(solid.companion()).libraries.iter().next().unwrap().0.to_string();
    let now = done(&solid, Arc::new(UpdatePropsCommand { libs: JsMap::from_iter([(key, input(&less))]), only: None }));
    assert!(now.design().parts.held(id).is_none());
    assert_eq!(now.design().parts.len(), s.design().parts.len() - 1);
    assert!(room(&now, "Cabin").parts.iter().all(|p| p.job != OwnedJob::Solid && !p.users));
}

#[test]
fn what_stops_people_at_a_thing_goes_with_it() {
    let (s, [console, ..]) = desk();
    let block = room(&s, "Cabin").parts.iter().find(|p| p.key.to_string() == format!("{console}.block")).and_then(|p| p.part).unwrap();
    let gone = also(&s, &format!(r#"{{"op":"deletePart","args":[{}]}}"#, console.0));
    assert!(gone.design().parts.held(console).is_none() && gone.design().parts.held(block).is_none());
    // The next part has its number, and nothing stops people at it, now or when the room is made again.
    let (next, id) = with(&gone, &mesh([2.0, 3.0, 0.0], [6.0, 5.0, 3.0]));
    assert_eq!(id, console);
    let again = also(&next, r#"{"op":"refitWalked","args":["$Cabin"]}"#);
    assert_eq!((solidity_of(again.design(), again.companion(), id).unwrap(), again.design().parts.len()), (Solidity::Through, next.design().parts.len()));
    // Both picked and deleted in one step.
    let edits = read_list(edits_of(&format!(r#"[{{"op":"deletePart","args":[{}]}},{{"op":"deletePart","args":[{}]}}]"#, console.0, block.0)), &mut Budget::default()).unwrap();
    let both = Command::list(edits, "Delete").unwrap().run(&s, &mut Cx::default()).unwrap_or_else(|e| panic!("{}", e.message));
    assert_eq!(both.state.design().parts.len(), gone.design().parts.len());
}
