// SPDX-License-Identifier: MIT
//! Rooms of a ship made without Drydock, once they are kept track of, through the edits that change their shape or their door: their walked
//! parts and doors are the user's. And the guard on every edit: no room there was is left with no walked space.

use super::joints::{cabin_door, facing, sent};
use super::room_edits::{is_sound, key, made, named, part, then, told};
use super::rooms::{at, hull, rect, room};
use crate::build::room_owned::{owned_states, OwnedState};
use crate::build::rooms::group_text;
use crate::companion::{Ceiling, Companion, OwnedJob, RoomRecord, Slope, Space, Walked};
use crate::format::part_types::ROOM_VOID;
use crate::format::parts::PartId;
use crate::interior::checks::interior_problems;
use crate::interior::extent::part_bounds;
use crate::interior::read::room_list;
use crate::model::commands::{replace_geometry, ReplaceGeometryOpts};
use crate::model::edit::State;
use crate::model::settings::setting_of;
use crate::model::transform::transform_faces;
use crate::vec3::Vec3;
use std::sync::Arc;

/// A cabin, a corridor and their door as another tool would have left them, both rooms kept track of.
fn kept() -> State {
    let s = made(&cabin_door());
    let mut s = State::new(s.design().clone(), Arc::new(Companion::default()));
    for row in room_list(s.design(), s.companion()).unwrap() {
        let ids: Vec<String> = row.parts.iter().map(ToString::to_string).collect();
        s = then(&s, &format!(r#"{{"op":"adoptRoom","args":[[{}]]}}"#, ids.join(",")));
    }
    assert!(gap(&s).is_none());
    s
}

fn gap(s: &State) -> Option<crate::companion::GapReason> {
    s.companion().rooms.as_ref().unwrap().links.values().next().unwrap().gap.map(|g| g.why)
}

/// Sound, but for what `sound` says of every part that is the user's.
#[track_caller]
fn sound_but_kept(what: &str, s: &State) {
    let faults: Vec<String> = super::sound(s).unwrap().into_iter().filter(|f| !f.ends_with("reads as not-made-here")).collect();
    assert!(faults.is_empty(), "{what}:\n{}", faults.join("\n"));
}

fn walked_state(s: &State, room: &str) -> OwnedState {
    owned_states(s.design(), s.companion(), &key(s, room)).unwrap().into_iter().find(|x| x.job == OwnedJob::Walked).unwrap().state
}

pub(super) fn refused(s: &State, edit: &str) -> String {
    let why = sent(s, &[edit.to_owned()]).err().unwrap_or_else(|| panic!("not refused: {edit}")).message;
    assert!(why.ends_with("Nothing was changed."), "{why}");
    why
}

/// The untied walked parts of the ship, each with its box and its group.
fn voids(s: &State) -> Vec<([Vec3; 2], String)> {
    let mut l: Vec<_> = s.design().parts.iter().filter(|p| p.ty == ROOM_VOID && !crate::build::rooms::is_tied(p)).map(|p| (part_bounds(p).map(|b| [b.min, b.max]).unwrap(), group_text(p))).collect();
    l.sort_by(|a, b| a.0[0][0].total_cmp(&b.0[0][0]));
    l
}

/// The design, section 5.3: the user's part goes along with its room and is never reshaped, and nothing stops following silently.
#[test]
fn a_kept_rooms_own_walked_part_stays_and_the_answer_says_so() {
    let s = kept();
    let id = part(&named(&s, "Cabin"), OwnedJob::Walked);
    let grown = |s: &State| interior_problems(s.design(), s.companion()).unwrap().into_iter().filter(|p| p.id == "room-outgrown").map(|p| p.parts).collect::<Vec<_>>();
    assert_eq!(grown(&s), Vec::<Vec<PartId>>::new());
    for (edit, side) in [(r#"["@Cabin","ceiling",1]"#, 2), (r#"["@Cabin","floor",0.5]"#, 2), (r#"["@Cabin","p1.1",3]"#, 0)] {
        let edit = format!(r#"{{"op":"resizeRoom","args":{edit}}}"#);
        let now = then(&s, &edit);
        assert_eq!(now.design().parts.held(id).unwrap().rev, s.design().parts.held(id).unwrap().rev, "{edit}");
        assert_eq!((now.design().parts.len(), walked_state(&now, "Cabin")), (s.design().parts.len(), OwnedState::NotMadeHere));
        assert!(told(&s, &edit).iter().any(|n| n.starts_with("The walkable space of Cabin is a part of your own, so it stayed as before")), "{:?}", told(&s, &edit));
        assert_eq!(grown(&now), [vec![id]], "{edit}");
        // Or the room is made to fit it again: the outline it was found with.
        let back = then(&now, r#"{"op":"fitRoomToWalked","args":["@Cabin"]}"#);
        assert_eq!((grown(&back).len(), walked_state(&back, "Cabin")), (0, OwnedState::NotMadeHere), "{edit}");
        let box_in = |s: &State| crate::interior::extent::room_bounds(None, &named(s, "Cabin")).unwrap();
        assert!((0..3).all(|k| (box_in(&back).min[k] - box_in(&s).min[k]).abs() < 1e-3 && (box_in(&back).max[k] - box_in(&s).max[k]).abs() < 1e-3), "{edit}");
        assert_eq!(back.design().parts.held(id).unwrap().rev, s.design().parts.held(id).unwrap().rev);
        // Handed over by name, it is the new shape.
        let handed = then(&now, r#"{"op":"letDrydockKeep","args":["@Cabin","walked","p1"]}"#);
        assert_eq!((grown(&handed).len(), walked_state(&handed, "Cabin")), (0, OwnedState::Follows));
        let size = |s: &State| part_bounds(s.design().parts.held(id).unwrap()).map(|b| std::array::from_fn::<f64, 3, _>(|k| b.max[k] - b.min[k])).unwrap();
        let more = size(&handed)[side] - size(&s)[side];
        assert!(more > 0.4 || size(&handed)[1] - size(&s)[1] > 0.4, "{edit}: {more}");
    }
}

/// An edit that gives the cabin its outline again with some corners changed.
fn redrawn(s: &State, change: &dyn Fn(&mut Vec<[f64; 2]>), opts: &str) -> String {
    let Space::Pieces(l) = &named(s, "Cabin").seen.clone() else { panic!("not drawn") };
    let p = &l[0];
    let mut at: Vec<[f64; 2]> = p.outline.iter().map(|c| c.at).collect();
    change(&mut at);
    let corners = at.iter().map(|q| format!(r#"{{"at":{q:?}}}"#)).collect::<Vec<_>>().join(",");
    let Ceiling::Slope(top) = &p.ceiling else { panic!("a dome") };
    let slope = |s: &Slope| format!(r#"{{"z":{:?},"x":{:?},"y":{:?}}}"#, s.z, s.x, s.y);
    format!(r#"{{"op":"reshapeRoom","args":["@Cabin",{{"seen":{{"kind":"pieces","pieces":[{{"id":"{}","outline":[{corners}],"floor":{},"ceiling":{}}}]}}}}{opts}]}}"#, p.id, slope(&p.floor), slope(top))
}

/// A shape can change with the box round the room staying as it was. People then walk outside the walls, or not in all of the room: that is
/// said as for any other new shape. What is no other shape isn't.
#[test]
fn a_kept_room_that_changes_within_its_box_has_outgrown_its_own_walked_part() {
    let s = kept();
    let id = part(&named(&s, "Cabin"), OwnedJob::Walked);
    let grown = |s: &State| interior_problems(s.design(), s.companion()).unwrap().into_iter().filter(|p| p.id == "room-outgrown").map(|p| p.parts).collect::<Vec<_>>();
    let along = |a: [f64; 2], b: [f64; 2], t: f64| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
    let corner = redrawn(&s, &|at| at[0] = at[0].map(|x| x * 0.8), "");
    // A bay cut into the middle of one wall: every corner of theirs is still a corner of the room.
    let bay = redrawn(&s, &|at| { let (a, b) = (at[0], at[1]); at.splice(1..1, [along(a, b, 0.4), along(along(a, b, 0.4), [0.0; 2], 0.2), along(along(a, b, 0.6), [0.0; 2], 0.2), along(a, b, 0.6)]); }, "");
    for edit in [corner, bay] {
        let now = then(&s, &edit);
        assert_eq!(now.design().parts.held(id).unwrap().rev, s.design().parts.held(id).unwrap().rev, "{edit}");
        assert_eq!(grown(&now), [vec![id]], "{edit}");
        assert!(told(&s, &edit).iter().any(|n| n.starts_with("The walkable space of Cabin is a part of your own, so it stayed as before")), "{:?}", told(&s, &edit));
        assert_eq!(grown(&then(&now, r#"{"op":"fitRoomToWalked","args":["@Cabin"]}"#)).len(), 0, "{edit}");
        assert_eq!(grown(&then(&now, r#"{"op":"letDrydockKeep","args":["@Cabin","walked","p1"]}"#)).len(), 0, "{edit}");
    }
    // One corner more on a straight wall, and a corner moved by less than counts.
    for edit in [redrawn(&s, &|at| { let m = along(at[0], at[1], 0.5); at.insert(1, m) }, ""), redrawn(&s, &|at| at[0][0] += 0.02, "")] {
        assert_eq!(grown(&then(&s, &edit)).len(), 0, "{edit}");
    }
}

/// The same edits with the user's yes in the call: the walked part is made in the new shape in the same step, under its own number, and
/// the answer says that theirs is gone. A corner drawn in leaves the box round the room as it was, and counts too.
#[test]
fn a_kept_rooms_own_walked_part_is_made_to_fit_when_the_user_said_so() {
    let s = kept();
    let id = part(&named(&s, "Cabin"), OwnedJob::Walked);
    let corner = redrawn(&s, &|at| at[0] = at[0].map(|x| x * 0.8), r#",{"walkedToo":true}"#);
    let resize = |args: &str| format!(r#"{{"op":"resizeRoom","args":["@Cabin",{args},{{"walkedToo":true}}]}}"#);
    for edit in [resize(r#""ceiling",1"#), resize(r#""floor",0.5"#), resize(r#""p1.1",3"#), corner] {
        let now = then(&s, &edit);
        assert_eq!((now.design().parts.len(), part(&named(&now, "Cabin"), OwnedJob::Walked), walked_state(&now, "Cabin")), (s.design().parts.len(), id, OwnedState::Follows), "{edit}");
        assert!(!interior_problems(now.design(), now.companion()).unwrap().iter().any(|p| p.id == "room-outgrown"), "{edit}");
        assert_ne!(now.design().parts.held(id).unwrap().rev, s.design().parts.held(id).unwrap().rev, "{edit}");
        assert!(told(&s, &edit).iter().any(|n| n.contains("Drydock made it again to fit the room, so its old shape is gone")), "{:?}", told(&s, &edit));
        // It is Drydock's now, so the next change says nothing of it.
        assert!(!told(&now, &edit).iter().any(|n| n.contains("a part of your own")), "{edit}");
    }
    // A room that keeps its shape keeps their part.
    let still = then(&s, &resize(r#""ceiling",0"#));
    assert_eq!(walked_state(&still, "Cabin"), OwnedState::NotMadeHere);
}

/// Sides of several rooms moved in one step take the same yes, for each of those rooms; without it both keep the part they came with.
#[test]
fn walls_moved_together_make_every_rooms_own_walked_part_fit_when_the_user_said_so() {
    let s = kept();
    let edit = |opts: &str| format!(r#"{{"op":"moveWalls","args":[[{{"room":"@Cabin","side":"ceiling","byFt":1}},{{"room":"@Corridor","side":"ceiling","byFt":1}}]{opts}]}}"#);
    let now = then(&s, &edit(r#",{"walkedToo":true}"#));
    let left = then(&s, &edit(""));
    for name in ["Cabin", "Corridor"] {
        let id = |s: &State| part(&named(s, name), OwnedJob::Walked);
        assert_eq!((id(&now), walked_state(&now, name)), (id(&s), OwnedState::Follows), "{name}");
        assert_eq!((id(&left), walked_state(&left, name)), (id(&s), OwnedState::NotMadeHere), "{name}");
        assert_eq!(left.design().parts.held(id(&s)).unwrap().rev, s.design().parts.held(id(&s)).unwrap().rev, "{name}");
        assert!(told(&s, &edit(r#",{"walkedToo":true}"#)).iter().any(|n| n.starts_with(&format!("The walkable space of {name} was a part of your own"))), "{name}");
    }
    assert!(!interior_problems(now.design(), now.companion()).unwrap().iter().any(|p| p.id == "room-outgrown"));
}

/// Its walked part is one for the whole room: it can't stay over both halves, or people in one would be in two rooms.
#[test]
fn a_kept_room_splits_and_merges_again() {
    let s = kept();
    let r = named(&s, "Cabin");
    let id = part(&r, OwnedJob::Walked);
    let Space::Pieces(l) = &r.seen else { panic!("not drawn") };
    let span = |k: usize| l[0].outline.iter().map(|c| c.at[k]).fold([f64::INFINITY, f64::NEG_INFINITY], |[a, b], v| [a.min(v), b.max(v)]);
    let (a, b) = (span(0), span(1));
    // Across its longer side.
    let line = if a[1] - a[0] > b[1] - b[0] { let m = (a[0] + a[1]) / 2.0; [[m, b[0]], [m, b[1]]] } else { let m = (b[0] + b[1]) / 2.0; [[a[0], m], [a[1], m]] };
    let split = format!(r#"{{"op":"splitRoom","args":["@Cabin",{line:?}]}}"#);
    let two = then(&s, &split);
    sound_but_kept("split", &two);
    let owned = |s: &State, room: &str| named(s, room).parts.iter().filter(|p| p.job == OwnedJob::Walked).map(|p| (p.part.unwrap(), p.users)).collect::<Vec<_>>();
    let [(first, true)] = owned(&two, "Cabin")[..] else { panic!("{:?}", owned(&two, "Cabin")) };
    let [(second, true)] = owned(&two, "Cabin 2")[..] else { panic!("{:?}", owned(&two, "Cabin 2")) };
    assert_eq!(first, id);
    let settings = |s: &State, id: PartId| ["gravity", "gravity_up", "access"].map(|k| setting_of(s.design().parts.held(id).unwrap(), k).cloned());
    assert_eq!(settings(&two, second), settings(&s, id));
    let group = |s: &State, id: PartId| group_text(s.design().parts.held(id).unwrap());
    assert_eq!((group(&two, first), group(&two, second)), ("Cabin".to_owned(), "Cabin 2".to_owned()));
    // One room again of the two parts, by one name.
    let one = then(&two, r#"{"op":"mergeRooms","args":[["@Cabin","@Cabin 2"]]}"#);
    sound_but_kept("merged", &one);
    assert_eq!(owned(&one, "Cabin"), [(first, true), (second, true)]);
    assert_eq!((voids(&one).len(), group(&one, second), gap(&one)), (3, "Cabin".to_owned(), None));
    assert_eq!(room_list(one.design(), one.companion()).unwrap().len(), 2, "no part of it is found as a room of its own");
    // And split where it was: whole parts go to their sides.
    let again = then(&one, &split);
    sound_but_kept("split again", &again);
    assert_eq!((owned(&again, "Cabin").len(), owned(&again, "Cabin 2").len(), voids(&again).len()), (1, 1, 3));

    // One that is more than the room's outline isn't cut up unasked; once it is handed over, it is.
    let m = s.design().parts.held(id).unwrap().meshes().next().unwrap().clone();
    let moved = transform_faces(&m, &[1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.3, 0.0, 0.0, 0.0, 1.0]).unwrap();
    let by_hand = State::new(replace_geometry(s.design(), id, &moved, &ReplaceGeometryOpts::default()).unwrap().0, s.companion().clone());
    assert!(refused(&by_hand, &split).contains("Let Drydock keep it first"));
    sound_but_kept("handed over, then split", &then(&then(&by_hand, r#"{"op":"letDrydockKeep","args":["@Cabin","walked","p1"]}"#), &split));
}

/// One walked space can't be half a part of the user's and half Drydock's: Drydock's would be made over the other.
#[test]
fn a_kept_room_joins_a_drawn_one_once_its_part_is_handed_over() {
    let s = kept();
    let b = crate::interior::extent::room_bounds(None, &named(&s, "Cabin")).unwrap();
    let beside = room("Annex", &at(0.0, 0.0, b.min[2]), &[rect("p1", [b.min[0], b.max[1], b.max[0], b.max[1] + 10.0], 0.0, 9.0)]);
    let s = then(&s, &beside);
    for l in [r#"["@Cabin","@Annex"]"#, r#"["@Annex","@Cabin"]"#] {
        let merge = format!(r#"{{"op":"mergeRooms","args":[{l}]}}"#);
        assert!(refused(&s, &merge).contains("Let Drydock keep that part first"));
        let one = then(&then(&s, r#"{"op":"letDrydockKeep","args":["@Cabin","walked","p1"]}"#), &merge);
        sound_but_kept(l, &one);
        assert_eq!(voids(&one).len(), 2, "one for both, and the corridor's");
    }
}

/// Meshes in a group of their own are furniture or trim: no room, but the user can have one kept as a room for looks.
#[test]
fn meshes_alone_are_no_room_until_one_is_kept() {
    let mesh = |ty: &str, x: f64| format!(r#"{{"op":"addPartOfType","args":["{ty}",{{"faces":{{"shapes":[{{"shape":"box","args":[[{x},0,0],[{},4,4]]}}]}}}},null,{{"group":"{ty} set"}}]}}"#, x + 4.0);
    let s = made(&[mesh("Mesh", 0.0), mesh("Room", 10.0)]);
    let names = |s: &State| room_list(s.design(), s.companion()).unwrap().iter().map(|r| r.name.to_string()).collect::<Vec<_>>();
    assert_eq!(names(&s), ["Room set"]);
    assert_eq!(names(&then(&s, r#"{"op":"adoptRoom","args":[[1]]}"#)), ["Mesh set", "Room set"]);
    let why = refused(&s, r#"{"op":"setRoom","args":[1,{"name":"Store"}]}"#);
    assert!(why.contains("Add it to one") && why.contains("keep track of its room"), "{why}");
}

#[test]
fn no_split_or_merge_takes_a_rooms_last_walked_space() {
    let one = |name: &str, x: f64| room(name, &at(0.0, 0.0, 0.0), &[rect("p1", [x, 0.0, x + 16.0, 12.0], 0.0, 10.0)]);
    let s = made(&[hull("[-20,-20,-6]", "[60,40,30]"), one("Cabin", 0.0), one("Store", 16.5)]);
    // Under the eaves the ceiling is down on the floor; the line from either end, so that part is the old room or the new one.
    let eaves = then(&made(&[hull("[-20,-20,-6]", "[60,40,30]")]), &one("Eaves", 0.0).replace(r#""ceiling":{"z":10,"x":0"#, r#""ceiling":{"z":10,"x":-0.8"#));
    for [from, to] in [[0, 12], [12, 0]] {
        let why = refused(&eaves, &format!(r#"{{"op":"splitRoom","args":["@Eaves",[[13,{from}],[13,{to}]]]}}"#));
        assert!(why.contains("no walkable space"), "{why}");
    }
    is_sound("split in the middle", &then(&s, r#"{"op":"splitRoom","args":["@Cabin",[[8,0],[8,12]]]}"#));
    // Where people walk in Cabin is a model of the user's: a drawing of both rooms has no place for it.
    let id: PartId = part(&named(&s, "Cabin"), OwnedJob::Walked);
    let mut e = (**s.companion().rooms.as_ref().unwrap()).clone();
    let own = RoomRecord { walked: Walked::Space(Box::new(Space::Parts(vec![id]))), ..(*named(&s, "Cabin")).clone() };
    e.rooms.insert(key(&s, "Cabin").as_str().into(), Arc::new(own));
    let theirs = State::new(s.design().clone(), Arc::new(Companion { rooms: Some(Arc::new(e)), ..(**s.companion()).clone() }));
    for l in [r#"["@Cabin","@Store"]"#, r#"["@Store","@Cabin"]"#] {
        assert!(refused(&theirs, &format!(r#"{{"op":"mergeRooms","args":[{l}]}}"#)).contains("follows its model"));
    }
    is_sound("merged", &then(&s, r#"{"op":"mergeRooms","args":[["@Cabin","@Store"]]}"#));
}

#[test]
fn a_kept_door_goes_where_it_is_put_with_all_it_has() {
    let s = kept();
    let l = s.companion().rooms.as_ref().unwrap().links.iter().next().map(|(k, l)| (k.to_string(), l.clone())).unwrap();
    let its: Vec<PartId> = l.1.parts.iter().filter_map(|p| p.part).chain(l.1.part).collect();
    assert!(its.len() >= 3, "a door, its doorway and its path: {its:?}");
    let place = |x: f64| format!(r#"{{"op":"setRoomLink","args":["{}",{{"at":{}}}]}}"#, l.0, facing([0.0, 1.0], [x, 4.0, 0.0]));
    let mid_x = |s: &State, id: PartId| part_bounds(s.design().parts.held(id).unwrap()).or_else(|| crate::model::bodies::path_ends(s.design().parts.held(id).unwrap()).map(|e| crate::vec3::box_of(e).unwrap())).map(|b| (b.min[0] + b.max[0]) / 2.0).unwrap();
    let was = mid_x(&s, l.1.part.unwrap());
    let now = then(&s, &place(-18.0));
    assert_eq!(gap(&now), None);
    assert_eq!(now.design().parts.len(), s.design().parts.len());
    for p in s.design().parts.iter() {
        let q = now.design().parts.held(p.id).unwrap();
        assert_eq!(its.contains(&p.id), q.rev != p.rev, "{}", crate::model::body_common::describe_part(p));
    }
    for id in &its {
        assert!((mid_x(&now, *id) - mid_x(&s, *id) - (-18.0 - was)).abs() < 0.05, "{id}: {} from {}, the door {was}", mid_x(&now, *id), mid_x(&s, *id));
    }
    // Past the cabin's side it joins nothing, and it is a gap that closes when it is put back.
    let far = then(&now, &place(0.0));
    assert!(gap(&far).is_some());
    let back = then(&far, &place(-20.0));
    assert_eq!(gap(&back), None);
    assert!(its.iter().all(|id| (mid_x(&back, *id) - mid_x(&s, *id)).abs() < 0.05));
}

/// Every group: "name: its rooms' names; its parts <the group it is in".
fn groups(s: &State) -> Vec<String> {
    let name = |k: &crate::companion::Text| s.companion().rooms.as_ref().and_then(|e| e.rooms.get(k)).map_or_else(|| format!("no {k}"), |r| r.name.to_string());
    let one = |x: &crate::companion::groups::PartGroup| {
        let up = x.within.as_ref().map_or_else(String::new, |k| format!(" <{k}"));
        format!("{}: {}; {}{up}", x.name, x.rooms.iter().map(name).collect::<Vec<_>>().join(", "), x.parts.len())
    };
    s.companion().groups.iter().flat_map(|g| g.iter()).map(|(_, x)| one(x)).collect()
}

/// Three rooms side by side, 16 ft by 12, and a table that is in none of them.
fn three() -> State {
    let one = |name: &str, x: f64| room(name, &at(x, 0.0, 0.0), &[rect("p1", [0.0, 0.0, 16.0, 12.0], 0.0, 10.0)]);
    let table = r#"{"op":"addPartOfType","args":["Mesh",{"faces":{"shapes":[{"shape":"box","args":[[0,40,0],[4,44,4]]}]}}]}"#.to_owned();
    made(&[one("Cabin", 0.0), one("Store", 16.5), one("Galley", 33.0), table])
}

#[test]
fn a_group_of_rooms_keeps_them_when_they_are_made_again() {
    let s = then(&three(), r#"{"op":"groupRooms","args":[["@Cabin","@Store"]," Aft "]}"#);
    assert_eq!(groups(&s), ["Aft: Cabin, Store; 0"]);
    assert!(refused(&s, r#"{"op":"groupRooms","args":[["@Store","@Cabin"],"Again"]}"#).contains("the group Aft already"));
    let wider = then(&s, r#"{"op":"resizeRoom","args":["@Cabin","p1.3",2]}"#);
    assert_eq!(groups(&wider), groups(&s));
    assert_eq!(groups(&super::saved::read_again("groups of rooms", &wider)), groups(&s));
    // The other half stands where its room did.
    let split = then(&s, r#"{"op":"splitRoom","args":["@Cabin",[[8,0],[8,12]]]}"#);
    let g = split.companion().groups.as_ref().unwrap().values().next().unwrap().rooms.len();
    assert_eq!(g, 3, "{:?}", groups(&split));
    // Of two that become one, the group is the one the first is in, or the other's where the first is in none.
    assert_eq!(groups(&then(&s, r#"{"op":"mergeRooms","args":[["@Store","@Galley"]]}"#)), ["Aft: Cabin, Store; 0"]);
    assert_eq!(groups(&then(&s, r#"{"op":"mergeRooms","args":[["@Galley","@Store"]]}"#)), ["Aft: Cabin, Galley; 0"]);
    // A copy of all of them is a group of its own; a copy of one is in none.
    let copy = |rooms: &str| then(&s, &format!(r#"{{"op":"duplicateRooms","args":[{rooms},{}]}}"#, at(0.0, 60.0, 0.0)));
    assert_eq!(groups(&copy(r#"["@Cabin","@Store"]"#)), ["Aft: Cabin, Store; 0", "Aft 2: Cabin 2, Store 2; 0"]);
    assert_eq!(groups(&copy(r#"["@Cabin"]"#)), ["Aft: Cabin, Store; 0"]);
}

#[test]
fn a_room_taken_out_or_deleted_leaves_its_group() {
    let s = then(&three(), r#"{"op":"groupRooms","args":[["@Cabin","@Store"],"Aft"]}"#);
    let set = |s: &State, patch: &str| then(s, &format!(r#"{{"op":"setGroup","args":["group-1",{patch}]}}"#));
    assert_eq!(groups(&set(&s, r#"{"removeRooms":["@Store"]}"#)), ["Aft: Cabin; 0"]);
    assert_eq!(groups(&set(&s, r#"{"addRooms":["@Galley"]}"#)), ["Aft: Cabin, Store, Galley; 0"]);
    assert!(refused(&s, r#"{"op":"setGroup","args":["group-1",{"removeRooms":["@Galley"]}]}"#).contains("Galley isn't in Aft"));
    let one = then(&s, r#"{"op":"removeRoom","args":["@Store"]}"#);
    assert_eq!(groups(&one), ["Aft: Cabin; 0"]);
    assert!(then(&one, r#"{"op":"removeRoom","args":["@Cabin"]}"#).companion().groups.is_none(), "one with nothing in it goes");
}

#[test]
fn rooms_and_parts_stand_in_one_group_and_groups_in_groups() {
    let s = three();
    let table = s.design().parts.iter().find(|p| p.ty == crate::format::part_types::MESH).unwrap().id;
    let s = then(&then(&s, r#"{"op":"groupRooms","args":[["@Cabin"],"Aft"]}"#), &format!(r#"{{"op":"setGroup","args":["group-1",{{"add":[{table}]}}]}}"#));
    assert_eq!(groups(&s), ["Aft: Cabin; 1"]);
    // Naming its room alone or its part alone takes that out of it.
    assert_eq!(groups(&then(&s, r#"{"op":"groupRooms","args":[["@Cabin","@Store"],"Both"]}"#)), ["Aft: ; 1", "Both: Cabin, Store; 0"]);
    assert_eq!(groups(&then(&s, &format!(r#"{{"op":"groupParts","args":[[{table}],"Table"]}}"#))), ["Aft: Cabin; 0", "Table: ; 1 <group-1"]);
    // A group of rooms goes into another whole, and taking that apart gives it back.
    let two = then(&then(&three(), r#"{"op":"groupRooms","args":[["@Cabin","@Store"],"Aft"]}"#), r#"{"op":"groupRooms","args":[["@Cabin","@Store","@Galley"],"All"]}"#);
    assert_eq!(groups(&two), ["Aft: Cabin, Store; 0 <group-2", "All: Galley; 0"]);
    assert_eq!(groups(&then(&two, r#"{"op":"ungroup","args":["group-2"]}"#)), ["Aft: Cabin, Store; 0"]);
    assert_eq!(groups(&then(&two, r#"{"op":"ungroup","args":["group-1"]}"#)), ["All: Galley, Cabin, Store; 0"]);
}

#[test]
fn a_group_whose_rooms_cannot_be_used_goes_back_into_the_file() {
    let file = r#"{"drydock":1,"groups":{"group-1":{"name":"Aft","parts":[],"rooms":["room-1"]},"group-2":{"name":"Odd","parts":[],"rooms":["room-1"]},"group-3":{"name":"Newer","parts":[],"rooms":{"of":"room-2"}}}}"#;
    let read = |t: &str| crate::companion::text::read(t, &Default::default());
    let c = read(file);
    assert_eq!(c.companion.groups.as_ref().unwrap().len(), 1);
    assert_eq!(c.warnings.len(), 2, "{:?}", c.warnings);
    let once = crate::companion::text::write(&c.companion, None);
    assert!(once.contains("Odd") && once.contains(r#""of": "room-2""#), "{once}");
    assert_eq!(crate::companion::text::write(&read(&once).companion, None), once);
}
