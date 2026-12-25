// SPDX-License-Identifier: MIT
//! What the user did to a room's walls, through the edits that give the room other parts: paint goes to the surface that stands there now, a
//! wall changed by hand stays theirs, and what goes is said. And a part that goes takes its ties along.

use super::room_edits::{key, made, named, part, then, told};
use super::rooms::{at, hull, rect, room};
use super::saved::read_again;
use crate::build::fresh_look::TILE_FT;
use crate::build::room_owned::{owned_states, OwnedState};
use crate::build::rooms::group_text;
use crate::companion::{Companion, OwnedJob};
use crate::format::geometry::{decode_face_attr, encode_face_attr, FaceAttr};
use crate::format::parts::PartId;
use crate::geometry::rasterise::tri_normal;
use crate::interior::edges::room_edges;
use crate::interior::extent::part_bounds;
use crate::interior::make::{remake, Remake};
use crate::interior::read::room_list;
use crate::interior::work::Work;
use crate::mesh::{Mesh, MeshBuilder};
use crate::model::commands::{replace_geometry, ReplaceGeometryOpts};
use crate::model::edit::State;
use crate::vec3::Vec3;
use std::sync::Arc;

fn mesh_of(s: &State, id: PartId) -> Arc<Mesh> {
    s.design().parts.held(id).unwrap().meshes().next().unwrap().clone()
}

fn walls(s: &State, room: &str) -> PartId {
    part(&named(s, room), OwnedJob::Surfaces)
}

fn normal(m: &Mesh, f: u32) -> Vec3 {
    tri_normal(&m.shape.pos.view().tris_of(m.tris(f)).next().unwrap().map(|p| *p))
}

fn attr_of(opacity: f64, like: &[u8]) -> Vec<u8> {
    encode_face_attr(&FaceAttr { opacity: Some(opacity as f32), ..decode_face_attr(like).unwrap() })
}

/// A room's wall facing along `way`, painted, and moved by `off` when that is a push by hand.
fn worked(s: &State, room: &str, way: Vec3, opacity: Option<f64>, off: Vec3) -> State {
    let id = walls(s, room);
    let m = mesh_of(s, id);
    let mut b = MeshBuilder::new(0, 0);
    let mut any = false;
    for f in 0..m.faces() {
        if crate::vec3::dot(&normal(&m, f), &way) < 0.9 {
            b.copy_face(&m, f);
            continue;
        }
        any = true;
        for c in m.corners(f) {
            let p = m.shape.pos.view().at(c);
            b.corner(crate::vec3::add(p, &off), *m.nrm.view().at(c), m.uv.at(c), m.trailer(c));
        }
        b.face(m.kind(f), &opacity.map_or_else(|| m.attr(f).to_vec(), |o| attr_of(o, m.attr(f))), &[], None);
    }
    assert!(any, "{room} has no wall facing {way:?}");
    State::new(replace_geometry(s.design(), id, &b.finish(None), &ReplaceGeometryOpts::default()).unwrap().0, s.companion().clone())
}

/// The box round a room's faces in one paint, and their area.
fn painted(s: &State, room: &str, opacity: f64) -> Option<(Vec3, Vec3, f64)> {
    let ids: Vec<PartId> = named(s, room).parts.iter().filter(|p| p.job == OwnedJob::Surfaces).filter_map(|p| p.part).collect();
    let mut at: Vec<Vec3> = vec![];
    for m in ids.iter().map(|id| mesh_of(s, *id)) {
        // By the paint alone: floor, walls and ceiling are on slots of their own.
        let paint = |f: u32| decode_face_attr(m.attr(f)).unwrap().opacity == Some(opacity as f32);
        at.extend((0..m.faces()).filter(|f| paint(*f)).flat_map(|f| m.shape.pos.view().iter_of(m.corners(f)).copied().collect::<Vec<_>>()));
    }
    let b = crate::vec3::box_of(&at)?;
    let area = at.chunks(3).map(|t| crate::vec3::length(&crate::vec3::cross(&crate::vec3::sub(&t[1], &t[0]), &crate::vec3::sub(&t[2], &t[0]))) / 2.0).sum();
    Some((b.min, b.max, area))
}

fn states(s: &State, room: &str, job: OwnedJob) -> Vec<(String, OwnedState)> {
    owned_states(s.design(), s.companion(), &key(s, room)).unwrap().into_iter().filter(|x| x.job == job).map(|x| (x.key, x.state)).collect()
}

fn edited(s: &State, room: &str) -> Vec<String> {
    states(s, room, OwnedJob::Surfaces).into_iter().filter(|x| x.1 == OwnedState::Edited).map(|x| x.0).collect()
}

/// Sound, but for the walls the user changed.
#[track_caller]
fn sound_but_edited(what: &str, s: &State) {
    let faults: Vec<String> = super::sound(s).unwrap().into_iter().filter(|f| !f.ends_with("reads as edited")).collect();
    assert!(faults.is_empty(), "{what}:\n{}", faults.join("\n"));
    read_again(what, s);
}

/// Cabin from x 0 to 16 and Store from 16 to 30, both 12 deep and 10 high, side by side.
fn side_by_side() -> State {
    let one = |name: &str, x: f64, to: f64| room(name, &at(0.0, 0.0, 0.0), &[rect("p1", [x, 0.0, to, 12.0], 0.0, 10.0)]);
    made(&[hull("[-20,-20,-6]", "[60,40,30]"), one("Cabin", 0.0, 16.0), one("Store", 16.0, 30.0)])
}

const MERGE: &str = r#"{"op":"mergeRooms","args":[["@Cabin","@Store"]]}"#;
const SPLIT: &str = r#"{"op":"splitRoom","args":["@Cabin",[[10,-5],[10,20]]]}"#;

