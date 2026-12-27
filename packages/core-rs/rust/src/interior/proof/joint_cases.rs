// SPDX-License-Identifier: MIT
//! Lane 4's named cases, which no proof room tells: a wall as it was before, a hole that isn't Drydock's any more, how many stops a file
//! holds, what follows a scale, and one invented ship for each of the lane's checks.

use super::joints::{across, cabin_door, facing, hangar, joint, list_of, sent, standing, stop_west, IDENTITY};
use super::room_edits::named;
use super::rooms::{at, hull, rect, room};
use super::{bytes, edits_of, empty_ship, sound};
use crate::checks::diagnostics_pathing::pathing_diagnostics;
use crate::companion::{OwnedJob, RoomLink};
use crate::format::parts::PartId;
use crate::interior::checks_links::link_problems;
use crate::interior::keep::made_of;
use crate::model::change::Who;
use crate::model::document::DesignDocument;
use crate::model::edit::{read_list, Budget, Command, Cx, State};
use crate::model::state_parts::{DOOR_CLOSED, DOOR_OPEN};
use std::sync::Arc;

fn made(edits: &[String]) -> State {
    sent(&empty_ship().unwrap(), edits).unwrap_or_else(|e| panic!("{}", e.message))
}

fn then(s: &State, edits: &[String]) -> State {
    sent(s, edits).unwrap_or_else(|e| panic!("{}", e.message))
}

fn link(s: &State) -> Arc<RoomLink> {
    s.companion().rooms.as_ref().unwrap().links.values().last().unwrap().clone()
}

fn link_key(s: &State) -> String {
    s.companion().rooms.as_ref().unwrap().links.iter().last().unwrap().0.to_string()
}

fn part(l: &RoomLink, job: OwnedJob, key: &str) -> PartId {
    l.parts.iter().find(|p| p.job == job && *p.key.to_string() == *key).and_then(|p| p.part).unwrap_or_else(|| panic!("no {key} among {:?}", l.parts.iter().map(|p| p.key.to_string()).collect::<Vec<_>>()))
}

fn found(s: &State) -> Vec<String> {
    link_problems(s.design(), s.companion()).unwrap().into_iter().map(|p| p.id.to_string()).collect()
}

/// A cabin whose west wall is a modeled one, and an entrance's place in the hull behind it.
fn at_the_hull() -> Vec<String> {
    vec![hull("[-10,-20,-6]", "[30,20,20]"), room("Cabin", &at(0.0, 0.0, 0.0), &[rect("p1", [-9.5, -8.0, 6.0, 8.0], 0.0, 10.0)])]
}

