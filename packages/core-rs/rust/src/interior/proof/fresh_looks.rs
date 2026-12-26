// SPDX-License-Identifier: MIT
//! What a new room looks like, and that one from before keeps the look it has (companion/room_look.rs, build/fresh_look.rs).

use super::{after, bytes, edits_of, empty_ship};
use crate::build::fresh_look::{is_plain, TILE_FT};
use crate::build::room_owned::{held_surfaces, laid_of, owner_of};
use crate::companion::room_look::look_in;
use crate::companion::surface::{surface_of, HULL_MATERIAL_NAME};
use crate::companion::{Companion, OwnedJob, RoomRecord, Text};
use crate::format::geometry::decode_face_attr;
use crate::format::parts::PartId;
use crate::interior::keep::made_of;
use crate::interior::lent::{lent_slots, slots_kept};
use crate::mesh::Mesh;
use crate::model::edit::{read_list, run_list, Budget, Cx, State};
use crate::texture::make_room::{tightest, Roomier};
use crate::texture::slots::palette_report;
use crate::texture::surface_state::slot_use;
use crate::vec3::{cross, dot, length_hypot, sub};
use std::collections::BTreeMap;
use std::sync::Arc;

const CABIN: &str = r#"{"op":"makeRoom","args":[{"starter":"box","size":[20,14,10]},{"name":"Cabin"}]}"#;

fn go(s: &State, edits: &[&str]) -> State {
    after(s, edits_of(&format!("[{}]", edits.join(",")))).unwrap()
}

fn key(s: &State, name: &str) -> Text {
    s.companion().rooms.as_ref().unwrap().rooms.iter().find(|(_, r)| r.name == *name).unwrap().0.clone()
}