#[test]
fn merged_rooms_keep_the_paint_on_the_walls_that_stay() {
    let s = side_by_side();
    // The far wall of each, and Store's wall toward Cabin.
    let s = worked(&s, "Cabin", [0.0, -1.0, 0.0], Some(0.5), [0.0; 3]);
    let s = worked(&s, "Store", [0.0, -1.0, 0.0], Some(0.25), [0.0; 3]);
    let s = worked(&s, "Store", [1.0, 0.0, 0.0], Some(0.75), [0.0; 3]);
    let one = then(&s, MERGE);
    sound_but_edited("merged", &one);
    assert_eq!(painted(&one, "Cabin", 0.5), Some(([0.0, 12.0, 0.0], [16.0, 12.0, 10.0], 160.0)));
    assert_eq!(painted(&one, "Cabin", 0.25), Some(([16.0, 12.0, 0.0], [30.0, 12.0, 10.0], 140.0)));
    assert_eq!(painted(&one, "Cabin", 0.75), None);
    let notes = told(&s, MERGE);
    assert!(notes.iter().any(|n| n.contains("The paint on wall p1.3 of Store is gone")), "{notes:?}");
    assert!(edited(&one, "Cabin").is_empty());
    // Nothing is said of paint where none goes.
    assert!(told(&side_by_side(), MERGE).iter().all(|n| !n.contains("paint")));
}

#[test]
fn a_split_room_keeps_its_paint_on_both_sides() {
    let s = side_by_side();
    let s = worked(&s, "Cabin", [0.0, -1.0, 0.0], Some(0.5), [0.0; 3]);
    for (line, left) in [(SPLIT.to_owned(), [0.0, 10.0]), (SPLIT.replace("[[10,-5],[10,20]]", "[[10,20],[10,-5]]"), [10.0, 16.0])] {
        let two = then(&s, &line);
        sound_but_edited(&line, &two);
        let right = if left[0] == 0.0 { [10.0, 16.0] } else { [0.0, 10.0] };
        for (name, [a, b]) in [("Cabin", left), ("Cabin 2", right)] {
            let (min, max, area) = painted(&two, name, 0.5).unwrap_or_else(|| panic!("{line}: no paint in {name}"));
            assert!((min[0] - a).abs() < 1e-3 && (max[0] - b).abs() < 1e-3 && min[1] == 12.0 && (area - (b - a) * 10.0).abs() < 0.05, "{line}, {name}: {min:?} {max:?} {area}");
        }
        assert!(told(&s, &line).iter().all(|n| !n.contains("paint")));
    }
    // A stripe stays a stripe, cut where the wall is.
    let id = walls(&s, "Cabin");
    let m = mesh_of(&s, id);
    let far = (0..m.faces()).find(|f| normal(&m, *f)[1] < -0.9).unwrap();
    let mut b = MeshBuilder::new(0, 0);
    (0..m.faces()).filter(|f| normal(&m, *f)[1] >= -0.9).for_each(|f| {
        b.copy_face(&m, f);
    });
    for (z0, z1, o) in [(0.0, 3.0, 0.5), (3.0, 5.0, 0.25), (5.0, 10.0, 0.5)] {
        let q = [[0.0, 12.0, z0], [0.0, 12.0, z1], [16.0, 12.0, z1], [16.0, 12.0, z0]];
        for t in [[q[0], q[1], q[2]], [q[0], q[2], q[3]]] {
            t.iter().for_each(|p| b.corner(*p, [0.0, -1.0, 0.0], [p[0] / 2.0, p[2] / 2.0], &[]));
            b.face(1, &attr_of(o, m.attr(far)), &[], None);
        }
    }
    let s = State::new(replace_geometry(s.design(), id, &b.finish(None), &ReplaceGeometryOpts::default()).unwrap().0, s.companion().clone());
    let two = then(&s, SPLIT);
    sound_but_edited("a stripe", &two);
    for (name, a, b) in [("Cabin", 0.0, 10.0), ("Cabin 2", 10.0, 16.0)] {
        let (min, max, area) = painted(&two, name, 0.25).unwrap();
        assert!((min[0] - a).abs() < 1e-3 && (max[0] - b).abs() < 1e-3 && (min[2], max[2]) == (3.0, 5.0) && (area - 2.0 * (b - a)).abs() < 0.05, "{name}: {min:?} {max:?} {area}");
    }
}

/// How many of a room's upright faces stand at y and face -y.
fn at_y(s: &State, room: &str, y: f64) -> usize {
    let m = mesh_of(s, walls(s, room));
    (0..m.faces()).filter(|f| normal(&m, *f)[1] < -0.9 && m.shape.pos.view().iter_of(m.corners(*f)).all(|p| (p[1] - y).abs() < 1e-6)).count()
}

