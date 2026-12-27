// SPDX-License-Identifier: MIT
//! Saved rooms: one case for each rule that `sound` and the record can't see. Invented rooms.

use super::room_edits::{key, then};
use super::rooms::{rect, room};
use super::room_light::{apply, dim_lounge, fixes, glows, lounge, of_type, panel, walked_at, BAKE, IDENTITY};
use super::{after, bytes, edits_of, empty_ship};
use crate::build::place_props::LibraryInput;
use crate::build::prop_overrides::{prop_overrides, DuplicatePlacedPropsCommand, PropTarget, RevertPropOverridesCommand};
use crate::build::prop_update::UpdatePropsCommand;
use crate::build::rooms::{group_text, list_mesh};
use crate::checks::memory::memory_breakdown;
use crate::companion::placed_props::placed_props_of;
use crate::companion::{Companion, PlacedProp, PropLibrary, Rec, StationSet, Text, Walked};
use crate::format::build::box_faces;
use crate::format::geometry::decode_face_attr;
use crate::format::part_types::{MESH, ROOM, STATION_NAVIGATOR, WINDOW};
use crate::interior::dim_fixes::{dim_fixes, give_faces, FixKind};
use crate::interior::room_cost::room_costs;
use crate::interior::save_room::{PlaceRoom, PlaceRoomOpts};
use crate::interior::saved_rooms::{fix_up_names, room_copies, Own};
use crate::interior::extent::part_bounds;
use crate::interior::solids::{solidity_of, Solidity};
use crate::interior::work::Work;
use crate::js::map::JsMap;
use crate::mesh::Columns;
use crate::model::commands::glow_of;
use crate::model::edit::{run, Cx, Edit, Op, State};
use crate::format::parts::PartId;
use crate::model::mat4::{scaling, translation, Mat4};
use crate::vec3::Vec3;
use std::collections::HashSet;
use std::sync::Arc;

fn done(s: &State, op: impl Op + 'static) -> State {
    run(&Edit::internal(Arc::new(op)), s, &mut Cx::default()).unwrap().state
}