/// Slot and feet a tile of a part's faces, rounded.
fn seen(s: &State, id: PartId, faces: &[u32]) -> Vec<(u8, i64)> {
    let m = s.design().parts.held(id).unwrap().meshes().next().unwrap().clone();
    let all: Vec<u32> = if faces.is_empty() { (0..m.faces()).collect() } else { faces.to_vec() };
    let mut out: Vec<(u8, i64)> = all.iter().flat_map(|f| laid_of(&m, *f).flat_map(|l| [l.gu, l.gv]).map(|g| (decode_face_attr(m.attr(*f)).unwrap().tex_index.unwrap_or(0), (100.0 / length_hypot(&g)).round() as i64)).collect::<Vec<_>>()).collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// The same for the surfaces of a room, by the word their keys begin with; none may read as painted.
fn looks(s: &State, name: &str) -> BTreeMap<String, Vec<(u8, i64)>> {
    let mut out: BTreeMap<String, Vec<(u8, i64)>> = BTreeMap::new();
    for h in held_surfaces(s.design(), &owner_of(s.companion(), &key(s, name).to_string()).unwrap()).unwrap() {
        assert!(h.follows && !h.painted, "{} reads as changed", h.key);
        let l = out.entry(h.key.to_string().split(' ').next().unwrap().to_owned()).or_default();
        l.extend(seen(s, h.part, &h.faces));
        l.sort_unstable();
        l.dedup();
    }
    out
}

fn want(floor: u8, ceiling: u8, feet: f64) -> BTreeMap<String, Vec<(u8, i64)>> {
    let x = (feet * 100.0).round() as i64;
    [("floor", floor), ("ceiling", ceiling), ("wall", 0)].map(|(k, s)| (k.to_owned(), vec![(s, x)])).into()
}

/// The ship as an older Drydock left it: no record says how anything looks, and the surfaces are made by that rule.
fn from_before(s: &State) -> State {
    let mut e = (**s.companion().rooms.as_ref().unwrap()).clone();
    for (k, r) in s.companion().rooms.as_ref().unwrap().rooms.iter() {
        e.rooms.insert(k.clone(), Arc::new(RoomRecord { extra: None, ..(**r).clone() }));
    }
    State::new(s.design().clone(), Arc::new(Companion { rooms: Some(Arc::new(e)), ..(**s.companion()).clone() }))
}

#[test]
fn a_new_room_has_its_floor_and_ceiling_pictures_and_keeps_them_through_edits() {
    let s = go(&empty_ship().unwrap(), &[CABIN]);
    assert_eq!(looks(&s, "Cabin"), want(5, 4, TILE_FT));
    let k = key(&s, "Cabin");
    let wide = go(&s, &[&format!(r#"{{"op":"resizeRoom","args":["{k}","p1.1",7]}}"#)]);
    assert_eq!(looks(&wide, "Cabin"), want(5, 4, TILE_FT));
    // Scaled with the ship, a wall moved after it has the size its neighbors have.
    let large = go(&s, &[r#"{"op":"scaleShip","args":[2]}"#, &format!(r#"{{"op":"resizeRoom","args":["{k}","p1.1",3]}}"#)]);
    assert_eq!(looks(&large, "Cabin"), want(5, 4, 2.0 * TILE_FT));
    // Mirrored it still reads as Drydock's.
    let ids: Vec<String> = s.design().parts.iter().map(|p| p.id.0.to_string()).collect();
    let turned = go(&s, &[&format!(r#"{{"op":"transformParts","args":[[{}],[-1,0,0,0, 0,1,0,0, 0,0,1,0, 0,0,0,1]]}}"#, ids.join(","))]);
    assert_eq!(looks(&turned, "Cabin"), want(5, 4, TILE_FT));
}

#[test]
fn a_room_from_before_keeps_two_feet_a_tile_and_slot_0() {
    let s = from_before(&go(&empty_ship().unwrap(), &[CABIN]));
    let k = key(&s, "Cabin");
    let same = bytes(&s).unwrap();
    assert!(!same.1.contains("\"look\""));
    let wide = go(&s, &[&format!(r#"{{"op":"resizeRoom","args":["{k}","p1.1",7]}}"#)]);
    assert_eq!(looks(&wide, "Cabin"), want(0, 0, 2.0));
    // One made beside it has the new look, and the old one stays.
    let both = go(&wide, &[r#"{"op":"makeRoom","args":[{"starter":"box","size":[10,10,10],"frame":[1,0,0,60,0,1,0,0,0,0,1,0,0,0,0,1]},{"name":"Hold"}]}"#]);
    assert_eq!((looks(&both, "Cabin"), looks(&both, "Hold")), (want(0, 0, 2.0), want(5, 4, TILE_FT)));
}

#[test]
fn a_ship_with_other_pictures_there_keeps_slot_0() {
    let other = r#"{"op":"setPaletteSlot","args":[5,{"texLibId":98,"image":null,"imageName":null}]}"#;
    let s = go(&empty_ship().unwrap(), &[other, CABIN]);
    assert_eq!(looks(&s, "Cabin"), want(0, 4, TILE_FT));
    // Another picture put in the slot afterward shows on the floor that is on it, and stays its slot.
    let s = go(&empty_ship().unwrap(), &[CABIN, other]);
    let wide = go(&s, &[&format!(r#"{{"op":"resizeRoom","args":["{}","p1.1",7]}}"#, key(&s, "Cabin"))]);
    assert_eq!(looks(&wide, "Cabin"), want(5, 4, TILE_FT));
}

#[test]
fn floor_and_ceiling_can_show_what_the_walls_do() {
    let bare = CABIN.replace(r#""name":"Cabin""#, r#""name":"Cabin","ownPictures":false"#);
    let s = go(&empty_ship().unwrap(), &[&bare]);
    assert_eq!(looks(&s, "Cabin"), want(0, 0, TILE_FT));
    let set = |s: &State, own: bool| go(s, &[&format!(r#"{{"op":"setRoom","args":["{}",{{"ownPictures":{own}}}]}}"#, key(s, "Cabin"))]);
    let own = set(&s, true);
    assert_eq!((looks(&own, "Cabin"), looks(&set(&own, false), "Cabin")), (want(5, 4, TILE_FT), want(0, 0, TILE_FT)));
    // One from before stays as it is until it is asked for them.
    let old = from_before(&s_with_old_surfaces());
    assert_eq!((looks(&set(&old, false), "Cabin"), looks(&set(&old, true), "Cabin")), (want(0, 0, 2.0), want(5, 4, TILE_FT)));
}

#[test]
fn a_room_from_before_with_a_painted_wall_keeps_its_look() {
    let old = from_before(&s_with_old_surfaces());
    let wall = held_surfaces(old.design(), &owner_of(old.companion(), &key(&old, "Cabin").to_string()).unwrap()).unwrap().into_iter().find(|h| h.key.to_string().starts_with("wall")).unwrap();
    let painted = go(&old, &[&format!(r#"{{"op":"setFaceAttributes","args":[{},{:?},{{"texIndex":3}}]}}"#, wall.part.0, wall.faces)]);
    let (after, notes) = told(&painted, &[&format!(r#"{{"op":"setRoom","args":["{}",{{"ownPictures":true}}]}}"#, key(&old, "Cabin"))]);
    assert_eq!(bytes(&after).unwrap(), bytes(&painted).unwrap());
    assert!(notes.iter().any(|n| n.starts_with("Cabin keeps its look")), "{notes:?}");
    // One with a look of its own changes where nobody painted, and the paint stays.
    let new = go(&empty_ship().unwrap(), &[CABIN]);
    let floor = held_surfaces(new.design(), &owner_of(new.companion(), &key(&new, "Cabin").to_string()).unwrap()).unwrap().into_iter().find(|h| h.key.to_string().starts_with("floor")).unwrap();
    let mine = go(&new, &[&format!(r#"{{"op":"setFaceAttributes","args":[{},{:?},{{"texIndex":3}}]}}"#, floor.part.0, floor.faces), &format!(r#"{{"op":"setRoom","args":["{}",{{"ownPictures":false}}]}}"#, key(&new, "Cabin"))]);
    let n = slot_use(mine.design()).unwrap().unwrap();
    assert!(n[3] > 0.0 && n[4] == 0.0 && n[5] == 0.0, "{n:?}");
}

/// A cabin whose surfaces were made by the rule from before.
fn s_with_old_surfaces() -> State {
    let s = from_before(&go(&empty_ship().unwrap(), &[CABIN]));
    let k = key(&s, "Cabin");
    go(&s, &[&format!(r#"{{"op":"resizeRoom","args":["{k}","p1.1",7]}}"#)])
}

#[test]
fn corridors_and_stairs_have_the_same_size_of_tile() {
    let run = r#"{"op":"addCorridor","args":[{"run":{"start":[0,0,0],"legs":[{"id":"l1","to":[0,30,0]},{"id":"l2","to":[25,30,0]}],"width":5,"height":8,"closed":false},"name":"Way"}]}"#;
    let s = go(&empty_ship().unwrap(), &[run]);
    assert_eq!(looks(&s, "Way"), want(5, 4, TILE_FT));
    let up = r#"{"op":"makeRoom","args":[{"starter":"box","size":[20,14,10],"frame":[1,0,0,0,0,1,0,0,0,0,1,14,0,0,0,1]},{"name":"Upper"}]}"#;
    let s = go(&empty_ship().unwrap(), &[CABIN, up]);
    let (a, b) = (key(&s, "Cabin"), key(&s, "Upper"));
    let s = go(&s, &[&format!(r#"{{"op":"addSteps","args":[{{"kind":"stairs","from":{{"room":"{a}","at":[-8,0,0]}},"to":{{"room":"{b}","at":[8,0,14]}},"width":4}}]}}"#)]);
    let e = s.companion().rooms.as_ref().unwrap();
    let l = e.links.iter().next().unwrap().1;
    assert!(look_in(&l.extra).is_some());
    let treads = l.parts.iter().find(|p| p.job == OwnedJob::Steps && p.key == "treads").unwrap().part.unwrap();
    assert_eq!(seen(&s, treads, &[]), vec![(5, (TILE_FT * 100.0).round() as i64)]);
}

/// The cabin and a hull, with slots 4 and 5 all that isn't pinned but `free`.
fn full_but(free: &[u32]) -> State {
    let hull = r#"{"op":"addPartOfType","args":["Hull",{"faces":{"shapes":[{"shape":"box","args":[[60,0,0],[70,10,8]]}]}},{},{"flatColor":false}]}"#;
    let pins: Vec<String> = [2, 3, 6, 7, 8, 9, 10, 11, 12, 13, 14].iter().filter(|s| !free.contains(s)).map(|s| format!(r#"{{"op":"pinSlot","args":[{s},true]}}"#)).collect();
    let all: Vec<&str> = [CABIN, hull].into_iter().chain(pins.iter().map(String::as_str)).collect();
    go(&empty_ship().unwrap(), &all)
}

fn hull_of(s: &State) -> PartId {
    s.design().parts.iter().find(|p| p.ty == crate::format::part_types::HULL).unwrap().id
}

fn textured(s: &State, library: u32, opts: &str) -> String {
    format!(r#"{{"op":"applyTexture","args":[[{{"part":{}}}],{{"library":{library}}}{opts}]}}"#, hull_of(s).0)
}

fn told(s: &State, edits: &[&str]) -> (State, Vec<String>) {
    let l = read_list(edits_of(&format!("[{}]", edits.join(","))), &mut Budget::default()).unwrap();
    let done = run_list(&l, s, &mut Cx::default()).unwrap();
    (done.state, done.told.notes)
}

fn kept(s: &State) -> usize {
    slots_kept(s.design(), Some(s.companion())).unwrap().unwrap()
}

#[test]
fn default_floors_and_ceilings_give_their_slots_to_a_texture_that_needs_one() {
    let s = full_but(&[]);
    // Slot 0 for the walls and slot 1 for the hull: the two of the default pictures count as free.
    assert_eq!((kept(&s), palette_report(s.design(), s.companion()).unwrap().used), (2, 2));
    let (one, notes) = told(&s, &[&textured(&s, 98, "")]);
    assert_eq!(looks(&one, "Cabin"), want(5, 0, TILE_FT));
    assert!(notes.iter().any(|n| n == "Slot 4 was freed to make room: the default ceilings show the walls' picture now."), "{notes:?}");
    assert_eq!(seen(&one, hull_of(&one), &[])[0].0, 4);
    // Two edits that each need one are told of their own; and what is made of the room next stays as it is.
    let half = format!(r#"{{"op":"applyTexture","args":[[{{"part":{},"faces":[0]}}],{{"library":99}}]}}"#, hull_of(&s).0);
    let (two, notes) = told(&s, &[&textured(&s, 98, ""), &half]);
    assert_eq!(looks(&two, "Cabin"), want(0, 0, TILE_FT));
    for (slot, what) in [(4, "ceilings"), (5, "floors")] {
        assert!(notes.iter().any(|n| *n == format!("Slot {slot} was freed to make room: the default {what} show the walls' picture now.")), "{notes:?}");
    }
    // One edit that needs both is told in one line.
    let both = tightest(Roomier { state: s.clone(), notes: vec![] }).unwrap();
    assert_eq!(looks(&both.state, "Cabin"), want(0, 0, TILE_FT));
    assert!(both.notes.iter().any(|n| n == "Slots 4 and 5 were freed to make room: the default ceilings and floors show the walls' picture now."), "{:?}", both.notes);
    let wide = go(&two, &[&format!(r#"{{"op":"resizeRoom","args":["{}","p1.1",7]}}"#, key(&two, "Cabin"))]);
    assert_eq!(looks(&wide, "Cabin"), want(0, 0, TILE_FT));
}

#[test]
fn a_free_slot_is_taken_first_and_a_named_one_is_given_back() {
    let s = full_but(&[7]);
    let (one, _) = told(&s, &[&textured(&s, 98, "")]);
    assert_eq!((looks(&one, "Cabin"), seen(&one, hull_of(&one), &[])[0].0), (want(5, 4, TILE_FT), 7));
    let (named, _) = told(&s, &[&textured(&s, 98, r#",{"slot":5}"#)]);
    assert_eq!((looks(&named, "Cabin"), seen(&named, hull_of(&named), &[])[0].0), (want(0, 4, TILE_FT), 5));
    let (freed, _) = told(&s, &[r#"{"op":"freeSlot","args":[5]}"#]);
    assert_eq!(looks(&freed, "Cabin"), want(0, 4, TILE_FT));
}

#[test]
fn a_default_picture_that_the_user_put_somewhere_keeps_its_slot() {
    // On the hull too, or the floor painted: it is the user's.
    let s = full_but(&[]);
    let (s, _) = told(&s, &[&textured(&s, 44, "")]);
    // It goes where the floors have it, though other slots may be free.
    assert_eq!((seen(&s, hull_of(&s), &[])[0].0, looks(&s, "Cabin")), (5, want(5, 4, TILE_FT)));
    let roomy = full_but(&[7]);
    assert_eq!(seen(&told(&roomy, &[&textured(&roomy, 44, "")]).0, hull_of(&roomy), &[])[0].0, 5);
    let slots = |s: &State| lent_slots(s.design(), s.companion()).unwrap().iter().map(|l| l.slot).collect::<Vec<_>>();
    assert_eq!((slots(&s), kept(&s)), (vec![4], 2));
    let s = full_but(&[]);
    let floor = held_surfaces(s.design(), &owner_of(s.companion(), &key(&s, "Cabin").to_string()).unwrap()).unwrap().into_iter().find(|h| h.key.to_string().starts_with("floor")).unwrap();
    let slid = go(&s, &[&format!(r#"{{"op":"transformUV","args":[[{{"part":{},"faces":{:?}}}],{{"offset":[0.3,0]}}]}}"#, floor.part.0, floor.faces)]);
    assert_eq!(slots(&slid), vec![4]);
}

#[test]
fn stairs_go_with_the_floors() {
    let up = r#"{"op":"makeRoom","args":[{"starter":"box","size":[20,14,10],"frame":[1,0,0,0,0,1,0,0,0,0,1,14,0,0,0,1]},{"name":"Upper"}]}"#;
    let s = go(&empty_ship().unwrap(), &[CABIN, up]);
    let (a, b) = (key(&s, "Cabin"), key(&s, "Upper"));
    let s = go(&s, &[&format!(r#"{{"op":"addSteps","args":[{{"kind":"stairs","from":{{"room":"{a}","at":[-8,0,0]}},"to":{{"room":"{b}","at":[8,0,14]}},"width":4}}]}}"#)]);
    assert_eq!(lent_slots(s.design(), s.companion()).unwrap().iter().map(|l| l.slot).collect::<Vec<_>>(), vec![4, 5]);
    let (s, _) = told(&s, &[r#"{"op":"freeSlot","args":[5]}"#]);
    assert_eq!(slot_use(s.design()).unwrap().unwrap()[5], 0.0);
}

/// How many faces of the room's surfaces are Plain, and how many there are; none of the surfaces may read as painted.
fn flat(s: &State, name: &str) -> (usize, usize) {
    looks(s, name);
    let of = held_surfaces(s.design(), &owner_of(s.companion(), &key(s, name).to_string()).unwrap()).unwrap();
    let all: Vec<bool> = of.iter().flat_map(|h| h.faces.iter().map(|f| flat_face(s, h.part, *f))).collect();
    (all.iter().filter(|x| **x).count(), all.len())
}

fn flat_face(s: &State, id: PartId, f: u32) -> bool {
    is_plain(&decode_face_attr(s.design().parts.held(id).unwrap().meshes().next().unwrap().attr(f)).unwrap())
}

#[test]
fn a_plain_room_stays_plain_through_edits_and_takes_no_slot() {
    let cabin = CABIN.replace(r#""name":"Cabin""#, r#""name":"Cabin","flatColor":true"#);
    let s = go(&empty_ship().unwrap(), &[&cabin]);
    let k = key(&s, "Cabin");
    let all = |s: &State| { let (n, of) = flat(s, "Cabin"); n == of && n > 0 };
    assert!(all(&s));
    assert!(slot_use(s.design()).unwrap().unwrap()[1..].iter().all(|n| *n == 0.0));
    let wide = go(&s, &[&format!(r#"{{"op":"resizeRoom","args":["{k}","p1.1",7]}}"#)]);
    assert!(all(&wide));
    // A door into a room with pictures: this one stays plain, its hole's sides and leaf too, and the other keeps its pictures.
    let other = r#"{"op":"makeRoom","args":[{"starter":"box","size":[20,14,10],"frame":[1,0,0,20.5,0,1,0,0,0,0,1,0,0,0,0,1]},{"name":"Hold"}]}"#;
    let two = go(&s, &[other]);
    let hold = key(&two, "Hold");
    let door = format!(r#"{{"op":"addRoomLink","args":[{{"kind":"door","from":"{k}","to":"{hold}","at":[0,0,-1,10,-1,0,0,0,0,1,0,0,0,0,0,1],"outline":[{{"at":[-1.5,0]}},{{"at":[1.5,0]}},{{"at":[1.5,7]}},{{"at":[-1.5,7]}}]}}]}}"#);
    let joined = go(&two, &[&door]);
    assert!(all(&joined));
    assert_eq!((flat(&joined, "Hold").0, looks(&joined, "Hold")), (0, want(5, 4, TILE_FT)));
    let l = joined.companion().rooms.as_ref().unwrap().links.values().next().unwrap().clone();
    let leaf = joined.design().parts.held(l.part.unwrap()).unwrap();
    assert!(leaf.meshes().all(|m| (0..m.faces()).all(|f| is_plain(&decode_face_attr(m.attr(f)).unwrap()))));
    // To pictures and back, and what was painted stays.
    let set = |s: &State, o: &str| go(s, &[&format!(r#"{{"op":"setRoom","args":["{k}",{{{o}}}]}}"#)]);
    let own = set(&s, r#""ownPictures":true"#);
    assert_eq!((flat(&own, "Cabin").0, looks(&own, "Cabin")), (0, want(5, 4, TILE_FT)));
    assert!(all(&set(&own, r#""flatColor":true"#)));
    assert_eq!(flat(&set(&s, r#""flatColor":false"#), "Cabin").0, 0);
}

#[test]
fn a_texture_put_on_a_plain_face_shows_and_stays_when_the_room_changes() {
    let cabin = CABIN.replace(r#""name":"Cabin""#, r#""name":"Cabin","flatColor":true"#);
    let s = go(&empty_ship().unwrap(), &[&cabin]);
    let k = key(&s, "Cabin");
    let walls = |s: &State| held_surfaces(s.design(), &owner_of(s.companion(), &k.to_string()).unwrap()).unwrap().into_iter().find(|h| h.key.to_string().starts_with("wall")).unwrap();
    let w = walls(&s);
    for op in [
        format!(r#"{{"op":"applyTexture","args":[[{{"part":{},"faces":{:?}}}],{{"library":98}}]}}"#, w.part.0, w.faces),
        format!(r#"{{"op":"setFaceAttributes","args":[{},{:?},{{"texIndex":3}}]}}"#, w.part.0, w.faces),
    ] {
        let on = go(&s, &[&op]);
        let mine = walls(&on);
        assert!(mine.painted && mine.faces.iter().all(|f| !flat_face(&on, mine.part, *f)), "{op}");
        // Made again and switched, the wall keeps it, and the rest is as the room says.
        let later = go(&on, &[&format!(r#"{{"op":"resizeRoom","args":["{k}","p1.2",3]}}"#), &format!(r#"{{"op":"setRoom","args":["{k}",{{"flatColor":true}}]}}"#)]);
        let kept = walls(&later);
        assert!(kept.painted && kept.faces.iter().all(|f| !flat_face(&later, kept.part, *f)), "{op}");
    }
}

#[test]
fn a_shape_is_plain_only_when_asked_and_shows_a_texture_put_on_it() {
    let hull = |opts: &str| format!(r#"{{"op":"addPartOfType","args":["Hull",{{"faces":{{"shapes":[{{"shape":"box","args":[[0,0,0],[10,10,8]]}}]}}}},{{}}{opts}]}}"#);
    let count = |s: &State| { let id = hull_of(s); (0..s.design().parts.held(id).unwrap().meshes().next().unwrap().faces()).filter(|f| flat_face(s, id, *f)).count() };
    // Hull parts default to flatColor (plain) so slot 1 is not consumed unless opted in.
    let s_default = go(&empty_ship().unwrap(), &[&hull("")]);
    assert!(count(&s_default) >= 6);
    assert_eq!(slot_use(s_default.design()).unwrap().unwrap()[1], 0.0);
    // Explicit flatColor: false opts into the hull material slot.
    let s = go(&empty_ship().unwrap(), &[&hull(r#",{"flatColor":false}"#)]);
    assert_eq!((count(&s), seen(&s, hull_of(&s), &[])[0].0), (0, 1));
    let s = go(&empty_ship().unwrap(), &[&hull(r#",{"flatColor":true}"#)]);
    assert!(count(&s) >= 6);
    assert_eq!(slot_use(s.design()).unwrap().unwrap()[1], 0.0);
    let on = go(&s, &[&textured(&s, 98, "")]);
    assert_eq!(count(&on), 0);
}

/// Every face of a mesh has tiles of the usual size both ways, slivers aside.
fn in_usual_tiles(m: &Mesh, what: &str) {
    let mut n = 0;
    for l in (0..m.faces()).flat_map(|f| laid_of(m, f)) {
        let [a, b, c] = l.tri;
        if length_hypot(&cross(&sub(&b, &a), &sub(&c, &a))) < 0.1 {
            continue;
        }
        n += 1;
        for g in [l.gu, l.gv] {
            let feet = 1.0 / length_hypot(&g);
            assert!((feet - TILE_FT).abs() < 0.02 * TILE_FT, "{what}: {feet} ft a tile on face {}", l.face);
        }
    }
    assert!(n > 0, "{what} has no faces");
}

/// A door's leaf in every state, its lining, a lift's car and doors, and an entrance's ramp have the tiles that rooms have. A leaf goes on from its
/// wall, and keeps its picture as it opens.
#[test]
fn doors_linings_lift_cars_and_ramps_have_the_size_of_tile_of_rooms() {
    use super::joints::{facing, joint, sent, standing, stop_west, IDENTITY};
    use super::rooms::{at, hull, rect, room};
    let make = |edits: &[String]| sent(&empty_ship().unwrap(), edits).unwrap_or_else(|e| panic!("{}", e.message));
    let last = |s: &State| s.companion().rooms.as_ref().unwrap().links.values().last().unwrap().clone();
    let meshes = |s: &State, id: PartId| s.design().parts.held(id).unwrap().meshes().cloned().collect::<Vec<Arc<Mesh>>>();
    let lining = |s: &State, what: &str| {
        let l = last(s);
        let id = l.parts.iter().find(|p| p.job == OwnedJob::Lining && p.key == "lining").and_then(|p| p.part).unwrap_or_else(|| panic!("{what} has no lining"));
        in_usual_tiles(&meshes(s, id)[0], what);
    };
    // A door between two rooms half a foot apart.
    let s = make(&[
        room("Cabin", &at(3.0, 1.0, 0.0), &[rect("p1", [0.0, 0.0, 16.0, 12.0], 0.0, 10.0)]),
        room("Hold", &at(3.0, -12.5, 0.0), &[rect("p1", [0.0, 0.0, 16.0, 13.0], 0.0, 10.0)]),
        joint("door", "Cabin", "Hold", &facing([0.0, 1.0], [9.0, 1.0, 0.0]), &standing(4.0, 7.5)),
    ]);
    lining(&s, "the door's lining");
    let states = meshes(&s, last(&s).part.unwrap());
    assert!(states.len() > 1);
    for m in &states {
        in_usual_tiles(m, "the leaf");
        assert!((0..m.corners_len() as u32).all(|c| m.uv.at(c) == states[0].uv.at(c)), "the picture slides on the leaf as it opens");
    }
    // Where the leaf looks into the cabin, its picture is the wall's.
    let front = |m: &Mesh, f: u32| laid_of(m, f).filter(|l| { let [a, b, c] = l.tri; let n = cross(&sub(&c, &a), &sub(&b, &a)); n[1] > 0.99 * length_hypot(&n) }).collect::<Vec<_>>();
    let owner = owner_of(s.companion(), &key(&s, "Cabin").to_string()).unwrap();
    let wall = held_surfaces(s.design(), &owner).unwrap().iter().filter(|h| h.key.to_string().starts_with("wall")).flat_map(|h| { let m = meshes(&s, h.part)[0].clone(); h.faces.iter().flat_map(|f| front(&m, *f)).collect::<Vec<_>>() }).next().unwrap();
    let leaf: Vec<_> = (0..states[0].faces()).flat_map(|f| front(&states[0], f)).collect();
    assert!(!leaf.is_empty());
    for l in &leaf {
        let e = sub(&l.tri[0], &wall.tri[0]);
        let on = [wall.uv0[0] + dot(&e, &wall.gu), wall.uv0[1] + dot(&e, &wall.gv)];
        assert!((0..2).all(|k| (on[k] - l.uv0[k]).abs() < 1e-3), "{on:?} on the wall and {:?} on the leaf", l.uv0);
    }
    // A lift of two stops.
    let mut upper = IDENTITY;
    upper[11] = 12.0;
    let plan = [rect("p1", [0.0, -8.0, 16.0, 8.0], 0.0, 10.0)];
    let s = make(&[
        hull("[-20,-20,-6]", "[30,20,40]"),
        room("Low", &at(0.0, 0.0, 0.0), &plan),
        room("High", &at(0.0, 0.0, 12.0), &plan),
        format!(r#"{{"op":"addLiftLink","args":[{{"stops":[{},{}]}}]}}"#, stop_west("Low", &IDENTITY, 0.0, 0.0, 0.0), stop_west("High", &upper, 0.0, 0.0, 0.0)),
    ]);
    let l = last(&s);
    // The walked space comes first, then the car (build/lifts.rs, add_lift).
    in_usual_tiles(meshes(&s, l.part.unwrap()).last().unwrap(), "the lift's car");
    let doors = made_of(&l).held;
    assert_eq!(doors.len(), 2);
    doors.iter().flat_map(|h| meshes(&s, h.part)).for_each(|m| in_usual_tiles(&m, "a lift's door"));
    // A way out down a ramp: its faces come with the open door.
    let s = make(&[
        hull("[-10,-20,-6]", "[30,20,20]"),
        room("Cabin", &at(0.0, 0.0, 0.0), &[rect("p1", [-9.5, -8.0, 6.0, 8.0], 0.0, 10.0)]),
        format!(r#"{{"op":"addEntrance","args":[{{"room":"@Cabin","at":{},"outline":{}}},{{"by":"ramp"}}]}}"#, facing([1.0, 0.0], [-9.75, 0.0, 0.0]), standing(4.0, 7.5)),
    ]);
    lining(&s, "the entrance's lining");
    let states = meshes(&s, last(&s).part.unwrap());
    let shut = states[0].faces();
    assert!(states.iter().any(|m| m.faces() > shut), "no ramp is drawn");
    states.iter().for_each(|m| in_usual_tiles(m, "the entrance's door and ramp"));
}

#[test]
fn the_hull_material_goes_back_on_faces_like_any_texture() {
    let s = full_but(&[7]);
    let other = go(&s, &[&textured(&s, 99, "")]);
    let hull = hull_of(&other);
    let material = surface_of(other.design(), other.companion()).unwrap().textures.iter().find(|t| t.name == *HULL_MATERIAL_NAME).unwrap().id.clone();
    assert!(seen(&other, hull, &[]).iter().all(|f| f.0 != 1));
    let back = go(&other, &[&format!(r#"{{"op":"applyTexture","args":[[{{"part":{}}}],"{material}",{{"size":10}}]}}"#, hull.0)]);
    assert!(seen(&back, hull, &[]).iter().all(|f| f.0 == 1));
}
