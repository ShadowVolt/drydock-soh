// SPDX-License-Identifier: MIT
//! Light baked into rooms, and what keeps a Dim room readable. Invented rooms; the right answers are the game's rules as render/lighting.rs
//! and the record have them.

use super::crew::{path, sent};
use super::room_edits::{is_sound, key, made, named, then, told};
use super::rooms::{hull, rect, room};
use super::bytes;
use crate::build::rooms::{group_text, list_mesh};
use crate::companion::{InteriorLight, LightFixKind, OwnedJob, Text};
use crate::format::part_types::{ROOM, ROOM_VOID, STATION_NAVIGATOR, WINDOW};
use crate::format::parts::{Part, PartId};
use crate::geometry::state::flight_state;
use crate::geometry::voids::{void_containing, VoidKind};
use crate::interior::checks::interior_problems;
use crate::interior::dim_fixes::{dim_fixes, DimFix, FixKind};
use crate::model::commands::glow_of;
use crate::model::edit::State;
use crate::render::lighting::{interior_ambient, interior_light};
use crate::vec3::{dot, Vec3};
use std::sync::Arc;

pub(super) const IDENTITY: &str = "[1,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1]";

/// A lounge of 20 by 16 ft and 10 high in a hull, in a frame, with some light of its own.
pub(super) fn lounge(frame: &str, light: &str) -> Vec<String> {
    let lit = format!(r#"{{"name":"Lounge","light":"{light}","sunlit":false}}"#);
    vec![hull("[-30,-30,-30]", "[30,30,30]"), room("Lounge", frame, &[rect("p1", [-10.0, -8.0, 10.0, 8.0], 0.0, 10.0)]).replace(r#"{"name":"Lounge"}"#, &lit)]
}

/// A panel under the ceiling that shines.
pub(super) fn panel(s: &State) -> State {
    let s = then(s, r#"{"op":"addPartOfType","args":["Mesh",{"faces":{"shapes":[{"shape":"box","args":[[-2,-1,9],[2,1,9.5]]}]}},null,{"group":"Lounge"}]}"#);
    let id = s.design().parts.iter().last().unwrap().id;
    then(&s, &format!(r#"{{"op":"setFinish","args":[[{{"part":{id}}}],{{"selfIllumination":1}}]}}"#))
}

pub(super) const BAKE: &str = r#"{"op":"bakeRoomLight","args":[["@Lounge"]]}"#;
const CLEAR: &str = r#"{"op":"clearBakedLight","args":[["@Lounge"]]}"#;

fn walls(s: &State) -> Arc<Part> {
    s.design().parts.iter().find(|p| p.ty == ROOM).unwrap().clone()
}

/// Each corner of the room's own faces: its normal and its glow.
pub(super) fn glows(s: &State) -> Vec<(Vec3, Vec3)> {
    let p = walls(s);
    let m = list_mesh(&p).unwrap();
    (0..m.corners_len() as u32).map(|c| (*m.nrm.view().at(c), glow_of(m.trailer(c)))).collect()
}

fn light(s: &State) -> InteriorLight {
    named(s, "Lounge").light[0].light
}

#[test]
fn a_bake_changes_glow_alone_and_comes_off_again() {
    let s = panel(&made(&lounge(IDENTITY, "Bright")));
    let lit = then(&s, BAKE);
    assert!(glows(&lit).iter().any(|g| g.1[0] > 0.01), "nothing was lit");
    // The ceiling has what comes off the floor, and the panel itself nothing.
    assert!(glows(&lit).iter().filter(|g| g.0[2] < -0.9).all(|g| g.1[0] > 0.2));
    let shining = list_mesh(lit.design().parts.iter().last().unwrap()).unwrap().clone();
    assert!((0..shining.corners_len() as u32).all(|c| glow_of(shining.trailer(c)) == [0.0; 3]));
    let bare = |s: &State| {
        let p = walls(s);
        let m = list_mesh(&p).unwrap().clone();
        ((0..m.faces()).map(|f| m.attr(f).to_vec()).collect::<Vec<_>>(), m.shape.pos.view().iter().copied().collect::<Vec<_>>())
    };
    assert_eq!(bare(&s), bare(&lit));
    assert_eq!(bytes(&then(&lit, CLEAR)).unwrap(), bytes(&s).unwrap());
    assert_eq!(bytes(&then(&lit, BAKE)).unwrap(), bytes(&lit).unwrap(), "twice is once");
    // The walls made again with their room keep their light, and it still comes off.
    let wider = then(&lit, r#"{"op":"resizeRoom","args":["@Lounge","p1.1",3]}"#);
    assert!(glows(&wider).iter().any(|g| g.1[0] > 0.01));
    assert!(glows(&then(&wider, CLEAR)).iter().all(|g| g.1 == [0.0; 3]));
}

#[test]
fn a_copy_of_a_lit_part_can_be_cleared_as_the_part_can() {
    let s = then(&panel(&made(&lounge(IDENTITY, "Bright"))), BAKE);
    let id = walls(&s).id;
    // As it is, and in a mirror, where the corners of every triangle are in another order.
    for m in ["[1,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1]", "[-1,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1]"] {
        let two = then(&s, &format!(r#"{{"op":"duplicatePart","args":[{id},{m}]}}"#));
        let copy = two.design().parts.iter().last().unwrap().id;
        let glow = |s: &State| {
            let m = list_mesh(s.design().parts.held(copy).unwrap()).unwrap().clone();
            (0..m.corners_len() as u32).filter(|c| glow_of(m.trailer(*c)) != [0.0; 3]).count()
        };
        assert!(glow(&two) > 0);
        assert_eq!(glow(&then(&two, &format!(r#"{{"op":"clearBakedLight","args":[[{{"part":{copy}}}]]}}"#))), 0, "{m}");
    }
}

#[test]
fn a_room_set_to_dim_for_its_bake_gets_its_light_back() {
    let s = panel(&made(&lounge(IDENTITY, "Bright")));
    let lit = then(&s, r#"{"op":"bakeRoomLight","args":[["@Lounge"],{"dim":true}]}"#);
    assert_eq!(light(&lit), InteriorLight::Dim);
    let back = then(&lit, CLEAR);
    assert_eq!(light(&back), InteriorLight::Bright);
    assert_eq!(bytes(&back).unwrap(), bytes(&s).unwrap());
    let of_faces = format!(r#"{{"op":"bakeRoomLight","args":[[{{"part":{}}}],{{"dim":true}}]}}"#, walls(&s).id);
    assert!(sent(&s, &[of_faces]).is_err());
    assert!(sent(&made(&lounge(IDENTITY, "Bright")), &[BAKE.to_owned()]).is_err(), "there is no light and nothing is turned");
}

#[test]
fn a_turned_room_gets_the_light_an_upright_one_has() {
    // 60 degrees about x, and its down with it.
    let (c, k) = (60f64.to_radians().cos(), 60f64.to_radians().sin());
    let s = made(&lounge(&format!("[1,0,0,0,0,{c},{},0,0,{k},{c},0,0,0,0,1]", -k), "Dim"));
    let dark = |s: &State| interior_problems(s.design(), s.companion()).unwrap().iter().any(|p| p.id == "room-turned-unlit");
    assert!(dark(&s));
    let lit = then(&s, BAKE);
    assert!(!dark(&lit) && dark(&then(&lit, CLEAR)));
    let (up, dim) = ([0.0, -k, c], interior_ambient(interior_light::DIM, false, &[0.0; 3]));
    for (n, glow) in glows(&lit) {
        let share = |u: &Vec3| (dot(&n, u) + 1.0) / 2.0;
        for i in 0..3 {
            // As the shader adds them up: never less than the ship's own light gives.
            let (got, want) = (dim[i] * share(&[0.0, 0.0, 1.0]) + glow[i], dim[i] * share(&up).max(share(&[0.0, 0.0, 1.0])));
            assert!((got - want).abs() < 1.0 / 255.0, "{n:?}: {got}, {want}");
        }
    }
    let off = r#"{"op":"bakeRoomLight","args":[["@Lounge"],{"turned":false}]}"#;
    assert!(sent(&s, &[off.replace("@Lounge", &key(&s, "Lounge"))]).is_err(), "with the fill off there is nothing to bake");
}

// ------------------------------------------------------------------ a Dim room

/// The lounge, Dim, with a station crew come to by a path, and a pane in its far wall with an inner and an outer side.
pub(super) fn dim_lounge() -> State {
    let station = r#"{"op":"addUse","args":["@Lounge",{"kind":"seat","type":"StationNavigator","place":{"at":[4,2,0],"facing":[1,0,0],"posture":"Stand"}}]}"#;
    let pane = r#"{"op":"addPartOfType","args":["Window",{"faces":{"shapes":[{"shape":"box","args":[[-3,8.1,3],[3,8.3,7]]}]}},null,{"group":"Lounge"}]}"#;
    made(&[lounge(IDENTITY, "Dim"), vec![station.to_owned(), path([-7.0, 0.0, 0.5], [0.0, 1.0, 0.5]), pane.to_owned()]].concat())
}

pub(super) fn fixes(s: &State) -> Vec<DimFix> {
    dim_fixes(s.design(), s.companion(), &Text::from(key(s, "Lounge").as_str())).unwrap()
}

pub(super) fn apply(s: &State, keys: &[&str]) -> State {
    then(s, &format!(r#"{{"op":"applyDimFixes","args":["@Lounge",{keys:?}]}}"#))
}

pub(super) fn of_type(s: &State, ty: u8) -> Vec<Arc<Part>> {
    s.design().parts.iter().filter(|p| p.ty == ty).cloned().collect()
}

/// The group of the walked part a place is in.
pub(super) fn walked_at(s: &State, at: &Vec3) -> String {
    void_containing(s.design(), at, flight_state(), Some(&[VoidKind::Room]), None).unwrap().map_or_else(String::new, |p| group_text(&p))
}

#[test]
fn a_dim_room_is_offered_its_window_and_its_seat() {
    let s = dim_lounge();
    let all = fixes(&s);
    assert_eq!(all.iter().map(|f| f.kind).collect::<Vec<_>>(), [FixKind::Window, FixKind::Seat]);
    assert!(all.iter().all(|f| !f.made && f.cost.parts == 2.0 && f.cost.bytes > 0.0 && !f.outline.is_empty()), "{:?}", all.iter().map(|f| f.cost).collect::<Vec<_>>());
    assert!(fixes(&made(&lounge(IDENTITY, "Dim"))).is_empty(), "no window and no seat");
    assert!(fixes(&then(&s, r#"{"op":"setRoom","args":["@Lounge",{"light":[{"group":"Lounge","light":"Bright","sunlit":false,"pieces":null}]}]}"#)).is_empty(), "a Bright room needs none");
}

#[test]
fn the_glass_glows_inside_and_the_seat_is_a_room_of_its_own() {
    let s = dim_lounge();
    let keys: Vec<String> = fixes(&s).into_iter().map(|f| f.key).collect();
    let keys: Vec<&str> = keys.iter().map(String::as_str).collect();
    let now = apply(&s, &keys);
    is_sound("fixed", &now);
    // One side of the pane's six is turned into the room.
    let panes = of_type(&now, WINDOW);
    assert_eq!(panes.iter().map(|p| (group_text(p), list_mesh(p).unwrap().faces())).collect::<Vec<_>>(), [("Lounge".to_owned(), 5), ("Lounge window".to_owned(), 1)]);
    // Its group has a walked space and no Room part, which is Bright to the game.
    assert_eq!(of_type(&now, ROOM_VOID).iter().filter(|p| group_text(p) == "Lounge window").count(), 1);
    assert!(!of_type(&now, ROOM).iter().any(|p| group_text(p) == "Lounge window"));
    // The place, its last joint and its station are in one group; the rest of the floor isn't.
    assert_eq!([[4.0, 2.0, 3.0], [0.0, 1.0, 3.0], [-7.0, 0.0, 3.0]].map(|p| walked_at(&now, &p)), ["Lounge seat", "Lounge seat", "Lounge"]);
    assert_eq!(group_text(&of_type(&now, STATION_NAVIGATOR)[0]), "Lounge seat");
    assert!(!interior_problems(now.design(), now.companion()).unwrap().iter().any(|p| p.id == "seat-arrival"));
    assert!(fixes(&now).iter().all(|f| f.made));

    // Each taken away again, the last first.
    let mut back = now.clone();
    for f in fixes(&now).iter().rev() {
        back = then(&back, &format!(r#"{{"op":"removeDimFix","args":["@Lounge","{}"]}}"#, f.key));
    }
    assert_eq!(bytes(&back).unwrap(), bytes(&s).unwrap());
}

#[test]
fn fixes_follow_their_room_and_their_seat() {
    let s = dim_lounge();
    let keys: Vec<String> = fixes(&s).into_iter().map(|f| f.key).collect();
    let s = apply(&s, &keys.iter().map(String::as_str).collect::<Vec<_>>());
    let up = then(&s, r#"{"op":"moveRooms","args":[["@Lounge"],[1,0,0,0,0,1,0,0,0,0,1,6,0,0,0,1]]}"#);
    is_sound("moved", &up);
    assert_eq!([[4.0, 2.0, 9.0], [0.0, 1.0, 9.0], [-7.0, 0.0, 9.0]].map(|p| walked_at(&up, &p)), ["Lounge seat", "Lounge seat", "Lounge"]);
    let id: PartId = of_type(&s, STATION_NAVIGATOR)[0].id;
    let aside = then(&s, &format!(r#"{{"op":"transformParts","args":[[{id}],[1,0,0,0,0,1,0,-5,0,0,1,0,0,0,0,1]]}}"#));
    assert_eq!([[4.0, -3.0, 3.0], [4.0, 4.5, 3.0]].map(|p| walked_at(&aside, &p)), ["Lounge seat", "Lounge"]);
    // So does where they stand at it.
    let step = then(&s, &format!(r#"{{"op":"setOperatorPlace","args":[{id},{{"at":[4,-3,0]}}]}}"#));
    assert_eq!([[4.0, -3.0, 3.0], [4.0, 4.5, 3.0]].map(|p| walked_at(&step, &p)), ["Lounge seat", "Lounge"]);
    // A copy of the seat is in the room, not in the first one's area.
    let more = then(&s, &format!(r#"{{"op":"duplicatePart","args":[{id},[1,0,0,-8,0,1,0,0,0,0,1,0,0,0,0,1]]}}"#));
    assert_eq!(of_type(&more, STATION_NAVIGATOR).iter().map(|p| group_text(p)).collect::<Vec<_>>(), ["Lounge seat", "Lounge"]);
    // The pane's inner side goes where the pane goes.
    let pane = of_type(&s, WINDOW)[0].id;
    let along = then(&s, &format!(r#"{{"op":"transformParts","args":[[{pane}],[1,0,0,1,0,1,0,0,0,0,1,0,0,0,0,1]]}}"#));
    let right = |s: &State| of_type(s, WINDOW).iter().map(|p| list_mesh(p).unwrap().shape.pos.view().iter().map(|p| p[0]).fold(f64::MIN, f64::max)).collect::<Vec<_>>();
    assert_eq!(right(&along), right(&s).iter().map(|x| x + 1.0).collect::<Vec<_>>());
    // A seat that is gone takes its area along when the room is made again.
    let gone = then(&then(&s, &format!(r#"{{"op":"deletePart","args":[{id}]}}"#)), r#"{"op":"refitWalked","args":["@Lounge"]}"#);
    let left: Vec<LightFixKind> = named(&gone, "Lounge").light.iter().filter_map(|l| l.fix.as_ref()).map(|f| f.kind).collect();
    assert_eq!(left, [LightFixKind::Window]);
    assert!(named(&gone, "Lounge").parts.iter().all(|p| p.job != OwnedJob::Walked || p.part.is_some()));
}

#[test]
fn the_answer_names_what_a_dim_room_does() {
    let s = dim_lounge();
    let notes = told(&panel(&s), BAKE);
    assert!(notes.iter().any(|n| n.contains("window")) && notes.iter().any(|n| n.contains("seat")), "{notes:?}");
}

#[test]
fn a_window_with_a_light_of_its_own_goes_whole_and_is_whole_again_without_its_room() {
    let s = dim_lounge();
    let key = fixes(&s).into_iter().find(|f| f.kind == FixKind::Window).unwrap().key;
    let now = apply(&s, &[&key]);
    let panes = of_type(&now, WINDOW);
    assert_eq!(panes.len(), 2);
    for p in &panes {
        let gone = then(&now, &format!(r#"{{"op":"deletePart","args":[{}]}}"#, p.id));
        assert!(of_type(&gone, WINDOW).is_empty() && !of_type(&gone, ROOM_VOID).iter().any(|p| group_text(p) == "Lounge window"));
        assert!(named(&gone, "Lounge").light.iter().all(|l| l.fix.is_none()));
    }
    let bare = then(&now, r#"{"op":"removeRoom","args":["@Lounge"]}"#);
    assert_eq!(of_type(&bare, WINDOW).iter().map(|p| (group_text(p), list_mesh(p).unwrap().faces())).collect::<Vec<_>>(), [("Lounge".to_owned(), 6)]);
}