/// A library with two rooms joined by a door, saved as one prop.
fn suite() -> State {
    let s = empty_ship().unwrap();
    let library = PropLibrary { id: Text::from("a-library"), next: 1.0, props: Rec::new() };
    let s = State::new(s.design().clone(), Arc::new(Companion { library: Some(Arc::new(library)), ..(**s.companion()).clone() }));
    super::joints::sent(&s, &[
        r#"{"op":"makeRoom","args":[{"starter":"box","size":[12,10,9]},{"name":"Suite"}]}"#.to_owned(),
        r#"{"op":"makeRoom","args":[{"starter":"box","size":[8,10,9],"frame":[1,0,0,10.5, 0,1,0,0, 0,0,1,0, 0,0,0,1]},{"name":"Suite bath"}]}"#.to_owned(),
        r#"{"op":"addRoomLink","args":[{"kind":"door","from":"@Suite","to":"@Suite bath","at":[0,0,-1,6.25, -1,0,0,0, 0,1,0,0, 0,0,0,1],"outline":[{"at":[-1.5,0]},{"at":[1.5,0]},{"at":[1.5,7]},{"at":[-1.5,7]}]}]}"#.to_owned(),
    ])
    .and_then(|s| {
        let rooms: Vec<String> = s.companion().rooms.iter().flat_map(|e| e.rooms.iter()).map(|(k, _)| format!("\"{k}\"")).collect();
        after(&s, edits_of(&format!(r#"[{{"op":"saveRoom","args":[[{}],"Suite"]}}]"#, rooms.join(","))))
    })
    .unwrap()
}

/// A room is saved with the platforms in it and what stands on them, though only the room was named, and is placed with them.
#[test]
fn a_room_is_saved_with_its_platforms() {
    use super::kit::{also, at, holding, made, says};
    let s = empty_ship().unwrap();
    let library = PropLibrary { id: Text::from("a-library"), next: 1.0, props: Rec::new() };
    let s = State::new(s.design().clone(), Arc::new(Companion { library: Some(Arc::new(library)), ..(**s.companion()).clone() }));
    let stage = made("box", "Stage", [10.0, 10.0, 4.0], &at([5.0, 0.0, 9.0])).replace(r#"{"name":"Stage"}"#, r#"{"name":"Stage","platform":{"in":"$Hall"}}"#);
    let s = also(&also(&also(&s, &made("box", "Hall", [40.0, 30.0, 24.0], &at([0.0; 3]))), &stage), &super::following::crate_at([4.0, 1.0, 9.5], ""));
    let (lib, notes) = says(&s, r#"{"op":"saveRoom","args":[["$Hall"],"Hall"]}"#).unwrap();
    assert!(notes.iter().any(|n| n == "Stage is saved too, since it stands inside what you saved."), "{notes:?}");
    let ship = place(&super::kit::ship([-60.0; 3], [60.0; 3], &[]), &lib, translation(&[-10.0, 5.0, 0.0]));
    let e = super::kit::rooms(&ship);
    let hall = e.rooms.iter().find(|(_, r)| r.name == *"Hall").unwrap().0.clone();
    assert_eq!((e.rooms.len(), crate::interior::platforms::platforms_in(&e, &hall).len()), (2, 1));
    assert_eq!((holding(&ship, &[-5.0, 5.0, 10.0]), holding(&ship, &[-20.0, 5.0, 10.0])), (vec!["Stage".to_owned()], vec!["Hall".to_owned()]));
    let crates = ship.design().parts.iter().filter(|p| p.ty == MESH).filter_map(|p| part_bounds(p)).filter(|b| (0..3).all(|k| (b.max[k] - b.min[k] - 1.0).abs() < 1e-3)).count();
    assert_eq!(crates, 1);
    super::room_edits::is_sound("placed", &ship);
}

/// A library with these made in it, and a room of them saved.
fn hall_saved(edits: &[String], name: &str) -> State {
    let s = empty_ship().unwrap();
    let library = PropLibrary { id: Text::from("a-library"), next: 1.0, props: Rec::new() };
    let s = State::new(s.design().clone(), Arc::new(Companion { library: Some(Arc::new(library)), ..(**s.companion()).clone() }));
    let s = edits.iter().fold(s, |s, e| super::kit::also(&s, e));
    super::kit::also(&s, &format!(r#"{{"op":"saveRoom","args":[["${name}"],"Set"]}}"#))
}

fn stage_in_hall(name: &str, p: Vec3) -> [String; 2] {
    use super::kit::{at, made};
    [made("box", "Hall", [40.0, 30.0, 24.0], &at([0.0; 3])), made("box", name, [10.0, 10.0, 4.0], &at(p)).replace(&format!(r#"{{"name":"{name}"}}"#), &format!(r#"{{"name":"{name}","platform":{{"in":"$Hall"}}}}"#))]
}

/// Whoever is on it is on it alone, it is cut out of the hall, and the hall has it.
#[track_caller]
fn stands_in_the_hall(what: &str, s: &State, name: &str) {
    use super::kit::{holding, room, rooms};
    let r = room(s, name);
    assert_eq!(holding(s, &[r.frame[3], r.frame[7], r.frame[11] + 1.0]), [name], "{what}");
    assert!(holding(s, &[r.frame[3], r.frame[7], r.frame[11] - 0.5]).is_empty(), "{what}: in its slab");
    let e = rooms(s);
    let hosts: Vec<String> = e.rooms.values().filter(|h| h.inside.iter().any(|k| e.rooms.get(k).is_some_and(|x| Arc::ptr_eq(x, &r)))).map(|h| h.name.to_string()).collect();
    assert_eq!(hosts, ["Hall"], "{what}");
    super::room_edits::is_sound(what, s);
}

/// A platform saved by itself and placed in a hall stands in that hall. In no room there is nothing to stand on, and that is said.
#[test]
fn a_saved_platform_stands_in_the_room_it_is_placed_in() {
    use super::kit::{at, made, says, ship};
    let lib = hall_saved(&stage_in_hall("Stage", [5.0, 0.0, 9.0]), "Stage");
    let bare = ship([-60.0; 3], [60.0; 3], &[made("box", "Hall", [40.0, 30.0, 24.0], &at([0.0; 3]))]);
    stands_in_the_hall("placed", &place(&bare, &lib, translation(&[-8.0, 2.0, 6.0])), "Stage");
    let out = run(&Edit::internal(Arc::new(PlaceRoom { lib: as_library(&lib), prop: Text::from("prop-1"), at: translation(&[0.0, 40.0, 0.0]), opts: PlaceRoomOpts::default() })), &bare, &mut Cx::default()).unwrap();
    assert!(out.told.notes.iter().any(|n| n.starts_with("Nobody can stand on Stage there")), "{:?}", out.told.notes);
    // Moved in from there it is the hall's.
    let (s, _) = says(&out.state, &super::kit::moves("Stage", [3.0, -40.0, 4.0])).unwrap();
    stands_in_the_hall("moved in", &s, "Stage");
}

/// The library's hall without the platform it had, and a platform that was put into the hall in the ship: each stays in the hall, which follows its library as before.
#[test]
fn platforms_the_library_doesnt_have_stay_in_their_hall() {
    use super::kit::{also, room, ship};
    let lib = hall_saved(&stage_in_hall("Stage", [5.0, 0.0, 9.0]), "Hall");
    let wide = |s: &State| -> f64 {
        let xs: Vec<f64> = super::pieces_of(&room(s, "Hall").seen)[0].outline.iter().map(|c| c.at[0]).collect();
        xs.iter().copied().fold(f64::MIN, f64::max) - xs.iter().copied().fold(f64::MAX, f64::min)
    };
    let placed = place(&ship([-60.0; 3], [60.0; 3], &[]), &lib, translation(&[-10.0, 5.0, 0.0]));
    let gone = also(&also(&also(&lib, r#"{"op":"removeRoom","args":["$Stage"]}"#), r#"{"op":"saveRoom","args":[["$Hall"],"Set"]}"#), r#"{"op":"resizeRoom","args":["$Hall","p1.1",4]}"#);
    let now = update(&placed, &gone);
    stands_in_the_hall("deleted in the library", &now, "Stage");
    assert!((wide(&now) - 44.0).abs() < 1e-6, "{}", wide(&now));

    let [_, mine] = stage_in_hall("Mine", [-22.0, 5.0, 12.0]);
    let own = also(&placed, &mine);
    let wider = also(&lib, r#"{"op":"resizeRoom","args":["$Hall","p1.1",4]}"#);
    let revert = |s: &State| done(s, RevertPropOverridesCommand { target: PropTarget::Placed { placed: Text::from("placed-1") } });
    for (what, s, feet) in [("updated", update(&own, &wider), 44.0), ("reverted", revert(&also(&own, r#"{"op":"resizeRoom","args":["$Hall","p1.1",-3]}"#)), 40.0)] {
        for name in ["Stage", "Mine"] {
            stands_in_the_hall(what, &s, name);
        }
        assert!((wide(&s) - feet).abs() < 1e-6, "{what}: {}", wide(&s));
    }
}

/// One of a placed set that was taken to another room of the ship is back in its hall when the set goes back to its library, and in that alone.
#[test]
fn a_platform_that_went_elsewhere_comes_back_with_its_set() {
    use super::kit::{also, at, made, moves, room, ship};
    let lib = hall_saved(&stage_in_hall("Stage", [5.0, 0.0, 9.0]), "Hall");
    let s = place(&ship([-90.0; 3], [90.0; 3], &[made("box", "Other", [40.0, 30.0, 24.0], &at([60.0, 0.0, 0.0]))]), &lib, translation(&[0.0; 3]));
    let away = also(&s, &moves("Stage", [55.0, 0.0, 0.0]));
    assert_eq!(room(&away, "Other").inside.len(), 1);
    let back = done(&away, RevertPropOverridesCommand { target: PropTarget::Placed { placed: Text::from("placed-1") } });
    stands_in_the_hall("back", &back, "Stage");
}

fn as_library(s: &State) -> LibraryInput {
    LibraryInput { design: s.design().clone(), companion: s.companion().clone(), path: "Rooms.SoH".to_owned(), whole: false }
}

pub(super) fn place(s: &State, lib: &State, at: Mat4) -> State {
    done(s, PlaceRoom { lib: as_library(lib), prop: Text::from("prop-1"), at, opts: PlaceRoomOpts::default() })
}

fn update(s: &State, lib: &State) -> State {
    done(s, UpdatePropsCommand { libs: JsMap::from_iter([("lib-1".to_owned(), as_library(lib))]), only: None })
}

fn names(s: &State) -> Vec<String> {
    s.companion().rooms.iter().flat_map(|e| e.rooms.values()).map(|r| r.name.to_string()).collect()
}

fn width(s: &State, key: &Text) -> f64 {
    let r = s.companion().rooms.as_ref().unwrap().rooms.get(key).unwrap().clone();
    assert_eq!(r.walked, Walked::Seen);
    let xs: Vec<f64> = super::pieces_of(&r.seen)[0].outline.iter().map(|c| c.at[0]).collect();
    xs.iter().copied().fold(f64::MIN, f64::max) - xs.iter().copied().fold(f64::MAX, f64::min)
}

#[test]
fn each_copy_has_names_and_a_joint_of_its_own_and_follows_the_library_but_for_what_was_changed_in_it() {
    let lib = suite();
    let s = place(&place(&empty_ship().unwrap(), &lib, translation(&[0.0; 3])), &lib, translation(&[0.0, 40.0, 0.0]));
    assert_eq!(names(&s), ["Suite", "Suite bath", "Suite 2", "Suite bath 2"]);
    let links: Vec<_> = s.companion().rooms.as_ref().unwrap().links.values().cloned().collect();
    assert!(links.len() == 2 && links.iter().all(|l| l.gap.is_none() && l.part.is_some_and(|id| s.design().parts.held(id).is_some())));
    // One copy is made wider here, then the library's room is.
    let copies = room_copies(s.design(), s.companion()).unwrap();
    let room = |i: usize| copies[i].rooms[0].room.clone();
    let wider = |k: &Text, by: f64| edits_of(&format!(r#"[{{"op":"resizeRoom","args":["{k}","wall p1.3",{by}]}}]"#));
    let s = after(&s, wider(&room(1), 1.0)).unwrap();
    assert_eq!(room_copies(s.design(), s.companion()).unwrap().iter().map(|c| c.rooms[0].own.clone()).collect::<Vec<_>>(), [vec![], vec![Own::Shape]]);
    let first = lib.companion().rooms.as_ref().unwrap().rooms.iter().next().unwrap().0.clone();
    let lib = after(&lib, wider(&first, 3.0)).unwrap();
    let s = update(&s, &lib);
    assert_eq!([width(&s, &room(0)), width(&s, &room(1))].map(f64::round), [15.0, 13.0]);
    assert_eq!(names(&s), ["Suite", "Suite bath", "Suite 2", "Suite bath 2"]);
    let s = done(&s, RevertPropOverridesCommand { target: PropTarget::Placed { placed: copies[1].placed.clone() } });
    assert_eq!(width(&s, &room(1)).round(), 15.0);
    // What was written of the copies is read back as it is.
    let text = bytes(&s).unwrap().1;
    assert_eq!(crate::companion::index::write_companion(&crate::companion::text::read_companion(&text).unwrap(), None), text);
}

/// A ship's lounge as a saved room of a library.
fn lounge_library(s: &State) -> State {
    library_of(s, r#"["@Lounge"]"#)
}

pub(super) fn library_of(s: &State, rooms: &str) -> State {
    let library = PropLibrary { id: Text::from("a-library"), next: 1.0, props: Rec::new() };
    let s = State::new(s.design().clone(), Arc::new(Companion { library: Some(Arc::new(library)), ..(**s.companion()).clone() }));
    then(&s, &format!(r#"{{"op":"saveRoom","args":[{rooms},"Saved"]}}"#))
}

#[test]
fn a_light_that_is_new_in_the_library_is_another_in_every_copy() {
    let hall = room("Hall", IDENTITY, &[rect("p1", [-6.0, -5.0, 6.0, 5.0], 0.0, 9.0), rect("p2", [6.0, -5.0, 14.0, 5.0], 0.0, 9.0)]);
    let lib = library_of(&super::room_edits::made(&[hall]), r#"["@Hall"]"#);
    let s = place(&place(&empty_ship().unwrap(), &lib, translation(&[0.0; 3])), &lib, translation(&[0.0, 40.0, 0.0]));
    let lights = |s: &State| s.companion().rooms.iter().flat_map(|e| e.rooms.values()).map(|r| r.light.iter().map(|l| l.group.to_string()).collect::<Vec<_>>()).collect::<Vec<_>>();
    let areas = |first: &str, second: &str| {
        let area = |g: &str, pieces: &str| format!(r#"{{"group":"{g}","light":"Dim","sunlit":true,"pieces":{pieces}}}"#);
        format!(r#"{{"op":"setRoom","args":["@Hall",{{"light":[{},{}]}}]}}"#, area(first, "null"), area(second, r#"["p2"]"#))
    };
    let two = then(&lib, &areas("Hall", "Hall end"));
    let now = update(&s, &two);
    assert_eq!(lights(&now), [["Hall", "Hall end"], ["Hall 2", "Hall end 2"]]);
    assert_eq!([[10.0, 0.0, 3.0], [10.0, 40.0, 3.0]].map(|p| walked_at(&now, &p)), ["Hall end", "Hall end 2"]);
    // The next Update finds the names it gave, and an area that only has another name in the library is the one it was.
    assert_eq!(lights(&update(&now, &then(&two, &areas("Hall", "Hall aft")))), lights(&now));
    // Taken out of one copy, and its name given to another room since: it comes back as a light of its own.
    let key = key(&now, "Hall");
    let one = then(&now, &format!(r#"{{"op":"setRoom","args":["{key}",{{"light":[{{"group":"Hall","light":"Dim","sunlit":true,"pieces":null}}]}}]}}"#));
    let taken = then(&one, &room("Hall end", "[1,0,0,0,0,1,0,80,0,0,1,0,0,0,0,1]", &[rect("p1", [-6.0, -5.0, 6.0, 5.0], 0.0, 9.0)]));
    let back = lights(&done(&taken, RevertPropOverridesCommand { target: PropTarget::Placed { placed: Text::from("placed-1") } }));
    let all: Vec<&String> = back.iter().flatten().collect();
    assert_eq!((all.len(), all.iter().collect::<HashSet<_>>().len()), (5, 5), "{back:?}");
}

#[test]
fn light_baked_into_a_copy_is_no_paint_and_the_library_paints_under_it() {
    let table = r#"{"op":"addPartOfType","args":["Mesh",{"faces":{"shapes":[{"shape":"box","args":[[-1,-1,0],[1,1,3]]}]}},null,{"group":"Lounge"}]}"#;
    let lib = lounge_library(&then(&panel(&super::room_edits::made(&lounge(IDENTITY, "Bright"))), table));
    let s = then(&place(&empty_ship().unwrap(), &lib, translation(&[0.0, 60.0, 0.0])), BAKE);
    assert!(prop_overrides(s.design(), s.companion()).is_empty());
    let revert = run(&Edit::internal(Arc::new(RevertPropOverridesCommand { target: PropTarget::Placed { placed: Text::from("placed-1") } })), &s, &mut Cx::default());
    assert!(revert.is_err(), "there is nothing to revert");
    // The table and the walls get another finish in the library.
    let mesh = |s: &State, ty: u8| list_mesh(of_type(s, ty).last().unwrap()).unwrap().clone();
    let finish = |s: &State, ty: u8| (0..mesh(s, ty).faces()).map(|f| decode_face_attr(mesh(s, ty).attr(f)).unwrap().self_illumination).collect::<Vec<_>>();
    let glow = |s: &State, ty: u8| (0..mesh(s, ty).corners_len() as u32).map(|c| glow_of(mesh(s, ty).trailer(c))).collect::<Vec<_>>();
    let parts = [ROOM, MESH].map(|ty| of_type(&lib, ty).last().unwrap().id);
    let painted = parts.iter().fold(lib.clone(), |l, id| then(&l, &format!(r#"{{"op":"setFinish","args":[[{{"part":{id}}}],{{"selfIllumination":0.25}}]}}"#)));
    let now = update(&s, &painted);
    let bare = then(&now, r#"{"op":"clearBakedLight","args":[["@Lounge"]]}"#);
    for ty in [ROOM, MESH] {
        assert_ne!(finish(&now, ty), finish(&s, ty));
        assert_eq!(finish(&now, ty), finish(&painted, ty));
        assert!(glow(&s, ty).iter().any(|g| g[0] > 0.01));
        assert_eq!(glow(&now, ty), glow(&s, ty));
        assert!(glow(&bare, ty).iter().all(|g| *g == [0.0; 3]));
    }
    assert!(prop_overrides(now.design(), now.companion()).is_empty());
}

#[test]
fn the_window_between_two_saved_rooms_comes_with_its_fix() {
    let s = super::room_edits::made(&[
        room("Suite", IDENTITY, &[rect("p1", [-6.0, -5.0, 6.0, 5.0], 0.0, 9.0)]),
        room("Bath", "[1,0,0,10.5,0,1,0,0,0,0,1,0,0,0,0,1]", &[rect("p1", [-4.0, -5.0, 4.0, 5.0], 0.0, 9.0)]),
        r#"{"op":"setRoom","args":["@Suite",{"light":[{"group":"Suite","light":"Dim","sunlit":false,"pieces":null}]}]}"#.to_owned(),
        r#"{"op":"addRoomLink","args":[{"kind":"window","from":"@Suite","to":"@Bath","at":[0,0,-1,6.25, -1,0,0,0, 0,1,0,0, 0,0,0,1],"outline":[{"at":[-1.5,3]},{"at":[1.5,3]},{"at":[1.5,6]},{"at":[-1.5,6]}]}]}"#.to_owned(),
    ]);
    // Its glass with a side to each room, as where the far wall is open.
    let mut w = Work::begin(&s).unwrap();
    let glass = of_type(&s, WINDOW)[0].id;
    let pane = Columns::of(&box_faces(&[6.4, -1.5, 3.0], &[6.5, 1.5, 6.0])).finish(None);
    give_faces(&mut w, glass, pane).unwrap();
    let s = State::new(w.design().clone(), w.companion().clone());
    let suite = Text::from(key(&s, "Suite").as_str());
    let fix = dim_fixes(s.design(), s.companion(), &suite).unwrap().into_iter().find(|f| f.kind == FixKind::Window).unwrap().key;
    let lib = library_of(&then(&s, &format!(r#"{{"op":"applyDimFixes","args":["@Suite",["{fix}"]]}}"#)), r#"["@Suite","@Bath"]"#);
    let s = place(&place(&empty_ship().unwrap(), &lib, translation(&[0.0; 3])), &lib, translation(&[0.0, 40.0, 0.0]));
    let panes = |s: &State| {
        let mut all: Vec<String> = of_type(s, WINDOW).iter().map(|p| format!("{}: {}", group_text(p), list_mesh(p).unwrap().faces())).collect();
        all.sort();
        all
    };
    assert_eq!(panes(&s), ["Suite 2: 5", "Suite window 2: 1", "Suite window: 1", "Suite: 5"]);
    // It is the library's: it goes when it goes there, and it is there again when it is.
    let bare = then(&lib, &format!(r#"{{"op":"removeDimFix","args":["@Suite","{fix}"]}}"#));
    let off = update(&s, &bare);
    assert_eq!(panes(&off), ["Suite 2: 6", "Suite: 6"]);
    assert_eq!(panes(&update(&off, &lib)), panes(&s));
}

#[test]
fn a_copy_is_lit_as_its_library_is_and_a_fix_is_no_change_of_it() {
    let s = dim_lounge();
    let keys: Vec<String> = fixes(&s).into_iter().map(|f| f.key).collect();
    let lib = lounge_library(&apply(&s, &keys.iter().map(String::as_str).collect::<Vec<_>>()));
    let s = place(&place(&empty_ship().unwrap(), &lib, translation(&[0.0; 3])), &lib, translation(&[0.0, 60.0, 0.0]));
    let panes = |s: &State| {
        let mut all: Vec<String> = of_type(s, WINDOW).iter().map(|p| format!("{}: {}", group_text(p), list_mesh(p).unwrap().faces())).collect();
        all.sort();
        all
    };
    let untouched = |s: &State| room_copies(s.design(), s.companion()).unwrap().iter().all(|c| c.rooms.iter().all(|r| r.own.is_empty())) && prop_overrides(s.design(), s.companion()).is_empty();
    assert_eq!(panes(&s), ["Lounge 2: 5", "Lounge window 2: 1", "Lounge window: 1", "Lounge: 5"]);
    assert_eq!(of_type(&s, STATION_NAVIGATOR).iter().map(|p| group_text(p)).collect::<Vec<_>>(), ["Lounge seat", "Lounge seat 2"]);
    assert_eq!([[4.0, 2.0, 3.0], [4.0, 62.0, 3.0], [-7.0, 60.0, 3.0]].map(|p| walked_at(&s, &p)), ["Lounge seat", "Lounge seat 2", "Lounge 2"]);
    assert!(untouched(&s));
    // Taken off in one copy, its window is whole again and still the library's.
    let first = fixes(&s).into_iter().find(|f| f.key.starts_with("window")).unwrap().key;
    let off = then(&s, &format!(r#"{{"op":"removeDimFix","args":["{}","{first}"]}}"#, key(&s, "Lounge")));
    assert_eq!(panes(&off), ["Lounge 2: 5", "Lounge window 2: 1", "Lounge: 6"]);
    assert!(untouched(&off));
    let revert = |s: &State| run(&Edit::internal(Arc::new(RevertPropOverridesCommand { target: PropTarget::Placed { placed: Text::from("placed-1") } })), s, &mut Cx::default());
    assert!(revert(&off).is_err(), "there is nothing to revert");
    // A change of the library comes, and each copy keeps the fixes it has.
    let other = then(&lib, r#"{"op":"resizeRoom","args":["@Lounge","wall p1.0",2]}"#);
    assert_eq!(panes(&update(&off, &other)), panes(&off));
    // Taken off in the library, it goes from the copies.
    let bare = fixes(&lib).into_iter().find(|f| f.key.starts_with("window")).unwrap().key;
    let bare = then(&lib, &format!(r#"{{"op":"removeDimFix","args":["@Lounge","{bare}"]}}"#));
    let now = update(&s, &bare);
    assert_eq!(panes(&now), ["Lounge 2: 6", "Lounge: 6"]);
    assert!(untouched(&now));
}

#[test]
fn a_copy_of_a_lit_room_can_be_cleared() {
    let lib = lounge_library(&then(&panel(&crate::interior::proof::room_edits::made(&lounge(IDENTITY, "Bright"))), BAKE));
    let s = place(&empty_ship().unwrap(), &lib, translation(&[0.0, 60.0, 0.0]));
    assert!(glows(&s).iter().any(|g| g.1[0] > 0.01), "the copy is lit");
    assert!(glows(&then(&s, r#"{"op":"clearBakedLight","args":[["@Lounge"]]}"#)).iter().all(|g| g.1 == [0.0; 3]));
}

#[test]
fn names_are_fixed_up_together_and_never_twice() {
    let t = |l: &[&str]| l.iter().map(|x| Text::from(*x)).collect::<Vec<_>>();
    let set = |l: &[&str]| l.iter().map(|x| x.to_string()).collect::<HashSet<_>>();
    let all = |r: Rec<Text>| r.iter().map(|(a, b)| format!("{a}>{b}")).collect::<Vec<_>>();
    assert_eq!(all(fix_up_names(&t(&["Cabin", "Cabin bath", "Deck light"]), &set(&["cabin", "cabin bath 2", "deck light"]), &set(&["deck light"]))), ["Cabin>Cabin 3", "Cabin bath>Cabin bath 3"]);
    assert!(fix_up_names(&t(&["Cabin", "Cabin"]), &set(&[]), &set(&[])).is_empty());
    assert_eq!(all(fix_up_names(&t(&["Cabin", "CABIN"]), &set(&[]), &set(&[]))), ["CABIN>CABIN (2)"]);
}

#[test]
fn the_rooms_and_the_rest_cost_what_the_ship_does() {
    let s = place(&empty_ship().unwrap(), &suite(), translation(&[0.0; 3]));
    let all = room_costs(s.design(), s.companion()).unwrap();
    assert_eq!((all.len(), all.iter().map(|r| r.bytes).sum::<f64>()), (3, memory_breakdown(s.design(), None).unwrap().total));
}

// ------------------------------------------------------------------ what a copy is tied to

fn thing(lo: Vec3, hi: Vec3) -> String {
    format!(r#"{{"op":"addPartOfType","args":["Mesh",{{"faces":{{"shapes":[{{"shape":"box","args":[{lo:?},{hi:?}]}}]}}}},null,{{"group":"Cabin"}}]}}"#)
}

/// A cabin with a table (m2) and, over the floor, a chair (m3), as a saved room of a library.
fn cabin() -> State {
    let table = thing([-4.0, -2.0, 0.0], [-1.0, 2.0, 3.0]);
    let chair = thing([1.0, -1.0, 2.0], [2.0, 1.0, 4.0]);
    library_of(&super::room_edits::made(&[room("Cabin", IDENTITY, &[rect("p1", [-6.0, -5.0, 6.0, 5.0], 0.0, 9.0)]), table, chair]), r#"["@Cabin"]"#)
}

/// A ship's cabin with a crate the user named and a stool linked from a set, sent to a library as the api hands it on, then placed.
#[test]
fn furniture_keeps_its_names_into_the_library_and_out_of_it() {
    let empty = |s: &State| State::new(s.design().clone(), Arc::new(Companion { library: Some(Arc::new(PropLibrary { id: Text::from("a-library"), next: 1.0, props: Rec::new() })), ..(**s.companion()).clone() }));
    let stool = empty(&then(&empty_ship().unwrap(), &thing([0.0, 0.0, 0.0], [1.0, 1.0, 2.0])));
    let set = then(&stool, &format!(r#"{{"op":"makeProp","args":["Stool",[{}]]}}"#, of_type(&stool, MESH)[0].id));
    let ship = super::room_edits::made(&[room("Cabin", IDENTITY, &[rect("p1", [-6.0, -5.0, 6.0, 5.0], 0.0, 9.0)]), thing([-4.0, -2.0, 0.0], [-1.0, 2.0, 3.0])]);
    let crate_ = of_type(&ship, MESH).last().unwrap().id;
    let c = crate::companion::part_names::set_part_name(ship.companion(), ship.design(), crate_, Some(&Text::from("Small crate"))).unwrap();
    let prop = set.companion().library.as_ref().unwrap().props.iter().next().unwrap().0.to_string();
    let placements = crate::js::json::parse(&format!(r#"[{{"prop":"{prop}","matrix":{:?},"roomGroup":"Cabin"}}]"#, translation(&[2.0, 0.0, 0.0]))).unwrap();
    let ship = done(&State::new(ship.design().clone(), c), crate::build::place_props::PlacePropsCommand { lib: as_library(&set), placements, linked: true });
    // By handle, as api/edits_in.rs gives the ship.
    let from = crate::format::view::object([("design", crate::handles::keep(ship.design().clone()).unwrap()), ("companion", crate::handles::hold(crate::handles::Held::Companion(ship.companion().clone())).unwrap())]);
    let from = <crate::interior::save_room::ShipInput as crate::model::args::FromValue>::from_value(&from, "from").unwrap();
    assert!(Arc::ptr_eq(&from.companion, ship.companion()));
    let lib = done(&empty(&empty_ship().unwrap()), crate::interior::save_room::SaveRoom {
        rooms: crate::interior::save_room::RoomsRef(vec![crate::model::args::FromValue::from_value(&crate::js::json::parse(&format!("\"{}\"", key(&ship, "Cabin"))).unwrap(), "room").unwrap()]),
        name: Text::from("Cabin"),
        opts: crate::interior::save_room::SaveRoomOpts { from: Some(from), ..Default::default() },
    });
    let called = |s: &State| {
        let mut all: Vec<String> = s.companion().names.values().map(|t| t.to_string()).collect();
        all.sort();
        all
    };
    assert_eq!(called(&lib), ["Small crate", "Stool"]);
    assert_eq!(called(&place(&empty_ship().unwrap(), &lib, translation(&[0.0; 3]))), ["Small crate", "Stool"]);
}

const AGAIN: &str = r#"{"op":"saveRoom","args":[["@Cabin"],"Saved"]}"#;

fn copy(s: &State, k: usize) -> PlacedProp {
    placed_props_of(s.companion()).placed.values().nth(k).unwrap().clone()
}

fn piece(s: &State, k: usize, m: &str) -> PartId {
    copy(s, k).parts.iter().find(|x| x.from == *m).unwrap_or_else(|| panic!("no {m}")).id
}

/// The least corner of a piece of a copy, to a thousandth.
fn low(s: &State, m: &str) -> [f64; 3] {
    part_bounds(s.design().parts.held(piece(s, 0, m)).unwrap()).unwrap().min.map(|x| (x * 1000.0).round() / 1000.0 + 0.0)
}

fn moved(id: PartId, m: &Mat4) -> String {
    format!(r#"{{"op":"transformParts","args":[[{id}],{m:?}]}}"#)
}

fn revert(s: &State) -> State {
    done(s, RevertPropOverridesCommand { target: PropTarget::Placed { placed: Text::from("placed-1") } })
}

#[test]
fn a_piece_of_a_copy_goes_by_itself_and_new_ones_come_by_the_room() {
    let lib = cabin();
    let s = place(&empty_ship().unwrap(), &lib, translation(&[0.0, 40.0, 0.0]));
    let on = then(&s, &format!(r#"{{"op":"placeOn","args":[[{}],{{"room":"@Cabin","side":"floor"}}]}}"#, piece(&s, 0, "m3")));
    assert_eq!((low(&on, "m2"), low(&on, "m3")), ([-4.0, 38.0, 0.0], [1.0, 39.0, 0.0]));
    // A row of the chair is of plain chairs, and no second copy of the room.
    let row = then(&on, &format!(r#"{{"op":"arrayContents","args":[[{}],{{"line":{{"count":3,"step":[1.2,0,0]}}}}]}}"#, piece(&on, 0, "m3")));
    assert_eq!((of_type(&row, MESH).len(), placed_props_of(row.companion()).placed.len()), (4, 1));
    // Both pieces moved, one mirrored, one stretched, and the room still knows where it is and how large.
    let far = [("m2", translation(&[2.0, 0.0, 0.0])), ("m3", translation(&[2.0, 0.0, 0.0])), ("m2", scaling(&[1.0, 1.0, 1.5])), ("m3", scaling(&[-1.0, 1.0, 1.0]))].iter().fold(s.clone(), |s, (m, by)| then(&s, &moved(piece(&s, 0, m), by)));
    assert!(room_copies(far.design(), far.companion()).unwrap()[0].rooms[0].own.is_empty());
    let more = then(&then(&lib, &thing([-1.0, 3.0, 0.0], [1.0, 4.0, 1.0])), AGAIN);
    let now = update(&far, &more);
    assert_eq!(low(&now, "m4"), [-1.0, 43.0, 0.0]);
    // The whole room moved takes them along, and what is new after that.
    let gone = then(&far, &format!(r#"{{"op":"moveRooms","args":[["@Cabin"],{:?}]}}"#, translation(&[0.0, 0.0, 20.0])));
    assert_eq!(low(&update(&gone, &more), "m4"), [-1.0, 43.0, 20.0]);
    // Revert puts each piece back.
    let back = revert(&now);
    assert_eq!((low(&back, "m2"), low(&back, "m3"), low(&back, "m4")), ([-4.0, 38.0, 0.0], [1.0, 39.0, 2.0], [-1.0, 43.0, 0.0]));
    assert_eq!(width(&back, &room_copies(back.design(), back.companion()).unwrap()[0].rooms[0].room).round(), 12.0);
}

#[test]
fn an_empty_saved_room_is_placed_and_furnished_where_it_went() {
    let lib = library_of(&super::room_edits::made(&[room("Cabin", IDENTITY, &[rect("p1", [-6.0, -5.0, 6.0, 5.0], 0.0, 9.0)])]), r#"["@Cabin"]"#);
    let s = place(&empty_ship().unwrap(), &lib, translation(&[0.0, 40.0, 0.0]));
    assert!(copy(&s, 0).parts.is_empty() && copy(&s, 0).room.is_some());
    let s = then(&s, &format!(r#"{{"op":"moveRooms","args":[["@Cabin"],{:?}]}}"#, translation(&[0.0, 0.0, 20.0])));
    let now = update(&s, &then(&then(&lib, &thing([-1.0, 3.0, 0.0], [1.0, 4.0, 1.0])), AGAIN));
    let m = copy(&now, 0).parts[0].from.to_string();
    assert_eq!(low(&now, &m), [-1.0, 43.0, 20.0]);
}

#[test]
fn a_saved_room_saved_again_leaves_its_copies_where_they_are() {
    let bed = |x: f64, group: &str| thing([x, -1.0, 0.0], [x + 2.0, 1.0, 2.0]).replace("Cabin", group);
    let rooms = |s: &State| s.companion().library.as_ref().unwrap().props.values().next().unwrap().room.as_ref().unwrap().rooms.clone();
    let save = |s: &State, which: &str| then(s, &format!(r#"{{"op":"saveRoom","args":[{which},"Suite"]}}"#));
    let lib = save(&then(&then(&suite(), &bed(-3.0, "Suite")), &bed(9.0, "Suite bath")), r#"["@Suite","@Suite bath"]"#);
    let s = place(&empty_ship().unwrap(), &lib, translation(&[0.0, 40.0, 0.0]));
    let all = |s: &State| copy(s, 0).parts.iter().map(|x| (x.from.to_string(), low(s, &x.from.to_string()))).collect::<Vec<_>>();
    // Picked the other way round, and one of the two alone.
    let other = save(&lib, r#"["@Suite bath","@Suite"]"#);
    assert_eq!(rooms(&other), rooms(&lib));
    assert_eq!(all(&update(&s, &other)), all(&s));
    let bath = key(&lib, "Suite bath");
    assert!(after(&lib, edits_of(&format!(r#"[{{"op":"saveRoom","args":[["{bath}"],"Bath"]}}]"#))).is_err_and(|e| e.message.contains("saved together")));
    // The first room gone from the library: the other is the one the frame is of now, and its bed stays in it here.
    let last = save(&then(&lib, r#"{"op":"removeRoom","args":["@Suite",{"contents":true}]}"#), r#"["@Suite bath"]"#);
    let now = update(&s, &last);
    let bed = all(&s).into_iter().find(|x| x.1[0] > 8.0).unwrap();
    assert_eq!(all(&now), std::slice::from_ref(&bed));
    assert!(prop_overrides(now.design(), now.companion()).is_empty());
    // And what is new there comes to it.
    let more = save(&then(&last, &thing([12.0, 2.0, 0.0], [13.0, 3.0, 1.0]).replace("Cabin", "Suite bath")), r#"["@Suite bath"]"#);
    assert!(all(&update(&now, &more)).iter().any(|x| x.1 == [12.0, 42.0, 0.0]));
}

#[test]
fn what_stops_people_follows_the_library() {
    let lib = cabin();
    let s = place(&empty_ship().unwrap(), &lib, translation(&[0.0, 40.0, 0.0]));
    let ids: Vec<PartId> = lib.companion().library.as_ref().unwrap().props.values().next().unwrap().members.values().copied().collect();
    let set = |s: &State, id: PartId, how: &str| then(s, &format!(r#"{{"op":"setSolid","args":[[{id}],"{how}"]}}"#));
    let how = |s: &State, m: &str| solidity_of(s.design(), s.companion(), piece(s, 0, m)).unwrap();
    let block = set(&lib, ids[0], "block");
    let now = update(&s, &block);
    assert_eq!([how(&now, "m2"), how(&now, "m3")], [Solidity::Block, Solidity::Through]);
    assert_eq!(how(&update(&now, &lib), "m2"), Solidity::Through);
    // Set here, it stays through an update, and goes at a revert.
    let mine = set(&now, piece(&now, 0, "m3"), "block");
    let kept = update(&mine, &set(&block, ids[0], "shape"));
    assert_eq!([how(&kept, "m2"), how(&kept, "m3")], [Solidity::Shape, Solidity::Block]);
    assert_eq!([how(&revert(&kept), "m2"), how(&revert(&kept), "m3")], [Solidity::Shape, Solidity::Through]);
}

#[test]
fn a_revert_gives_back_walls_that_were_moved_or_deleted() {
    let s = place(&empty_ship().unwrap(), &cabin(), translation(&[0.0, 40.0, 0.0]));
    let wall = of_type(&s, ROOM)[0].id;
    let walls = |s: &State| of_type(s, ROOM).iter().map(|p| part_bounds(p).unwrap().min.map(f64::round)).collect::<Vec<_>>();
    let own = |s: &State| room_copies(s.design(), s.companion()).unwrap()[0].rooms[0].own.clone();
    assert!(own(&s).is_empty());
    for edit in [moved(wall, &translation(&[0.0, 0.0, 2.0])), format!(r#"{{"op":"deletePart","args":[{wall}]}}"#)] {
        let changed = then(&s, &edit);
        assert_eq!(own(&changed), [Own::Surfaces], "{edit}");
        let back = revert(&changed);
        assert_eq!(walls(&back), walls(&s), "{edit}");
        assert!(own(&back).is_empty(), "{edit}");
        assert!(run(&Edit::internal(Arc::new(RevertPropOverridesCommand { target: PropTarget::Placed { placed: Text::from("placed-1") } })), &back, &mut Cx::default()).is_err(), "nothing is left to revert after {edit}");
    }
    // Duplicate Linked takes a wall as it is here.
    let changed = then(&s, &moved(wall, &translation(&[0.0, 0.0, 2.0])));
    let two = done(&changed, DuplicatePlacedPropsCommand { placed: vec![Text::from("placed-1")], m: translation(&[0.0, 40.0, 0.0]) });
    let heights: Vec<f64> = walls(&two).iter().map(|b| b[2]).collect();
    assert_eq!(heights, [heights[0]; 2]);
}

#[test]
fn a_door_moved_in_a_copy_stays_when_the_library_drops_it() {
    let lib = suite();
    let s = place(&empty_ship().unwrap(), &lib, translation(&[0.0, 40.0, 0.0]));
    let link = |s: &State| s.companion().rooms.as_ref().unwrap().links.iter().map(|(k, l)| (k.to_string(), l.part)).collect::<Vec<_>>();
    let bare = then(&then(&lib, &format!(r#"{{"op":"removeRoomLink","args":["{}"]}}"#, link(&lib)[0].0)), r#"{"op":"saveRoom","args":[["@Suite","@Suite bath"],"Suite"]}"#);
    assert!(link(&update(&s, &bare)).is_empty());
    let wide = then(&s, &format!(r#"{{"op":"setRoomLink","args":["{}",{{"outline":[{{"at":[-2,0]}},{{"at":[2,0]}},{{"at":[2,7]}},{{"at":[-2,7]}}]}}]}}"#, link(&s)[0].0));
    let kept = update(&wide, &bare);
    assert_eq!(link(&kept).len(), 1);
    assert!(link(&kept)[0].1.is_some_and(|id| kept.design().parts.held(id).is_some()));
}

#[test]
fn a_duplicated_copy_has_its_station_sets() {
    let s = place(&empty_ship().unwrap(), &cabin(), translation(&[0.0, 40.0, 0.0]));
    let set = StationSet { add: vec![piece(&s, 0, "m3")], remove: vec![], extra: None };
    let c = Companion { station_sets: Arc::new([(piece(&s, 0, "m2"), set)].into_iter().collect()), ..(**s.companion()).clone() };
    let two = done(&State::new(s.design().clone(), Arc::new(c)), DuplicatePlacedPropsCommand { placed: vec![Text::from("placed-1")], m: translation(&[0.0, 40.0, 0.0]) });
    assert_eq!(two.companion().station_sets[&piece(&two, 1, "m2")].add, [piece(&two, 1, "m3")]);
}