fn way_out() -> String {
    format!(r#"{{"op":"addEntrance","args":[{{"room":"@Cabin","at":{},"outline":{}}},{{"by":"none"}}]}}"#, facing([1.0, 0.0], [-9.75, 0.0, 0.0]), standing(4.0, 7.5))
}

fn hull_faces(s: &State) -> Vec<[f64; 3]> {
    s.design().parts.iter().next().unwrap().meshes().next().unwrap().shape.pos.view().iter().copied().collect()
}

#[test]
fn a_cut_moved_and_undone_leaves_the_walls_bytes() {
    let s = made(&at_the_hull());
    let mut doc = DesignDocument::new(s.design().clone(), Some(s.companion().clone())).unwrap();
    let mut all = vec![bytes(doc.state()).unwrap()];
    let mut go = |doc: &mut DesignDocument, e: String| {
        let e = e.replace("@Cabin", &s.companion().rooms.as_ref().unwrap().rooms.iter().next().unwrap().0.to_string());
        for e in read_list(super::edits_of(&format!("[{e}]")), &mut Budget::default()).unwrap() {
            doc.apply(&Command::one(e), crate::model::change::Who(0), &mut Cx::default()).unwrap_or_else(|e| panic!("{}", e.message));
        }
        all.push(bytes(doc.state()).unwrap());
    };
    go(&mut doc, way_out());
    assert_ne!(hull_faces(doc.state()), hull_faces(&s), "the hull is cut");
    let key = link_key(doc.state());
    go(&mut doc, format!(r#"{{"op":"setRoomLink","args":["{key}",{{"at":{}}}]}}"#, facing([1.0, 0.0], [-9.75, 3.0, 0.0])));
    go(&mut doc, format!(r#"{{"op":"removeRoomLink","args":["{key}"]}}"#));
    for was in all.iter().rev().skip(1) {
        doc.undo().unwrap();
        assert!(bytes(doc.state()).unwrap() == *was, "undone to the byte");
    }
}

/// A part's faces: each one's corners, and how it looks.
fn faces_of(s: &State, id: PartId) -> Vec<(Vec<[f64; 3]>, Vec<[f64; 2]>, Vec<u8>)> {
    let m = s.design().parts.held(id).unwrap().meshes().next().unwrap().clone();
    (0..m.faces()).map(|f| (m.shape.pos.view().iter_of(m.corners(f)).copied().collect(), m.corners(f).map(|c| m.uv.at(c)).collect(), m.attr(f).to_vec())).collect()
}

/// Whether two parts have the very same faces in the same order, to a rounding.
fn same_faces(a: &State, b: &State, id: PartId) -> Result<(), String> {
    let (x, y) = (faces_of(a, id), faces_of(b, id));
    if x.len() != y.len() {
        return Err(format!("{} faces, not {}", y.len(), x.len()));
    }
    for (i, (p, q)) in x.iter().zip(&y).enumerate() {
        let near = p.0.len() == q.0.len() && p.0.iter().flatten().zip(q.0.iter().flatten()).all(|(u, v)| (u - v).abs() < 1e-9) && p.1.iter().flatten().zip(q.1.iter().flatten()).all(|(u, v)| (u - v).abs() < 1e-5);
        if !near || p.2 != q.2 {
            return Err(format!("face {i} is {q:?}, not {p:?}"));
        }
    }
    Ok(())
}

fn first_part(s: &State) -> PartId {
    s.design().parts.iter().next().unwrap().id
}

fn moved(room: &str, x: f64, y: f64, z: f64) -> String {
    format!(r#"{{"op":"moveRooms","args":[["@{room}"],{}]}}"#, at(x, y, z))
}

/// Moves a room there and back along each axis, twice over: its hull has the very faces it had, and once the room's way out is taken away, those of
/// the hull before there was one.
fn there_and_back_leaves(hull: PartId, plain: &State, s: &State, rooms: &[&str]) {
    let mut now = s.clone();
    for [x, y, z] in [[6.5, 0.0, 0.0], [0.0, 6.5, 0.0], [0.0, 0.0, 6.5], [1.5, 0.0, 0.0], [0.0, 1.5, 0.0], [0.0, 0.0, 1.5]] {
        for room in rooms {
            now = then(&now, &[moved(room, x, y, z)]);
            now = then(&now, &[moved(room, -x, -y, -z)]);
            same_faces(s, &now, hull).unwrap_or_else(|e| panic!("{room} by {:?} and back: {e}", [x, y, z]));
        }
    }
    let keys: Vec<String> = now.companion().rooms.as_ref().unwrap().links.iter().map(|x| x.0.to_string()).collect();
    for k in keys {
        now = then(&now, &[format!(r#"{{"op":"removeRoomLink","args":["{k}"]}}"#)]);
    }
    same_faces(plain, &now, hull).unwrap_or_else(|e| panic!("with no hole: {e}"));
}

#[test]
fn a_hull_door_carried_about_leaves_its_hull_the_very_faces() {
    let s = made(&hangar());
    there_and_back_leaves(first_part(&s), &made(&hangar()[..2]), &s, &["Hangar"]);
}

#[test]
fn two_doors_in_one_hull_side_leave_it_the_very_faces() {
    let cabin = |name: &str, y: f64| room(name, &at(0.0, 0.0, 0.0), &[rect("p1", [-9.5, y - 5.0, 6.0, y + 5.0], 0.0, 10.0)]);
    let out = |name: &str, y: f64| way_out().replace("@Cabin", &format!("@{name}")).replace(&facing([1.0, 0.0], [-9.75, 0.0, 0.0]), &facing([1.0, 0.0], [-9.75, y, 0.0]));
    let hull = hull("[-10,-30,-6]", "[30,30,26]");
    let s = made(&[hull.clone(), cabin("Fore", -8.0), cabin("Aft", 8.0), out("Fore", -8.0), out("Aft", 8.0)]);
    there_and_back_leaves(first_part(&s), &made(&[hull]), &s, &["Fore", "Aft"]);
}

/// A hull of one shape, and a way out 6 ft wide through it.
fn door_in(shape: &str) -> (State, State) {
    let hull = format!(r#"{{"op":"addPartOfType","args":["Hull",{{"faces":{{"shapes":[{shape}]}}}}]}}"#);
    let cabin = room("Cabin", &at(0.0, 0.0, 0.0), &[rect("p1", [-18.5, -6.0, 6.0, 6.0], 0.0, 10.0)]);
    let out = format!(r#"{{"op":"addEntrance","args":[{{"room":"@Cabin","at":{},"outline":{}}},{{"by":"none"}}]}}"#, facing([1.0, 0.0], [-19.0, 0.0, 0.0]), standing(6.0, 7.5));
    (made(std::slice::from_ref(&hull)), made(&[hull, cabin, out]))
}

/// A ball in faces of some 2 by 1.5 ft: a door takes some of them away whole.
#[test]
fn a_door_in_a_round_hull_leaves_it_the_very_faces() {
    let (plain, s) = door_in(r#"{"shape":"sphere","args":[[0,0,4],22,64,48]}"#);
    let gone = made_of(&link(&s)).cuts[0].whole.iter().filter(|w| w.left == 0.0).count();
    assert!(gone >= 4, "{gone} faces are gone whole");
    there_and_back_leaves(first_part(&s), &plain, &s, &["Cabin"]);
}

/// A texture shifted after the door was cut stays shifted on the faces that close.
#[test]
fn a_hull_whose_texture_moved_since_its_door_was_cut_keeps_it_so() {
    let (plain, s) = door_in(r#"{"shape":"cylinder","args":[[0,0,-10],22,40,64]}"#);
    let id = first_part(&s);
    let shift = format!(r#"{{"op":"transformUV","args":[[{{"part":{id}}}],{{"offset":[0.25,0]}}]}}"#);
    let (shifted, s) = (then(&plain, std::slice::from_ref(&shift)), then(&s, &[shift]));
    assert!(same_faces(&plain, &shifted, id).is_err());
    let s = then(&s, &[format!(r#"{{"op":"removeRoomLink","args":["{}"]}}"#, link_key(&s))]);
    same_faces(&shifted, &s, id).unwrap_or_else(|e| panic!("{e}"));
}

/// Faces that run past the door above and below, upright, leaning in and slanted to both sides of a crease down the doorway's middle.
#[test]
fn a_door_in_a_cylinder_a_cone_or_a_crease_leaves_it_the_very_faces() {
    for shape in [
        r#"{"shape":"cylinder","args":[[0,0,-10],22,40,64]}"#,
        r#"{"shape":"cone","args":[[0,0,-10],25,100,64]}"#,
        r#"{"shape":"extrude","args":[[[-22,0],[-20,-20],[30,-20],[30,20],[-20,20]],-10,30,"z"]}"#,
    ] {
        println!("{shape}");
        let (plain, s) = door_in(shape);
        assert!(made_of(&link(&s)).cuts[0].whole.len() >= 2);
        there_and_back_leaves(first_part(&s), &plain, &s, &["Cabin"]);
    }
}

/// In a document what goes through the hull is looked after at the end of each step: a door carried along its own way out and back finds its hole again, and doesn't become a gap.
#[test]
fn a_door_carried_along_its_way_in_a_document_finds_its_hole() {
    let (plain, s) = door_in(r#"{"shape":"extrude","args":[[[-22,0],[-20,-20],[30,-20],[30,20],[-20,20]],-10,30,"z"]}"#);
    let mut doc = DesignDocument::new(s.design().clone(), Some(s.companion().clone())).unwrap();
    let go = |doc: &mut DesignDocument, e: String| {
        let e = e.replace("@Cabin", &super::room_edits::key(&s, "Cabin"));
        for e in read_list(edits_of(&format!("[{e}]")), &mut Budget::default()).unwrap() {
            let told = doc.apply(&Command::one(e), Who(0), &mut Cx::default()).unwrap_or_else(|e| panic!("{}", e.message)).event;
            assert!(!told.notes.iter().any(|n| n.contains("gap")), "{:?}", told.notes);
        }
    };
    for x in [6.5, 1.5] {
        go(&mut doc, moved("Cabin", x, 0.0, 0.0));
        go(&mut doc, moved("Cabin", -x, 0.0, 0.0));
        same_faces(&s, doc.state(), first_part(&s)).unwrap_or_else(|e| panic!("by {x} and back: {e}"));
    }
    go(&mut doc, format!(r#"{{"op":"removeRoomLink","args":["{}"]}}"#, link_key(&s)));
    same_faces(&plain, doc.state(), first_part(&s)).unwrap_or_else(|e| panic!("with no hole: {e}"));
}

#[test]
fn a_hole_widened_by_hand_is_not_healed() {
    let s = made(&[at_the_hull(), vec![way_out()]].concat());
    let wall = made_of(&link(&s)).cuts[0].part;
    // The hull face beside the door goes: the one along its whole jamb.
    let beside = faces_of(&s, wall).iter().position(|f| f.0.iter().all(|p| (p[0] + 10.0).abs() < 1e-6) && [0.0, 7.5].iter().all(|z| f.0.iter().any(|p| (p[1] - 2.0).abs() < 1e-6 && (p[2] - z).abs() < 1e-6))).unwrap();
    let s = then(&s, &[format!(r#"{{"op":"deleteElements","args":[{wall},{{"faces":[{beside}]}}]}}"#)]);
    let was = hull_faces(&s);
    let key = link_key(&s);
    let s = then(&s, &[format!(r#"{{"op":"removeRoomLink","args":["{key}"]}}"#)]);
    assert_eq!(hull_faces(&s), was, "the hole stays as the user made it");
}

fn cut_with(hull: PartId, mode: &str, lo: &str, hi: &str) -> String {
    format!(r#"{{"op":"cutPart","args":[{hull},{{"faces":{{"shapes":[{{"shape":"box","args":[{lo},{hi}]}}]}}}},{{"mode":"{mode}"}}]}}"#)
}

#[test]
fn a_hull_with_drydocks_door_in_it_can_be_cut_by_the_user() {
    let plain = made(&at_the_hull());
    let id = first_part(&plain);
    // A recess round the door, half a foot deep, and a dent in the roof far from it.
    for (lo, hi) in [("[-11,-4,-1]", "[-9.6,4,9]"), ("[5,-5,18]", "[15,5,21]")] {
        let recess = cut_with(id, "pocket", lo, hi);
        let s = then(&plain, &[way_out(), recess.clone()]);
        let l = link(&s);
        assert!(l.gap.is_none() && made_of(&l).cuts.len() == 1);
        assert_eq!(super::joints::passes(&s).unwrap(), Vec::<String>::new());
        assert_eq!(sound(&s).unwrap(), Vec::<String>::new());
        let s = then(&s, &[format!(r#"{{"op":"removeRoomLink","args":["{}"]}}"#, link_key(&s))]);
        same_faces(&then(&plain, &[recess]), &s, id).unwrap_or_else(|e| panic!("{e}"));
    }
}

/// Plates laid on such a hull, on its roof and beside the door, and a post on its roof joined to it by a fillet: the door is still there, and once
/// it goes the hull is what the same tool makes of one that never had a door.
#[test]
fn a_hull_with_drydocks_door_in_it_can_be_plated_and_filleted() {
    let plain = made(&[at_the_hull(), vec![hull("[5,-2,18]", "[9,2,26]")]].concat());
    let (id, post) = (first_part(&plain), newest(&plain));
    let plate = |o: &str, u: &str, v: &str| format!(r#"{{"outline":[[-1,-0.5],[1,-0.5],[1,0.5],[-1,0.5]],"frame":{{"origin":{o},"u":{u},"v":{v}}},"lift":0.1,"kind":"block"}}"#);
    for tool in [
        format!(r#"{{"op":"addPlates","args":[{id},[{},{}],{{"into":{id}}}]}}"#, plate("[20,5,20]", "[1,0,0]", "[0,1,0]"), plate("[-10,6,4]", "[0,-1,0]", "[0,0,1]")),
        format!(r#"{{"op":"filletParts","args":[{id},{post},{{"radius":0.5}}]}}"#),
    ] {
        let s = then(&plain, &[way_out(), tool.clone()]);
        assert!(link(&s).gap.is_none() && made_of(&link(&s)).cuts.len() == 1, "{tool}");
        assert_eq!(super::joints::passes(&s).unwrap(), Vec::<String>::new(), "{tool}");
        let s = then(&s, &[format!(r#"{{"op":"removeRoomLink","args":["{}"]}}"#, link_key(&s))]);
        let (as_plain, now) = (then(&plain, std::slice::from_ref(&tool)), s);
        assert!(faces_of(&as_plain, id).len() > faces_of(&plain, id).len());
        same_faces(&as_plain, &now, id).unwrap_or_else(|e| panic!("{tool}: {e}"));
    }
}

/// A thin hull plate cut down to a piece smaller than the door in it: there is nothing left to cut the door from, so its joint is a gap, said in words.
#[test]
fn a_door_that_cant_be_cut_again_is_a_gap_with_its_reason() {
    let s = made(&[hull("[-10.6,-20,-6]", "[-10,20,20]"), at_the_hull().remove(1), way_out()]);
    assert!(link(&s).gap.is_none() && made_of(&link(&s)).cuts[0].lined);
    let e = read_list(super::edits_of(&format!("[{}]", cut_with(first_part(&s), "intersect", "[-11,-1,1]", "[-9.9,1,6]"))), &mut Budget::default()).unwrap().remove(0);
    let done = Command::one(e).run(&s, &mut Cx::default()).unwrap_or_else(|e| panic!("{}", e.message));
    assert_eq!(link(&done.state).gap.map(|g| g.why), Some(crate::companion::GapReason::ThroughHull));
    assert!(done.told.notes.iter().any(|n| n.starts_with("The entrance of Cabin can't be cut again")), "{:?}", done.told.notes);
    // Tried again it still is.
    let again = then(&done.state, &[format!(r#"{{"op":"closeGap","args":["{}"]}}"#, link_key(&done.state))]);
    assert!(link(&again).gap.is_some());
}

/// Two hulls bridged by faces the user picks by number on the one with a door in it.
#[test]
fn a_hull_with_drydocks_door_in_it_can_be_bridged() {
    let mut all = at_the_hull();
    all.extend([hull("[40,-20,-6]", "[60,20,20]"), way_out()]);
    let s = made(&all);
    let ids: Vec<PartId> = s.design().parts.iter().filter(|p| p.ty == crate::format::part_types::HULL).map(|p| p.id).collect();
    let side = |s: &State, id: PartId, x: f64| -> String {
        let l: Vec<String> = faces_of(s, id).iter().enumerate().filter(|(_, f)| f.0.iter().all(|p| (p[0] - x).abs() < 1e-6)).map(|(i, _)| i.to_string()).collect();
        l.join(",")
    };
    let now = then(&s, &[format!(r#"{{"op":"bridge","args":[{},{{"region":{{"faces":[{}]}}}},{{"part":{},"region":{{"faces":[{}]}}}}]}}"#, ids[0], side(&s, ids[0], 30.0), ids[1], side(&s, ids[1], 40.0))]);
    assert!(now.design().parts.held(ids[1]).is_none());
    assert!(link(&now).gap.is_none() && made_of(&link(&now)).cuts.len() == 1);
    assert_eq!(super::joints::passes(&now).unwrap(), Vec::<String>::new());
}

/// Two rooms over one another and a lift beside them, from its stops' names.
fn lifted(crew: bool, names: &[&str]) -> Vec<String> {
    let mut all = vec![hull("[-20,-20,-6]", "[30,20,70]")];
    let mut stops = vec![];
    for (i, name) in names.iter().enumerate() {
        let z = 12.0 * i as f64;
        all.push(room(name, &at(0.0, 0.0, z), &[rect("p1", [0.0, -8.0, 16.0, 8.0], 0.0, 10.0)]));
        let mut f = IDENTITY;
        f[11] = z;
        stops.push(stop_west(name, &f, 0.0, 0.0, 0.0).replace("{\"room\"", &format!("{{\"name\":\"{name}\",\"room\"")));
    }
    all.push(format!(r#"{{"op":"addLiftLink","args":[{{"stops":[{}],"crew":{crew}}}]}}"#, stops.join(",")));
    all
}

#[test]
fn a_lift_of_32_stops_is_refused() {
    let one = room("Lobby", &at(0.0, 0.0, 0.0), &[rect("p1", [0.0, -8.0, 16.0, 8.0], 0.0, 10.0)]);
    let stops = |n: usize| vec![stop_west("Lobby", &IDENTITY, 0.0, 0.0, 0.0); n].join(",");
    let s = made(&[one]);
    let why = sent(&s, &[format!(r#"{{"op":"addLiftLink","args":[{{"stops":[{}]}}]}}"#, stops(32))]).err().unwrap().message;
    assert!(why.contains("at most 31") && why.ends_with("Nothing was changed."), "{why}");
}

#[test]
fn a_dropped_stop_is_told_on_a_lift_for_crew_alone() {
    let dropped = |s: &State| -> Vec<String> { pathing_diagnostics(s.design()).unwrap().iter().filter(|p| p.id == "lift-stop-dropped").map(|p| format!("{} {}", p.title, p.detail)).collect() };
    assert_eq!(dropped(&made(&lifted(false, &["Low", "Middle", "High"]))), Vec::<String>::new());
    let s = made(&lifted(true, &["Low", "Middle", "High"]));
    assert_eq!(dropped(&s), Vec::<String>::new());
    let path = part(&link(&s), OwnedJob::Path, "s2.path");
    let s = then(&s, &[format!(r#"{{"op":"setPartSettings","args":[{path},{{"assoc_state":{}}}]}}"#, DOOR_CLOSED.0)]);
    let told = dropped(&s);
    assert!(told.len() == 1 && told[0].contains("Middle") && told[0].contains("Closed state"), "{told:?}");
}

#[test]
fn a_scaled_ships_lift_and_door_are_still_theirs() {
    let grow = || r#"{"op":"scaleShip","args":[1.25]}"#.to_owned();
    // The walked space's set-in is in feet, so the next change makes the rooms' hidden parts again: after it, all is sound at the new size.
    let again = |s: &State, op: &str, patch: &str| then(s, &[format!(r#"{{"op":"{op}","args":["{}",{patch}]}}"#, link_key(s))]);
    let s = again(&made(&[lifted(false, &["Low", "High"]), vec![grow()]].concat()), "setLiftLink", r#"{"crew":false}"#);
    let m = made_of(&link(&s));
    let size = m.size.unwrap();
    assert!((size[0] - 1.25 * 6.561_679_790_026_246).abs() < 1e-6, "{size:?}");
    assert_eq!(sound(&s).unwrap(), Vec::<String>::new());
    assert_eq!(super::joints::passes(&s).unwrap(), Vec::<String>::new());
    let whole = hull_faces(&made(&[at_the_hull(), vec![grow()]].concat()));
    let s = again(&made(&[at_the_hull(), vec![way_out(), grow()]].concat()), "setRoomLink", r#"{"crew":true}"#);
    assert_eq!(sound(&s).unwrap(), Vec::<String>::new());
    // Taken away, its hole closes to the hull's own faces at the new size.
    let s = then(&s, &[format!(r#"{{"op":"removeRoomLink","args":["{}"]}}"#, link_key(&s))]);
    let now = hull_faces(&s);
    assert!(now.len() == whole.len() && now.iter().zip(&whole).all(|(a, b)| (0..3).all(|k| (a[k] - b[k]).abs() < 1e-9)), "{} corners, {}", now.len(), whole.len());
}

/// The middle of a part's box.
fn middle(s: &State, id: PartId) -> [f64; 3] {
    let b = crate::interior::extent::part_bounds(s.design().parts.held(id).unwrap()).unwrap();
    std::array::from_fn(|k| (b.min[k] + b.max[k]) / 2.0)
}

fn newest(s: &State) -> PartId {
    s.design().parts.iter().last().unwrap().id
}

fn add_at(what: &str, at: [f64; 3], facing: [f64; 3]) -> String {
    format!(r#"{{"op":"addPartOfType","args":["{what}",{{"at":{at:?},"facing":{facing:?}}}]}}"#)
}

/// A screen on a room's west wall goes with the wall when the room is made wider, also when the wall got a door since the screen was put on it.
#[test]
fn a_screen_on_a_wall_goes_with_it_when_the_room_is_resized() {
    let shape = |x: f64| format!(r#"{{"op":"reshapeRoom","args":["@Cabin",{{"seen":{{"kind":"pieces","pieces":[{}]}}}}]}}"#, rect("p1", [x, -8.0, 6.0, 8.0], 0.0, 10.0));
    let s = made(&[hull("[-30,-20,-6]", "[30,20,20]"), room("Cabin", &at(0.0, 0.0, 0.0), &[rect("p1", [-6.0, -8.0, 6.0, 8.0], 0.0, 10.0)])]);
    let walls = s.companion().rooms.as_ref().unwrap().rooms.values().next().unwrap().parts.iter().find(|p| p.job == OwnedJob::Surfaces).unwrap().part.unwrap();
    let s = then(&s, &[add_at("StatusAlert", [-5.9, 4.0, 5.0], [1.0, 0.0, 0.0])]);
    let screen = newest(&s);
    let s = then(&s, &[format!(r#"{{"op":"attachUse","args":[{screen},{walls}]}}"#)]);
    let was = middle(&s, screen);
    let holds = |s: &State, by: f64| {
        let now = middle(s, screen);
        assert!((now[0] - was[0] - by).abs() < 1e-6 && (now[1] - was[1]).abs() < 1e-6 && (now[2] - was[2]).abs() < 1e-6, "{was:?} is {now:?}, not {by} further");
    };
    let wider = then(&s, &[shape(-9.0)]);
    holds(&wider, -3.0);
    holds(&then(&wider, &[shape(-6.0)]), 0.0);
    let lounge = room("Lounge", &at(0.0, 0.0, 0.0), &[rect("p1", [6.5, -8.0, 20.0, 8.0], 0.0, 10.0)]);
    let door = joint("opening", "Lounge", "Cabin", &facing([1.0, 0.0], [6.5, 0.0, 0.0]), &standing(4.0, 7.5));
    holds(&then(&s, &[lounge, door, shape(-9.0)]), -3.0);
}

/// On a ship made larger, a screen on a console is as much further off it, and moves with it from there.
#[test]
fn a_screen_on_a_console_follows_it_on_a_scaled_ship() {
    let s = then(&made(&at_the_hull()), &[add_at("StationHelm", [0.0, 0.0, 3.0], [0.0, 1.0, 0.0])]);
    let desk = newest(&s);
    let s = then(&s, &[add_at("StatusAlert", [1.0, 2.0, 4.0], [0.0, 1.0, 0.0])]);
    let screen = newest(&s);
    let off = |s: &State| -> [f64; 3] { std::array::from_fn(|k| middle(s, screen)[k] - middle(s, desk)[k]) };
    let s = then(&s, &[format!(r#"{{"op":"attachUse","args":[{screen},{desk}]}}"#), r#"{"op":"scaleShip","args":[1.25]}"#.to_owned()]);
    let was = off(&s);
    let moved = then(&s, &[format!(r#"{{"op":"transformParts","args":[[{desk}],{}]}}"#, at(-2.0, 1.0, 0.0))]);
    assert!((middle(&moved, desk)[0] - middle(&s, desk)[0] + 2.0).abs() < 1e-9);
    assert!((0..3).all(|k| (off(&moved)[k] - was[k]).abs() < 1e-6), "{was:?} is {:?}", off(&moved));
}

/// A placed door from a library whose doorway was deleted and made again: once its own motion is back, its record names the doorway it has.
#[test]
fn a_reverted_door_names_its_rebuilt_doorway() {
    use crate::build::place_props::{LibraryInput, PlacePropsCommand};
    use crate::companion::doors::door_record_of;
    use crate::companion::index::{read_companion, ReadCompanionO};
    use crate::format::part_types::{DOOR, ROOM_VOID};
    let two = |y: f64| [("One", 0.0), ("Two", 21.5)].map(|(name, x)| format!(r#"{{"op":"addRoom","args":[{{"box":[[{x},{y},0],[{},{},12]]}},{{"name":"{name}"}}]}}"#, x + 20.0, y + 16.0)).to_vec();
    let one_of = |s: &State, ty: u8| s.design().parts.iter().filter(|p| p.ty == ty).map(|p| p.id).collect::<Vec<_>>();
    let empty = empty_ship().unwrap();
    let c = read_companion(r#"{"drydock":1,"library":{"id":"lib-test","next":1,"props":{}}}"#, &ReadCompanionO::default()).companion;
    let lib = then(&State::new(empty.design().clone(), c), &two(20.0));
    let rooms = one_of(&lib, crate::format::part_types::ROOM);
    let lib = then(&lib, &[format!(r#"{{"op":"addDoorBetween","args":[{},{},{{"center":[20.75,28,4]}}]}}"#, rooms[0], rooms[1])]);
    let lib = then(&lib, &[format!(r#"{{"op":"makeProp","args":["Door",[{}]]}}"#, one_of(&lib, DOOR)[0])]);
    let (key, prop) = lib.companion().library.as_ref().unwrap().props.iter().next().map(|(k, p)| (k.to_string(), p.clone())).unwrap();
    let mut to = prop.frame;
    to[7] -= 20.0;
    let placements = edits_of(&format!(r#"[{{"prop":"{key}","matrix":{},"roomGroup":"Two","backGroup":"One"}}]"#, list_of(&to)));
    let place = PlacePropsCommand { lib: LibraryInput { design: lib.design().clone(), companion: lib.companion().clone(), path: "Props.SoH".to_owned(), whole: false }, placements: crate::wire::Value::List(placements), linked: true };
    let s = Command::one(crate::model::edit::Edit::internal(Arc::new(place))).run(&then(&empty, &two(0.0)), &mut Cx::default()).unwrap_or_else(|e| panic!("{}", e.message)).state;
    let door = one_of(&s, DOOR)[0];
    let doorway = door_record_of(s.companion(), door).unwrap().made.voids[0];
    let s = then(&s, &[format!(r#"{{"op":"deletePart","args":[{doorway}]}}"#)]);
    let had = one_of(&s, ROOM_VOID);
    let s = then(&s, &[format!(r#"{{"op":"makeDoor","args":[[{door}],{{"motion":{{"kind":"swing","hinge":"left","angleDeg":60,"opensTo":"front"}}}}]}}"#)]);
    let rebuilt: Vec<PartId> = one_of(&s, ROOM_VOID).into_iter().filter(|id| !had.contains(id)).collect();
    assert_eq!(rebuilt.len(), 1);
    let s = then(&s, &[format!(r#"{{"op":"revertPropOverrides","args":[{{"part":{door}}}]}}"#)]);
    assert_eq!(door_record_of(s.companion(), door).unwrap().made.voids, rebuilt);
    assert_eq!(one_of(&s, ROOM_VOID).len(), had.len() + 1);
}

// ------------------------------------------------------------------ a ship for each check

/// A barrier tied to a door stops nobody, in any state of the door, and the ship is told once for all it has. An untied one holds.
#[test]
fn a_barrier_tied_to_a_door_stops_nobody_and_is_told() {
    use crate::companion::{DesignState, DoorsAre};
    use crate::geometry::movement::path_blocked;
    use crate::geometry::state::flight_state;
    let s = made(&cabin_door());
    let door = link(&s).part.unwrap();
    let wall = |y: f64, state: Option<u8>| {
        let tie = state.map_or(String::new(), |x| format!(r#",{{"assoc_part":{door},"assoc_state":{x}}}"#));
        format!(r#"{{"op":"addPartOfType","args":["Barrier",{{"faces":{{"shapes":[{{"shape":"box","args":[[-24,{y},0],[-16,{},9]]}}]}}}}{tie}]}}"#, y + 0.1)
    };
    let stops = |s: &State, doors| path_blocked(s.design(), &[-20.0, 0.5, 3.0], &[-20.0, 1.6, 3.0], &DesignState { doors, ..*flight_state() }).unwrap();
    let untied = then(&s, &[wall(1.0, None)]);
    assert!(stops(&untied, DoorsAre::Open) && stops(&untied, DoorsAre::Closed));
    assert_eq!(found(&untied), Vec::<String>::new());
    let tied = then(&s, &[wall(1.0, Some(DOOR_CLOSED.0)), wall(1.3, Some(DOOR_OPEN.0))]);
    assert!(!stops(&tied, DoorsAre::Open) && !stops(&tied, DoorsAre::Closed));
    let told = link_problems(tied.design(), tied.companion()).unwrap();
    assert_eq!(told.iter().map(|p| (p.id.as_ref(), p.parts.len())).collect::<Vec<_>>(), [("barrier-tied", 2)]);
}

/// The ramp's floor is a barrier tied to the door: it carries who walks down it and brings no warning. Nobody beside the ramp steps through the
/// floor's side onto nothing: a hull void lies under it, and without that they would.
#[test]
fn nobody_stands_on_nothing_under_a_ramp() {
    use crate::checks::diagnostics_ramp::{ramp_air, ramp_side_step_air, RampAirStepHow};
    use crate::format::part_types::{BARRIER, HULL_VOID};
    use crate::geometry::ground::landed_ground;
    use crate::geometry::movement::height_above_floor;
    use crate::geometry::rays::face_list_extents;
    use crate::geometry::state::landed_state;
    let s = made(&[at_the_hull(), vec![way_out().replace(r#""by":"none""#, r#""by":"ramp""#)]].concat());
    let door = link(&s).part.unwrap();
    let ground = landed_ground(s.design()).unwrap().unwrap();
    let air = |s: &State| ramp_air(s.design(), door, ground, None).unwrap();
    assert_eq!((air(&s).len(), ramp_side_step_air(s.design(), door, ground, None).unwrap().len()), (0, 0));
    assert_eq!(found(&s), Vec::<String>::new());
    let of = |ty| s.design().parts.iter().filter(move |p| p.ty == ty).map(|p| (p.id, crate::build::rooms::list_mesh(p).and_then(face_list_extents).unwrap()));
    assert_eq!(of(BARRIER).count(), 1);
    // Half way down, where the surface has fallen from the sill at 0 by half of the 6 ft to the ground.
    let half = |z: f64| height_above_floor(s.design(), &[-16.0, 0.3, z], landed_state(), None).unwrap();
    assert!((half(0.0) - 3.0).abs() < 0.05, "{}", half(0.0));
    let (under, _) = of(HULL_VOID).find(|(_, b)| b.min[1] > -2.0 && b.max[1] < 2.0).expect("a void under the floor");
    let without = then(&s, &[format!(r#"{{"op":"deletePart","args":[{under}]}}"#)]);
    assert!(air(&without).iter().any(|x| x.how == RampAirStepHow::Strafe));
}

/// The crew paths of a ramp meet at its top, which is solid while the door is shut. All are tied to the door, so crew open it before they set out for
/// there and nothing is told. With a path there untied, or none that leads on, it is.
#[test]
fn crew_paths_that_meet_in_a_ramps_doorway_are_told_only_when_they_dont_open_it() {
    use crate::format::part_types::PATH_WALK;
    let s = made(&[at_the_hull(), vec![way_out().replace(r#""by":"none""#, r#""by":"ramp""#)]].concat());
    let told = |s: &State| pathing_diagnostics(s.design()).unwrap().iter().filter(|p| p.id == *"door-path-end-in-door-void").count();
    // From the room out: the path through the door first, then the ones down the ramp.
    let paths: Vec<PartId> = s.design().parts.iter().filter(|p| p.ty == PATH_WALK).map(|p| p.id).collect();
    assert!(paths.len() >= 3, "{paths:?}");
    assert_eq!(told(&s), 0);
    let untied = then(&s, &[format!(r#"{{"op":"setPartSettings","args":[{},{{"assoc_part":0}}]}}"#, paths[1])]);
    assert!(told(&untied) > 0);
    let ended = then(&s, &paths[1..].iter().map(|p| format!(r#"{{"op":"deletePart","args":[{p}]}}"#)).collect::<Vec<_>>());
    assert!(told(&ended) > 0);
}

#[test]
fn a_low_opening_is_told() {
    let mut all = cabin_door();
    all.pop();
    all.push(joint("opening", "Cabin", "Corridor", &facing([0.0, 1.0], [-20.0, 4.0, 0.0]), &standing(4.0, 5.0)));
    assert_eq!(found(&made(&all)), ["door-low"]);
}

#[test]
fn two_lifts_with_a_stop_of_one_name() {
    let s = made(&lifted(false, &["Low", "High"]));
    assert_eq!(found(&s), Vec::<String>::new());
    let shape = |a: &str, b: &str| format!(r#"{{"shapes":[{{"shape":"box","args":[{a},{b}]}}]}}"#);
    let s = then(&s, &[format!(r#"{{"op":"addLift","args":[{{"car":{},"roomVoid":{},"stops":[{{"name":"High","offset":[25,0,0]}},{{"name":"Top","offset":[25,0,20]}}]}}]}}"#, shape("[-3,-3,0]", "[3,3,9]"), shape("[-2,-2,0]", "[2,2,8]"))]);
    assert_eq!(found(&s), ["lift-stop-name-twice"]);
}

#[test]
fn a_doorway_that_reaches_into_the_car_and_someone_who_idles_in_one() {
    let s = made(&lifted(false, &["Low", "High"]));
    let door = made_of(&link(&s)).held[0].part;
    let open = crate::model::state_parts::DOOR_OPEN.0;
    let into = format!(r#"{{"op":"addPartOfType","args":["RoomVoid",{{"faces":{{"shapes":[{{"shape":"box","args":[[-1.3,-1.5,0],[1.5,1.5,7]]}}]}}}},{{"assoc_part":{door},"assoc_state":{open}}}]}}"#);
    assert_eq!(found(&then(&s, &[into])), ["lift-doorway-in-car"]);
    let post = r#"{"op":"addPartOfType","args":["BerthCrew",{"at":[0.8,0,1],"facing":[1,0,0]}]}"#.to_owned();
    assert_eq!(found(&then(&s, &[post])), ["lift-doorway-idle"]);
}

#[test]
fn a_remote_door_with_no_way_in_and_a_hangar_without_gravity() {
    let hangar = |more: &str| [at_the_hull(), vec![way_out().replace(r#"{"by":"none"}"#, more)]].concat();
    let s = made(&hangar(r#"{"by":"none","hangar":{}}"#));
    assert_eq!(found(&s), Vec::<String>::new());
    let path = part(&link(&s), OwnedJob::Path, "path");
    assert_eq!(found(&then(&s, &[format!(r#"{{"op":"deletePart","args":[{path}]}}"#)])), ["remote-door-no-inside-path"]);
    let plain = r#"{"op":"setDesignProperties","args":[{"props":{"modules":{"cnc":234,"hull":237,"lifeSupport":238,"maneuverDrive":235,"powerPlant":239,"capacitor":352}}}]}"#.to_owned();
    assert_eq!(found(&then(&s, &[plain])), ["hangar-no-gravity"]);
}

#[test]
fn an_arch_joins_two_rooms_with_no_door_part() {
    let s = made(&[
        hull("[-30,-20,-6]", "[30,20,20]"),
        room("Mess", &list_of(&IDENTITY), &[rect("p1", [-20.0, -8.0, 0.0, 8.0], 0.0, 10.0)]),
        room("Lounge", &list_of(&IDENTITY), &[rect("p1", [0.5, -8.0, 20.0, 8.0], 0.0, 10.0)]),
        joint("opening", "Lounge", "Mess", &list_of(&across(0.5)), r#"[{"at":[-3,0]},{"at":[3,0]},{"at":[3,5],"bulge":1},{"at":[-3,5]}]"#),
    ]);
    let l = link(&s);
    assert!(l.part.is_none() && l.gap.is_none());
    assert_eq!(super::joints::passes(&s).unwrap(), Vec::<String>::new());
    assert_eq!(sound(&s).unwrap(), Vec::<String>::new());
}

/// The view, the pictures and a box have the car at the stop the design stores, "High" here, the first by name: the file keeps its faces by
/// the ship's middle.
#[test]
fn a_lifts_car_stands_at_its_stored_stop() {
    use crate::checks::report::box_of_faces;
    use crate::render::scene::{designer_state, preview_state, solid_faces, DoorsShown};
    let s = made(&lifted(false, &["Low", "High"]));
    let car = s.design().parts.iter().find(|p| p.ty == crate::format::part_types::LIFT).unwrap().clone();
    let raw = car.meshes().map(|m| box_of_faces(m).unwrap()).fold(f64::INFINITY, |z, b| z.min(b.min[2]));
    assert!(raw.abs() < 0.5, "stored by the ship's middle: {raw}");
    for (state, ship) in [(preview_state(), true), (designer_state(), false)] {
        let m = solid_faces(&car, state, ship, &DoorsShown::new()).unwrap().unwrap();
        let low = box_of_faces(&m).unwrap().min[2];
        assert!((low - 12.0).abs() < 0.5, "drawn at {low} ft");
        assert!(Arc::ptr_eq(&m, &solid_faces(&car, state, ship, &DoorsShown::new()).unwrap().unwrap()), "kept with the part");
    }
    // Moved as a part, it goes along whole.
    let went = then(&s, &[format!(r#"{{"op":"transformParts","args":[[{}],[0,-1,0,5, 1,0,0,0, 0,0,1,3, 0,0,0,1]]}}"#, car.id)]);
    let m = solid_faces(went.design().parts.held(car.id).unwrap(), preview_state(), true, &DoorsShown::new()).unwrap().unwrap();
    let was = solid_faces(&car, preview_state(), true, &DoorsShown::new()).unwrap().unwrap();
    for (a, b) in was.shape.pos.view().iter().zip(m.shape.pos.view().iter()) {
        assert!((b[0] - (5.0 - a[1])).abs() < 1e-3 && (b[1] - a[0]).abs() < 1e-3 && (b[2] - a[2] - 3.0).abs() < 1e-3, "{a:?} went to {b:?}");
    }
}

/// A hull with normals that point into it, on its far wall and on the wall that is cut, takes an entrance: many ships have some, and the cut
/// makes none on the walls that had none.
#[test]
fn a_hull_lit_from_behind_takes_an_entrance() {
    use crate::mesh::{Columns, Mesh};
    use crate::model::commands::{replace_geometry, ReplaceGeometryOpts};
    let start = made(&at_the_hull());
    let id = start.design().parts.iter().next().unwrap().id;
    // The normals of the faces at x = `at` turned round.
    let turned = |s: &State, at: &[f64]| -> State {
        let m = s.design().parts.held(id).unwrap().meshes().next().unwrap().clone();
        let on = |c: u32| -> bool { let t = c / 3 * 3; at.iter().any(|x| (t..t + 3).all(|k| (m.shape.pos.view().at(k)[0] - x).abs() < 1e-6)) };
        let mut c = Columns::of(&m);
        c.nrm = c.nrm.set((0..m.corners_len() as u32).filter(|k| on(*k)).map(|k| (k, m.nrm.view().at(k).map(|x| -x))));
        State::new(replace_geometry(s.design(), id, &c.finish(Some(&m)), &ReplaceGeometryOpts::default()).unwrap().0, s.companion().clone())
    };
    // The walls with a corner lit from behind, by the side they face.
    let behind = |m: &Mesh| -> Vec<String> {
        let mut out: Vec<String> = m.shape.pos.view().tris().zip(0..).filter_map(|(t, i)| {
            let n = crate::geometry::rasterise::tri_normal(&t.map(|p| *p));
            m.nrm.view().tri(i).iter().any(|x| crate::vec3::dot(x, &n) < -0.1).then(|| format!("{:?}", n.map(|x| x.round() + 0.0)))
        }).collect();
        out.sort();
        out.dedup();
        out
    };
    for at in [&[30.0][..], &[-10.0], &[30.0, -10.0]] {
        let s = turned(&start, at);
        let had = behind(s.design().parts.held(id).unwrap().meshes().next().unwrap());
        assert_eq!(had.len(), at.len(), "the test's own hull: {had:?}");
        let now = then(&s, &[way_out()]);
        assert_ne!(hull_faces(&now), hull_faces(&s), "{at:?}: the hull is cut");
        assert_eq!(behind(now.design().parts.held(id).unwrap().meshes().next().unwrap()), had, "{at:?}");
        assert_eq!(super::joints::passes(&now).unwrap(), Vec::<String>::new());
    }
}

/// Where the hole itself would bring such a corner the cut is refused still.
#[test]
fn a_hole_that_is_lit_from_behind_is_refused() {
    use crate::build::hull::boolean::{boolean_faces, BooleanMode, BooleanOptions};
    use crate::format::build::box_faces;
    use crate::mesh::Columns;
    let (hull, hole) = (box_faces(&[0.0; 3], &[20.0, 20.0, 20.0]), box_faces(&[-1.0, 5.0, 5.0], &[4.0, 9.0, 12.0]));
    let cut = |b: &Arc<crate::mesh::Mesh>| boolean_faces(&hull, b, BooleanMode::Difference, &BooleanOptions::default()).map(|_| ()).map_err(|e| e.message);
    assert_eq!(cut(&hole), Ok(()));
    let mut c = Columns::of(&hole);
    c.nrm = c.nrm.map(|n| n.map(|x| -x));
    let why = cut(&c.finish(Some(&hole))).unwrap_err();
    assert!(why.contains("would leave a corner lit from behind"), "{why}");
}

// ------------------------------------------------------------------ what follows a change

fn notes_of(s: &State, edit: &str) -> (State, Vec<String>) {
    let mut e = edit.to_owned();
    for (k, r) in s.companion().rooms.iter().flat_map(|e| e.rooms.iter()) {
        e = e.replace(&format!("\"@{}\"", r.name), &format!("\"{k}\""));
    }
    let one = read_list(edits_of(&format!("[{e}]")), &mut Budget::default()).unwrap().remove(0);
    let done = Command::one(one).run(s, &mut Cx::default()).unwrap_or_else(|e| panic!("{}", e.message));
    (done.state, done.told.notes.clone())
}

fn remove_last(s: &State) -> State {
    then(s, &[format!(r#"{{"op":"removeRoomLink","args":["{}"]}}"#, link_key(s))])
}

/// A hull moved, turned or made larger by itself, from under the door that is cut in it: the door stands in a hole there too, and once it goes
/// the hull is what it would be with no door ever cut.
#[test]
fn a_hull_moved_from_under_its_door_is_cut_where_the_door_is() {
    let plain = made(&at_the_hull());
    let id = first_part(&plain);
    for m in [at(0.0, 3.0, 0.0), at(-0.5, 0.0, 1.0), "[1.1,0,0,0,0,1.1,0,0,0,0,1.1,0,0,0,0,1]".to_owned(), "[1,0,0,0,0,-1,0,0,0,0,1,0,0,0,0,1]".to_owned()] {
        let go = format!(r#"{{"op":"transformParts","args":[[{id}],{m}]}}"#);
        let s = then(&then(&plain, &[way_out()]), std::slice::from_ref(&go));
        let cuts = made_of(&link(&s)).cuts;
        assert!(link(&s).gap.is_none() && cuts.len() == 1, "{m}");
        assert_eq!(super::joints::passes(&s).unwrap(), Vec::<String>::new(), "{m}");
        let key = link_key(&s);
        let (now, notes) = notes_of(&s, &format!(r#"{{"op":"removeRoomLink","args":["{key}"]}}"#));
        assert!(!notes.iter().any(|n| n.contains("was changed since")), "{m}: {notes:?}");
        same_faces(&then(&plain, &[go]), &now, id).unwrap_or_else(|e| panic!("{m}: {e}"));
    }
}

/// A hull moved together with its room keeps its hole as it is.
#[test]
fn a_hull_moved_with_its_room_keeps_its_hole() {
    let s = made(&[at_the_hull(), vec![way_out()]].concat());
    let ids: Vec<String> = s.design().parts.iter().map(|p| p.id.to_string()).collect();
    let go = |y: f64| format!(r#"{{"op":"transformParts","args":[[{}],{}]}}"#, ids.join(","), at(0.0, y, 0.0));
    let now = then(&s, &[go(3.0), go(-3.0)]);
    same_faces(&s, &now, first_part(&s)).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(super::joints::passes(&now).unwrap(), Vec::<String>::new());
}

/// A jamb the user pulled in from the rim of a hole Drydock cut, in a wall painted since: it stays when the door goes.
#[test]
fn a_jamb_the_user_made_is_not_healed_away() {
    use crate::format::geometry::{encode_face_attr, FaceAttr};
    use crate::interior::work::Work;
    use crate::mesh::MeshBuilder;
    let s = made(&[at_the_hull(), vec![way_out()]].concat());
    let id = made_of(&link(&s)).cuts[0].part;
    let m = s.design().parts.held(id).unwrap().meshes().next().unwrap().clone();
    let paint = encode_face_attr(&FaceAttr { tex_index: None, color_theme: None, opacity: Some(0.5), paint: None, reflectivity: None, self_illumination: None, shine: None, surface_effect: None });
    let west = |p: &[f64; 3]| (p[0] + 10.0).abs() < 1e-6;
    let first = (0..m.faces()).find(|f| m.shape.pos.view().iter_of(m.corners(*f)).all(west)).unwrap();
    let mut b = MeshBuilder::new(0, 0);
    for f in 0..m.faces() {
        if f != first {
            b.copy_face(&m, f);
            continue;
        }
        for c in m.corners(f) {
            b.corner(*m.shape.pos.view().at(c), *m.nrm.view().at(c), m.uv.at(c), m.trailer(c));
        }
        b.face(m.kind(f), &paint, m.face_edges(f), None);
    }
    let (p, q, r, t) = ([-10.0, -2.0, 0.0], [-9.8, -2.0, 0.0], [-9.8, -2.0, 7.5], [-10.0, -2.0, 7.5]);
    for l in [[p, q, r], [p, r, t]] {
        l.iter().for_each(|x| b.corner(*x, [0.0, 1.0, 0.0], [0.0, 0.0], &[0]));
        b.face(1, m.attr(first), &[], None);
    }
    let mut w = Work::begin(&s).unwrap();
    w.replace_faces(id, &b.finish(Some(&m))).unwrap();
    let now = remove_last(&w.state());
    let jamb = faces_of(&now, id).iter().filter(|f| f.0.iter().all(|x| (x[1] + 2.0).abs() < 1e-6) && f.0.iter().any(|x| (x[0] + 9.8).abs() < 1e-6)).count();
    assert_eq!(jamb, 2);
}

/// What a link's `made` holds that this version doesn't know or can't read is written back with every change.
#[test]
fn what_a_link_remembers_in_other_words_is_kept() {
    use crate::interior::keep::with_made;
    use crate::js::json::{parse, stringify, Map};
    use crate::wire::Value;
    let s = made(&[at_the_hull(), vec![way_out()]].concat());
    let l = link(&s);
    let Some(Value::Obj(mut m)) = l.extra.as_ref().and_then(|e| e.get("made")).cloned() else { panic!("nothing is remembered") };
    let odd = |t: &str| parse(t).unwrap();
    m.insert("later".to_owned(), odd(r#"{"a":1}"#));
    m.insert("riser".to_owned(), odd(r#""steep""#));
    for k in ["cuts", "held"] {
        let Some(Value::List(mut all)) = m.get(k).cloned() else { panic!("no {k}") };
        let Value::Obj(one) = &mut all[0] else { panic!("{k} is no list of objects") };
        one.insert("hue".to_owned(), odd("7"));
        all.push(odd(r#"{"part":"another kind"}"#));
        m.insert(k.to_owned(), Value::List(all));
    }
    let Some(Value::Obj(mut down)) = m.get("down").cloned() else { panic!("no way down") };
    down.insert("rail".to_owned(), odd("true"));
    m.insert("down".to_owned(), Value::Obj(down));
    let mut extra = Map::new();
    extra.insert("made".to_owned(), Value::Obj(m));
    let l = RoomLink { extra: Some(Arc::new(extra)), ..(*l).clone() };
    let mut made = made_of(&l);
    assert_eq!(made.cuts.len(), 1);
    made.width = Some(4.0);
    let now = with_made(l, &made);
    let text = stringify(&Value::Obj((**now.extra.as_ref().unwrap()).clone()), None);
    for x in [r#""later":{"a":1}"#, r#""riser":"steep""#, r#""hue":7"#, r#"{"part":"another kind"}"#, r#""rail":true"#, r#""width":4"#] {
        assert!(text.contains(x), "{x} is gone: {text}");
    }
    assert_eq!(text.matches(r#""hue":7"#).count(), 2);
    assert_eq!(text.matches("another kind").count(), 2);
    assert_eq!(made_of(&now), made);
}

/// A hangar door in the roof and one in the belly: a landed ship can open each, and people coming aboard elsewhere aren't sent to it.
#[test]
fn a_hangar_door_in_a_roof_or_a_belly_opens_from_inside() {
    use crate::geometry::obstruction::{is_inside_hull, obstruction_model};
    use crate::geometry::paths::path_segment_ends;
    let all = |place: &str| vec![hull("[-30,-30,-0.5]", "[30,30,20]"), room("Bay", &at(0.0, 0.0, 0.0), &[rect("p1", [-28.0, -28.0, 28.0, 28.0], 0.0, 19.5)]), format!(r#"{{"op":"addEntrance","args":[{{"room":"@Bay","at":{place},"outline":{}}},{{"by":"none","hangar":{{}}}}]}}"#, standing(16.0, 16.0))];
    for place in ["[1,0,0,0,0,-1,0,0,0,0,-1,19.5,0,0,0,1]", "[1,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1]"] {
        let mut edits = all(place);
        let last = edits.pop().unwrap();
        let (s, notes) = notes_of(&made(&edits), &last);
        assert!(link(&s).gap.is_none(), "{place}: {notes:?}");
        assert!(notes.iter().any(|n| n.starts_with("A ship inside can open this door by remote")), "{notes:?}");
        assert!(!notes.iter().any(|n| n.contains("no walk path")), "{notes:?}");
        assert_eq!(found(&s), Vec::<String>::new(), "{place}");
        let ends = path_segment_ends(s.design().parts.held(part(&link(&s), OwnedJob::Path, "path")).unwrap()).unwrap().unwrap();
        let m = obstruction_model(s.design(), crate::geometry::state::landed_state()).unwrap();
        assert!(ends.iter().all(|e| is_inside_hull(&m, e).unwrap()), "{place}: {ends:?} would be a way out of the ship");
        let (laid, told) = notes_of(&s, r#"{"op":"layCrewPaths","args":[]}"#);
        assert!(!told.iter().any(|n| n.contains("can't")), "{place}: {told:?}");
        assert_eq!(sound(&laid).unwrap(), Vec::<String>::new(), "{place}");
    }
}

/// The faces a door has more when open than shut, and their lowest and highest place.
fn treads(s: &State) -> Option<(usize, f64, f64)> {
    use crate::format::parts::PartBody;
    let door = s.design().parts.held(link(s).part?)?;
    let PartBody::State(b) = &door.body else { return None };
    let of = |state| b.meshes.iter().find(|m| m.state == state).map(|m| m.mesh.clone());
    let (shut, open) = (of(DOOR_CLOSED)?, of(crate::model::state_parts::DOOR_OPEN)?);
    let z: Vec<f64> = (shut.faces()..open.faces()).flat_map(|f| open.shape.pos.view().iter_of(open.corners(f)).map(|p| p[2]).collect::<Vec<_>>()).collect();
    (!z.is_empty()).then(|| ((open.faces() - shut.faces()) as usize, z.iter().copied().fold(f64::INFINITY, f64::min), z.iter().copied().fold(f64::NEG_INFINITY, f64::max)))
}

/// An entrance's ramp or stairs stay to be seen when its door is changed, and reach the ground from wherever the door goes.
#[test]
fn a_changed_entrance_keeps_its_ramp() {
    for by in ["ramp", "stairs"] {
        let s = made(&[at_the_hull(), vec![way_out().replace(r#""by":"none""#, &format!(r#""by":"{by}""#))]].concat());
        // The top step is a riser under the sill.
        let under = if by == "stairs" { 0.6 } else { 0.0 };
        let first = treads(&s).unwrap_or_else(|| panic!("no {by} to see"));
        assert!((first.1 + 6.0).abs() < 0.1 && (first.2 + under).abs() < 0.05, "{by}: {first:?}");
        assert_eq!(sound(&s).unwrap(), Vec::<String>::new(), "{by}");
        let key = link_key(&s);
        let set = |patch: &str| format!(r#"{{"op":"setRoomLink","args":["{key}",{patch}]}}"#);
        for patch in [format!(r#"{{"outline":{}}}"#, standing(5.0, 8.0)), r#"{"door":{"preset":"hatch"}}"#.to_owned()] {
            let now = then(&s, &[set(&patch)]);
            assert_eq!(treads(&now).map(|t| t.0), Some(first.0), "{by}, {patch}");
            assert_eq!(sound(&now).unwrap(), Vec::<String>::new(), "{by}, {patch}");
        }
        // Its sill half a foot up, then the whole room a little more: much higher and a ramp this steep would end too far off this hull.
        let up = then(&s, &[set(&format!(r#"{{"at":{}}}"#, facing([1.0, 0.0], [-9.75, 1.0, 0.5])))]);
        let higher = then(&up, &[moved("Cabin", 0.0, 0.0, 0.2)]);
        for (now, sill) in [(&up, 0.5), (&higher, 0.7)] {
            let t = treads(now).unwrap();
            assert!((t.1 + 6.0).abs() < 0.05 && (t.2 - sill + under).abs() < 0.05, "{by}: {t:?} from a sill at {sill}");
        }
        assert_eq!(sound(&higher).unwrap(), Vec::<String>::new(), "{by}");
    }
}

/// Two legs that reach down to a height, under the hull of `at_the_hull`.
fn legs_to(z: f64) -> String {
    let leg = |y: f64| format!(r#"{{"shape":"box","args":[[20,{},{z}],[21,{},-5]]}}"#, y, y + 1.0);
    format!(r#"{{"op":"addLandingGear","args":[{{"shapes":[{},{}]}}]}}"#, leg(-10.0), leg(10.0))
}

fn steps_of(all: &[String]) -> Command {
    Command::list(read_list(edits_of(&format!("[{}]", all.join(","))), &mut Budget::default()).unwrap(), "One step").unwrap()
}

/// Where the last entrance's way down ends, less how far a ramp runs on below the ground, or a ladder's joint is over it.
fn foot(s: &State, by: &str) -> f64 {
    let p = s.design().parts.held(part(&link(s), OwnedJob::Steps, if by == "ladder" { "ladder" } else { "floor" })).unwrap();
    if by == "ladder" {
        let e = crate::geometry::paths::path_segment_ends(p).unwrap().unwrap();
        return e[0][2].min(e[1][2]) - crate::build::doorway::path_up_ft();
    }
    p.meshes().next().unwrap().shape.pos.view().iter().map(|q| q[2]).fold(f64::INFINITY, f64::min) + crate::build::ramp::ramp_ft::BELOW_GROUND_FT
}

/// All that the last link says of itself.
fn said_of(s: &State) -> String {
    format!("{:?}", link(s))
}

/// An entrance's way down ends on the ground after gear came, went, or a hull was put lower, in the same step: one undo takes both back.
#[test]
fn a_way_down_follows_the_ground() {
    for by in ["ramp", "stairs", "ladder"] {
        let s = made(&[at_the_hull(), vec![way_out().replace(r#""by":"none""#, &format!(r#""by":"{by}""#))]].concat());
        let mut doc = DesignDocument::new(s.design().clone(), Some(s.companion().clone())).unwrap();
        let mut states = vec![bytes(doc.state()).unwrap()];
        let lower = r#"{"op":"addPartOfType","args":["Hull",{"faces":{"shapes":[{"shape":"box","args":[[12,-4,-6.6],[18,4,-5.5]]}]}}]}"#.to_owned();
        let mut go = |doc: &mut DesignDocument, edits: &[String], ground: f64| {
            let told = doc.apply(&steps_of(edits), Who(0), &mut Cx::default()).unwrap_or_else(|e| panic!("{by}: {}", e.message)).event;
            assert!((foot(doc.state(), by) - ground).abs() < 0.01, "{by}: ends at {}, the ground is at {ground}", foot(doc.state(), by));
            assert_eq!(told.notes.iter().filter(|n| n.contains("laid again")).count(), 1, "{by}: {:?}", told.notes);
            states.push(bytes(doc.state()).unwrap());
        };
        assert!((foot(doc.state(), by) + 6.0).abs() < 0.01);
        // A list of edits is one step, with the gear in it.
        go(&mut doc, &[legs_to(-6.5), r#"{"op":"addPartOfType","args":["PathWalk",{"from":[0,0,3],"to":[2,0,3]}]}"#.to_owned()], -6.5);
        let gear = doc.design().parts.iter().find(|p| p.ty == crate::format::part_types::LANDING_GEAR).unwrap().id;
        go(&mut doc, &[lower], -6.6);
        let hull = doc.design().parts.iter().filter(|p| p.ty == crate::format::part_types::HULL).last().unwrap().id;
        go(&mut doc, &[format!(r#"{{"op":"transformParts","args":[[{hull}],{}]}}"#, at(0.0, 0.0, 0.3))], -6.5);
        go(&mut doc, &[format!(r#"{{"op":"deletePart","args":[{gear}]}}"#)], -6.3);
        // Each step back and again, the record with it.
        for i in (0..4).rev() {
            doc.undo().unwrap();
            assert!(bytes(doc.state()).unwrap() == states[i], "{by}: undone to {i}");
        }
        for (i, was) in states.iter().enumerate().skip(1) {
            doc.redo().unwrap();
            assert!(bytes(doc.state()).unwrap() == *was, "{by}: done again to {i}");
        }
    }
}

/// On legs too long for the ramp the gear is added all the same: the ramp stays where it was, and the answer says so.
#[test]
fn a_ramp_that_cant_reach_the_new_ground_stays_and_is_told() {
    let s = made(&[at_the_hull(), vec![way_out().replace(r#""by":"none""#, r#""by":"ramp""#)]].concat());
    let mut doc = DesignDocument::new(s.design().clone(), Some(s.companion().clone())).unwrap();
    let told = doc.apply(&steps_of(&[legs_to(-14.0)]), Who(0), &mut Cx::default()).unwrap().event;
    assert_eq!(doc.design().parts.len(), s.design().parts.len() + 1);
    assert_eq!((said_of(doc.state()), foot(doc.state(), "ramp")), (said_of(&s), foot(&s, "ramp")));
    assert!(told.notes.iter().any(|n| n.contains("ramp of the entrance to Cabin") && n.contains("can't be laid on the new ground: there is no longer room between the door and the ground. Change")), "{:?}", told.notes);
    assert!(!told.notes.iter().any(|n| n.contains("spec") || n.contains("can't lay")), "{:?}", told.notes);
}

/// An entrance first built where its ramp has no room says so in a user's words: no part numbers, no fields of the ramp builder.
#[test]
fn an_entrance_whose_ramp_doesnt_fit_says_so_in_plain_words() {
    let s = made(&[at_the_hull(), vec![legs_to(-14.0)]].concat());
    let cabin = super::room_edits::key(&s, "Cabin");
    let mut doc = DesignDocument::new(s.design().clone(), Some(s.companion().clone())).unwrap();
    let told = doc.apply(&steps_of(&[way_out().replace(r#""by":"none""#, r#""by":"ramp""#).replace("@Cabin", &cabin)]), Who(0), &mut Cx::default()).unwrap().event;
    assert!(told.notes.iter().any(|n| n.starts_with("The entrance has no way down: the ramp doesn't fit between the door and the ground.")), "{:?}", told.notes);
    assert!(!told.notes.iter().any(|n| n.contains("spec") || n.contains("can't lay")), "{:?}", told.notes);
}

/// A step that leaves the ground where it is leaves a way down alone, also one that was left behind before Drydock laid them again; so does a
/// ship's being opened. One without an entrance has nothing done to it.
#[test]
fn a_way_down_is_left_alone_while_the_ground_stays() {
    let s = made(&[at_the_hull(), vec![way_out().replace(r#""by":"none""#, r#""by":"ramp""#)]].concat());
    // Not through a document, so the ramp stays behind.
    let old = then(&s, &[legs_to(-6.5)]);
    assert_eq!(said_of(&old), said_of(&s));
    let mut doc = DesignDocument::new(old.design().clone(), Some(old.companion().clone())).unwrap();
    assert!(bytes(doc.state()).unwrap() == bytes(&old).unwrap());
    let path = r#"{"op":"addPartOfType","args":["PathWalk",{"from":[0,0,3],"to":[2,0,3]}]}"#.to_owned();
    let told = doc.apply(&steps_of(std::slice::from_ref(&path)), Who(0), &mut Cx::default()).unwrap().event;
    assert!(!told.notes.iter().any(|n| n.contains("ground")), "{:?}", told.notes);
    assert!(bytes(doc.state()).unwrap() == bytes(&then(&old, &[path])).unwrap());
    let bare = made(&at_the_hull());
    let mut doc = DesignDocument::new(bare.design().clone(), Some(bare.companion().clone())).unwrap();
    doc.apply(&steps_of(&[legs_to(-6.5)]), Who(0), &mut Cx::default()).unwrap();
    assert!(bytes(doc.state()).unwrap() == bytes(&then(&bare, &[legs_to(-6.5)])).unwrap());
}

/// Beside a ramp or stairs nobody comes to stand on nothing, whether the door is open or shut, whichever way it opens, and after the way down was
/// laid again elsewhere. The ramp's voids are measured against the collision shapes, and those of a turned ship aren't the ship's own.
#[test]
fn nobody_stands_on_nothing_beside_an_entrance() {
    use crate::checks::diagnostics_ramp::{ramp_air, ramp_side_step_air};
    use crate::geometry::ground::landed_ground;
    // The hull, the room by its wall, and the way in with the sill's middle.
    let sides = [
        ("out to -x", "[-10,-20,-6]", "[30,20,20]", [-9.5, -8.0, 6.0, 8.0], [1.0, 0.0], [-9.75, 0.0, 0.0]),
        ("out to +x", "[-30,-20,-6]", "[10,20,20]", [-6.0, -8.0, 9.5, 8.0], [-1.0, 0.0], [9.75, 0.0, 0.0]),
        ("out to -y", "[-20,-10,-6]", "[20,30,20]", [-8.0, -9.5, 8.0, 6.0], [0.0, 1.0], [0.0, -9.75, 0.0]),
        ("out to +y", "[-20,-30,-6]", "[20,10,20]", [-8.0, -6.0, 8.0, 9.5], [0.0, -1.0], [0.0, 9.75, 0.0]),
    ];
    let mut wrong = vec![];
    for by in ["ramp", "stairs"] {
        for (side, lo, hi, plan, way, sill) in sides {
            let entrance = format!(r#"{{"op":"addEntrance","args":[{{"room":"@Cabin","at":{},"outline":{}}},{{"by":"{by}"}}]}}"#, facing(way, sill), standing(4.0, 7.5));
            let s = made(&[hull(lo, hi), room("Cabin", &at(0.0, 0.0, 0.0), &[rect("p1", plan, 0.0, 10.0)]), entrance]);
            let set = |patch: String| format!(r#"{{"op":"setRoomLink","args":["{}",{patch}]}}"#, link_key(&s));
            let higher = then(&s, &[set(format!(r#"{{"at":{}}}"#, facing(way, [sill[0], sill[1], 0.5])))]);
            let wider = then(&s, &[set(format!(r#"{{"outline":{}}}"#, standing(5.0, 8.0)))]);
            // Laid again on one side alone: it is the same code on each.
            let laid = [(&s, "new"), (&higher, "higher"), (&wider, "wider")];
            for (s, what) in laid.into_iter().take(if side == "out to -x" { 3 } else { 1 }) {
                let (d, door) = (s.design(), link(s).part.unwrap());
                let ground = landed_ground(d).unwrap().unwrap();
                let air = ramp_air(d, door, ground, None).unwrap();
                let off = ramp_side_step_air(d, door, ground, None).unwrap();
                if !air.is_empty() || !off.is_empty() {
                    wrong.push(format!("{by} {side}, {what}: {} and {}, first {:?}", air.len(), off.len(), air.first().map(|x| (x.s.doors, x.s.gear, x.q))));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "steps onto nothing:\n{}", wrong.join("\n"));
}

/// The same of a way out on neither of the ship's axes: its voids are measured on the ship as it lies, not on one turned to an axis.
#[test]
fn nobody_stands_on_nothing_beside_an_entrance_askew() {
    use crate::checks::diagnostics_ramp::{ramp_air, ramp_side_step_air};
    use crate::geometry::ground::landed_ground;
    let mut wrong = vec![];
    for by in ["ramp", "stairs"] {
        for degrees in [12.0_f64, 30.0, 45.0, 118.0] {
            let (s, c) = degrees.to_radians().sin_cos();
            let turned = format!("[{c},{},0,0,{s},{c},0,0,0,0,1,0,0,0,0,1]", -s);
            let plain = made(&[hull("[-10,-20,-6]", "[30,20,20]")]);
            let ship = then(&plain, &[format!(r#"{{"op":"transformParts","args":[[{}],{turned}]}}"#, first_part(&plain))]);
            let entrance = format!(r#"{{"op":"addEntrance","args":[{{"room":"@Cabin","at":{},"outline":{}}},{{"by":"{by}"}}]}}"#, facing([c, s], [-9.75 * c, -9.75 * s, 0.0]), standing(4.0, 7.5));
            let ship = then(&ship, &[room("Cabin", &turned, &[rect("p1", [-9.5, -8.0, 6.0, 8.0], 0.0, 10.0)]), entrance]);
            let (d, door) = (ship.design(), link(&ship).part.unwrap());
            let ground = landed_ground(d).unwrap().unwrap();
            // It was laid, and comes down out of the hull the way the door faces.
            let floor = d.parts.held(part(&link(&ship), OwnedJob::Steps, "floor")).unwrap().meshes().next().unwrap().clone();
            let out = floor.shape.pos.view().iter().map(|q| -(q[0] * c + q[1] * s)).fold(f64::NEG_INFINITY, f64::max);
            let aside = floor.shape.pos.view().iter().map(|q| (q[1] * c - q[0] * s).abs()).fold(0.0, f64::max);
            assert!(out > 15.0 && (aside - 2.0).abs() < 0.01, "{by} at {degrees}: {out} out and {aside} aside");
            let (air, off) = (ramp_air(d, door, ground, None).unwrap(), ramp_side_step_air(d, door, ground, None).unwrap());
            if !air.is_empty() || !off.is_empty() {
                wrong.push(format!("{by} at {degrees}: {} and {}, first {:?}", air.len(), off.len(), air.first().map(|x| (x.s.doors, x.s.gear, x.q))));
            }
        }
    }
    assert!(wrong.is_empty(), "steps onto nothing:\n{}", wrong.join("\n"));
}

/// A door, an opening, a window and a way out moved along their walls: each has all its parts at the new place, and none at the old.
#[test]
fn a_joint_moved_along_its_wall_takes_its_parts() {
    let two = |kind: &str| {
        let mut all = cabin_door();
        all.pop();
        all.push(joint(kind, "Cabin", "Corridor", &facing([0.0, 1.0], [-20.0, 4.0, 0.0]), &standing(4.0, 7.5)));
        (all, facing([0.0, 1.0], [-18.0, 4.0, 0.0]))
    };
    for (all, to) in [two("door"), two("opening"), two("window"), ([at_the_hull(), vec![way_out()]].concat(), facing([1.0, 0.0], [-9.75, 2.0, 0.0]))] {
        let s = made(&all);
        let (now, notes) = notes_of(&s, &format!(r#"{{"op":"setRoomLink","args":["{}",{{"at":{to}}}]}}"#, link_key(&s)));
        assert!(!notes.iter().any(|n| n.contains("by hand")), "{notes:?}");
        assert_eq!(now.design().parts.len(), s.design().parts.len());
        assert_eq!(sound(&now).unwrap(), Vec::<String>::new());
        if link(&now).kind != crate::companion::RoomLinkKind::Window {
            assert_eq!(super::joints::passes(&now).unwrap(), Vec::<String>::new());
        }
    }
}

/// The same of a lift whose stops were put elsewhere along the wall.
#[test]
fn a_lift_put_elsewhere_takes_its_parts() {
    let s = made(&lifted(true, &["Low", "High"]));
    let stops: Vec<String> = [("Low", 0.0), ("High", 12.0)].iter().map(|(n, z)| { let mut f = IDENTITY; f[11] = *z; stop_west(n, &f, 0.0, 2.0, 0.0) }).collect();
    let (now, notes) = notes_of(&s, &format!(r#"{{"op":"setLiftLink","args":["{}",{{"stops":[{}]}}]}}"#, link_key(&s), stops.join(",")));
    assert!(!notes.iter().any(|n| n.contains("by hand")), "{notes:?}");
    assert_eq!(now.design().parts.len(), s.design().parts.len());
    assert_eq!(sound(&now).unwrap(), Vec::<String>::new());
    assert_eq!(super::joints::passes(&now).unwrap(), Vec::<String>::new());
}

/// A lift whose car is a piece of a room's floor: its stops are stored, each with its call panel, and it says that crew don't ride it.
#[test]
fn a_floor_that_rises_has_its_stops_and_takes_no_crew() {
    use crate::format::part_types::{DOOR, LIFT};
    use crate::model::state_parts::decode_lift;
    let bay = room("Bay", &at(0.0, 0.0, 0.0), &[rect("p1", [0.0, 0.0, 30.0, 10.0], 0.0, 16.0), rect("p2", [0.0, 10.0, 30.0, 24.0], 0.0, 16.0), rect("p3", [0.0, 24.0, 30.0, 34.0], 2.5, 16.0)]);
    let stop = |z: f64| format!(r#"{{"room":"@Bay","at":{}}}"#, at(15.0, 17.0, z));
    let lift = |more: &str| format!(r#"{{"op":"addLiftLink","args":[{{"stops":[{},{}],"car":{{"room":"@Bay","piece":"p2"}}{more}}}]}}"#, stop(0.0), stop(2.5));
    let start = made(&[hull("[-20,-20,-6]", "[50,50,40]"), bay]);
    let s = then(&start, &[lift(""), moved("Bay", 1.0, 0.0, 0.0)]);
    let car = s.design().parts.iter().find(|p| p.ty == LIFT).unwrap();
    assert_eq!(decode_lift(car).unwrap().stops.len(), 2);
    assert_eq!(made_of(&link(&s)).stops.len(), 2);
    assert_eq!(s.design().parts.iter().filter(|p| p.ty == DOOR).count(), 2);
    let why = sent(&start, &[lift(r#","crew":true"#)]).err().unwrap().message;
    assert!(why.contains("crew") && why.ends_with("Nothing was changed."), "{why}");
    let why = sent(&s, &[format!(r#"{{"op":"setLiftLink","args":["{}",{{"crew":true}}]}}"#, link_key(&s))]).err().unwrap().message;
    assert!(why.contains("crew") && why.ends_with("Nothing was changed."), "{why}");
}

/// Three lifts between the same two decks: an edit that has nothing to do with their names leaves them.
#[test]
fn a_third_lift_leaves_the_seconds_stops_their_names() {
    let mut all = vec![hull("[-20,-60,-6]", "[30,60,70]")];
    for (i, name) in ["Low", "High"].iter().enumerate() {
        all.push(room(name, &at(0.0, 0.0, 12.0 * i as f64), &[rect("p1", [0.0, -40.0, 16.0, 40.0], 0.0, 10.0)]));
    }
    for y in [-20.0, 0.0, 20.0] {
        let stops: Vec<String> = [("Low", 0.0), ("High", 12.0)].iter().map(|(n, z)| { let mut f = IDENTITY; f[11] = *z; stop_west(n, &f, 0.0, y, 0.0) }).collect();
        all.push(format!(r#"{{"op":"addLiftLink","args":[{{"stops":[{}]}}]}}"#, stops.join(",")));
    }
    let s = made(&all);
    let names = |s: &State| -> Vec<String> { s.companion().rooms.as_ref().unwrap().links.values().flat_map(|l| made_of(l).stops).map(|x| x.name.to_string()).collect() };
    let was = names(&s);
    // Each lift that is added has the ones before it made again as well.
    for i in 0..2 {
        assert_eq!([&was[2 + i], &was[4 + i]], [&format!("{} Lift 2", was[i]), &format!("{} Lift 3", was[i])], "{was:?}");
    }
    assert_eq!(names(&then(&s, &[moved("Low", 0.0, 0.0, -0.5), moved("Low", 0.0, 0.0, 0.5)])), was);
}

/// A place on the floor of a room whose down is the ship's up is in that room: the game reads it a little up from there.
#[test]
fn a_place_on_a_floor_overhead_is_in_its_room() {
    use crate::interior::walker::room_of_place;
    let over = "[1,0,0,0,0,-1,0,0,0,0,-1,10,0,0,0,1]";
    let s = made(&[hull("[-10,-20,-6]", "[30,20,20]"), room("Under", over, &[rect("p1", [0.0, -8.0, 16.0, 8.0], 0.0, 9.0)])]);
    assert!(room_of_place(s.design(), &[8.0, 0.0, 10.0], crate::geometry::state::flight_state()).unwrap().is_some());
}

/// A new room gets the sun with a window to the outside and loses it with the window; one whose Sunlit the user set keeps it.
#[test]
fn the_sun_follows_the_windows_until_the_user_says() {
    let sunlit = |s: &State| named(s, "Cabin").light[0].sunlit;
    let window = format!(r#"{{"op":"addRoomLink","args":[{{"kind":"window","from":"@Cabin","to":"outside","at":{},"outline":{}}}]}}"#, facing([1.0, 0.0], [-9.75, 0.0, 3.0]), standing(3.0, 3.0));
    let gone = |s: &State| then(s, &[format!(r#"{{"op":"removeRoomLink","args":["{}"]}}"#, link_key(s))]);
    let s = made(&at_the_hull());
    assert!(!sunlit(&s));
    let lit = then(&s, std::slice::from_ref(&window));
    assert!(sunlit(&lit));
    assert!(!sunlit(&gone(&lit)));
    let group = &named(&s, "Cabin").light[0].group;
    let chosen = then(&lit, &[format!(r#"{{"op":"setRoom","args":["@Cabin",{{"light":[{{"group":"{group}","light":"Bright","sunlit":false,"pieces":null}}]}}]}}"#)]);
    assert!(!sunlit(&then(&gone(&chosen), &[window])));
}

/// A walk path up a weightless shaft is told; the same one with gravity, and a level one, are not.
#[test]
fn a_walk_path_up_a_weightless_shaft_is_told() {
    let told = |mode: &str, top: f64| {
        let gravity = format!(r#"{{"op":"setRoom","args":["@Shaft",{{"gravity":[{{"mode":"{mode}","down":{{"kind":"flat","dir":[0,0,-1]}},"middle":"nobody","pieces":null}}]}}]}}"#);
        let walk = format!(r#"{{"op":"addPartOfType","args":["PathWalk",{{"from":[0,0,2],"to":[3,0,{top:?}]}}]}}"#);
        let s = made(&[hull("[-20,-20,-20]", "[20,20,30]"), room("Shaft", &at(0.0, 0.0, 0.0), &[rect("p1", [-5.0, -5.0, 5.0, 5.0], 0.0, 20.0)]), gravity, walk]);
        pathing_diagnostics(s.design()).unwrap().iter().filter(|p| p.id == "weightless-climb").count()
    };
    assert_eq!([told("none", 16.0), told("on", 16.0), told("none", 3.0)], [1, 0, 0]);
}

// ------------------------------------------------------------------ steps between two rooms beside each other

/// Two rooms with a wall each between them, the second's floor 2 ft higher, and a flight from one into the other.
fn next_door(kind: &str, high: f64) -> Vec<String> {
    let o = at(0.0, 0.0, 0.0);
    vec![
        hull("[-20,-20,-6]", "[60,20,24]"),
        room("Mess", &o, &[rect("p1", [0.0, -8.0, 20.0, 8.0], 0.0, high)]),
        room("Loft", &o, &[rect("p1", [20.5, -8.0, 40.0, 8.0], 2.0, 2.0 + high)]),
        format!(r#"{{"op":"addSteps","args":[{{"kind":"{kind}","from":{{"room":"@Mess","at":[14,0,0]}},"to":{{"room":"@Loft","at":[26,1,2]}}}}]}}"#),
    ]
}

/// The triangles of the two rooms' plain surfaces and of the link's lining, each with its stored normals.
fn drawn(s: &State) -> Vec<([[f64; 3]; 3], [[f64; 3]; 3])> {
    let mut ids: Vec<PartId> = ["Mess", "Loft"].iter().flat_map(|n| named(s, n).parts.iter().filter(|p| p.job == OwnedJob::Surfaces).filter_map(|p| p.part).collect::<Vec<_>>()).collect();
    ids.push(part(&link(s), OwnedJob::Lining, "lining"));
    let mut out = vec![];
    for id in ids {
        for m in s.design().parts.held(id).unwrap().meshes() {
            let (pos, nrm) = (m.shape.pos.view(), m.nrm.view());
            out.extend((0..m.corners_len() as u32).step_by(3).map(|c| ([0, 1, 2].map(|k| *pos.at(c + k)), [0, 1, 2].map(|k| *nrm.at(c + k)))));
        }
    }
    out
}

/// How many of the triangles a line goes through.
fn met(all: &[([[f64; 3]; 3], [[f64; 3]; 3])], a: [f64; 3], b: [f64; 3]) -> usize {
    use crate::vec3::{cross, dot, sub};
    let way = sub(&b, &a);
    let hit = |t: &[[f64; 3]; 3]| {
        let n = cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0]));
        let far = dot(&n, &sub(&t[0], &a)) / dot(&n, &way);
        let p: [f64; 3] = std::array::from_fn(|k| a[k] + far * way[k]);
        let beside = |i: usize| dot(&cross(&sub(&t[(i + 1) % 3], &t[i]), &sub(&p, &t[i])), &n);
        (0.0..=1.0).contains(&far) && (0..3).all(|i| beside(i) >= 0.0)
    };
    all.iter().filter(|x| hit(&x.0)).count()
}

fn way_is_open(s: &State, what: &str) {
    let all = drawn(s);
    // Along the flight, which runs aside by a foot: at the shins, at the head, and at both shoulders.
    for (aside, up) in [(0.0, 0.7), (0.0, 6.0), (1.4, 3.0), (-1.4, 3.0)] {
        assert_eq!(met(&all, [14.5, 0.04 + aside, 0.08 + up], [25.5, 0.96 + aside, 1.92 + up]), 0, "{what}: something drawn stands in the way, {aside} aside and {up} up");
    }
    // Over the hole and beside it each room still has its wall, and the ceiling over the flight is whole.
    assert_eq!(met(&all, [19.0, 0.51, 8.8], [21.5, 0.52, 8.8]), 2, "{what}: the walls over the hole");
    assert_eq!(met(&all, [19.0, 4.03, 4.1], [21.5, 4.05, 4.1]), 2, "{what}: the walls beside it");
    assert_eq!(met(&all, [18.03, 0.31, 5.0], [18.04, 0.32, 14.0]), 1, "{what}: the ceiling");
    for (t, stored) in &all {
        let n = crate::geometry::rasterise::tri_normal(t);
        assert!(stored.iter().all(|x| crate::vec3::dot(x, &n) > 0.999), "{what}: a normal of {t:.2?} is {stored:.2?}");
    }
}

#[test]
fn a_ramp_or_stairs_into_the_room_next_door_go_through_a_hole_in_both_walls() {
    for kind in ["slope", "stairs"] {
        let s = made(&next_door(kind, 10.0));
        assert_eq!(sound(&s).unwrap(), Vec::<String>::new(), "{kind}");
        way_is_open(&s, kind);
        // The lining looks into the way.
        let lining = part(&link(&s), OwnedJob::Lining, "lining");
        for t in crate::geometry::rasterise::mesh_tris(s.design().parts.held(lining).unwrap().meshes().next().unwrap()) {
            let n = crate::geometry::rasterise::tri_normal(&t);
            assert!(crate::vec3::dot(&n, &crate::vec3::sub(&[20.25, 0.52, 4.0], &t[0])) > 0.0, "{kind}: {t:.2?} looks away");
        }
        // Made again, for itself and with a room that changes, both walls keep the hole.
        way_is_open(&then(&s, &[r#"{"op":"refitWalked","args":["@Mess"]}"#.to_owned()]), "made again");
        let wider = format!(r#"{{"op":"reshapeRoom","args":["@Loft",{{"seen":{{"kind":"pieces","pieces":[{}]}}}}]}}"#, rect("p1", [20.5, -10.0, 44.0, 10.0], 2.0, 12.0));
        way_is_open(&then(&s, &[wider]), "the other room reshaped");
        // Taken away, the walls are whole again.
        let gone = then(&s, &[format!(r#"{{"op":"removeRoomLink","args":["{}"]}}"#, link_key(&s))]);
        let before = made(&next_door(kind, 10.0)[..3]);
        for name in ["Mess", "Loft"] {
            let count = |s: &State| named(s, name).parts.iter().filter(|p| p.job == OwnedJob::Surfaces).map(|p| s.design().parts.held(p.part.unwrap()).unwrap().meshes().map(|m| m.corners_len()).sum::<usize>()).sum::<usize>();
            assert_eq!(count(&gone), count(&before), "{kind}: {name}");
        }
    }
}

/// The upper floor begins at the flight's sides and its end, and what stands open below its edge is closed by one face, not by two.
#[test]
fn nothing_shows_between_the_upper_floor_and_a_flight_from_the_room_next_door() {
    let (run, half) = (145f64.sqrt(), crate::interior::steps::WIDTH_FT / 2.0);
    // `along` and `aside` in feet from the lower foot, on the way from (14, 0) to (26, 1).
    let place = |along: f64, aside: f64, z: f64| [14.0 + (12.0 * along - aside) / run, (along + 12.0 * aside) / run, z];
    for kind in ["slope", "stairs"] {
        let s = made(&next_door(kind, 10.0));
        let all = drawn(&s);
        let down = |along: f64, aside: f64| met(&all, place(along, aside, 2.3), place(along, aside, 1.99));
        for part in [0.6, 0.7, 0.8, 0.9, 0.97] {
            let along = part * run;
            for side in [-1.0, 1.0] {
                assert_eq!([down(along, side * (half - 0.02)), down(along, side * (half + 0.02))], [0, 1], "{kind}: the floor's edge at {part}, side {side}");
                // From over the middle of the way, past the floor's edge, down between it and the flight.
                let z = 1.0 + part;
                assert_eq!(met(&all, place(along, 0.0, z + 4.0), place(along, side * half * 1.1, z - 0.4)), 1, "{kind}: under the floor at {part}, side {side}");
            }
        }
        assert_eq!([down(run - 0.02, 0.3), down(run + 0.02, 0.3)], [0, 1], "{kind}: the end of the hole");
        if kind == "stairs" {
            assert_eq!(met(&all, place(run - 0.3, 0.3, 1.8), place(run + 0.3, 0.31, 1.8)), 1, "the last riser");
        }
    }
}

#[test]
fn steps_through_a_wall_too_low_for_them_are_refused() {
    for kind in ["slope", "stairs"] {
        let all = next_door(kind, 7.0);
        let s = made(&all[..3]);
        let why = sent(&s, &all[3..]).err().unwrap_or_else(|| panic!("{kind}: made all the same")).message;
        assert!(why.contains("too little wall") && why.contains("Mess"), "{why}");
    }
}

/// A hall with a ledge along one side, 12 ft up, and stairs of its own up to it.
#[test]
fn stairs_beside_a_ledge_at_any_place() {
    let hall = made(&[
        hull("[-30,-20,-6]", "[30,50,40]"),
        room("Hall", &at(0.0, 0.0, 0.0), &[rect("p1", [-15.0, 0.0, 15.0, 24.0], 0.0, 24.0), rect("p2", [-15.0, 24.0, 15.0, 30.0], 0.0, 11.0), rect("p3", [-15.0, 24.0, 15.0, 30.0], 12.0, 24.0)]),
    ]);
    let mut tries = vec![(5.0, 4.0, 24.5), (3.3, 6.0, 26.0), (5.0, 6.0, 24.0), (4.0, 2.0, 24.0)];
    tries.extend((0..=32).map(|k| (4.0, 2.0 + 0.25 * f64::from(k), 24.5)));
    let mut wrong = vec![];
    for (width, y, u) in tries {
        let stairs = format!(r#"{{"op":"addSteps","args":[{{"kind":"stairs","from":{{"room":"@Hall","at":[0,{y},0]}},"to":{{"room":"@Hall","at":[0,{u},12]}},"width":{width}}}]}}"#);
        match sent(&hall, &[stairs]) {
            Ok(s) if link(&s).gap.is_none() => {}
            Ok(s) => wrong.push(format!("{width} wide from {y} to {u}: a gap, {:?}", link(&s).gap)),
            Err(why) => wrong.push(format!("{width} wide from {y} to {u}: {}", why.message)),
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Rows of seats, each lower than the one behind it, and an aisle of stairs over all of them.
#[test]
fn stairs_up_through_tiers() {
    let tiers: Vec<String> = (0..8).map(|i| rect(&format!("p{}", i + 1), [-20.0, 4.0 * f64::from(i), 20.0, 4.0 * f64::from(i + 1)], -1.5 * f64::from(i), 16.0)).collect();
    let s = made(&[
        hull("[-30,-10,-20]", "[30,50,30]"),
        room("Hall", &at(0.0, 0.0, 0.0), &tiers),
        r#"{"op":"addSteps","args":[{"kind":"stairs","from":{"room":"@Hall","at":[0,30,-10.5]},"to":{"room":"@Hall","at":[0,2,0]},"width":4}]}"#.to_owned(),
    ]);
    assert!(link(&s).gap.is_none());
}

/// Scaling a window's lining in 3D resizes the window link's aperture, hull cut, lining, and glass together without detaching it as Edited.
#[test]
fn scaling_a_window_lining_resizes_its_aperture_and_keeps_it_following() {
    let s = made(&[
        hull("[-12,-12,-2]", "[12,12,12]"),
        room("Cabin", &at(0.0, 0.0, 0.0), &[rect("p1", [-10.0, -10.0, 10.0, 10.0], 0.0, 10.0)]),
        format!(r#"{{"op":"addRoomLink","args":[{{"kind":"window","from":"@Cabin","to":"outside","at":{},"outline":{}}}]}}"#, facing([-1.0, 0.0], [10.0, 0.0, 3.0]), standing(4.0, 3.0)),
    ]);
    let lining = part(&link(&s), OwnedJob::Lining, "lining");
    // Scale 1.5x around the window center (10, 0, 4.5).
    let scale = [1.5, 0.0, 0.0, -5.0, 0.0, 1.5, 0.0, 0.0, 0.0, 0.0, 1.5, -2.25, 0.0, 0.0, 0.0, 1.0];
    let after = then(&s, &[format!(r#"{{"op":"transformParts","args":[[{}],{scale:?}]}}"#, lining.0)]);
    let l = link(&after);
    assert!(l.gap.is_none());
    let xs: Vec<f64> = l.outline.iter().map(|c| c.at[0]).collect();
    let ys: Vec<f64> = l.outline.iter().map(|c| c.at[1]).collect();
    let w = xs.iter().copied().fold(f64::NEG_INFINITY, f64::max) - xs.iter().copied().fold(f64::INFINITY, f64::min);
    let h = ys.iter().copied().fold(f64::NEG_INFINITY, f64::max) - ys.iter().copied().fold(f64::INFINITY, f64::min);
    assert!((w - 6.0).abs() < 1e-4, "width should scale from 4 to 6 ft, got {w}");
    assert!((h - 4.5).abs() < 1e-4, "height should scale from 3 to 4.5 ft, got {h}");
    // The lining still follows Drydock (not marked Edited).
    let states = crate::build::room_owned::owned_states(after.design(), after.companion(), &link_key(&after)).unwrap();
    assert!(states.iter().all(|st| st.state == crate::build::room_owned::OwnedState::Follows));
}

/// Duplicating a hull part that has an interior window cut into it gives a clean solid copy without that hole.
#[test]
fn duplicating_a_hull_heals_interior_cuts_on_the_copy() {
    let bare = made(&[hull("[-12,-12,-2]", "[12,12,12]")]);
    let hull_id = bare.design().parts.iter().next().unwrap().id;
    let bare_faces = bare.design().parts.held(hull_id).unwrap().meshes().next().unwrap().faces();
    let with_window = then(&bare, &[
        room("Cabin", &at(0.0, 0.0, 0.0), &[rect("p1", [-10.0, -10.0, 10.0, 10.0], 0.0, 10.0)]),
        format!(r#"{{"op":"addRoomLink","args":[{{"kind":"window","from":"@Cabin","to":"outside","at":{},"outline":{}}}]}}"#, facing([-1.0, 0.0], [10.0, 0.0, 3.0]), standing(4.0, 3.0)),
    ]);
    let cut_faces = with_window.design().parts.held(hull_id).unwrap().meshes().next().unwrap().faces();
    assert!(cut_faces > bare_faces, "window should have cut the hull ({cut_faces} vs {bare_faces})");
    let shift = at(0.0, 40.0, 0.0);
    let duped = then(&with_window, &[format!(r#"{{"op":"duplicatePart","args":[{},{shift}]}}"#, hull_id.0)]);
    // Original hull still keeps its window cut; duplicate hull is whole (bare_faces).
    assert_eq!(duped.design().parts.held(hull_id).unwrap().meshes().next().unwrap().faces(), cut_faces);
    let copy_id = duped.design().parts.iter().filter(|p| p.ty == crate::format::part_types::HULL && p.id != hull_id).next().unwrap().id;
    let copy_faces = duped.design().parts.held(copy_id).unwrap().meshes().next().unwrap().faces();
    assert_eq!(copy_faces, bare_faces, "duplicated hull should have interior window hole healed");
}
