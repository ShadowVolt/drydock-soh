// SPDX-License-Identifier: MIT
//! Lane 1's edits of a room there is already: taken away, given another shape or frame, handed back, without surfaces, and too narrow. What
//! `sound` sees of them isn't asked again here.

use super::joints::{cabin_door, facing, list_of, sent, standing, stop_west, IDENTITY};
use super::rooms::{at, hull, rect, room};
use super::{bytes, edits_of, empty_ship, sound};
use crate::build::room_owned::{owned_states, OwnedState};
use crate::companion::{GapReason, OwnedJob, RoomRecord};
use crate::format::parts::PartId;
use crate::model::commands::{delete_part, replace_geometry, ReplaceGeometryOpts};
use crate::model::document::DesignDocument;
use crate::model::edit::{read_list, Budget, Command, Cx, State};
use crate::model::transform::transform_faces;
use crate::vec3::Vec3;
use std::sync::Arc;

pub(super) fn made(edits: &[String]) -> State {
    sent(&empty_ship().unwrap(), edits).unwrap_or_else(|e| panic!("{}", e.message))
}

pub(super) fn then(s: &State, edit: &str) -> State {
    sent(s, &[edit.to_owned()]).unwrap_or_else(|e| panic!("{edit}: {}", e.message))
}

/// The answer's sentences to one edit; rooms by "@Name".
pub(super) fn told(s: &State, edit: &str) -> Vec<String> {
    let mut e = edit.to_owned();
    for (k, r) in s.companion().rooms.iter().flat_map(|e| e.rooms.iter()) {
        e = e.replace(&format!("\"@{}\"", r.name), &format!("\"{k}\""));
    }
    let e = read_list(edits_of(&format!("[{e}]")), &mut Budget::default()).unwrap().remove(0);
    Command::one(e).run(s, &mut Cx::default()).unwrap_or_else(|e| panic!("{edit}: {}", e.message)).told.notes.clone()
}

pub(super) fn named(s: &State, name: &str) -> Arc<RoomRecord> {
    s.companion().rooms.as_ref().unwrap().rooms.values().find(|r| r.name == *name).unwrap_or_else(|| panic!("no {name}")).clone()
}

pub(super) fn key(s: &State, name: &str) -> String {
    s.companion().rooms.as_ref().unwrap().rooms.iter().find(|(_, r)| r.name == *name).unwrap().0.to_string()
}

pub(super) fn part(r: &RoomRecord, job: OwnedJob) -> PartId {
    r.parts.iter().find(|p| p.job == job).and_then(|p| p.part).unwrap_or_else(|| panic!("{} has no {job:?} part", r.name))
}

#[track_caller]
pub(super) fn is_sound(what: &str, s: &State) {
    let faults = sound(s).unwrap_or_else(|e| panic!("{what}: {}", e.message));
    assert!(faults.is_empty(), "{what}:\n{}", faults.join("\n"));
}

/// The top of a room's walked parts, in the ship.
pub(super) fn top(s: &State, name: &str) -> f64 {
    let m = s.design().parts.held(part(&named(s, name), OwnedJob::Walked)).unwrap().meshes().next().unwrap().clone();
    let top = m.shape.pos.view().iter().map(|p| p[2]).fold(f64::NEG_INFINITY, f64::max);
    top
}

