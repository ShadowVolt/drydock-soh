// SPDX-License-Identifier: MIT
//! Tests for authoritative custom walkable-space shells on Hull Interiors (`Space::Filled`):
//! once a room's `OwnedJob::Walked` `RoomVoid` mesh is edited by hand, downstream doors, hallways,
//! `shells_now`, and `whole_space` follow the edited void while `Inner Walls` remain independently `Auto`
//! and `refitWalked` restores hull-fitted walkable space.

use super::kit::{also, at, room, rooms, ship};
use crate::build::room_owned::{owned_states, OwnedState};
use crate::companion::{OwnedJob, Space};
use crate::format::part_types::HULL;
use crate::interior::extent::{part_bounds, walked_space};
use crate::interior::inside::shells_now;
use crate::interior::work::Work;
use crate::model::edit::State;

fn room_key(s: &State, name: &str) -> String {
    rooms(s).rooms.iter().find(|(_, r)| r.name == name).unwrap().0.to_string()
}

fn hull_interior_with_lining() -> (State, crate::format::parts::PartId, crate::format::parts::PartId, crate::format::parts::PartId, String) {
    let s = ship([-30.0, -20.0, -15.0], [30.0, 20.0, 15.0], &[]);
    let hull = s.design().parts.iter().find(|p| p.ty == HULL).unwrap().id;
    let s = also(&s, &format!(r#"{{"op":"makeRoom","args":[{{"inside":{hull}}},{{"name":"Cabin"}}]}}"#));
    let s = also(&s, r#"{"op":"setRoom","args":["$Cabin",{"innerWalls":true}]}"#);
    let r = room(&s, "Cabin");
    let void_id = r.parts.iter().find(|p| p.job == OwnedJob::Walked).and_then(|p| p.part).unwrap();
    let lining_id = match &r.seen {
        Space::Parts(ids) => ids[0],
        _ => panic!("expected inner walls"),
    };
    let key = room_key(&s, "Cabin");
    (s, hull, void_id, lining_id, key)
}

#[test]
fn edited_filled_room_void_becomes_authoritative_for_doors_and_shells() {
    let (s, _, void_id, _, key) = hull_interior_with_lining();
    let before_box = part_bounds(s.design().parts.held(void_id).unwrap()).unwrap();
    // Move the +X face vertices inward by 2.5 ft.
    let pts: Vec<[f64; 3]> = s
        .design()
        .parts
        .held(void_id)
        .unwrap()
        .meshes()
        .next()
        .unwrap()
        .shape
        .pos
        .view()
        .iter()
        .copied()
        .filter(|p| (p[0] - before_box.max[0]).abs() < 0.05)
        .collect();
    assert!(!pts.is_empty(), "expected +X vertices on RoomVoid");
    let s = also(&s, &format!(r#"{{"op":"moveElements","args":[{void_id},{{"points":{pts:?}}},{:?}]}}"#, at([-2.5, 0.0, 0.0])));

    let states = owned_states(s.design(), s.companion(), &key).unwrap();
    assert!(states.iter().any(|x| x.job == OwnedJob::Walked && x.state == OwnedState::Edited), "walked must be Edited");
    assert!(matches!(walked_space(&room(&s, "Cabin")), Some(Space::Filled { .. })), "Space::Filled must remain intact on record");

    let w = Work::reading(&s).unwrap();
    let shells = shells_now(&w, &key.clone().into()).unwrap();
    let max_x = shells
        .iter()
        .flat_map(|m| m.shape.pos.view().iter().map(|p| p[0]))
        .fold(f64::NEG_INFINITY, f64::max);
    let expected_max_x = before_box.max[0] - 2.5;
    assert!((max_x - expected_max_x).abs() < 0.1, "shells_now max_x={max_x}, expected={expected_max_x}");
}

#[test]
fn hull_edit_keeps_custom_void_and_relines_auto_inner_walls() {
    let (s, hull, void_id, lining_id, key) = hull_interior_with_lining();
    let before_box = part_bounds(s.design().parts.held(void_id).unwrap()).unwrap();
    let pts: Vec<[f64; 3]> = s
        .design()
        .parts
        .held(void_id)
        .unwrap()
        .meshes()
        .next()
        .unwrap()
        .shape
        .pos
        .view()
        .iter()
        .copied()
        .filter(|p| (p[0] - before_box.max[0]).abs() < 0.05)
        .collect();
    let s = also(&s, &format!(r#"{{"op":"moveElements","args":[{void_id},{{"points":{pts:?}}},{:?}]}}"#, at([-2.5, 0.0, 0.0])));
    let edited_void_box = part_bounds(s.design().parts.held(void_id).unwrap()).unwrap();

    // Reshape the hull wider on -X / +Z using a Document step so follow_parts_filled runs.
    let mut doc = crate::model::document::DesignDocument::new(s.design().clone(), Some(s.companion().clone())).unwrap();
    let reshape = super::kit::edit_on(doc.state(), &format!(r#"{{"op":"replaceGeometry","args":[{hull},{{"shapes":[{{"shape":"box","args":[[-40,-20,-15],[30,20,20]]}}]}}]}}"#));
    let moved = doc.apply(&crate::model::edit::Command::one(reshape), crate::model::change::Who(0), &mut crate::model::edit::Cx::default()).unwrap();
    let notes = &moved.event.notes;

    let after_void_box = part_bounds(doc.state().design().parts.held(void_id).unwrap()).unwrap();
    assert!((after_void_box.max[0] - edited_void_box.max[0]).abs() < 0.01 && (after_void_box.min[0] - edited_void_box.min[0]).abs() < 0.01, "custom void must stay untouched");
    assert!(notes.iter().any(|n| n.to_lowercase().contains("custom") || n.to_lowercase().contains("hand")), "{notes:?}");

    let after_lining_box = part_bounds(doc.state().design().parts.held(lining_id).unwrap()).unwrap();
    assert!((after_lining_box.min[0] - (-40.0)).abs() < 0.5 && (after_lining_box.max[2] - 20.0).abs() < 0.5, "auto inner walls must reline to new hull: {after_lining_box:?}");
    let _ = key;
}

#[test]
fn refit_walked_discards_custom_void_and_restores_auto() {
    let (s, _, void_id, _, key) = hull_interior_with_lining();
    let before_box = part_bounds(s.design().parts.held(void_id).unwrap()).unwrap();
    let pts: Vec<[f64; 3]> = s
        .design()
        .parts
        .held(void_id)
        .unwrap()
        .meshes()
        .next()
        .unwrap()
        .shape
        .pos
        .view()
        .iter()
        .copied()
        .filter(|p| (p[0] - before_box.max[0]).abs() < 0.05)
        .collect();
    let s = also(&s, &format!(r#"{{"op":"moveElements","args":[{void_id},{{"points":{pts:?}}},{:?}]}}"#, at([-2.5, 0.0, 0.0])));
    let s = also(&s, &format!(r#"{{"op":"refitWalked","args":["{key}"]}}"#));

    let states = owned_states(s.design(), s.companion(), &key).unwrap();
    assert!(states.iter().filter(|x| x.job == OwnedJob::Walked).all(|x| x.state == OwnedState::Follows), "refitWalked must restore Follows");
    let w = Work::reading(&s).unwrap();
    let shells = shells_now(&w, &key.clone().into()).unwrap();
    let max_x = shells
        .iter()
        .flat_map(|m| m.shape.pos.view().iter().map(|p| p[0]))
        .fold(f64::NEG_INFINITY, f64::max);
    assert!((max_x - before_box.max[0]).abs() < 0.1, "max_x={max_x}, expected={}", before_box.max[0]);
}

#[test]
fn hull_edit_with_custom_void_and_custom_lining_has_no_contradictory_note_and_walked_reach_covers_gap() {
    let (s, hull, void_id, lining_id, key) = hull_interior_with_lining();
    let before_box = part_bounds(s.design().parts.held(void_id).unwrap()).unwrap();
    let pts: Vec<[f64; 3]> = s
        .design()
        .parts
        .held(void_id)
        .unwrap()
        .meshes()
        .next()
        .unwrap()
        .shape
        .pos
        .view()
        .iter()
        .copied()
        .filter(|p| (p[0] - before_box.max[0]).abs() < 0.05)
        .collect();
    let s = also(&s, &format!(r#"{{"op":"moveElements","args":[{void_id},{{"points":{pts:?}}},{:?}]}}"#, at([-12.0, 0.0, 0.0])));
    let s = also(&s, &format!(r#"{{"op":"detachRoomPart","args":["{key}",{lining_id}]}}"#));

    // Check walked_reach covers the pulled-in gap between hull and custom RoomVoid.
    let w = Work::reading(&s).unwrap();
    let reach = crate::interior::passage::walked_reach(&w, &room(&s, "Cabin")).unwrap();
    assert!(reach >= 12.0, "walked_reach={reach} should cover the ~12 ft custom void inset");

    // Edit hull and verify notes do NOT contradict themselves with "while inner walls update".
    let mut doc = crate::model::document::DesignDocument::new(s.design().clone(), Some(s.companion().clone())).unwrap();
    let reshape = super::kit::edit_on(doc.state(), &format!(r#"{{"op":"replaceGeometry","args":[{hull},{{"shapes":[{{"shape":"box","args":[[-40,-20,-15],[30,20,20]]}}]}}]}}"#));
    let moved = doc.apply(&crate::model::edit::Command::one(reshape), crate::model::change::Who(0), &mut crate::model::edit::Cx::default()).unwrap();
    let notes = &moved.event.notes;
    assert!(!notes.iter().any(|n| n.contains("while inner walls update")), "contradictory note: {notes:?}");
    assert!(notes.iter().any(|n| n.contains("were left as you changed them")), "expected custom lining note: {notes:?}");
}
