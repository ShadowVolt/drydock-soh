// SPDX-License-Identifier: MIT
//! Rooms trimmed to the hull (trim.rs): the walked space stops where the hull does, follows it, and a hull too fine to cut by is refused with nothing changed.

use super::empty_ship;
use super::far_doors::{orders, stopped};
use super::kit::{also, at, holding, made, room, rooms, says};
use super::room_edits::is_sound;
use crate::companion::room_look::with_key;
use crate::companion::{Companion, OwnedJob, RoomRecord, RoomsEntry, Text};
use crate::format::part_types::HULL;
use crate::geometry::movement::height_above_floor;
use crate::geometry::rasterise::{mesh_tris, tri_normal};
use crate::geometry::state::flight_state;
use crate::interior::costs::{hull_inset_ft, HULL_INSET_FT};
use crate::interior::edges::room_edges;
use crate::interior::room_hull::{hull_inset_of, walked_at_hull};
use crate::js::jsmath::{cos, sin};
use crate::model::change::Who;
use crate::model::document::DesignDocument;
use crate::model::edit::{Command, Cx, State};
use crate::vec3::{distance, dot, sub, Vec3};
use std::sync::Arc;

const TRIM: &str = r#"{"op":"setRoom","args":["$Hold",{"atHull":"trim"}]}"#;
/// Its sides lean together: |x| is at most 15 - y / 2. 20 ft wide at its narrowest.
const LEANING: &str = r#"{"shape":"extrude","args":[[[-20,-10],[20,-10],[10,10],[-10,10]],-6,20,"z"]}"#;