fn box_room(name: &str, size: &str, frame: &str, more: &str) -> String {
    format!(r#"{{"op":"makeRoom","args":[{{"starter":"box","size":{size},"frame":{frame}}},{{"name":"{name}"{more}}}]}}"#)
}

const POST: &str = r#"{"op":"addPartOfType","args":["CitizenPost",{"at":[-20,12,0],"facing":[1,0,0]}]}"#;

// ------------------------------------------------------------------ taken away

#[test]
fn a_room_removed_leaves_its_neighbor_whole_and_a_gap() {
    let s = made(&[cabin_door(), vec![POST.to_owned()]].concat());
    is_sound("before", &s);
    let post = |s: &State| s.design().parts.iter().filter(|p| p.ty == crate::format::part_types::CITIZEN_POST).count();
    let doors = |s: &State| s.design().parts.iter().filter(|p| p.ty == crate::format::part_types::DOOR).count();
    assert_eq!((post(&s), doors(&s)), (1, 1));
    for (which, contents, left) in [("Cabin", false, (1, 1)), ("Cabin", true, (0, 0)), ("Corridor", true, (1, 1))] {
        let edit = format!(r#"{{"op":"removeRoom","args":["@{which}",{{"contents":{contents}}}]}}"#);
        let what = format!("{which} removed, contents {contents}");
        let now = then(&s, &edit);
        assert_eq!((post(&now), doors(&now)), left, "{what}: {:?}", told(&s, &edit));
        let e = now.companion().rooms.clone().unwrap();
        assert_eq!((e.rooms.len(), e.links.len()), (1, 1), "{what}");
        assert_eq!(e.links.values().next().unwrap().gap.as_ref().map(|g| g.why), Some(GapReason::FarEndGone), "{what}");
        is_sound(&what, &now);
        // The gap stays one when it is tried, and goes when it is taken out.
        let link = e.links.iter().next().unwrap().0.to_string();
        let tried = then(&now, &format!(r#"{{"op":"closeGap","args":["{link}"]}}"#));
        assert!(tried.companion().rooms.as_ref().unwrap().links.values().next().unwrap().gap.is_some(), "{what}");
        is_sound(&format!("{what}, its joint too"), &then(&now, &format!(r#"{{"op":"removeRoomLink","args":["{link}"]}}"#)));
    }
    assert!(told(&s, r#"{"op":"removeRoom","args":["@Cabin"]}"#).iter().any(|n| n == "1 part that stood in the room stayed."));
}

#[test]
fn a_room_with_a_way_out_goes_and_the_hull_closes() {
    let start = made(&[hull("[-10,-20,-6]", "[30,20,20]")]);
    let hull_of = |s: &State| -> Vec<Vec3> { s.design().parts.iter().next().unwrap().meshes().next().unwrap().shape.pos.view().iter().copied().collect() };
    let s = then(&start, &room("Cabin", &at(0.0, 0.0, 0.0), &[rect("p1", [-9.5, -8.0, 6.0, 8.0], 0.0, 10.0)]));
    let s = then(&s, &format!(r#"{{"op":"addEntrance","args":[{{"room":"@Cabin","at":{},"outline":{}}},{{"by":"none"}}]}}"#, facing([1.0, 0.0], [-9.75, 0.0, 0.0]), standing(4.0, 7.5)));
    assert_ne!(hull_of(&s), hull_of(&start));
    let s = then(&s, r#"{"op":"removeRoom","args":["@Cabin"]}"#);
    let e = s.companion().rooms.clone().unwrap();
    assert_eq!((e.rooms.len(), e.links.len(), s.design().parts.len()), (0, 0, 1));
    assert_eq!(hull_of(&s), hull_of(&start));
}

#[test]
fn a_top_held_down_goes_back_up_and_a_lift_keeps_its_stops() {
    let one = |name: &str, z: f64| room(name, &at(0.0, 0.0, z), &[rect("p1", [0.0, -8.0, 16.0, 8.0], 0.0, 10.0)]);
    let low = made(&[hull("[-20,-20,-6]", "[30,20,70]"), one("Low", 0.0)]);
    let free = top(&low, "Low");
    let both = then(&low, &one("High", 10.2));
    is_sound("one close over another", &both);
    assert!(top(&both, "Low") <= 9.2 + 1e-9 && free > 9.6, "{} from {free}", top(&both, "Low"));
    assert!(told(&low, &one("High", 10.2)).iter().any(|n| n.contains("walkable space of Low is held down")));
    let gone = then(&both, r#"{"op":"removeRoom","args":["@High"]}"#);
    is_sound("alone again", &gone);
    assert_eq!(top(&gone, "Low"), free);
    let aside = then(&both, &format!(r#"{{"op":"reshapeRoom","args":["@High",{{"starter":"box","size":[4,4,8],"frame":{}}}]}}"#, at(25.0, 0.0, 10.2)));
    is_sound("reshaped off it", &aside);
    assert_eq!(top(&aside, "Low"), free);

    let mut all = vec![hull("[-20,-20,-6]", "[30,20,70]")];
    let mut stops = vec![];
    for (i, name) in ["Low", "Middle", "High"].iter().enumerate() {
        let z = 12.0 * i as f64;
        all.push(one(name, z));
        let mut f = IDENTITY;
        f[11] = z;
        stops.push(stop_west(name, &f, 0.0, 0.0, 0.0));
    }
    all.push(format!(r#"{{"op":"addLiftLink","args":[{{"stops":[{}],"crew":false}}]}}"#, stops.join(",")));
    let s = made(&all);
    is_sound("a lift", &s);
    is_sound("a lift with a stop at no room", &then(&s, r#"{"op":"removeRoom","args":["@Middle"]}"#));
    is_sound("a lift whose first room is gone", &then(&s, r#"{"op":"removeRoom","args":["@Low"]}"#));
}

// ------------------------------------------------------------------ handed back, and the older edits

#[test]
fn a_walked_space_changed_or_deleted_is_fitted_again() {
    let s = made(&cabin_door());
    let r = named(&s, "Cabin");
    let id = part(&r, OwnedJob::Walked);
    let m = s.design().parts.held(id).unwrap().meshes().next().unwrap().clone();
    let raised = transform_faces(&m, &[1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.7, 0.0, 0.0, 0.0, 1.0]).unwrap();
    let changed = State::new(replace_geometry(s.design(), id, &raised, &ReplaceGeometryOpts::default()).unwrap().0, s.companion().clone());
    let state = |s: &State| owned_states(s.design(), s.companion(), &key(s, "Cabin")).unwrap().into_iter().find(|x| x.job == OwnedJob::Walked).map(|x| x.state);
    assert_eq!(state(&changed), Some(OwnedState::Edited));
    let (surfaces, was) = (part(&r, OwnedJob::Surfaces), bytes(&s).unwrap());
    let again = [r#"{"op":"refitWalked","args":["@Cabin"]}"#.to_owned(), format!(r#"{{"op":"generateRoomVoid","args":[{surfaces}]}}"#)];
    for e in &again {
        let now = then(&changed, e);
        assert_eq!(state(&now), Some(OwnedState::Follows), "{e}");
        assert!(bytes(&now).unwrap() == was, "{e}: as if nobody had touched it");
    }
    // Deleted by the user, it stays out of every other edit until it is asked for.
    let deleted = then(&s, &format!(r#"{{"op":"deletePart","args":[{id}]}}"#));
    assert!(delete_part(s.design(), id).is_ok());
    let other = then(&deleted, r#"{"op":"setRoom","args":["@Cabin",{"access":1}]}"#);
    assert_eq!(state(&other), Some(OwnedState::Deleted));
    let back = then(&deleted, &again[0]);
    assert_eq!(state(&back), Some(OwnedState::Follows));
    is_sound("brought back", &back);
}

#[test]
fn the_older_edits_go_through_the_record() {
    let s = made(&cabin_door());
    let id = part(&named(&s, "Cabin"), OwnedJob::Surfaces);
    // Longer away from the corridor: the wall with the door stays where it was.
    let s = then(&s, &format!(r#"{{"op":"editRoom","args":[{id},{{"box":[[-28,4,0],[-12,24,11]]}}]}}"#));
    let r = named(&s, "Cabin");
    let l = s.companion().rooms.as_ref().unwrap().links.values().next().unwrap().clone();
    assert!(l.gap.is_none(), "{:?}", l.gap);
    is_sound("edited", &s);
    let b = crate::interior::extent::room_bounds(None, &r).unwrap();
    assert_eq!((b.min, b.max), ([-28.0, 4.0, 0.0], [-12.0, 24.0, 11.0]));
    let frame = crate::interior::extent::part_bounds(s.design().parts.held(l.part.unwrap()).unwrap()).unwrap();
    assert!((frame.min[0] + frame.max[0]) / 2.0 + 20.0 < 0.3, "the door stands where it stood: {frame:?}");
    let s = then(&s, &format!(r#"{{"op":"deleteRoom","args":[{}]}}"#, part(&r, OwnedJob::Surfaces)));
    assert_eq!(s.companion().rooms.as_ref().unwrap().rooms.len(), 1);
    is_sound("deleted", &s);
}

#[test]
fn a_room_given_a_leaning_frame_is_made_there_and_its_door_is_a_gap() {
    let s = made(&cabin_door());
    let (c, k) = (15f64.to_radians().cos(), 15f64.to_radians().sin());
    let mut f = IDENTITY;
    [f[0], f[2], f[8], f[10]] = [c, k, -k, c];
    [f[3], f[7], f[11]] = [-20.0, 24.0, 6.0];
    let s = then(&s, &format!(r#"{{"op":"reshapeRoom","args":["@Cabin",{{"starter":"round","size":[16,16,10],"frame":{}}}]}}"#, list_of(&f)));
    assert!(s.companion().rooms.as_ref().unwrap().links.values().next().unwrap().gap.is_some());
    is_sound("leaning", &s);
}

#[test]
fn every_step_of_a_room_undoes_to_the_byte() {
    let mut doc = {
        let s = made(&cabin_door());
        DesignDocument::new(s.design().clone(), Some(s.companion().clone())).unwrap()
    };
    let mut all = vec![bytes(doc.state()).unwrap()];
    let bright = r#"[{"group":"Cabin","light":"Dim","sunlit":false,"pieces":null}]"#;
    for e in [
        r#"{"op":"reshapeRoom","args":["@Cabin",{"seen":{"kind":"pieces","pieces":[PIECE]}}]}"#.replace("PIECE", &rect("p1", [-6.5, 0.0, 6.5, 20.0], 0.0, 12.0)),
        r#"{"op":"setRoom","args":["@Cabin",{"name":"Berth"}]}"#.to_owned(),
        format!(r#"{{"op":"setRoom","args":["@Berth",{{"light":{bright}}}]}}"#),
        r#"{"op":"setRoom","args":["@Berth",{"surfaces":{"floor":"plain","walls":"none","ceiling":"none"}}]}"#.to_owned(),
        r#"{"op":"removeRoom","args":["@Corridor",{"contents":true}]}"#.to_owned(),
        r#"{"op":"removeRoom","args":["@Berth",{"contents":true}]}"#.to_owned(),
    ] {
        let mut e = e;
        for (k, r) in doc.state().companion().rooms.iter().flat_map(|e| e.rooms.iter()) {
            e = e.replace(&format!("\"@{}\"", r.name), &format!("\"{k}\""));
        }
        let edit = read_list(edits_of(&format!("[{e}]")), &mut Budget::default()).unwrap().remove(0);
        doc.apply(&Command::one(edit), crate::model::change::Who(0), &mut Cx::default()).unwrap_or_else(|x| panic!("{e}: {}", x.message));
        is_sound(&e, doc.state());
        all.push(bytes(doc.state()).unwrap());
    }
    assert_eq!(doc.state().design().parts.len(), 1, "only the hull is left: {:?}", doc.state().design().parts.iter().map(|p| crate::model::body_common::describe_part(p)).collect::<Vec<_>>());
    for was in all.iter().rev().skip(1) {
        doc.undo().unwrap();
        assert!(bytes(doc.state()).unwrap() == *was);
    }
    for now in all.iter().skip(1) {
        doc.redo().unwrap();
        assert!(bytes(doc.state()).unwrap() == *now);
    }
}

// ------------------------------------------------------------------ narrow, and nothing to see

#[test]
fn narrow_rooms_are_walked_and_say_so() {
    let ship = [hull("[-40,-40,-6]", "[40,40,30]")];
    for (wide, off) in [(4.0, None), (3.0, Some("1.31")), (2.3, Some("0.98")), (1.6, Some("0.66")), (1.0, Some("0.33"))] {
        let s = made(&ship);
        let e = box_room("Slit", &format!("[{wide},16,9]"), &at(0.0, 0.0, 0.0), "");
        let notes: Vec<String> = told(&s, &e).into_iter().filter(|n| n.contains("narrow")).collect();
        match off {
            Some(off) => assert!(notes.len() == 1 && notes[0].contains(&format!("walk {off} ft")), "{wide} ft wide: {notes:?}"),
            None => assert_eq!(notes, Vec::<String>::new()),
        }
        is_sound(&format!("{wide} ft wide"), &then(&s, &e));
    }
    // A neck of 2.5 ft between two halls keeps them one walked space.
    let s = made(&[ship[0].clone(), room("Halls", &at(0.0, 0.0, 0.0), &[rect("p1", [-20.0, -8.0, -4.0, 8.0], 0.0, 10.0), rect("p2", [-4.0, -1.25, 4.0, 1.25], 0.0, 10.0), rect("p3", [4.0, -8.0, 20.0, 8.0], 0.0, 10.0)])]);
    is_sound("a neck", &s);
    assert_eq!(named(&s, "Halls").parts.iter().filter(|p| p.job == OwnedJob::Walked).count(), 1);
}

#[test]
fn a_room_with_no_surfaces_is_kept_like_any_other() {
    const NONE: &str = r#"{"floor":"none","walls":"none","ceiling":"none"}"#;
    let s = made(&[hull("[-40,-40,-6]", "[40,40,30]"), box_room("Bare", "[14,16,10]", &at(0.0, 0.0, 0.0), &format!(r#","surfaces":{NONE}"#))]);
    is_sound("made bare", &s);
    assert_eq!(named(&s, "Bare").parts.iter().map(|p| p.job).collect::<Vec<_>>(), [OwnedJob::Walked, OwnedJob::Light]);
    let wider = then(&s, r#"{"op":"reshapeRoom","args":["@Bare",{"starter":"round","size":[20,20,12]}]}"#);
    is_sound("reshaped bare", &wider);
    let dressed = then(&wider, r#"{"op":"setRoom","args":["@Bare",{"surfaces":{"floor":"plain","walls":"plain","ceiling":"plain"}}]}"#);
    is_sound("dressed", &dressed);
    let bare = then(&dressed, &format!(r#"{{"op":"setRoom","args":["@Bare",{{"surfaces":{NONE}}}]}}"#));
    is_sound("bare again", &bare);
    assert_eq!(bare.design().parts.len(), 3, "a hull, a walked space and the light");
}

// ------------------------------------------------------------------ renamed

/// Every part of the room follows its name, the user's things in it too, and none of them reads as changed by hand afterwards.
#[test]
fn a_renamed_rooms_parts_take_its_name() {
    let s = made(&[cabin_door(), vec![r#"{"op":"addPartOfType","args":["BerthCrew",{"at":[-20,12,2],"facing":[1,0,0]},null,{"group":"Cabin"}]}"#.to_owned()]].concat());
    let of = |s: &State, g: &str| s.design().parts.iter().filter(|p| crate::build::rooms::group_text(p) == g).count();
    let n = of(&s, "Cabin");
    assert!(n >= 4, "walked space, surfaces, door and berth: {n}");
    let now = then(&s, r#"{"op":"setRoom","args":["@Cabin",{"name":"Store"}]}"#);
    assert_eq!((of(&now, "Cabin"), of(&now, "Store")), (0, n));
    assert_eq!(named(&now, "Store").light[0].group.to_string(), "Store");
    is_sound("renamed", &now);
    let e = now.companion().rooms.clone().unwrap();
    for k in e.rooms.iter().map(|x| x.0).chain(e.links.iter().map(|x| x.0)) {
        let odd: Vec<_> = owned_states(now.design(), now.companion(), &k.to_string()).unwrap().into_iter().filter(|x| x.state != OwnedState::Follows).map(|x| x.job).collect();
        assert!(odd.is_empty(), "{k}: {odd:?}");
    }
    let bright = r#"{"op":"setRoom","args":["@Store",{"access":1}]}"#;
    assert!(told(&now, bright).iter().all(|n| !n.contains("left as you changed")));
    let was = bytes(&s).unwrap();
    assert!(bytes(&then(&now, r#"{"op":"setRoom","args":["@Store",{"name":"Cabin"}]}"#)).unwrap() == was, "named back, it is as it was");
    // The game leaves a room named Hull out of its rooms.
    let hull = then(&s, r#"{"op":"setRoom","args":["@Cabin",{"name":"Hull"}]}"#);
    assert_eq!((of(&hull, "Hull 2"), named(&hull, "Hull").parts.len()), (n, named(&s, "Cabin").parts.len()));
    // One light for two rooms: neither is parted from the other.
    let light = |g: &str| format!(r#"{{"light":[{{"group":"{g}","light":"Bright","sunlit":false,"pieces":null}}]}}"#);
    let one = then(&s, &format!(r#"{{"op":"setRoom","args":["@Corridor",{}]}}"#, light("Cabin")));
    let edit = r#"{"op":"setRoom","args":["@Cabin",{"name":"Store"}]}"#;
    assert!(told(&one, edit).iter().any(|n| n.starts_with("The parts of Store keep the name Cabin, which Corridor has too")));
    assert_eq!(of(&then(&one, edit), "Store"), 0);
}

/// The last walked space of a room never goes by an edit that wasn't asked to take it.
#[test]
fn a_rooms_last_walked_space_stays() {
    let s = made(&cabin_door());
    let id = part(&named(&s, "Cabin"), OwnedJob::Walked);
    let refused = |s: &State, e: &str| {
        let edit = e.replace("@Cabin", &key(s, "Cabin"));
        sent(s, &[edit]).err().unwrap_or_else(|| panic!("not refused: {e}")).message
    };
    // The user's own model of where people walk: that very part, named as one.
    let e = s.companion().rooms.as_ref().unwrap();
    let mut rooms = (**e).clone();
    let k: crate::companion::Text = key(&s, "Cabin").as_str().into();
    let r = named(&s, "Cabin");
    rooms.rooms.insert(k, Arc::new(RoomRecord { walked: crate::companion::Walked::Space(Box::new(crate::companion::Space::Parts(vec![id]))), ..(*r).clone() }));
    let c = crate::companion::Companion { rooms: Some(Arc::new(rooms)), ..(**s.companion()).clone() };
    let theirs = State::new(s.design().clone(), Arc::new(c));
    let why = refused(&theirs, r#"{"op":"refitWalked","args":["@Cabin"]}"#);
    assert!(why.contains("a model of your own") && why.ends_with("Nothing was changed."), "{why}");
    // Without it the room's own problems say so, and it can be had again.
    let has = |s: &State| crate::interior::checks_people::people_problems(s.design(), s.companion()).unwrap().iter().any(|p| p.id == "room-not-walked");
    assert!(!has(&s) && !has(&theirs));
    let gone = then(&s, &format!(r#"{{"op":"deletePart","args":[{id}]}}"#));
    assert!(has(&gone));
    assert!(!has(&then(&gone, r#"{"op":"refitWalked","args":["@Cabin"]}"#)));
}
