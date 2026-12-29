// SPDX-License-Identifier: MIT
//! Tests for `setPartRoom`: reassigning eligible parts across rooms or clearing to exterior,
//! syncing `belongs`, cleanly detaching managed linings, and refusing ineligible structural/marker parts.

use super::kit::{also, at, room, rooms, says, ship};
use crate::build::rooms::group_text;
use crate::companion::{OwnedJob, Space};
use crate::format::part_types::{HULL, MESH, ROOM, ROOM_VOID, WINDOW};
use crate::format::parts::PartId;
use crate::model::edit::State;

fn room_key(s: &State, name: &str) -> String {
    rooms(s).rooms.iter().find(|(_, r)| r.name == name).unwrap().0.to_string()
}

fn two_rooms_with_lining() -> (State, PartId, String, String) {
    let s = ship([-30.0, -20.0, -15.0], [30.0, 20.0, 15.0], &[]);
    let hull = s.design().parts.iter().find(|p| p.ty == HULL).unwrap().id;
    let s = also(&s, &format!(r#"{{"op":"makeRoom","args":[{{"inside":{hull}}},{{"name":"Room 1"}}]}}"#));
    let s = also(&s, r#"{"op":"setRoom","args":["$Room 1",{"innerWalls":true}]}"#);
    let s = also(&s, &format!(r#"{{"op":"makeRoom","args":[{{"starter":"box","size":[12,12,10],"frame":{:?}}},{{"name":"Room 2"}}]}}"#, at([60.0, 0.0, 0.0])));
    let lining_id = match &room(&s, "Room 1").seen {
        Space::Parts(ids) => ids[0],
        _ => panic!("expected inner walls on Room 1"),
    };
    let k1 = room_key(&s, "Room 1");
    let k2 = room_key(&s, "Room 2");
    (s, lining_id, k1, k2)
}

#[test]
fn moves_inner_wall_mesh_to_room_2_and_survives_room_1_delete() {
    let (s, lining_id, k1, k2) = two_rooms_with_lining();
    let r2_group = room(&s, "Room 2").light[0].group.to_string();
    let s = also(&s, &format!(r#"{{"op":"setPartRoom","args":[[{lining_id}],"{k2}"]}}"#));

    let moved = s.design().parts.held(lining_id).expect("lining mesh still present");
    assert_eq!(moved.ty, MESH);
    assert_eq!(group_text(moved), r2_group, "header.group should match Room 2");

    let r1 = room(&s, "Room 1");
    let r2 = room(&s, "Room 2");
    assert!(matches!(r1.seen, Space::Hull { .. }), "Room 1 should revert to Space::Hull");
    assert!(!r1.parts.iter().any(|p| p.part == Some(lining_id)), "Room 1 must drop moved lining entry");
    assert!(r1.belongs.remove.contains(&lining_id), "Room 1 belongs.remove must include moved mesh");
    assert!(r2.belongs.add.contains(&lining_id), "Room 2 belongs.add must include moved mesh");

    // Deleting Room 1 with parts: true must NOT touch the moved mesh in Room 2.
    let s = also(&s, &format!(r#"{{"op":"removeRoom","args":["{k1}",{{"parts":true}}]}}"#));
    let still = s.design().parts.held(lining_id).expect("moved mesh must survive Room 1 deletion");
    assert_eq!(group_text(still), r2_group);
}

#[test]
fn clears_part_to_exterior_when_room_is_none() {
    let (s, lining_id, k1, _) = two_rooms_with_lining();
    let s = also(&s, &format!(r#"{{"op":"setPartRoom","args":[[{lining_id}],null]}}"#));
    let p = s.design().parts.held(lining_id).unwrap();
    assert_eq!(group_text(p), "", "clearing room must clear header.group");
    let r_all = rooms(&s);
    let r1 = r_all.rooms.get(&k1.into()).unwrap();
    assert!(r1.belongs.remove.contains(&lining_id));
}

#[test]
fn refuses_hull_room_void_and_light_marker() {
    let (s, _, _, k2) = two_rooms_with_lining();
    let hull_id = s.design().parts.iter().find(|p| p.ty == HULL).unwrap().id;
    let void_id = room(&s, "Room 1").parts.iter().find(|p| p.job == OwnedJob::Walked).and_then(|p| p.part).unwrap();
    let light_id = s.design().parts.iter().find(|p| p.ty == ROOM && room(&s, "Room 1").parts.iter().any(|o| o.part == Some(p.id))).unwrap().id;
    assert_eq!(s.design().parts.held(void_id).unwrap().ty, ROOM_VOID);

    for bad in [hull_id, void_id, light_id] {
        let err = says(&s, &format!(r#"{{"op":"setPartRoom","args":[[{bad}],"{k2}"]}}"#)).err().expect("expected refusal");
        assert!(err.ends_with("Nothing was changed."), "bad={bad}: {err}");
    }
}

#[test]
fn accepts_found_room_and_platform_host_group() {
    let (s, lining_id, _, _) = two_rooms_with_lining();
    let s = also(&s, &format!(r#"{{"op":"makeRoom","args":[{{"starter":"box","size":[6,6,5],"frame":{:?}}},{{"name":"Stage","platform":{{"in":"$Room 1"}}}}]}}"#, at([0.0, 0.0, -5.0])));
    let stage_key = room_key(&s, "Stage");
    let stage_group = room(&s, "Stage").light.first().map(|l| l.group.to_string()).unwrap_or_else(|| room(&s, "Room 1").light[0].group.to_string());
    let s = also(&s, &format!(r#"{{"op":"setPartRoom","args":[[{lining_id}],"{stage_key}"]}}"#));
    assert_eq!(group_text(s.design().parts.held(lining_id).unwrap()), stage_group);

    // Also test a found (untracked) room by adding an independent RoomVoid.
    let s = also(&s, r#"{"op":"addPartOfType","args":["RoomVoid",{"faces":{"shapes":[{"shape":"box","args":[[-5,-5,-4],[5,5,4]]}]}},{},{"group":"LegacyBay"}]}"#);
    let legacy_void = s.design().parts.iter().find(|p| p.ty == ROOM_VOID && group_text(p) == "LegacyBay").unwrap().id;
    let s = also(&s, &format!(r#"{{"op":"setPartRoom","args":[[{lining_id}],{legacy_void}]}}"#));
    assert_eq!(group_text(s.design().parts.held(lining_id).unwrap()), "LegacyBay");
}

#[test]
fn moving_window_updates_room_group() {
    let (s, _, _, k2) = two_rooms_with_lining();
    let s = also(&s, r#"{"op":"addPartOfType","args":["Window",{"faces":{"shapes":[{"shape":"box","args":[[0,0,0],[2,2,0.5]]}]}},{},{"group":"Old"}]}"#);
    let win_id = s.design().parts.iter().find(|p| p.ty == WINDOW).unwrap().id;
    let r2_group = room(&s, "Room 2").light[0].group.to_string();
    let s = also(&s, &format!(r#"{{"op":"setPartRoom","args":[[{win_id}],"{k2}"]}}"#));
    assert_eq!(group_text(s.design().parts.held(win_id).unwrap()), r2_group);
}

#[test]
fn moving_non_lining_key_owned_mesh_drops_old_room_ownership_link() {
    let (s, _, k1, k2) = two_rooms_with_lining();
    let s = also(&s, r#"{"op":"addPartOfType","args":["Mesh",{"faces":{"shapes":[{"shape":"box","args":[[0,0,0],[2,2,2]]}]}}]}"#);
    let mesh_id = s.design().parts.iter().filter(|p| p.ty == MESH).map(|p| p.id).max().unwrap();
    let mut comp: crate::companion::Companion = (**s.companion()).clone();
    let mut entry = (**comp.rooms.as_ref().unwrap()).clone();
    let k1_text: crate::companion::Text = k1.clone().into();
    let mut r1: crate::companion::RoomRecord = (**entry.rooms.get(&k1_text).unwrap()).clone();
    r1.parts.push(crate::companion::OwnedPart {
        part: Some(mesh_id),
        job: OwnedJob::Lining,
        key: "windows".into(),
        users: false,
        written: None,
        settings: "".into(),
        surfaces: None,
    });
    entry.rooms.insert(k1_text.clone(), std::sync::Arc::new(r1));
    comp.rooms = Some(std::sync::Arc::new(entry));
    let doc = crate::model::document::DesignDocument::new(s.design().clone(), Some(std::sync::Arc::new(comp))).unwrap();
    let s_with_link = doc.state().clone();

    let s_moved = also(&s_with_link, &format!(r#"{{"op":"setPartRoom","args":[[{mesh_id}],"{k2}"]}}"#));
    let r1_after = room(&s_moved, "Room 1");
    assert!(!r1_after.parts.iter().any(|p| p.part == Some(mesh_id)), "old room must drop non-lining ownership link for moved part");
}

#[test]
fn remove_room_clears_stale_group_on_kept_parts_and_preserves_mod_tags() {
    let s = ship([-30.0, -20.0, -15.0], [30.0, 20.0, 15.0], &[]);
    let hull = s.design().parts.iter().find(|p| p.ty == HULL).unwrap().id;
    let s = also(&s, &format!(r#"{{"op":"makeRoom","args":[{{"inside":{hull}}},{{"name":"Room 1"}}]}}"#));
    let s = also(&s, r#"{"op":"setRoom","args":["$Room 1",{"innerWalls":true}]}"#);
    let lining_id = match &room(&s, "Room 1").seen {
        Space::Parts(ids) => ids[0],
        _ => panic!("expected inner walls on Room 1"),
    };
    let s = also(&s, r#"{"op":"addPartOfType","args":["Window",{"faces":{"shapes":[{"shape":"box","args":[[0,0,0],[2,2,0.5]]}]}},{},{"group":"Room 1"}]}"#);
    let win_id = s.design().parts.iter().find(|p| p.ty == WINDOW).unwrap().id;
    let s = also(&s, r#"{"op":"addPartOfType","args":["Mesh",{"faces":{"shapes":[{"shape":"box","args":[[2,2,0],[4,4,2]]}]}},{},{"group":"Room 1 #osd1-status"}]}"#);
    let tagged_id = s.design().parts.iter().filter(|p| p.ty == MESH && group_text(p).contains("#osd1-status")).map(|p| p.id).next().unwrap();

    let k1 = room_key(&s, "Room 1");
    let s = also(&s, &format!(r#"{{"op":"removeRoom","args":["{k1}",{{"parts":false}}]}}"#));
    assert_eq!(group_text(s.design().parts.held(lining_id).expect("kept lining")), "", "kept inner wall must have stale group cleared");
    assert_eq!(group_text(s.design().parts.held(win_id).expect("kept window")), "", "kept window must have stale group cleared");
    assert_eq!(group_text(s.design().parts.held(tagged_id).expect("tagged mesh")), "Room 1 #osd1-status", "mod-tagged group must be preserved");

    // A newly created "Room 1" should now reuse game group "Room 1" rather than drifting to "Room 2".
    let s = also(&s, &format!(r#"{{"op":"makeRoom","args":[{{"inside":{hull}}},{{"name":"Room 1"}}]}}"#));
    assert_eq!(room(&s, "Room 1").light[0].group.to_string(), "Room 1");
}

#[test]
fn sync_room_groups_reclaims_room_name_and_aligns_children() {
    use crate::format::parts::PartHeader;
    use crate::model::commands::replace_parts;
    use std::sync::Arc;

    let s = ship([-30.0, -20.0, -15.0], [30.0, 20.0, 15.0], &[]);
    let hull = s.design().parts.iter().find(|p| p.ty == HULL).unwrap().id;
    let s = also(&s, &format!(r#"{{"op":"makeRoom","args":[{{"inside":{hull}}},{{"name":"Room 1"}}]}}"#));
    let k1 = room_key(&s, "Room 1");
    let s = also(&s, r#"{"op":"addPartOfType","args":["Mesh",{"faces":{"shapes":[{"shape":"box","args":[[-1,-1,-1],[1,1,1]]}]}},{},{"group":"Room 1"}]}"#);
    let inside_mesh = s.design().parts.iter().filter(|p| p.ty == MESH && group_text(p) == "Room 1").map(|p| p.id).next().unwrap();
    let s = also(&s, r#"{"op":"addPartOfType","args":["Window",{"faces":{"shapes":[{"shape":"box","args":[[2,-1,-1],[3,1,1]]}]}},{},{"group":"Room 2"}]}"#);
    let inside_win = s.design().parts.iter().find(|p| p.ty == WINDOW).unwrap().id;
    let s = also(&s, r##"{"op":"addPartOfType","args":["Mesh",{"faces":{"shapes":[{"shape":"box","args":[[-3,-1,-1],[-2,1,1]]}]}},{},{"group":"#osd1-status"}]}"##);
    let tagged_mesh = s.design().parts.iter().filter(|p| p.ty == MESH && group_text(p) == "#osd1-status").map(|p| p.id).next().unwrap();

    // Simulate a drifted room whose RoomVoid/Light/record carry "Room 3" while display name is "Room 1".
    let r1 = room(&s, "Room 1");
    let void_id = r1.parts.iter().find(|p| p.job == OwnedJob::Walked).and_then(|p| p.part).unwrap();
    let light_id = s.design().parts.iter().find(|p| p.ty == ROOM && r1.parts.iter().any(|o| o.part == Some(p.id))).unwrap().id;
    let g3: Arc<[u16]> = "Room 3".encode_utf16().collect::<Vec<u16>>().into();
    let d_drifted = replace_parts(s.design(), &[
        Arc::new(s.design().parts.held(void_id).unwrap().with_header(PartHeader { group: Some(g3.clone()), ..s.design().parts.held(void_id).unwrap().header.clone() })),
        Arc::new(s.design().parts.held(light_id).unwrap().with_header(PartHeader { group: Some(g3), ..s.design().parts.held(light_id).unwrap().header.clone() })),
    ]);
    let mut comp = (**s.companion()).clone();
    let mut entry = (**comp.rooms.as_ref().unwrap()).clone();
    let mut rec = (**entry.rooms.get(&k1.clone().into()).unwrap()).clone();
    rec.light[0].group = "Room 3".into();
    entry.rooms.insert(k1.clone().into(), Arc::new(rec));
    comp.rooms = Some(Arc::new(entry));
    let s_drifted = crate::model::document::DesignDocument::new(d_drifted, Some(Arc::new(comp))).unwrap().state().clone();

    // 1. Free name case: reclaims "Room 1" and aligns children, leaving mod tag untouched.
    let s_fixed = also(&s_drifted, &format!(r#"{{"op":"syncRoomGroups","args":["{k1}"]}}"#));
    assert_eq!(room(&s_fixed, "Room 1").light[0].group.to_string(), "Room 1");
    assert_eq!(group_text(s_fixed.design().parts.held(void_id).unwrap()), "Room 1");
    assert_eq!(group_text(s_fixed.design().parts.held(light_id).unwrap()), "Room 1");
    assert_eq!(group_text(s_fixed.design().parts.held(inside_mesh).unwrap()), "Room 1");
    assert_eq!(group_text(s_fixed.design().parts.held(inside_win).unwrap()), "Room 1");
    assert_eq!(group_text(s_fixed.design().parts.held(tagged_mesh).unwrap()), "#osd1-status");

    // 2. Blocked name case: an outside part holds "Room 1", so syncRoomGroups keeps "Room 3" and aligns children to "Room 3".
    let s_blocked = also(&s_drifted, r#"{"op":"addPartOfType","args":["Mesh",{"faces":{"shapes":[{"shape":"box","args":[[80,0,0],[82,2,2]]}]}},{},{"group":"Room 1"}]}"#);
    let s_aligned = also(&s_blocked, &format!(r#"{{"op":"syncRoomGroups","args":["{k1}"]}}"#));
    assert_eq!(room(&s_aligned, "Room 1").light[0].group.to_string(), "Room 3");
    assert_eq!(group_text(s_aligned.design().parts.held(void_id).unwrap()), "Room 3");
    assert_eq!(group_text(s_aligned.design().parts.held(light_id).unwrap()), "Room 3");
    assert_eq!(group_text(s_aligned.design().parts.held(inside_mesh).unwrap()), "Room 3");
    assert_eq!(group_text(s_aligned.design().parts.held(inside_win).unwrap()), "Room 3");
    assert_eq!(group_text(s_aligned.design().parts.held(tagged_mesh).unwrap()), "#osd1-status");
}
