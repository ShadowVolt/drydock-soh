// SPDX-License-Identifier: MIT
//! Doors in a wall that stands far behind the hull (interior/outer.rs), and what is said of a way that isn't one (interior/passage.rs `Amiss`).

use super::joints::{passes, standing};
use super::kit::{also, at, door, edit_on, links, made, room, says, ship};
use super::rooms::rect;
use super::{bytes, sound, there_and_back};
use crate::companion::{DesignState, DoorsAre, OwnedJob};
use crate::format::design::Design;
use crate::format::part_types::{HULL, HULL_VOID};
use crate::format::parts::{PartBody, PartId, PartList};
use crate::geometry::movement::{height_above_floor, path_blocker_in};
use crate::geometry::obstruction::obstruction_model;
use crate::geometry::rays::find_nearest_face;
use crate::geometry::state::flight_state;
use crate::interior::extent::part_bounds;
use crate::interior::links::walked_parts;
use crate::interior::openings::{straight_corners, Opening};
use crate::interior::passage::{passage, place_of, walked_reach, Amiss, Beyond, PassageSpec, Place};
use crate::interior::work::Work;
use crate::model::change::Who;
use crate::model::document::DesignDocument;
use crate::model::edit::{Command, Cx, State};
use crate::model::mat4::invert_affine;
use crate::model::state_parts::DOOR_CLOSED;
use crate::vec3::{distance, lerp, Vec3};
use std::sync::Arc;

const UP: Vec3 = [0.0, 0.0, 1.0];
const HANGAR: &str = r#"{"by":"none","hangar":{}}"#;

/// A hangar 80 ft square and 25 high whose front wall stands some feet behind a hull's side at y 60, with no door yet.
fn hangar(behind: f64) -> State {
    ship([-60.0, -60.0, -10.0], [60.0, 60.0, 40.0], &[made("box", "Hangar", [80.0, 80.0, 25.0], &at([0.0, 20.0 - behind, 0.0]))])
}

