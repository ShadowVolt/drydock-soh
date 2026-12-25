// SPDX-License-Identifier: MIT
//! The glow of a new room's plain ceiling (make.rs `CEILING_GLOW`), and the four notes on where nobody gets to and what is outside or dark
//! (checks_ways.rs). How bright the ceiling is beside the walls is measured in Preview, not here.

use super::kit::{also, at, door, made, room, rooms, says, ship};
use super::room_edits::is_sound;
use crate::build::room_owned::{held_surfaces, owner_of, states_of};
use crate::companion::{Companion, InteriorLight, OwnedJob, RoomRecord};
use crate::format::geometry::decode_face_attr;
use crate::interior::checks_ways::way_problems;
use crate::interior::make::{ceiling_glow, CEILING_GLOW};
use crate::model::edit::State;
use crate::vec3::Vec3;
use std::sync::Arc;

const UP: Vec3 = [0.0, 0.0, 1.0];

fn key(s: &State, name: &str) -> String {
    rooms(s).rooms.iter().find(|(_, r)| r.name == *name).unwrap().0.to_string()
}

/// How much each surface of a room glows, by the word its key begins with.
fn glow(s: &State, name: &str, of: &str) -> Vec<Option<f32>> {
    let mut out: Vec<Option<f32>> = vec![];
    for h in held_surfaces(s.design(), &owner_of(s.companion(), &key(s, name)).unwrap()).unwrap().into_iter().filter(|h| h.key.to_string().starts_with(of)) {
        let m = s.design().parts.held(h.part).unwrap().meshes().next().unwrap().clone();
        out.extend(h.faces.iter().map(|f| decode_face_attr(m.attr(*f)).unwrap().self_illumination));
    }
    out.dedup();
    out
}

fn cabin() -> State {
    ship([-60.0, -60.0, -10.0], [60.0, 60.0, 30.0], &[made("box", "Cabin", [14.0, 16.0, 9.0], &at([0.0; 3]))])
}