/// A wall changed by hand is the user's: it is never made over, never doubled, and never taken.
#[test]
fn a_wall_changed_by_hand_outlasts_every_edit_of_its_room() {
    let s = worked(&side_by_side(), "Store", [0.0, -1.0, 0.0], None, [0.0, -2.0, 0.0]);
    assert_eq!(edited(&s, "Store").len(), 1);
    let one = then(&s, MERGE);
    sound_but_edited("merged", &one);
    assert!(at_y(&one, "Cabin", 10.0) > 0, "the pushed wall is there");
    assert_eq!(edited(&one, "Cabin").len(), 1, "and it is the user's, in place of Drydock's");
    let store = mesh_of(&one, walls(&one, "Cabin"));
    let doubled = (0..store.faces()).any(|f| normal(&store, f)[1] < -0.9 && store.shape.pos.view().iter_of(store.corners(f)).all(|p| p[1] == 12.0 && p[0] >= 16.0));
    assert!(!doubled, "Drydock's wall isn't made behind it");

    // Split between them again: it goes to the side it stands on.
    let two = then(&one, r#"{"op":"splitRoom","args":["@Cabin",[[16,-5],[16,20]]]}"#);
    sound_but_edited("split", &two);
    assert_eq!((at_y(&two, "Cabin", 10.0), edited(&two, "Cabin").len()), (0, 0));
    assert!(at_y(&two, "Cabin 2", 10.0) > 0 && edited(&two, "Cabin 2").len() == 1);

    // Without plain surfaces it stays, and with them again it isn't doubled.
    let set = |v: &str| format!(r#"{{"op":"setRoom","args":["@Store",{{"surfaces":{{"floor":"{v}","walls":"{v}","ceiling":"{v}"}}}}]}}"#);
    let bare = then(&s, &set("none"));
    sound_but_edited("bare", &bare);
    let m = mesh_of(&bare, walls(&bare, "Store"));
    assert!(at_y(&bare, "Store", 10.0) as u32 == m.faces(), "only the user's wall is left");
    let again = then(&bare, &set("plain"));
    sound_but_edited("plain again", &again);
    assert_eq!((walls(&again, "Store"), edited(&again, "Store").len(), at_y(&again, "Store", 12.0)), (walls(&s, "Store"), 1, 0));
    assert_eq!(mesh_of(&again, walls(&s, "Store")).faces(), mesh_of(&s, walls(&s, "Store")).faces());

    // The room deleted: the wall stays, by name, and Drydock's own go.
    let id = walls(&s, "Store");
    let gone = then(&s, r#"{"op":"removeRoom","args":["@Store"]}"#);
    assert_eq!(mesh_of(&gone, id).faces(), m.faces());
    let notes = told(&s, r#"{"op":"removeRoom","args":["@Store"]}"#);
    assert!(notes.iter().any(|n| n.starts_with(&format!("Part {id} of this room was changed by hand"))), "{notes:?}");
    let all = r#"{"op":"removeRoom","args":["@Store",{"parts":true}]}"#;
    assert!(then(&s, all).design().parts.held(id).is_none());
    let notes = told(&s, all);
    assert!(notes.iter().any(|n| n.contains("which was changed by hand") && n.starts_with("Gone with the room")), "{notes:?}");
}

/// A Room part with a light the user set on the Model tab is theirs whole: it stays in one piece where it stands, and the walls it doesn't have
/// are made.
#[test]
fn a_room_part_that_is_all_the_users_stays_and_the_rest_is_made() {
    let s = side_by_side();
    let theirs = |s: &State, room: &str| then(s, &format!(r#"{{"op":"setPartSettings","args":[{},{{"light":2}}]}}"#, walls(s, room)));
    // The area of all faces of a room's Room parts: nothing missing and nothing twice.
    let area = |s: &State, room: &str| -> f64 {
        let ids = named(s, room).parts.iter().filter(|p| p.job == OwnedJob::Surfaces).filter_map(|p| p.part).collect::<Vec<_>>();
        ids.iter().flat_map(|id| crate::geometry::rasterise::mesh_tris(&mesh_of(s, *id)).collect::<Vec<_>>()).map(|t| crate::vec3::length(&crate::vec3::cross(&crate::vec3::sub(&t[1], &t[0]), &crate::vec3::sub(&t[2], &t[0]))) / 2.0).sum()
    };
    let plain = area(&then(&s, MERGE), "Cabin");
    for who in ["Cabin", "Store"] {
        let one = then(&theirs(&s, who), MERGE);
        read_again(who, &one);
        // The user's part keeps its wall toward the other room, 120 square feet that Drydock would not have made.
        assert!((area(&one, "Cabin") - plain - 120.0).abs() < 0.1, "{who}: {} beside {plain}", area(&one, "Cabin"));
        let again = then(&one, r#"{"op":"setRoom","args":["@Cabin",{"access":1}]}"#);
        assert_eq!(area(&again, "Cabin"), area(&one, "Cabin"), "{who}: and so it stays");
    }
    let whole = area(&s, "Cabin");
    let two = then(&theirs(&s, "Cabin"), SPLIT);
    read_again("split", &two);
    let (a, b) = (area(&two, "Cabin"), area(&two, "Cabin 2"));
    // And the wall between them, on both sides.
    assert!((a + b - whole - 240.0).abs() < 0.1 && a > 100.0 && b > 100.0, "{a} and {b} of {whole}");
}

/// Paint that goes with a room, or with a new shape of it, is named.
#[test]
fn paint_that_goes_is_named() {
    let s = worked(&side_by_side(), "Store", [0.0, -1.0, 0.0], Some(0.5), [0.0; 3]);
    let notes = told(&s, r#"{"op":"removeRoom","args":["@Store"]}"#);
    assert!(notes.iter().any(|n| n.contains("the paint on wall p1.2")), "{notes:?}");
    let shape = |deep: f64| format!(r#"{{"op":"reshapeRoom","args":["@Store",{{"seen":{{"kind":"pieces","pieces":[{}]}}}}]}}"#, rect("p7", [16.0, 0.0, 28.0, deep], 0.0, 10.0));
    // A wall in the old one's place takes the paint over, whatever it is called; where none stands there any more, it is gone.
    assert_eq!(told(&s, &shape(12.0)), Vec::<String>::new());
    assert_eq!(painted(&then(&s, &shape(12.0)), "Store", 0.5), Some(([16.0, 12.0, 0.0], [28.0, 12.0, 10.0], 120.0)));
    let notes = told(&s, &shape(8.0));
    assert!(notes.iter().any(|n| n.starts_with("The paint on wall p1.2 is gone")), "{notes:?}");
}

/// A light of its own for one piece puts that piece's walls in another part: with their paint.
#[test]
fn a_light_area_takes_its_walls_with_their_paint() {
    let two = room("Hall", &at(0.0, 0.0, 0.0), &[rect("p1", [0.0, 0.0, 10.0, 12.0], 0.0, 10.0), rect("p2", [10.0, 0.0, 24.0, 12.0], 0.0, 10.0)]);
    let s = made(&[hull("[-20,-20,-6]", "[60,40,30]"), two]);
    let s = worked(&s, "Hall", [0.0, -1.0, 0.0], Some(0.5), [0.0; 3]);
    let areas = r#"{"op":"setRoom","args":["@Hall",{"light":[{"group":"Hall","light":"Bright","sunlit":true,"pieces":null},{"group":"Hall 2","light":"Dim","sunlit":true,"pieces":["p2"]}]}]}"#;
    let lit = then(&s, areas);
    sound_but_edited("two lights", &lit);
    assert_eq!(painted(&lit, "Hall", 0.5), Some(([0.0, 12.0, 0.0], [24.0, 12.0, 10.0], 240.0)));
    assert!(told(&s, areas).iter().all(|n| !n.contains("paint")));
}

// ------------------------------------------------------------------ ties

/// A screen on Store's far wall.
fn with_screen() -> (State, PartId) {
    let s = side_by_side();
    let to = walls(&s, "Store");
    let screen = r#"{"op":"addPartOfType","args":["StatusAlert",{"at":[23,11.9,5],"facing":[0,-1,0]}]}"#;
    let now = then(&s, screen);
    let id = now.design().parts.iter().find(|p| s.design().parts.held(p.id).is_none()).unwrap().id;
    (then(&now, &format!(r#"{{"op":"attachUse","args":[{id},{to}]}}"#)), id)
}

#[test]
fn a_new_part_never_takes_a_gone_ones_ties() {
    let (s, screen) = with_screen();
    let to = walls(&s, "Store");
    let tied = |s: &State| -> Vec<(PartId, PartId)> { s.companion().rooms.as_ref().unwrap().rooms.values().flat_map(|r| r.uses.iter().map(|u| (u.part, u.to))).collect() };
    assert_eq!(tied(&s), [(screen, to)]);
    let mesh = r#"{"op":"addPartOfType","args":["Mesh",{"faces":{"shapes":[{"shape":"box","args":[[40,0,0],[41,1,1]]}]}}]}"#;
    let middle = |s: &State| part_bounds(s.design().parts.held(screen).unwrap()).unwrap().min;
    let bare = r#"{"op":"setRoom","args":["@Store",{"surfaces":{"floor":"none","walls":"none","ceiling":"none"}}]}"#;
    for (edit, still) in [(bare, false), (MERGE, true), (r#"{"op":"removeRoom","args":["@Store"]}"#, false)] {
        let mut now = then(&s, edit);
        assert!(now.design().parts.held(to).is_none(), "{edit}: the part goes");
        assert_eq!(tied(&now), if still { vec![(screen, walls(&now, "Cabin"))] } else { vec![] }, "{edit}");
        let notes = told(&s, edit);
        assert_eq!(notes.iter().any(|n| n.contains("no longer attached")), !still, "{edit}: {notes:?}");
        // Other parts under the numbers that are free now, moved: the screen stays.
        for _ in 0..3 {
            now = then(&now, mesh);
        }
        assert!(now.design().parts.held(to).is_some_and(|p| p.ty == crate::format::part_types::MESH), "{edit}: the number is used again");
        let moved = then(&now, &format!(r#"{{"op":"transformParts","args":[[{to}],[1,0,0,5,0,1,0,0,0,0,1,0,0,0,0,1]]}}"#));
        assert_eq!(middle(&moved), middle(&now), "{edit}");
    }
}

/// A saved route that ends at a part doesn't go over to the next part of that number, whoever deletes it.
#[test]
fn a_new_part_never_takes_a_gone_ones_routes() {
    let (s, _) = with_screen();
    let to = walls(&s, "Store");
    let route = |name: &str, end: &str| format!(r#"{{"op":"saveProbe","args":[{{"name":"{name}","from":{{"at":[1,1,1]}},"to":{end},"state":{{"doors":"open","gear":"extended","canUnlockDoors":true}}}}]}}"#);
    let s = then(&then(&s, &route("To the wall", &format!(r#"{{"part":{to}}}"#))), &route("Free", r#"{"at":[2,2,2]}"#));
    let bare = r#"{"op":"setRoom","args":["@Store",{"surfaces":{"floor":"none","walls":"none","ceiling":"none"}}]}"#;
    let mesh = r#"{"op":"addPartOfType","args":["Mesh",{"faces":{"shapes":[{"shape":"box","args":[[40,0,0],[41,1,1]]}]}}]}"#;
    for edit in [bare, &format!(r#"{{"op":"deletePart","args":[{to}]}}"#)] {
        let mut now = then(&s, edit);
        let notes = told(&s, edit);
        assert_eq!(notes.iter().filter(|n| n.contains("saved route")).collect::<Vec<_>>(), ["The saved route To the wall went with it, as it ended there."], "{edit}");
        for _ in 0..3 {
            now = then(&now, mesh);
        }
        assert!(now.design().parts.held(to).is_some_and(|p| p.ty == crate::format::part_types::MESH), "{edit}: the number is used again");
        let left: Vec<String> = now.companion().probes.iter().map(|p| p.name.to_string()).collect();
        assert_eq!(left, ["Free"], "{edit}");
    }
    // The user deletes one themselves: it goes for no part's sake, and nothing says so.
    let both = r#"{"op":"deleteProbe","args":["Free"]}"#;
    assert!(told(&s, both).iter().all(|n| !n.contains("went with it")));
}

// ------------------------------------------------------------------ a room made elsewhere, deleted

#[test]
fn a_found_rooms_own_parts_go_when_asked() {
    let s = made(&super::joints::cabin_door());
    let mut s = State::new(s.design().clone(), Arc::new(Companion::default()));
    for row in room_list(s.design(), s.companion()).unwrap() {
        let ids: Vec<String> = row.parts.iter().map(ToString::to_string).collect();
        s = then(&s, &format!(r#"{{"op":"adoptRoom","args":[[{}]]}}"#, ids.join(",")));
    }
    let desk = r#"{"op":"addPartOfType","args":["Mesh",{"faces":{"shapes":[{"shape":"box","args":[[-22,10,0],[-20,12,3]]}]}}]}"#;
    let s = then(&s, desk);
    let in_group = |s: &State, g: &str| s.design().parts.iter().filter(|p| group_text(p) == g && !matches!(p.ty, crate::format::part_types::DOOR | crate::format::part_types::MESH)).count();
    let found = |s: &State| room_list(s.design(), s.companion()).unwrap().into_iter().filter(|r| r.key.is_none()).count();
    let count = |s: &State, ty: u8| s.design().parts.iter().filter(|p| p.ty == ty).count();
    use crate::format::part_types::{DOOR, MESH, PATH_WALK, ROOM_VOID};
    // The desk, and the lining of the door's hole, which no record names.
    assert_eq!((found(&s), count(&s, ROOM_VOID), count(&s, DOOR), count(&s, MESH)), (0, 3, 1, 2));

    let stop = r#"{"op":"removeRoom","args":["@Cabin"]}"#;
    let kept = then(&s, stop);
    assert_eq!((kept.design().parts.len(), found(&kept)), (s.design().parts.len(), 1));
    let notes = told(&s, stop);
    assert!(notes.iter().any(|n| n.contains("Cabin is listed again as a room Drydock doesn't keep track of")), "{notes:?}");

    let all = r#"{"op":"removeRoom","args":["@Cabin",{"parts":true}]}"#;
    let gone = then(&s, all);
    let notes = told(&s, all);
    assert_eq!((found(&gone), in_group(&gone, "Cabin")), (0, 0), "{notes:?}");
    assert_eq!((count(&gone, ROOM_VOID), count(&gone, PATH_WALK), count(&gone, DOOR), count(&gone, MESH)), (1, 0, 1, 2), "the doorway and its path go, the door and the desk stay");
    assert!(notes.iter().any(|n| n.starts_with("Deleted with it: ")) && notes.iter().all(|n| !n.contains("listed again")), "{notes:?}");
    read_again("deleted whole", &gone);

    // A panel a hair off its wall lay over no hull, and none is gone.
    let panel = r#"{"op":"addPartOfType","args":["Mesh",{"faces":{"shapes":[{"shape":"box","args":[[-26.49,8,4],[-26.48,10,6]]}]}}]}"#;
    let notes = told(&then(&s, panel), all);
    assert!(notes.iter().all(|n| !n.contains("lay over")), "{notes:?}");

    // The hull is the ship's, also for a room that is made of it.
    let hull = s.design().parts.iter().find(|p| p.ty == crate::format::part_types::HULL).unwrap().id;
    let inside = then(&s, &format!(r#"{{"op":"makeRoom","args":[{{"seen":{{"kind":"parts","ids":[{hull}]}},"walked":null}},{{"name":"Shell"}}]}}"#));
    let gone = then(&inside, r#"{"op":"removeRoom","args":["@Shell",{"parts":true}]}"#);
    assert!(gone.design().parts.held(hull).is_some() && gone.design().parts.len() == s.design().parts.len());

    // Walls that another walked space shares its name with are another room's too.
    let shared = then(&s, r#"{"op":"addPartOfType","args":["RoomVoid",{"faces":{"shapes":[{"shape":"box","args":[[60,0,0],[70,10,9]]}]}},null,{"group":"Cabin"}]}"#);
    let notes = told(&shared, all);
    assert!(notes.iter().any(|n| n.contains("stayed, since another room uses it")), "{notes:?}");
    assert_eq!(in_group(&then(&shared, all), "Cabin"), 2, "the other walked space and the walls");
}

// ------------------------------------------------------------------ another outline, and doors in painted walls

/// The cabin drawn anew with an alcove in its first side, so that every other side is four numbers on.
const ALCOVE: &str = r#"{"op":"reshapeRoom","args":["@Cabin",{"seen":{"kind":"pieces","pieces":[{"id":"p1","outline":[{"at":[0,0]},{"at":[4,0]},{"at":[4,-3]},{"at":[8,-3]},{"at":[8,0]},{"at":[16,0]},{"at":[16,12]},{"at":[0,12]}],"floor":{"z":0,"x":0,"y":0},"ceiling":{"z":10,"x":0,"y":0}}]}}]}"#;

fn painted_keys(s: &State, room: &str) -> Vec<String> {
    owned_states(s.design(), s.companion(), &key(s, room)).unwrap().into_iter().filter(|x| x.painted).map(|x| x.key).collect()
}

#[test]
fn paint_and_hand_made_walls_stay_in_place_under_a_new_outline() {
    let s = side_by_side();
    let s = worked(&s, "Cabin", [0.0, -1.0, 0.0], Some(0.5), [0.0; 3]);
    let s = worked(&s, "Cabin", [0.0, 1.0, 0.0], Some(0.25), [0.0; 3]);
    assert_eq!(painted_keys(&s, "Cabin"), ["wall p1.0", "wall p1.2"]);
    let now = then(&s, ALCOVE);
    sound_but_edited("an alcove", &now);
    assert_eq!(painted(&now, "Cabin", 0.5), Some(([0.0, 12.0, 0.0], [16.0, 12.0, 10.0], 160.0)));
    // The first side has two stretches left, and the back of the alcove is new.
    assert_eq!(painted(&now, "Cabin", 0.25), Some(([0.0, 0.0, 0.0], [16.0, 0.0, 10.0], 120.0)));
    assert_eq!(painted_keys(&now, "Cabin"), ["wall p1.0", "wall p1.4", "wall p1.6"]);
    // A wall pushed out by hand is the user's where it stands, and Drydock makes none beside it.
    let pushed = then(&worked(&side_by_side(), "Cabin", [0.0, -1.0, 0.0], None, [0.0, 0.4, 0.0]), ALCOVE);
    // The pushed wall stands outside the drawn room, as it did before.
    let faults: Vec<String> = super::sound(&pushed).unwrap().into_iter().filter(|f| !f.ends_with("reads as edited") && !f.ends_with(": 2 triangles don't face into the room")).collect();
    assert_eq!(faults, Vec::<String>::new());
    read_again("an alcove, and a wall by hand", &pushed);
    assert_eq!(edited(&pushed, "Cabin"), ["wall p1.6"]);
    let m = mesh_of(&pushed, walls(&pushed, "Cabin"));
    let far: Vec<f64> = (0..m.faces()).filter(|f| normal(&m, *f)[1] < -0.9).flat_map(|f| m.shape.pos.view().iter_of(m.corners(f)).map(|p| p[1]).collect::<Vec<_>>()).collect();
    assert!(!far.is_empty() && far.iter().all(|y| *y == 12.4), "{far:?}");
}

#[test]
fn a_round_room_made_longer_keeps_its_paint_on_the_side_it_was() {
    let q = std::f64::consts::SQRT_2 - 1.0;
    let drawn = |l: [[f64; 3]; 4]| {
        let l: Vec<String> = l.iter().map(|c| format!(r#"{{"at":[{},{}],"bulge":{}}}"#, c[0], c[1], c[2])).collect();
        format!(r#"{{"id":"p1","outline":[{}],"floor":{{"z":0,"x":0,"y":0}},"ceiling":{{"z":10,"x":0,"y":0}}}}"#, l.join(","))
    };
    let s = made(&[hull("[-60,-40,-6]", "[60,40,30]"), room("Cabin", &at(0.0, 0.0, 0.0), &[drawn([[8.0, 0.0, q], [0.0, 8.0, q], [-8.0, 0.0, q], [0.0, -8.0, q]])])]);
    // The quarter from east to north looks back to the southwest.
    let half = -std::f64::consts::FRAC_1_SQRT_2;
    let s = worked(&s, "Cabin", [half, half, 0.0], Some(0.5), [0.0; 3]);
    let long = drawn([[-4.0, -8.0, 0.0], [4.0, -8.0, 1.0], [4.0, 8.0, 0.0], [-4.0, 8.0, 1.0]]);
    let now = then(&s, &format!(r#"{{"op":"reshapeRoom","args":["@Cabin",{{"seen":{{"kind":"pieces","pieces":[{long}]}}}}]}}"#));
    let (min, max, _) = painted(&now, "Cabin", 0.5).expect("its paint is gone");
    assert!(min[0] > -4.1 && max[1] > 0.0 && max[0].max(max[1]) > 7.9, "{min:?} {max:?}");
}

/// The wall of a room that looks along -x, painted up to a height.
fn striped(s: &State, room: &str, high: f64) -> State {
    let id = walls(s, room);
    let m = mesh_of(s, id);
    let (mut b, mut at) = (MeshBuilder::new(0, 0), vec![]);
    let mut like = vec![];
    for f in 0..m.faces() {
        if normal(&m, f)[0] > -0.9 {
            b.copy_face(&m, f);
        } else {
            at.extend(m.shape.pos.view().iter_of(m.corners(f)).copied());
            like = m.attr(f).to_vec();
        }
    }
    let w = crate::vec3::box_of(&at).unwrap();
    let (x, n) = (w.min[0], [-1.0, 0.0, 0.0]);
    for (z0, z1, attr) in [(w.min[2], high, attr_of(0.5, &like)), (high, w.max[2], like.clone())] {
        let q = [[x, w.min[1], z0], [x, w.min[1], z1], [x, w.max[1], z1], [x, w.max[1], z0]];
        for t in [[q[0], q[1], q[2]], [q[0], q[2], q[3]]] {
            let t = if tri_normal(&t)[0] < 0.0 { t } else { [t[0], t[2], t[1]] };
            t.iter().for_each(|p| b.corner(*p, n, [-p[1] / 2.0, p[2] / 2.0], &[]));
            b.face(1, &attr, &[], None);
        }
    }
    State::new(replace_geometry(s.design(), id, &b.finish(None), &ReplaceGeometryOpts::default()).unwrap().0, s.companion().clone())
}

#[test]
fn a_door_that_comes_and_goes_leaves_a_striped_wall_striped() {
    // Made again once, as any edit of the room does, so that its faces are in the order Drydock has them.
    let s = then(&striped(&side_by_side(), "Cabin", 3.0), r#"{"op":"setRoom","args":["@Cabin",{"access":1}]}"#);
    let is = |s: &State, area: f64, what: &str| {
        let (min, max, got) = painted(s, "Cabin", 0.5).unwrap_or_else(|| panic!("{what}: no paint"));
        assert!(min[2] == 0.0 && (max[2] - 3.0).abs() < 1e-9 && (got - area).abs() < 0.05, "{what}: {min:?} {max:?} {got}");
        sound_but_edited(what, s);
    };
    is(&s, 36.0, "striped");
    let way = r#"{"op":"addRoomLink","args":[{"kind":"opening","from":"@Cabin","to":"@Store","at":[0,0,-1,16,-1,0,0,6,0,1,0,0,0,0,0,1],"outline":[{"at":[-2,0]},{"at":[2,0]},{"at":[2,7]},{"at":[-2,7]}]}]}"#;
    let open = then(&s, way);
    is(&open, 24.0, "with a way through it");
    let link = open.companion().rooms.as_ref().unwrap().links.iter().next().unwrap().0.to_string();
    // Where the way was, the stripe goes on as high as beside it.
    is(&then(&open, &format!(r#"{{"op":"removeRoomLink","args":["{link}"]}}"#)), 36.0, "closed again");
}

#[test]
fn a_texture_that_was_only_turned_stays_turned() {
    for (what, s) in [("two rooms and a door", made(&super::joints::cabin_door())), ("a corridor", super::kit::two_rooms())] {
        for r in s.companion().rooms.as_ref().unwrap().rooms.values() {
            assert_eq!(painted_keys(&s, &r.name.to_string()), Vec::<String>::new(), "{what}");
        }
    }
    let plain = side_by_side();
    let id = walls(&plain, "Cabin");
    let m = mesh_of(&plain, id);
    let mut b = MeshBuilder::new(0, 0);
    for f in 0..m.faces() {
        if normal(&m, f)[1] > -0.9 {
            b.copy_face(&m, f);
            continue;
        }
        m.corners(f).for_each(|c| b.corner(*m.shape.pos.view().at(c), *m.nrm.view().at(c), [-m.uv.at(c)[1], m.uv.at(c)[0]], m.trailer(c)));
        b.face(m.kind(f), m.attr(f), &[], None);
    }
    let s = State::new(replace_geometry(plain.design(), id, &b.finish(None), &ReplaceGeometryOpts::default()).unwrap().0, plain.companion().clone());
    assert_eq!(painted_keys(&s, "Cabin"), ["wall p1.2"]);
    let runs_up = |s: &State| {
        let m = mesh_of(s, walls(s, "Cabin"));
        (0..m.faces()).filter(|f| normal(&m, *f)[1] < -0.9).flat_map(|f| m.corners(f)).all(|c| (m.uv.at(c)[0] + m.shape.pos.view().at(c)[2] / TILE_FT).abs() < 1e-3)
    };
    let raised = then(&s, r#"{"op":"resizeRoom","args":["@Cabin","ceiling",2]}"#);
    assert!(runs_up(&s) && runs_up(&raised) && !runs_up(&plain));
    assert_eq!(painted_keys(&raised, "Cabin"), ["wall p1.2"]);
    // A new frame under the same walls doesn't make them the user's.
    let framed = then(&plain, &format!(r#"{{"op":"reshapeRoom","args":["@Cabin",{{"starter":"box","size":[16,12,10],"frame":{}}}]}}"#, at(8.0, 6.0, 0.0)));
    assert_eq!(painted_keys(&framed, "Cabin"), Vec::<String>::new());
}

#[test]
fn a_mirror_of_the_ship_makes_no_plain_wall_the_users() {
    let flip = |op: &str| format!(r#"{{"op":"{op}[-1,0,0,0, 0,1,0,0, 0,0,1,0, 0,0,0,1]]}}"#);
    for (what, s) in [("a cabin", side_by_side()), ("two rooms and a door", made(&super::joints::cabin_door())), ("a corridor", super::kit::two_rooms())] {
        let all: Vec<String> = s.design().parts.iter().map(|p| p.id.to_string()).collect();
        for op in [r#"transformDesign","args":["#.to_owned(), format!(r#"transformParts","args":[[{}],"#, all.join(","))] {
            let now = then(&s, &flip(&op));
            for r in now.companion().rooms.as_ref().unwrap().rooms.values() {
                assert_eq!((painted_keys(&now, &r.name.to_string()), edited(&now, &r.name.to_string())), (vec![], vec![]), "{what}, {}", r.name);
            }
        }
    }
    // What the user painted stays theirs, and shows what it did.
    let s = worked(&side_by_side(), "Cabin", [0.0, -1.0, 0.0], Some(0.5), [0.0; 3]);
    let now = then(&s, &flip(r#"transformDesign","args":["#));
    assert_eq!(painted_keys(&now, "Cabin"), painted_keys(&s, "Cabin"));
}

/// The faces of a corridor along x but for those at its ends: each one's corners with their places in the texture, and its looks.
fn along_it(s: &State) -> Vec<(Vec<[i64; 5]>, Vec<u8>)> {
    let m = mesh_of(s, walls(s, "Hallway"));
    let corner = |c: u32| {
        let (p, uv) = (m.shape.pos.view().at(c), m.uv.at(c));
        [p[0], p[1], p[2], uv[0], uv[1]].map(|x| (x * 1e3).round() as i64)
    };
    let mut out: Vec<_> = (0..m.faces())
        .filter(|f| normal(&m, *f)[0].abs() < 0.9)
        .map(|f| {
            let mut l: Vec<[i64; 5]> = m.corners(f).map(corner).collect();
            l.sort_unstable();
            l.dedup();
            (l, m.attr(f).to_vec())
        })
        .collect();
    out.sort();
    out
}

#[test]
fn a_mirrored_corridor_keeps_what_was_done_to_each_side_when_it_is_made_again() {
    let s = super::kit::two_rooms();
    let leg = match &named(&s, "Hallway").seen {
        crate::companion::Space::Run(run) => run.legs[0].id.to_string(),
        _ => panic!("no corridor"),
    };
    let s = worked(&s, "Hallway", [0.0, -1.0, 0.0], Some(0.5), [0.0; 3]);
    let s = then(&s, &format!(r#"{{"op":"setRoomEdge","args":["@Hallway","{leg}.left",true]}}"#));
    // Where the edge is that was left open, and the one painted wall's name.
    let open = |s: &State| {
        let r = named(s, "Hallway");
        assert_eq!(r.open_edges.len(), 1);
        let e = room_edges(s.design(), s.companion(), &key(s, "Hallway").into()).unwrap().into_iter().find(|e| r.open_edges[0] == *e.key.as_str()).unwrap();
        (e.a[1] + e.b[1]) / 2.0
    };
    let ids: Vec<String> = s.design().parts.iter().map(|p| p.id.to_string()).collect();
    for (across, side) in [("[-1,0,0,0, 0,1,0,0, 0,0,1,0, 0,0,0,1]", 1.0), ("[1,0,0,0, 0,-1,0,0, 0,0,1,0, 0,0,0,1]", -1.0)] {
        for op in [format!(r#"{{"op":"transformDesign","args":[{across}]}}"#), format!(r#"{{"op":"transformParts","args":[[{}],{across}]}}"#, ids.join(","))] {
            let now = then(&s, &op);
            assert!((open(&now) - side * open(&s)).abs() < 0.01, "{op}");
            assert_eq!(painted_keys(&now, "Hallway").len(), 1);
            let mut w = Work::begin(&now).unwrap();
            remake(&mut w, &Remake { rooms: vec![key(&now, "Hallway").into()], ..Remake::default() }).unwrap();
            let again = w.state();
            assert_eq!(along_it(&again), along_it(&now), "{op}");
            assert_eq!(painted_keys(&again, "Hallway"), painted_keys(&now, "Hallway"));
            assert!((open(&again) - open(&now)).abs() < 0.01);
        }
    }
}

#[test]
fn deleting_what_stands_in_a_found_room_leaves_the_room_s_own_parts() {
    let s = made(&super::joints::cabin_door());
    let mut s = State::new(s.design().clone(), Arc::new(Companion::default()));
    for row in room_list(s.design(), s.companion()).unwrap() {
        let ids: Vec<String> = row.parts.iter().map(ToString::to_string).collect();
        s = then(&s, &format!(r#"{{"op":"adoptRoom","args":[[{}]]}}"#, ids.join(",")));
    }
    let s = then(&s, r#"{"op":"addPartOfType","args":["Mesh",{"faces":{"shapes":[{"shape":"box","args":[[-22,10,0],[-20,12,3]]}]}}]}"#);
    let desk = s.design().parts.iter().map(|p| p.id).max().unwrap();
    let own: Vec<PartId> = named(&s, "Cabin").parts.iter().filter_map(|p| p.part).collect();
    let edit = r#"{"op":"removeRoom","args":["@Cabin",{"contents":true}]}"#;
    let gone = then(&s, edit);
    assert!(gone.design().parts.held(desk).is_none() && !own.is_empty() && own.iter().all(|id| gone.design().parts.held(*id).is_some()));
    let notes = told(&s, edit);
    assert!(notes.iter().any(|n| n.starts_with("Deleted ") && n.ends_with("that stood in the room.")) && notes.iter().any(|n| n.contains("not made by Drydock, and stayed")), "{notes:?}");
}

#[test]
fn two_found_rooms_of_one_name_each_have_their_own_walls() {
    let shape = |ty: &str, x: f64, g: &str| format!(r#"{{"op":"addPartOfType","args":["{ty}",{{"faces":{{"shapes":[{{"shape":"box","args":[[{x},0,0],[{},10,9]]}}]}}}},null,{{"group":"{g}"}}]}}"#, x + 12.0);
    let s = made(&[hull("[-20,-20,-6]", "[80,40,30]"), shape("RoomVoid", 0.0, "Berth"), shape("RoomVoid", 30.0, "Berth"), shape("Room", 0.0, "Berth"), shape("Room", 30.0, "Berth")]);
    let own = |s: &State| -> Vec<Vec<PartId>> { s.companion().rooms.as_ref().unwrap().rooms.values().map(|r| crate::interior::contents::own_parts(r)).collect() };
    let both = then(&s, r#"{"op":"adoptRoom","args":[[2,3],{"split":true}]}"#);
    assert_eq!(own(&both), [vec![PartId(2), PartId(4)], vec![PartId(3), PartId(5)]]);
    // The far one alone, too; and renamed, it leaves the name to the one that is only found.
    let one = then(&s, r#"{"op":"adoptRoom","args":[[3]]}"#);
    assert_eq!(own(&one), [vec![PartId(3), PartId(5)]]);
    let rename = r#"{"op":"setRoom","args":["@Berth",{"name":"Store"}]}"#;
    assert!(told(&one, rename).iter().any(|n| n.contains("keep the name Berth")));
    assert!(then(&one, rename).design().parts.iter().skip(1).all(|p| group_text(p) == "Berth"));
    // A room without a name in the game gets one, and nothing else does.
    let s = made(&[hull("[-20,-20,-6]", "[80,40,30]"), shape("RoomVoid", 0.0, ""), shape("RoomVoid", 30.0, "")]);
    let named_so = then(&s, r#"{"op":"adoptRoom","args":[[2],{"name":"Store"}]}"#);
    assert_eq!(named_so.design().parts.iter().skip(1).map(|p| group_text(p)).collect::<Vec<_>>(), ["Store", ""]);
}