/// A way out in the middle of that wall, from the floor up.
fn front_door(behind: f64, size: [f64; 2], down: &str) -> String {
    format!(r#"{{"op":"addEntrance","args":[{{"room":"$Hangar","at":{:?},"outline":{}}},{down}]}}"#, door([0.0, 60.0 - behind, 0.0], [0.0, -1.0, 0.0], UP), standing(size[0], size[1]))
}

/// A design with its parts in three orders: the game takes the first of two walked spaces that share a place.
pub(super) fn orders(d: &Arc<Design>) -> [Arc<Design>; 3] {
    let all: Vec<_> = d.parts.iter().cloned().collect();
    let (back, mut half) = (all.iter().rev().cloned().collect::<Vec<_>>(), all.clone());
    half.rotate_left(all.len() / 2);
    [all, back, half].map(|l| d.with_parts(PartList::new(l.into())))
}

/// Where somebody who goes straight from one place to another is stopped, by the game's rule, in steps of some feet.
pub(super) fn stopped(d: &Arc<Design>, from: &Vec3, to: &Vec3, step: f64, with: &DesignState) -> Option<Vec3> {
    let m = obstruction_model(d, with).unwrap();
    let n = (distance(from, to) / step).ceil();
    (0..n as u32).find_map(|i| {
        let [a, b] = [i, i + 1].map(|k| lerp(from, to, f64::from(k) / n));
        path_blocker_in(&m, &a, &b, with, &|_| Ok(true)).unwrap().map(|x| x.at)
    })
}

pub(super) fn shut() -> DesignState {
    DesignState { doors: DoorsAre::Closed, ..*flight_state() }
}

fn hull_of(s: &State) -> PartId {
    s.design().parts.iter().find(|p| p.ty == HULL).unwrap().id
}

/// How far out along y a ray from outside meets the hull.
fn hull_met(s: &State, x: f64, z: f64) -> f64 {
    let m = s.design().parts.held(hull_of(s)).unwrap().meshes().next().unwrap().clone();
    find_nearest_face(&m, &[x, 90.0, z], &[0.0, -1.0, 0.0]).map_or(f64::NEG_INFINITY, |h| h.loc[1])
}

/// Along y, where the door of the only link stands when it is shut.
fn leaf(s: &State) -> [f64; 2] {
    let p = s.design().parts.held(links(s)[0].part.unwrap()).unwrap();
    let PartBody::State(b) = &p.body else { panic!("no door") };
    let m = &b.meshes.iter().find(|m| m.state == DOOR_CLOSED).unwrap().mesh;
    m.shape.pos.view().iter().fold([f64::INFINITY, f64::NEG_INFINITY], |r, p| [r[0].min(p[1]), r[1].max(p[1])])
}

fn ok(s: &State) {
    assert_eq!(passes(s).unwrap(), Vec::<String>::new());
    assert_eq!(sound(s).unwrap(), Vec::<String>::new());
}

#[test]
fn a_hangar_door_13_ft_behind_the_hull() {
    for behind in [7.0, 13.0] {
        let (s, notes) = says(&hangar(behind), &front_door(behind, [40.0, 16.0], HANGAR)).unwrap();
        let l = links(&s)[0].clone();
        assert!(l.gap.is_none());
        assert!(!notes.contains(&Amiss::NoHull.words(&[0.0, 60.0 - behind, 8.0])), "{notes:?}");
        // The hull has a hole as large as the door, and the door stands in it.
        for (x, z) in [(-19.8, 0.2), (0.3, 8.0), (19.8, 15.8)] {
            assert!(hull_met(&s, x, z) < 0.0, "the hull is whole at ({x}, {z})");
        }
        assert!(hull_met(&s, 20.5, 8.0) > 59.9 && hull_met(&s, 0.3, 16.5) > 59.9);
        let [back, front] = leaf(&s);
        assert!(back > 59.0 && (front - 60.0).abs() < 1e-6, "the door stands from {back} to {front}");
        // A ship's line goes in, and not with the door shut.
        for x in [-18.0, 0.3, 18.0] {
            for z in [1.0, 8.0, 15.0] {
                assert_eq!(stopped(s.design(), &[x, 80.0, z], &[x, 30.0, z], 0.5, flight_state()), None, "at ({x}, {z})");
            }
        }
        assert!(stopped(s.design(), &[0.3, 80.0, 8.0], &[0.3, 30.0, 8.0], 0.5, &shut()).is_some());
        // One walks up to the shut door, whose switch works from 3 m off.
        let (from, to) = ([0.3, 60.0 - behind - 6.0, 3.0], [0.3, 56.0, 3.0]);
        for d in orders(s.design()) {
            assert_eq!(stopped(&d, &from, &to, 0.02, &shut()), None);
            // On the floor one sees, all the way.
            for y in [from[1], 60.0 - behind - 1.0, 50.0, to[1], 58.8] {
                let up = height_above_floor(&d, &[0.3, y, 3.0], &shut(), None).unwrap();
                assert!((up - 3.0).abs() < 1e-3, "{up} ft over a floor at y {y}, not 3");
            }
        }
        ok(&s);
        assert_eq!(there_and_back(&s).unwrap(), Vec::<String>::new());
    }
}

#[test]
fn a_door_near_the_hull_stays_as_it_was_made() {
    let (s, _) = says(&hangar(1.0), &front_door(1.0, [40.0, 16.0], HANGAR)).unwrap();
    let l = links(&s)[0].clone();
    assert!(l.gap.is_none() && !l.parts.iter().any(|p| p.key == *"shaft"));
    assert!(leaf(&s).iter().zip([59.0, 60.0]).all(|(a, b)| (a - b).abs() < 1e-6), "as thick as the wall: {:?}", leaf(&s));
    ok(&s);
}

#[test]
fn a_room_between_is_named() {
    let store = made("box", "Store", [30.0, 4.0, 10.0], &at([0.0, 54.0, 0.0]));
    let s = also(&hangar(13.0), &store);
    let (s, notes) = says(&s, &front_door(13.0, [20.0, 8.0], HANGAR)).unwrap();
    assert!(notes.iter().any(|n| n.contains("Store")), "{notes:?}");
    assert!(!notes.contains(&Amiss::NoHull.words(&[0.0, 47.0, 4.0])), "there is a hull: {notes:?}");
    assert!((hull_met(&s, 0.3, 4.0) - 60.0).abs() < 1e-6, "the hull is whole");
    // Nor is there an unseen way out through it.
    assert!(stopped(s.design(), &[0.3, 80.0, 4.0], &[0.3, 30.0, 4.0], 0.5, flight_state()).is_some());
    let lane = links(&s)[0].parts.iter().filter_map(|p| s.design().parts.held(p.part?)).find(|p| p.ty == HULL_VOID).and_then(|p| part_bounds(p)).unwrap();
    assert!(lane.max[1] < 60.0, "{lane:?}");
}

/// The hull drawn 5 ft out takes the door along, and the hole; back again all is as it was. One that somebody moved stays where they want it.
#[test]
fn the_door_goes_with_the_hull() {
    let (s, _) = says(&hangar(13.0), &front_door(13.0, [40.0, 16.0], HANGAR)).unwrap();
    let hull = |s: &State, by: f64| format!(r#"{{"op":"transformParts","args":[[{}],{:?}]}}"#, hull_of(s), at([0.0, by, 0.0]));
    let mut doc = DesignDocument::new(s.design().clone(), Some(s.companion().clone())).unwrap();
    let go = |doc: &mut DesignDocument, e: String| {
        let e = edit_on(doc.state(), &e);
        drop(doc.apply(&Command::one(e), Who(0), &mut Cx::default()).unwrap_or_else(|why| panic!("{}", why.message)));
    };
    let first = bytes(doc.state()).unwrap();
    go(&mut doc, hull(&s, 5.0));
    assert!((leaf(doc.state())[1] - 65.0).abs() < 1e-6, "{:?}", leaf(doc.state()));
    assert!(hull_met(doc.state(), 0.3, 8.0) < 0.0 && links(doc.state())[0].gap.is_none());
    ok(doc.state());
    go(&mut doc, hull(&s, -5.0));
    assert!((leaf(doc.state())[1] - 60.0).abs() < 1e-6);
    ok(doc.state());
    assert!(doc.undo().is_some() && doc.undo().is_some());
    assert!(bytes(doc.state()).unwrap() == first);
    let id = links(&s)[0].part.unwrap();
    go(&mut doc, format!(r#"{{"op":"transformParts","args":[[{id}],{:?}]}}"#, at([0.0, -3.0, 0.0])));
    go(&mut doc, hull(&s, 5.0));
    assert!((leaf(doc.state())[1] - 57.0).abs() < 1e-6, "{:?}", leaf(doc.state()));
}

#[test]
fn a_ramp_begins_at_the_hull() {
    // 6 ft over the ground: a ramp may end 20 ft past the ship at the most (build/ramp.rs), whoever builds it.
    let low = ship([-60.0, -60.0, -6.0], [60.0, 60.0, 40.0], &[made("box", "Hangar", [80.0, 80.0, 25.0], &at([0.0, 7.0, 0.0]))]);
    let (s, notes) = says(&low, &front_door(13.0, [6.0, 8.0], r#"{"by":"ramp"}"#)).unwrap();
    let l = links(&s)[0].clone();
    let floor = l.parts.iter().find(|p| p.job == OwnedJob::Steps && p.key == *"floor").and_then(|p| s.design().parts.held(p.part?)).unwrap_or_else(|| panic!("no ramp: {notes:?}"));
    let b = part_bounds(floor).unwrap();
    // Down to the ground at 1 in 2, from the hull and not from the wall.
    assert!(b.min[1] > 58.0 && b.max[1] > 71.0 && b.min[2] < -5.9, "{b:?}");
    ok(&s);
}

/// Two rooms side by side along x with half a foot of wall between at x 0, West and East, East as given.
fn pair(east: &str) -> State {
    let west = made("box", "West", [20.0, 20.0, 12.0], &at([-10.5, 0.0, 0.0]));
    ship([-60.0, -60.0, -20.0], [60.0, 60.0, 40.0], &[west, format!(r#"{{"op":"makeRoom","args":[{{"seen":{{"kind":"pieces","pieces":[{}]}}{east}}},{{"name":"East"}}]}}"#, rect("p1", [0.0, -10.0, 20.0, 10.0], 0.0, 12.0))])
}

fn between(sill: f64, size: [f64; 2]) -> String {
    format!(r#"{{"op":"addRoomLink","args":[{{"kind":"opening","from":"$West","to":"$East","at":{:?},"outline":{}}}]}}"#, door([-0.5, 0.0, sill], [-1.0, 0.0, 0.0], UP), standing(size[0], size[1]))
}

/// What passage.rs finds amiss reaches whoever made the opening, each of the five, and a good one says nothing.
#[test]
fn no_note_is_dropped() {
    let walked = |r: [f64; 4], top: f64| format!(r#","walked":{{"kind":"pieces","pieces":[{}]}}"#, rect("p1", r, 0.0, top));
    let said = |s: &State, e: &str| says(s, e).unwrap().1;
    let any = |l: &[String], x: Amiss, at: Vec3| l.contains(&x.words(&at));
    let good = said(&pair(""), &between(0.0, [4.0, 8.0]));
    assert_eq!(good, Vec::<String>::new());
    // People walk in the far half of East alone.
    let l = said(&pair(&walked([12.0, -10.0, 20.0, 10.0], 11.0)), &between(0.0, [4.0, 8.0]));
    assert!(any(&l, Amiss::Apart, [-0.5, 0.0, 4.0]), "{l:?}");
    // Higher over the floor than one steps in: lower down the way goes on to the floor.
    let l = said(&pair(""), &between(5.0, [0.2, 0.2]));
    assert!(any(&l, Amiss::Small, [-0.5, 0.0, 5.1]), "{l:?}");
    let l = said(&pair(&walked([0.0, -10.0, 20.0, 10.0], 1.5)), &between(0.0, [4.0, 2.4]));
    assert!(any(&l, Amiss::CrewOut, [-0.5, 0.0, 1.2]), "{l:?}");
    // East's floor 3 ft higher.
    let raised = |more: &str| ship([-60.0, -60.0, -20.0], [60.0, 60.0, 40.0], &[made("box", "West", [20.0, 20.0, 12.0], &at([-10.5, 0.0, 0.0])), format!(r#"{{"op":"makeRoom","args":[{{"starter":"box","size":[20,20,12],"frame":{:?}}},{{"name":"East"{more}}}]}}"#, at([10.0, 0.0, 3.0]))]);
    let l = said(&raised(""), &between(3.0, [4.0, 7.0]));
    assert!(any(&l, Amiss::Step(3.0), [-0.5, 0.0, 6.5]), "{l:?}");
    // One who floats needs no steps.
    let l = said(&raised(r#","gravity":[{"mode":"none","down":{"kind":"floor"},"middle":"nobody","pieces":null}]"#), &between(3.0, [4.0, 7.0]));
    assert!(!any(&l, Amiss::Step(3.0), [-0.5, 0.0, 6.5]), "{l:?}");
    // A door to the outside of a room that stands beside the hull.
    let s = ship([-60.0, -60.0, -20.0], [-40.0, 60.0, 40.0], &[made("box", "West", [20.0, 20.0, 12.0], &at([-10.5, 0.0, 0.0]))]);
    let l = said(&s, &format!(r#"{{"op":"addRoomLink","args":[{{"kind":"door","from":"$West","to":"outside","at":{:?},"outline":{}}}]}}"#, door([-0.5, 0.0, 0.0], [-1.0, 0.0, 0.0], UP), standing(4.0, 8.0)));
    assert!(any(&l, Amiss::NoHull, [-0.5, 0.0, 4.0]), "{l:?}");
}

/// In a room from a hull part people may stop many feet from the wall: a door there reaches as far as its room says (`walked_reach`).
#[test]
fn a_door_into_a_filled_room_13_ft_from_its_wall() {
    let s = pair(&format!(r#","walked":{{"kind":"pieces","pieces":[{}]}}"#, rect("p1", [13.0, -10.0, 20.0, 10.0], 0.0, 11.0)));
    let w = Work::reading(&s).unwrap();
    let voids = |name: &str| Beyond::Walked(walked_parts(s.design(), &room(&s, name)));
    let o = Opening { at: door([-0.5, 0.0, 0.0], [-1.0, 0.0, 0.0], UP), outline: straight_corners(&[[-2.0, 0.0], [2.0, 0.0], [2.0, 8.0], [-2.0, 8.0]]) };
    let near = place_of(&o, &UP).unwrap();
    let far = Place { reach: [walked_reach(&w, &room(&s, "West")).unwrap(), 13.0 + 1.64], ..near.clone() };
    let through = |place: &Place| {
        let spec = PassageSpec { place, sides: [voids("West"), voids("East")], door: None, prefix: "", path: true, path_into_ft: None, to_owner: invert_affine(&o.at).unwrap() };
        passage(s.design(), &spec).unwrap()
    };
    assert_eq!(through(&near).amiss, [Amiss::Apart]);
    let p = through(&far);
    assert!(p.amiss.is_empty() && p.wanted.iter().any(|x| x.key == "doorway"), "{:?}", p.amiss);
}