fn ship(hulls: &[&str], hold: &str) -> State {
    let start = hulls.iter().fold(empty_ship().unwrap(), |s, h| also(&s, &format!(r#"{{"op":"addPartOfType","args":["Hull",{{"faces":{{"shapes":[{h}]}}}}]}}"#)));
    also(&start, hold)
}

/// Wider than the leaning hull.
fn hold() -> String {
    made("box", "Hold", [30.0, 16.0, 10.0], &at([0.0; 3]))
}

fn walked(s: &State) -> Vec<Vec3> {
    let r = room(s, "Hold");
    let parts = r.parts.iter().filter(|p| p.job == OwnedJob::Walked).filter_map(|p| s.design().parts.held(p.part?));
    parts.flat_map(|p| p.meshes()).flat_map(|m| m.shape.pos.view().iter().copied().collect::<Vec<_>>()).collect()
}

/// How near the walked space comes to a ship's one hull part, which bulges everywhere. Under 0 it goes on outside.
fn nearest(s: &State) -> f64 {
    let hull: Vec<[Vec3; 3]> = s.design().parts.iter().filter(|p| p.ty == HULL).flat_map(|p| p.meshes()).flat_map(|m| mesh_tris(m).collect::<Vec<_>>()).collect();
    let l = walked(s);
    assert!(!l.is_empty());
    l.iter().flat_map(|p| hull.iter().map(move |t| -dot(&tri_normal(t), &sub(p, &t[0])))).fold(f64::INFINITY, f64::min)
}

#[track_caller]
fn stops_at(what: &str, s: &State, ft: f64) {
    let near = nearest(s);
    // Where a hull moved in by just so much has faces a hair apart, it is a little more.
    assert!(near > ft - 0.01 && near < 1.06 * ft + 0.02, "{what}: {near} ft from the hull, and not {ft}");
}

fn edges(s: &State) -> Vec<String> {
    let k = rooms(s).rooms.iter().find(|(_, r)| r.name == *"Hold").unwrap().0.clone();
    room_edges(s.design(), s.companion(), &k).unwrap().into_iter().map(|e| e.key).collect()
}

#[test]
fn the_walked_space_stops_at_the_hull() {
    let drawn = ship(&[LEANING], &hold());
    assert!(nearest(&drawn) < 0.0);
    let s = also(&drawn, TRIM);
    stops_at("wider than its hull", &s, hull_inset_ft(20.0));
    is_sound("wider than its hull", &s);
    // Its two ends are the sides that were drawn, and what the hull cut goes by its place.
    let l = edges(&s);
    assert!(["p1.0", "p1.2"].iter().all(|k| l.iter().any(|x| x == k)) && l.iter().filter(|k| k.starts_with("at ")).count() == 2, "{l:?}");
    // Whole again, it is what it was.
    let whole = also(&s, r#"{"op":"setRoom","args":["$Hold",{"atHull":"whole"}]}"#);
    assert_eq!(walked(&whole), walked(&drawn));
    // Nothing is cut where it is inside anyway.
    let small = ship(&[LEANING], &made("box", "Hold", [10.0, 8.0, 10.0], &at([0.0; 3])));
    assert_eq!(walked(&also(&small, TRIM)), walked(&small));
}

#[test]
fn a_round_hull_too() {
    let ball = r#"{"shape":"sphere","args":[[0,0,0],20,12,6]}"#;
    let s = also(&ship(&[ball], &made("box", "Hold", [34.0, 34.0, 20.0], &at([0.0, 0.0, -10.0]))), TRIM);
    stops_at("a ball", &s, HULL_INSET_FT);
    is_sound("a ball", &s);
}

/// The hull's sides lean outward from the floor: a ball's, and those of two hulls that cross and so turn inward where they meet. Whoever goes at them is stopped over the floor, and not
/// carried up them, whichever of the room's spaces the game asks first.
#[test]
fn nobody_is_carried_up_the_hull() {
    let ball = r#"{"shape":"sphere","args":[[0,0,0],20,12,6]}"#;
    // 16 ft wide at the bottom and 36 at the top, one along x and one along y.
    let crossing = [r#"{"shape":"extrude","args":[[[-8,-10],[8,-10],[18,10],[-18,10]],-30,30,"x"]}"#, r#"{"shape":"extrude","args":[[[-10,-8],[-10,8],[10,18],[10,-18]],-30,30,"y"]}"#];
    for (what, hulls, wide, least) in [("a ball", &[ball][..], 34.0, 13.0), ("two that cross", &crossing[..], 50.0, 5.0)] {
        let s = also(&ship(hulls, &made("box", "Hold", [wide, wide, 18.0], &at([0.0, 0.0, -9.0]))), TRIM);
        for d in orders(s.design()) {
            for deg in (0..360).step_by(15).map(|x| f64::from(x) + 2.0) {
                let (x, y) = (cos(deg.to_radians()), sin(deg.to_radians()));
                let place = |far: f64| [far * x, far * y, -6.0];
                let end = stopped(&d, &place(0.0), &place(32.0), 0.02, flight_state()).unwrap_or_else(|| panic!("{what}: out through the hull at {deg} degrees"));
                let far = distance(&end, &place(0.0));
                assert!(far > least, "{what}: stopped {far} ft out at {deg} degrees");
                for i in 0..50 {
                    let p = place((far - 0.05) * f64::from(i) / 49.0);
                    let up = height_above_floor(&d, &p, flight_state(), None).unwrap();
                    assert!((up - 3.0).abs() < 0.05, "{what}: {up} ft over a floor at {p:?}");
                }
            }
        }
    }
}

/// Near the bottom of a hull people stand on the room's floor, or on the hull where that is higher, and not over it by as much as they stay from its walls.
#[test]
fn people_stand_on_the_hulls_bottom() {
    let up = |s: &State, y: f64, z: f64| height_above_floor(s.design(), &[2.0, y, z], flight_state(), None).unwrap();
    let flat = also(&ship(&[r#"{"shape":"box","args":[[-20,-10,-0.5],[20,10,20]]}"#], &hold()), TRIM);
    assert!((up(&flat, 3.0, 3.0) - 3.0).abs() < 1e-6, "{}", up(&flat, 3.0, 3.0));
    stops_at_walls(&flat);
    // The bottom rises by 1 in 5 to both sides, from 6 ft under to 2.
    let keel = r#"{"shape":"extrude","args":[[[0,-6],[20,-2],[20,16],[-20,16],[-20,-2]],-20,20,"x"]}"#;
    let s = also(&ship(&[keel], &made("box", "Hold", [30.0, 36.0, 14.0], &at([0.0, 0.0, -5.5]))), TRIM);
    for (y, floor) in [(0.5, -5.5), (5.0, -5.0), (10.0, -4.0), (-12.0, -3.6)] {
        assert!((up(&s, y, floor + 3.0) - 3.0).abs() < 1e-3, "{} at y {y}", up(&s, y, floor + 3.0));
    }
}

/// 1 ft from the sides of a hull 20 ft wide.
#[track_caller]
fn stops_at_walls(s: &State) {
    let far = walked(s).iter().map(|p| p[1].abs()).fold(0.0, f64::max);
    assert!(far <= 9.0 + 1e-6, "{far}");
}

#[test]
fn a_fine_ball_is_refused_and_nothing_changed() {
    let ball = r#"{"shape":"sphere","args":[[0,0,0],20,48,24]}"#;
    let s = ship(&[ball], &made("box", "Hold", [34.0, 34.0, 34.0], &at([0.0, 0.0, -17.0])));
    let why = says(&s, TRIM).err().unwrap();
    assert!(why.contains("finely shaped") && why.contains("faces") && why.ends_with("Nothing was changed."), "{why}");
}

#[test]
fn a_distance_of_its_own() {
    let s = ship(&[LEANING], &hold());
    let of = |ft: f64| format!(r#"{{"op":"setRoom","args":["$Hold",{{"atHull":"trim","insetFt":{ft:?}}}]}}"#);
    for ft in [3.0, 0.0] {
        let now = also(&s, &of(ft));
        stops_at("asked for", &now, ft);
        // Asked to trim once more, it keeps the distance.
        let again = also(&now, TRIM);
        assert_eq!(hull_inset_of(&room(&again, "Hold")), Some(ft));
        stops_at("trimmed again", &again, ft);
    }
    // 10 ft from each side of a hull 20 ft wide.
    let why = says(&s, &of(10.0)).err().unwrap();
    assert!(why.contains("the most that leaves some") && why.ends_with("Nothing was changed."), "{why}");
}

fn stretched(x: f64) -> String {
    format!(r#"{{"op":"transformParts","args":[[1],[{x:?},0,0,0,0,1,0,0,0,0,1,0,0,0,0,1]]}}"#)
}

fn step(d: &mut DesignDocument, edit: &str) -> Vec<String> {
    let e = super::kit::edit_on(d.state(), edit);
    d.apply(&Command::one(e), Who(0), &mut Cx::default()).unwrap_or_else(|why| panic!("{edit}: {}", why.message)).event.notes.clone()
}

fn doc(s: &State) -> DesignDocument {
    DesignDocument::new(s.design().clone(), Some(s.companion().clone())).unwrap()
}

#[test]
fn it_follows_the_hull() {
    let s = also(&ship(&[LEANING], &hold()), TRIM);
    let mut d = doc(&s);
    for x in [0.8, 1.2] {
        step(&mut d, &stretched(x));
        stops_at("the hull is another", d.state(), hull_inset_ft(20.0));
        is_sound("the hull is another", d.state());
        d.undo().unwrap();
        assert_eq!(walked(d.state()), walked(&s), "undone in one step");
    }
    // Paint is no other shape.
    let was = room(d.state(), "Hold");
    step(&mut d, r#"{"op":"setFinish","args":[[{"part":1}],{"selfIllumination":0.25}]}"#);
    assert!(Arc::ptr_eq(&was, &room(d.state(), "Hold")));
}

/// A room trimmed before people stopped at the hull goes on past it until somebody trims it again.
#[test]
fn one_from_before_stays_as_it_is() {
    let s = ship(&[LEANING], &hold());
    let e = rooms(&s);
    let trimmed = room(&also(&s, TRIM), "Hold").extra.clone();
    let (key, r) = e.rooms.iter().next().unwrap();
    let mut next: RoomsEntry = (*e).clone();
    next.rooms.insert(key.clone(), Arc::new(RoomRecord { extra: with_key(trimmed, "walkedAtHull", None), ..(**r).clone() }));
    let old = State::new(s.design().clone(), Arc::new(Companion { rooms: Some(Arc::new(next)), ..(**s.companion()).clone() }));
    assert!(!walked_at_hull(&room(&old, "Hold")));
    let mut d = doc(&old);
    step(&mut d, &stretched(0.8));
    assert_eq!(walked(d.state()), walked(&s));
    step(&mut d, TRIM);
    stops_at("trimmed again", d.state(), hull_inset_ft(20.0));
}

#[test]
fn trimmed_by_two_parts() {
    // 20 ft wide up to x 1, and 12 ft from x -1 on, a little lower.
    let hulls = [r#"{"shape":"box","args":[[-20,-10,-6],[1,10,20]]}"#, r#"{"shape":"box","args":[[-1,-6,-5],[20,6,19]]}"#];
    let s = also(&ship(&hulls, &made("box", "Hold", [36.0, 18.0, 10.0], &at([0.0; 3]))), TRIM);
    is_sound("two hull parts", &s);
    let held = |x: f64, y: f64| holding(&s, &[x, y, 3.0]) == ["Hold"];
    // One space, with nothing of either part's end in it. People stay 1.64 ft from a wall that is drawn: 16.36 ft from the middle along x, and 7.36 along y. From the hull they stay
    // farther, by how the game stops them at one: in the narrower part up to 6 ft less that.
    let side = 6.0 - HULL_INSET_FT;
    assert!((-32..=32).all(|i| held(f64::from(i) / 2.0 + 0.013, 0.0)));
    assert_eq!(room(&s, "Hold").parts.iter().filter(|p| p.job == OwnedJob::Walked).count(), 1);
    assert_eq!([held(-10.0, 7.0), held(10.0, side - 0.05), held(10.0, side + 0.05), held(10.0, 7.0)], [true, true, false, false]);
    let l: Vec<Text> = edges(&s).into_iter().map(Text::from).collect();
    assert!(l.iter().any(|k| *k == *"p1.1") && l.iter().any(|k| *k == *"p1.3"), "{l:?}");
}