/// A room as one made before had it: its ceiling is as black as the game leaves it, and its record says nothing.
fn from_before(s: &State, name: &str) -> State {
    let off = also(s, &format!(r#"{{"op":"setRoom","args":["${name}",{{"ceilingGlows":false}}]}}"#));
    assert_eq!(glow(&off, name, "ceiling"), [None]);
    off
}

fn found(s: &State, id: &str) -> Vec<String> {
    way_problems(s.design(), s.companion()).unwrap().into_iter().filter(|p| p.id == id).map(|p| p.title).collect()
}

#[test]
fn a_new_ceiling_has_the_glow() {
    let s = cabin();
    assert_eq!([glow(&s, "Cabin", "ceiling"), glow(&s, "Cabin", "floor"), glow(&s, "Cabin", "wall")], [vec![Some(CEILING_GLOW as f32)], vec![None], vec![None]]);
    // It is Drydock's own look, not paint, and stays through a change.
    assert!(states_of(s.design(), &owner_of(s.companion(), &key(&s, "Cabin")).unwrap()).unwrap().iter().all(|x| !x.painted));
    is_sound("glowing", &s);
    let taller = also(&s, r#"{"op":"resizeRoom","args":["$Cabin","ceiling",1]}"#);
    assert_eq!(glow(&taller, "Cabin", "ceiling"), [Some(CEILING_GLOW as f32)]);
    // As much less in a room with less light, as its walls have.
    let light = |l: &str| also(&s, &format!(r#"{{"op":"setRoom","args":["$Cabin",{{"light":[{{"group":"Cabin","light":"{l}","sunlit":false,"pieces":null}}]}}]}}"#));
    assert_eq!(glow(&light("Dim"), "Cabin", "ceiling"), [Some(ceiling_glow(InteriorLight::Dim))]);
    assert!(ceiling_glow(InteriorLight::Dim) < 0.11 && ceiling_glow(InteriorLight::Dim) > 0.09);
}

/// A painted ceiling keeps its paint, and an older room its black one, until somebody asks.
#[test]
fn a_painted_ceiling_and_an_older_room_are_left_alone() {
    let old = from_before(&cabin(), "Cabin");
    let taller = also(&old, r#"{"op":"resizeRoom","args":["$Cabin","ceiling",1]}"#);
    assert_eq!(glow(&taller, "Cabin", "ceiling"), [None]);
    // One made beside it glows.
    let both = also(&old, &made("box", "Mess", [14.0, 16.0, 9.0], &at([20.0, 0.0, 0.0])));
    assert_eq!((glow(&both, "Cabin", "ceiling"), glow(&both, "Mess", "ceiling")), (vec![None], vec![Some(CEILING_GLOW as f32)]));
    // Painted: every face of its Room part in a color.
    let part = room(&old, "Cabin").parts.iter().find(|p| p.job == OwnedJob::Surfaces).and_then(|p| p.part).unwrap();
    let painted = also(&old, &format!(r#"{{"op":"setFinish","args":[[{{"part":{part}}}],{{"paint":{{"spec":1,"a":65535,"r":65535,"g":0,"b":0,"pad":0}}}}]}}"#));
    let paint = |s: &State| {
        let m = s.design().parts.held(part).unwrap().meshes().next().unwrap().clone();
        (0..m.faces()).map(|f| decode_face_attr(m.attr(f)).unwrap().paint).collect::<Vec<_>>()
    };
    assert_eq!(paint(&also(&painted, r#"{"op":"resizeRoom","args":["$Cabin","ceiling",1]}"#)), paint(&painted));
    assert_eq!(glow(&painted, "Cabin", "ceiling"), [None]);
    // Asked to, it glows in its paint.
    let asked = also(&painted, r#"{"op":"setRoom","args":["$Cabin",{"ceilingGlows":true}]}"#);
    assert_eq!((glow(&asked, "Cabin", "ceiling"), glow(&asked, "Cabin", "floor"), paint(&asked)), (vec![Some(CEILING_GLOW as f32)], vec![None], paint(&painted)));
}

#[test]
fn a_black_ceiling_is_told_once_for_all_rooms_and_not_where_a_lamp_shows() {
    let s = also(&cabin(), &made("box", "Mess", [14.0, 16.0, 9.0], &at([20.0, 0.0, 0.0])));
    assert_eq!(found(&s, "room-dark-ceiling"), Vec::<String>::new());
    let s = from_before(&from_before(&s, "Cabin"), "Mess");
    assert_eq!(found(&s, "room-dark-ceiling"), ["The ceilings of Cabin and Mess are black."]);
    let on = |s: &State, name: &str, patch: &str| also(s, &format!(r#"{{"op":"setRoom","args":["${name}",{patch}]}}"#));
    assert_eq!(found(&on(&s, "Mess", r#"{"ceilingGlows":true}"#), "room-dark-ceiling"), ["The ceiling of Cabin is black."]);
    // Dark on purpose, or with no ceiling of Drydock's.
    let dark = on(&s, "Mess", r#"{"light":[{"group":"Mess","light":"Dark","sunlit":false,"pieces":null}]}"#);
    assert_eq!(found(&dark, "room-dark-ceiling"), ["The ceiling of Cabin is black."]);
    assert_eq!(found(&on(&s, "Mess", r#"{"surfaces":{"floor":"plain","walls":"plain","ceiling":"none"}}"#), "room-dark-ceiling"), ["The ceiling of Cabin is black."]);
    // A lamp under the ceiling that shines down.
    let lamp = r#"{"op":"addPartOfType","args":["Mesh",{"faces":{"shapes":[{"shape":"box","args":[[18,-1,8],[22,1,8.5]]}]}},{},{"group":"Mess"}]}"#;
    let (lit, id) = super::following::with(&s, lamp);
    let shines = also(&lit, &format!(r#"{{"op":"setFinish","args":[[{{"part":{id}}}],{{"selfIllumination":1}}]}}"#));
    assert_eq!(found(&lit, "room-dark-ceiling").len(), 1);
    assert_eq!(found(&shines, "room-dark-ceiling"), ["The ceiling of Cabin is black."]);
}

fn opening(from: &str, to: &str, p: Vec3) -> String {
    format!(r#"{{"op":"addRoomLink","args":[{{"kind":"opening","from":"${from}","to":"${to}","at":{:?},"outline":[{{"at":[-1.5,0]}},{{"at":[1.5,0]}},{{"at":[1.5,7]}},{{"at":[-1.5,7]}}]}}]}}"#, door(p, [-1.0, 0.0, 0.0], UP))
}

#[test]
fn a_room_nobody_gets_into_is_told() {
    let s = also(&cabin(), &made("box", "Mess", [14.0, 16.0, 9.0], &at([14.0, 0.0, 0.0])));
    assert_eq!(found(&s, "room-no-way-in"), ["Nobody can get into Cabin.", "Nobody can get into Mess."]);
    let joined = also(&s, &opening("Cabin", "Mess", [7.0, 0.0, 0.0]));
    assert_eq!(found(&joined, "room-no-way-in"), Vec::<String>::new());
    // A gap leads nowhere.
    let apart = also(&joined, r#"{"op":"moveRooms","args":[["$Mess"],[1,0,0,10,0,1,0,0,0,0,1,0,0,0,0,1]]}"#);
    assert_eq!(found(&apart, "room-no-way-in").len(), 2);
    // A crawlspace, a room for looks, and rooms Drydock only found aren't asked about.
    let on = |patch: &str| also(&s, &format!(r#"{{"op":"setRoom","args":["$Mess",{patch}]}}"#));
    assert_eq!(found(&on(r#"{"crawl":true}"#), "room-no-way-in"), ["Nobody can get into Cabin."]);
    let looks = also(&cabin(), r#"{"op":"makeRoom","args":[{"seen":{"kind":"pieces","pieces":[{"id":"p1","outline":[{"at":[20,0]},{"at":[28,0]},{"at":[28,8]},{"at":[20,8]}],"floor":{"z":0,"x":0,"y":0},"ceiling":{"z":9,"x":0,"y":0}}]},"walked":null},{"name":"Alcove"}]}"#);
    assert_eq!(found(&looks, "room-no-way-in"), ["Nobody can get into Cabin."]);
}

/// A room that came with the ship has the ways it came with, also once Drydock keeps its walked space: walked spaces that meet, a door, a path.
#[test]
fn a_room_that_came_with_the_ship_keeps_its_ways() {
    let bare = |name: &str, p: Vec3| format!(r#"{{"op":"makeRoom","args":[{{"starter":"box","size":[14,16,9],"frame":{:?}}},{{"name":"{name}","surfaces":{{"floor":"none","walls":"none","ceiling":"none"}}}}]}}"#, at(p));
    let made_here = |l: &[(&str, Vec3)]| ship([-60.0, -60.0, -10.0], [120.0, 60.0, 30.0], &l.iter().map(|(n, p)| bare(n, *p)).collect::<Vec<_>>());
    // Found without a record, the cabin alone kept track of, made higher, and its walked space handed over.
    let handed = |s: &State| {
        let mut s = State::new(s.design().clone(), Arc::new(Companion::default()));
        let row = crate::interior::read::room_list(s.design(), s.companion()).unwrap().into_iter().find(|r| r.name == *"Cabin").unwrap();
        let ids: Vec<String> = row.parts.iter().map(ToString::to_string).collect();
        for edit in [format!(r#"{{"op":"adoptRoom","args":[[{}]]}}"#, ids.join(",")), r#"{"op":"resizeRoom","args":["$Cabin","ceiling",1]}"#.to_owned(), r#"{"op":"letDrydockKeep","args":["$Cabin","walked","p1"]}"#.to_owned()] {
            s = also(&s, &edit);
        }
        assert!(room(&s, "Cabin").parts.iter().all(|p| p.job != OwnedJob::Walked || !p.users));
        s
    };
    let meet = made_here(&[("Cabin", [0.0; 3]), ("Mess", [14.0, 0.0, 0.0])]);
    assert_eq!(found(&handed(&meet), "room-no-way-in"), Vec::<String>::new());
    assert_eq!(found(&handed(&super::room_edits::made(&super::joints::cabin_door())), "room-no-way-in"), Vec::<String>::new());
    let alone = made_here(&[("Cabin", [0.0; 3]), ("Mess", [90.0, 0.0, 0.0])]);
    assert_eq!(found(&handed(&alone), "room-no-way-in"), ["Nobody can get into Cabin."]);
    let path = |from: Vec3, to: Vec3| also(&alone, &format!(r#"{{"op":"addPartOfType","args":["PathWalk",{{"from":{from:?},"to":{to:?}}}]}}"#));
    assert_eq!(found(&handed(&path([0.0, 0.0, 1.6], [40.0, 0.0, 1.6])), "room-no-way-in"), Vec::<String>::new());
    // One that stays in the room leads nowhere.
    assert_eq!(found(&handed(&path([0.0, 0.0, 1.6], [4.0, 0.0, 1.6])), "room-no-way-in").len(), 1);
    // Made here, they are told also where they meet.
    assert_eq!(found(&meet, "room-no-way-in").len(), 2);
}

/// The rooms of a ship without a record were made elsewhere: nothing is said of them.
#[test]
fn a_ship_from_the_games_designer_gets_none_of_them() {
    let s = also(&cabin(), &made("box", "Loft", [14.0, 16.0, 9.0], &at([90.0, 0.0, 12.0])));
    let theirs = State::new(s.design().clone(), Arc::new(Companion::default()));
    assert_eq!(way_problems(theirs.design(), theirs.companion()).unwrap().len(), 0);
    // Kept track of, they have the ways they came with.
    let mut kept = theirs;
    for r in crate::interior::read::room_list(kept.design(), kept.companion()).unwrap() {
        let ids: Vec<String> = r.parts.iter().map(ToString::to_string).collect();
        kept = says(&kept, &format!(r#"{{"op":"adoptRoom","args":[[{}]]}}"#, ids.join(","))).unwrap().0;
    }
    assert!(rooms(&kept).rooms.values().all(|r: &Arc<RoomRecord>| r.parts.iter().any(|p| p.users)));
    assert_eq!([found(&kept, "room-no-way-in"), found(&kept, "room-dark-ceiling")], [const { Vec::<String>::new() }; 2]);
}
