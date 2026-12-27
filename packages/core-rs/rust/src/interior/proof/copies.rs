// SPDX-License-Identifier: MIT
//! The same room many times (interior/copies.rs, copies_follow.rs), one case for each thing that can change in one of them. All of it goes by the document, since that is what has the
//! others follow, once a step.

use super::kit::{also, at, door, edit_on, holding, links, made, read_on, room, rooms, says, ship};
use super::room_edits::is_sound;
use super::saved::read_again;
use crate::companion::{InteriorLight, RoomLinkKind, RoomRecord, Space, Text};
use crate::format::geometry::decode_face_attr;
use crate::format::part_types::MESH;
use crate::format::parts::PartId;
use crate::interior::copies::{linked_with, sets_in, CopySet};
use crate::interior::extent::part_bounds;
use crate::interior::platforms::{held_edges, host_of, platform_of, platforms_in};
use crate::interior::twins::twin_of;
use crate::model::change::Who;
use crate::model::document::DesignDocument;
use crate::model::edit::{Command, Cx, State};
use crate::model::mat4::{apply_point, invert_affine, Mat4};
use crate::vec3::{distance, Vec3};
use std::sync::Arc;

const UP: Vec3 = [0.0, 0.0, 1.0];
/// A quarter turn about z, then 60 ft off.
const AWAY: Mat4 = [0.0, -1.0, 0.0, 60.0, 1.0, 0.0, 0.0, 10.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];

fn doc(s: &State) -> DesignDocument {
    DesignDocument::new(s.design().clone(), Some(s.companion().clone())).unwrap()
}

/// Edits as one step of somebody's, room names filled in from the ship before it; what the answer says.
#[track_caller]
fn step(d: &mut DesignDocument, edits: &[&str]) -> Vec<String> {
    let l = edits.iter().map(|e| edit_on(d.state(), e)).collect();
    let made = d.apply(&Command::list(l, "Step").unwrap(), Who(0), &mut Cx::default()).unwrap_or_else(|why| panic!("{edits:?}: {}", why.message));
    made.event.notes.clone()
}

fn table(lo: Vec3, hi: Vec3) -> String {
    format!(r#"{{"op":"addPartOfType","args":["Mesh",{{"faces":{{"shapes":[{{"shape":"box","args":[{lo:?},{hi:?}]}}]}}}},{{}},{{"group":"Shop"}}]}}"#)
}

/// A shop 14 by 12 with a counter in it.
fn shop() -> State {
    ship([-150.0, -150.0, -30.0], [150.0, 150.0, 60.0], &[made("box", "Shop", [14.0, 12.0, 9.0], &at([0.0; 3])), table([-3.0, 2.0, 0.0], [3.0, 4.0, 3.0])])
}

/// The shop and a linked copy of it, "Shop 2", a quarter turn away.
fn two() -> DesignDocument {
    let mut d = doc(&shop());
    step(&mut d, &[&format!(r#"{{"op":"duplicateRooms","args":[["$Shop"],{AWAY:?},{{"linked":true}}]}}"#)]);
    d
}

fn key(s: &State, name: &str) -> Text {
    rooms(s).rooms.iter().find(|(_, r)| r.name == *name).unwrap_or_else(|| panic!("no {name}")).0.clone()
}

fn set(s: &State) -> CopySet {
    let mut l = sets_in(&rooms(s));
    assert_eq!(l.len(), 1);
    l.remove(0)
}

/// The meshes in a room, each by its box in the room's own frame, sorted.
fn things(s: &State, name: &str) -> Vec<(PartId, [Vec3; 2])> {
    let to_room = invert_affine(&room(s, name).frame).unwrap();
    let k = key(s, name);
    let owned = crate::interior::contents::owners(s.design(), s.companion()).unwrap();
    let mut out: Vec<(PartId, [Vec3; 2])> = s.design().parts.iter().filter(|p| p.ty == MESH && owned.get(&p.id).is_some_and(|o| o.0 == k)).map(|p| {
        let b = part_bounds(p).unwrap();
        let (x, y) = (apply_point(&to_room, &b.min), apply_point(&to_room, &b.max));
        (p.id, [std::array::from_fn(|i| x[i].min(y[i])), std::array::from_fn(|i| x[i].max(y[i]))])
    }).collect();
    out.sort_by(|a, b| a.1[0][0].total_cmp(&b.1[0][0]).then(a.1[0][1].total_cmp(&b.1[0][1])));
    out
}

/// The corners of a drawn room in its own frame.
fn outline(r: &RoomRecord) -> Vec<Vec3> {
    let Space::Pieces(l) = &r.seen else { panic!("{} is drawn", r.name) };
    l.iter().flat_map(|p| p.outline.iter().map(|c| [c.at[0], c.at[1], p.floor.z])).collect()
}

#[track_caller]
fn alike(what: &str, s: &State, a: &str, b: &str) {
    let near = |x: &[Vec3], y: &[Vec3]| x.len() == y.len() && x.iter().zip(y).all(|(p, q)| distance(p, q) < 1e-4);
    assert!(near(&outline(&room(s, a)), &outline(&room(s, b))), "{what}: {:?} {:?}", outline(&room(s, a)), outline(&room(s, b)));
    let of = |n: &str| things(s, n).into_iter().flat_map(|x| x.1).collect::<Vec<_>>();
    assert!(near(&of(a), &of(b)), "{what}: {:?} {:?}", of(a), of(b));
    let light = |n: &str| room(s, n).light.iter().map(|l| (l.light, l.sunlit)).collect::<Vec<_>>();
    assert_eq!(light(a), light(b), "{what}");
}

#[test]
fn a_copy_has_what_is_in_the_room_and_its_joints() {
    let d = two();
    let s = d.state();
    alike("copied", s, "Shop", "Shop 2");
    is_sound("copied", s);
    assert_eq!(linked_with(s.companion(), &key(s, "Shop")), [key(s, "Shop 2")]);
    let set = set(s);
    assert_eq!((set.rooms.len(), set.parts[0].len()), (2, 1));
    let back = read_again("copies", s);
    assert_eq!(sets_in(&rooms(&back)), sets_in(&rooms(s)));
    // Not linked, it is a copy and no more.
    let (plain, _) = says(&shop(), &format!(r#"{{"op":"duplicateRooms","args":[["$Shop"],{AWAY:?}]}}"#)).unwrap();
    assert!(sets_in(&rooms(&plain)).is_empty() && things(&plain, "Shop 2").len() == 1);
    // Two rooms with the door between them, and turned upside down.
    let y = door([7.0, 0.0, 0.0], [-1.0, 0.0, 0.0], UP);
    let with_back = [made("box", "Back", [8.0, 12.0, 9.0], &at([11.0, 0.0, 0.0])), format!(r#"{{"op":"addRoomLink","args":[{{"kind":"door","from":"$Shop","to":"$Back","at":{y:?},"outline":[{{"at":[-1.5,0]}},{{"at":[1.5,0]}},{{"at":[1.5,7]}},{{"at":[-1.5,7]}}]}}]}}"#)];
    let s = with_back.iter().fold(shop(), |s, e| super::kit::also(&s, e));
    let over: Mat4 = [1.0, 0.0, 0.0, 0.0, 0.0, -1.0, 0.0, 0.0, 0.0, 0.0, -1.0, 40.0, 0.0, 0.0, 0.0, 1.0];
    let (s, _) = says(&s, &format!(r#"{{"op":"duplicateRooms","args":[["$Shop","$Back"],{over:?},{{"linked":true}}]}}"#)).unwrap();
    assert!(links(&s).len() == 2 && links(&s).iter().all(|l| l.gap.is_none() && l.part.is_some()));
    is_sound("upside down", &s);
    // Alone, the shop has nothing to join there: it says so, and keeps a gap.
    let (alone, notes) = says(&s, &format!(r#"{{"op":"duplicateRooms","args":[["$Shop"],{AWAY:?}]}}"#)).unwrap();
    assert!(notes.iter().any(|n| n.contains("the door to Back")), "{notes:?}");
    assert_eq!(links(&alone).iter().filter(|l| l.gap.is_some()).count(), 1);
}

#[test]
fn a_linked_copy_follows() {
    let id = |d: &DesignDocument, n: &str| things(d.state(), n)[0].0;
    // Whichever of the two it is done to.
    for (one, frame) in [("Shop", at([0.0; 3])), ("Shop 2", AWAY)] {
        let mut d = two();
        let to = |p: Vec3| apply_point(&frame, &p);
        let by = |p: Vec3| at(crate::vec3::sub(&to(p), &to([0.0; 3])));
        let edits = [
            format!(r#"{{"op":"resizeRoom","args":["${one}","p1.1",3]}}"#),
            format!(r#"{{"op":"resizeRoom","args":["${one}","floor",0.5]}}"#),
            format!(r#"{{"op":"transformParts","args":[[{}],{:?}]}}"#, id(&d, one).0, by([1.5, -4.0, 0.0])),
            format!(r#"{{"op":"setRoom","args":["${one}",{{"light":[{{"group":"{one}","light":"Dim","sunlit":false,"pieces":null}}]}}]}}"#),
            format!(r#"{{"op":"setFinish","args":[[{{"part":{}}}],{{"selfIllumination":0.25}}]}}"#, id(&d, one).0),
            {
                let (a, b) = (to([-6.0, -5.0, 0.5]), to([-4.0, -3.0, 3.0]));
                table(std::array::from_fn(|i| a[i].min(b[i])), std::array::from_fn(|i| a[i].max(b[i]))).replace("\"Shop\"", &format!("\"{one}\""))
            },
        ];
        for e in &edits {
            let was = d.state().clone();
            step(&mut d, &[e]);
            alike(e, d.state(), "Shop", "Shop 2");
            is_sound(e, d.state());
            let now = d.state().clone();
            d.undo().unwrap();
            assert!(d.state().same(&was), "one undo takes both back: {e}");
            d.redo().unwrap();
            assert!(d.state().same(&now));
        }
        assert_eq!(things(d.state(), "Shop 2").len(), 2);
        assert_eq!(set(d.state()).parts[0].len(), 2, "the chair is linked as well");
        let shine = |n: &str| {
            let m = d.state().design().parts.held(things(d.state(), n)[1].0).unwrap().meshes().next().unwrap().clone();
            decode_face_attr(m.attr(0)).unwrap().self_illumination
        };
        assert_eq!(shine("Shop"), shine("Shop 2"));
        assert_eq!(room(d.state(), "Shop 2").light[0].light, InteriorLight::Dim);
        // What is taken away in one goes in both.
        let gone = format!(r#"{{"op":"deletePart","args":[{}]}}"#, id(&d, one).0);
        step(&mut d, &[&gone]);
        assert_eq!((things(d.state(), "Shop").len(), things(d.state(), "Shop 2").len()), (1, 1));
        alike("deleted", d.state(), "Shop", "Shop 2");
    }
}

#[test]
fn moving_one_moves_one() {
    let mut d = two();
    let was = room(d.state(), "Shop 2");
    let turned: Mat4 = [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, -1.0, -40.0, 0.0, 1.0, 0.0, 12.0, 0.0, 0.0, 0.0, 1.0];
    step(&mut d, &[&format!(r#"{{"op":"moveRooms","args":[["$Shop"],{turned:?}]}}"#)]);
    assert!(Arc::ptr_eq(&was, &room(d.state(), "Shop 2")), "the other wasn't touched");
    alike("tilted", d.state(), "Shop", "Shop 2");
    // And from there it goes on, on its side as it is.
    step(&mut d, &[r#"{"op":"resizeRoom","args":["$Shop 2","p1.0",2]}"#]);
    alike("after it was moved", d.state(), "Shop", "Shop 2");
    is_sound("tilted", d.state());
}

#[test]
fn its_own_stays_its_own() {
    let mut d = two();
    let glow = |id: PartId, by: f64| format!(r#"{{"op":"setFinish","args":[[{{"part":{}}}],{{"selfIllumination":{by}}}]}}"#, id.0);
    let ids = ["Shop", "Shop 2"].map(|n| things(d.state(), n)[0].0);
    // Both in one step, each another way: neither gives its own to the other.
    step(&mut d, &[&glow(ids[0], 0.25), &glow(ids[1], 0.5)]);
    let shines = |s: &State| ids.map(|id| decode_face_attr(s.design().parts.held(id).unwrap().meshes().next().unwrap().attr(0)).unwrap().self_illumination);
    let own = shines(d.state());
    assert_ne!(own[0], own[1]);
    step(&mut d, &[r#"{"op":"resizeRoom","args":["$Shop","p1.1",3]}"#]);
    alike("the shape goes on", d.state(), "Shop", "Shop 2");
    assert_eq!(shines(d.state()), own);
    // Where the counter is goes on too.
    step(&mut d, &[&format!(r#"{{"op":"transformParts","args":[[{}],{:?}]}}"#, ids[0].0, at([1.0, 0.0, 0.0]))]);
    alike("and its place", d.state(), "Shop", "Shop 2");
    assert_eq!(shines(d.state()), own);
}

#[test]
fn one_deleted_and_unlinked() {
    let mut d = two();
    let more: Mat4 = at([-60.0, 0.0, 0.0]);
    step(&mut d, &[&format!(r#"{{"op":"duplicateRooms","args":[["$Shop"],{more:?},{{"linked":true}}]}}"#)]);
    assert_eq!(set(d.state()).rooms.len(), 3, "one more of the same");
    step(&mut d, &[r#"{"op":"removeRoom","args":["$Shop",{"contents":true}]}"#]);
    assert_eq!(rooms(d.state()).rooms.len(), 2, "the others go on");
    step(&mut d, &[r#"{"op":"resizeRoom","args":["$Shop 2","p1.1",3]}"#]);
    alike("without the first", d.state(), "Shop 2", "Shop 3");
    step(&mut d, &[r#"{"op":"unlinkRooms","args":[["$Shop 3"]]}"#]);
    assert!(sets_in(&rooms(d.state())).is_empty());
    let was = room(d.state(), "Shop 3");
    step(&mut d, &[r#"{"op":"resizeRoom","args":["$Shop 2","p1.1",1]}"#]);
    assert!(Arc::ptr_eq(&was, &room(d.state(), "Shop 3")));
    assert!(says(d.state(), r#"{"op":"unlinkRooms","args":[["$Shop 3"]]}"#).err().unwrap().contains("no linked copies"));
    // Split, a room is linked no longer: half a shop is no shop.
    let mut d = two();
    let notes = step(&mut d, &[r#"{"op":"splitRoom","args":["$Shop",[[0,-6],[0,6]]]}"#]);
    assert!(notes.iter().any(|n| n.contains("no longer linked")), "{notes:?}");
    assert!(sets_in(&rooms(d.state())).is_empty());
}

#[test]
fn one_room_of_two_that_goes_leaves_the_other_copies_whole() {
    let mut d = doc(&super::kit::also(&shop(), &made("box", "Back", [8.0, 12.0, 9.0], &at([11.0, 0.0, 0.0]))));
    for x in [-50.0, 50.0] {
        step(&mut d, &[&format!(r#"{{"op":"duplicateRooms","args":[["$Shop","$Back"],{:?},{{"linked":true}}]}}"#, at([x, 0.0, 0.0]))]);
    }
    assert_eq!(set(d.state()).rooms.iter().map(Vec::len).collect::<Vec<_>>(), [2, 2, 2]);
    step(&mut d, &[r#"{"op":"removeRoom","args":["$Back"]}"#]);
    let mut sizes: Vec<(usize, usize)> = sets_in(&rooms(d.state())).iter().map(|s| (s.rooms.len(), s.rooms[0].len())).collect();
    sizes.sort_unstable();
    assert_eq!(sizes, [(2, 1), (3, 1)]);
    step(&mut d, &[r#"{"op":"resizeRoom","args":["$Back 2","p1.1",2]}"#]);
    alike("the backs", d.state(), "Back 2", "Back 3");
}

/// A ring of 40 ft radius with a shop on its outside that opens onto it.
fn ring() -> DesignDocument {
    let way = door([46.0, 0.0, 0.0], [1.0, 0.0, 0.0], UP);
    doc(&ship([-150.0, -150.0, -30.0], [150.0, 150.0, 60.0], &[
        r#"{"op":"makeRoom","args":[{"seen":{"kind":"run","run":{"start":[40,0,0],"legs":[{"id":"l1","to":[-40,0,0],"bulge":1},{"id":"l2","to":[40,0,0],"bulge":1}],"closed":true,"width":12,"height":10}}},{"name":"Ring"}]}"#.to_owned(),
        made("box", "Shop", [12.0, 10.0, 9.0], &at([52.0, 0.0, 0.0])),
        table([53.0, 2.0, 0.0], [57.0, 4.0, 3.0]),
        format!(r#"{{"op":"addRoomLink","args":[{{"kind":"opening","from":"$Shop","to":"$Ring","at":{way:?},"outline":[{{"at":[-2,0]}},{{"at":[2,0]}},{{"at":[2,7]}},{{"at":[-2,7]}}]}}]}}"#),
    ]))
}

#[test]
fn twelve_round_a_ring() {
    let mut d = ring();
    step(&mut d, &[r#"{"op":"arrayRooms","args":[["$Shop"],{"radial":{"count":12,"through":[0,0,0]}}]}"#]);
    let all = set(d.state());
    assert_eq!(all.rooms.len(), 12);
    assert_eq!((links(d.state()).len(), links(d.state()).iter().filter(|l| l.gap.is_some()).count()), (12, 0), "each opens onto the ring");
    let e = rooms(d.state());
    for (i, k) in all.rooms.iter().enumerate() {
        let f = e.rooms.get(&k[0]).unwrap().frame;
        let turn = f[4].atan2(f[0]).to_degrees().rem_euclid(360.0);
        assert!((turn - 30.0 * i as f64).abs() < 1e-6 || (turn - 30.0 * i as f64).abs() > 360.0 - 1e-6, "{i}: {turn}");
        assert!((distance(&[f[3], f[7], f[11]], &[0.0; 3]) - 52.0).abs() < 1e-6);
    }
    // The far wall of the fourth goes out, and its opening gets wider.
    let fourth = all.rooms[3][0].clone();
    let started = std::time::Instant::now();
    step(&mut d, &[&format!(r#"{{"op":"resizeRoom","args":["{fourth}","p1.1",4]}}"#)]);
    println!("one changed, twelve follow: {:?}", started.elapsed());
    let e = rooms(d.state());
    let wide = |k: &Text| outline(e.rooms.get(k).unwrap()).iter().map(|p| p[0]).fold([f64::MAX, f64::MIN], |[a, b], x| [a.min(x), b.max(x)]);
    assert!(all.rooms.iter().all(|k| { let [a, b] = wide(&k[0]); (b - a - 16.0).abs() < 1e-6 }));
    assert_eq!((e.links.len(), e.links.values().filter(|l| l.gap.is_some()).count()), (12, 0), "each has its one opening still");
    let its = e.links.iter().find(|(_, l)| crate::interior::links::rooms_of(l).contains(&fourth)).unwrap().0.clone();
    step(&mut d, &[&format!(r#"{{"op":"setRoomLink","args":["{its}",{{"outline":[{{"at":[-3,0]}},{{"at":[3,0]}},{{"at":[3,7]}},{{"at":[-3,7]}}]}}]}}"#)]);
    let e = rooms(d.state());
    assert!(e.links.len() == 12 && e.links.values().all(|l| l.gap.is_none() && l.outline.iter().all(|c| (c.at[0].abs() - 3.0).abs() < 1e-6)));
    // A door put into one is in all of them, and out of all again.
    let doors = |d: &DesignDocument| rooms(d.state()).links.values().filter(|l| l.kind == RoomLinkKind::Door && l.part.is_some() && l.gap.is_none()).count();
    step(&mut d, &[&format!(r#"{{"op":"setRoomLink","args":["{its}",{{"door":{{}}}}]}}"#)]);
    assert_eq!((doors(&d), rooms(d.state()).links.len()), (12, 12));
    d.undo().unwrap();
    // Taken away in one, it goes in all, and comes back in all.
    step(&mut d, &[&format!(r#"{{"op":"removeRoomLink","args":["{its}"]}}"#)]);
    assert!(rooms(d.state()).links.is_empty());
    d.undo().unwrap();
    assert_eq!(rooms(d.state()).links.len(), 12);
}

#[test]
fn a_copy_with_a_twin() {
    // The shop off the middle with its twin across it, and a linked copy of it farther aft.
    let twin = format!(r#"{{"op":"makeRoom","args":[{{"starter":"box","size":[14,12,9],"frame":{:?}}},{{"name":"Shop","twin":true}}]}}"#, at([20.0, 0.0, 0.0]));
    let s = ship([-150.0, -150.0, -30.0], [150.0, 150.0, 60.0], &[twin]);
    let (a, b) = ("Shop, starboard", "Shop, port");
    let long = |s: &State, k: &Text| { let r = rooms(s).rooms.get(k).unwrap().clone(); outline(&r).iter().map(|p| p[1]).fold([f64::MAX, f64::MIN], |[a, b], y| [a.min(y), b.max(y)]) };
    for both in [false, true] {
        let mut d = doc(&s);
        let list = if both { format!(r#"["${a}","${b}"]"#) } else { format!(r#"["${a}"]"#) };
        step(&mut d, &[&format!(r#"{{"op":"duplicateRooms","args":[{list},{:?},{{"linked":true}}]}}"#, at([0.0, -40.0, 0.0]))]);
        let all = rooms(d.state());
        // Copied together, the copies are twins as well.
        let paired = all.rooms.iter().filter(|(k, _)| twin_of(&all, k).unwrap().is_some()).count();
        assert_eq!(paired, if both { 4 } else { 2 });
        // Whichever is changed, all have it, in one step.
        for k in all.rooms.iter().map(|(k, _)| k.clone()).collect::<Vec<_>>() {
            let was = d.state().clone();
            step(&mut d, &[&format!(r#"{{"op":"resizeRoom","args":["{k}","p1.2",2]}}"#)]);
            let [lo, hi] = long(d.state(), &k);
            for o in all.rooms.iter().map(|(k, _)| k) {
                let [x, y] = long(d.state(), o);
                assert!((y - x - (hi - lo)).abs() < 1e-6 && (y - x - 14.0).abs() < 1e-6, "{both} {k} {o}: {x} {y}");
            }
            d.undo().unwrap();
            assert!(d.state().same(&was));
        }
    }
}

/// Rooms are moved and turned: a smaller one is made by Scale, and a mirrored one is a twin.
#[test]
fn a_copy_is_neither_smaller_nor_mirrored_nor_stretched() {
    let s = shop();
    for (what, x, y, z) in [("smaller", 0.5, 0.5, 0.5), ("mirrored", -1.0, 1.0, 1.0), ("stretched", 2.0, 1.0, 1.0)] {
        let m: Mat4 = [x, 0.0, 0.0, 50.0, 0.0, y, 0.0, 0.0, 0.0, 0.0, z, 0.0, 0.0, 0.0, 0.0, 1.0];
        let why = read_on(&s, &format!(r#"{{"op":"duplicateRooms","args":[["$Shop"],{m:?},{{"linked":true}}]}}"#)).err().unwrap();
        assert!(why.contains("a turn and a move"), "{what}: {why}");
    }
}

#[test]
fn a_row_along_a_wall_and_a_ship_made_larger() {
    let mut d = doc(&shop());
    step(&mut d, &[r#"{"op":"arrayRooms","args":[["$Shop"],{"line":{"count":3,"step":[20,0,0]}}]}"#]);
    let frames = |d: &DesignDocument| rooms(d.state()).rooms.values().map(|r| r.frame[3]).collect::<Vec<_>>();
    assert_eq!(frames(&d), [0.0, 20.0, 40.0]);
    // All of them changed alike in one step: none has anything to give another.
    let twice = [2.0, 0.0, 0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 0.0, 1.0];
    let notes = step(&mut d, &[&format!(r#"{{"op":"transformDesign","args":[{twice:?}]}}"#)]);
    assert!(notes.iter().all(|n| !n.contains("linked copy")), "{notes:?}");
    assert_eq!(frames(&d), [0.0, 40.0, 80.0]);
    step(&mut d, &[r#"{"op":"resizeRoom","args":["$Shop 2","ceiling",-1]}"#]);
    alike("afterward", d.state(), "Shop", "Shop 3");
}

#[test]
fn a_thing_of_a_prop_library_stays_one_in_every_copy() {
    // A room placed from a library is linked with it in the copy too, and both follow one update.
    let lib = super::saved_rooms::library_of(&shop(), r#"["@Shop"]"#);
    let s = super::saved_rooms::place(&super::empty_ship().unwrap(), &lib, at([0.0; 3]));
    let (s, _) = says(&s, &format!(r#"{{"op":"duplicateRooms","args":[["$Shop"],{:?},{{"linked":true}}]}}"#, at([40.0, 0.0, 0.0]))).unwrap();
    let copies = crate::interior::saved_rooms::room_copies(s.design(), s.companion()).unwrap();
    assert_eq!(copies.len(), 2);
    assert!(copies.iter().all(|c| c.rooms.len() == 1 && c.rooms[0].own.is_empty()));
    let mut d = doc(&s);
    step(&mut d, &[r#"{"op":"resizeRoom","args":["$Shop","p1.1",2]}"#]);
    let copies = crate::interior::saved_rooms::room_copies(d.state().design(), d.state().companion()).unwrap();
    assert!(copies.len() == 2 && copies.iter().all(|c| c.rooms[0].own.len() == 1), "both have their own shape now, and are still the library's");
}

#[test]
fn a_room_shaped_by_its_points_is_so_in_every_copy() {
    let mut d = two();
    step(&mut d, &[r#"{"op":"roomToBody","args":["$Shop"]}"#]);
    let nets = |d: &DesignDocument| ["Shop", "Shop 2"].map(|n| {
        let r = room(d.state(), n);
        let Space::Body(b) = &r.seen else { panic!("{n} is drawn still") };
        crate::interior::body_room::body_corners(&crate::model::mat4::identity(), b)
    });
    let one = |d: &DesignDocument| { let [x, y] = nets(d); x.len() == y.len() && x.iter().zip(&y).all(|(p, q)| distance(p, q) < 1e-4) };
    assert!(one(&d));
    let was = nets(&d);
    // A point pulled in the copy, which is a quarter turn round.
    let r = room(d.state(), "Shop 2");
    let part = r.parts.iter().find(|p| p.job == crate::companion::OwnedJob::Surfaces).and_then(|p| p.part).unwrap();
    let net = crate::interior::body_room::net_of_room(d.state().design(), &r).unwrap().unwrap();
    step(&mut d, &[&format!(r#"{{"op":"moveElements","args":[{},{{"areas":[{}]}},{:?}]}}"#, part.0, net.areas.last().unwrap().id, at([0.0, 0.0, 1.0]))]);
    assert!(one(&d) && nets(&d) != was);
    assert_eq!(linked_with(d.state().companion(), &key(d.state(), "Shop")).len(), 1);
    assert_eq!([things(d.state(), "Shop").len(), things(d.state(), "Shop 2").len()], [1, 1]);
}

fn pull(d: &mut DesignDocument, room: &str, of: &str, to: crate::interior::hands::PullTo) -> Vec<String> {
    let op = crate::interior::hands::PullRoom { grab: super::hands::held(d.state(), room, of, None, false), to };
    d.apply(&Command::one(crate::model::edit::Edit::internal(Arc::new(op))), Who(0), &mut Cx::default()).unwrap_or_else(|why| panic!("{}", why.message)).event.notes.clone()
}

/// The middle leg of three bent up: the other two are hallways of their own from then on, in every copy, with what stood on them.
#[test]
fn a_bend_goes_to_the_copies_with_the_legs_it_parts() {
    let crate_ = |x: f64| super::following::crate_at([x, 0.0, 0.5], "Way");
    let run = r#"{"op":"makeRoom","args":[{"seen":{"kind":"run","run":{"start":[0,0,0],"legs":[{"id":"l1","to":[20,0,0]},{"id":"l2","to":[60,0,0]},{"id":"l3","to":[80,0,0]}],"closed":false,"width":8,"height":9}}},{"name":"Way"}]}"#.to_owned();
    let mut d = doc(&ship([-150.0; 3], [150.0; 3], &[run, crate_(10.0), crate_(40.0), crate_(70.0)]));
    let off = [0.0, 60.0, 0.0];
    step(&mut d, &[&format!(r#"{{"op":"duplicateRooms","args":[["$Way"],{:?},{{"linked":true}}]}}"#, at(off))]);
    let notes = pull(&mut d, "Way", "l2", crate::interior::hands::PullTo { bend_deg: Some([0.0, 60.0]), ..Default::default() });
    let s = d.state();
    let e = rooms(s);
    assert_eq!((e.rooms.len(), links(s).len()), (6, 4), "{notes:?}");
    assert!(links(s).iter().all(|l| l.gap.is_none()));
    let corners = |r: &RoomRecord| crate::interior::extent::space_corners(None, &r.frame, &r.seen);
    let far = |r: &RoomRecord| corners(r).iter().map(|p| p[1]).sum::<f64>() / corners(r).len() as f64 > 30.0;
    let [here, there]: [Vec<&Arc<RoomRecord>>; 2] = [false, true].map(|x| e.rooms.values().filter(|r| far(r) == x).collect());
    assert_eq!((here.len(), there.len()), (3, 3));
    for r in &here {
        let l: Vec<Vec3> = corners(r).iter().map(|p| crate::vec3::add(p, &off)).collect();
        assert!(there.iter().any(|q| { let m = corners(q); m.len() == l.len() && l.iter().zip(&m).all(|(a, b)| distance(a, b) < 1e-3) }), "{} has no copy", r.name);
    }
    let crates: Vec<Vec3> = s.design().parts.iter().filter(|p| p.ty == MESH).map(|p| part_bounds(p).unwrap()).map(|b| crate::vec3::mid(&b.min, &b.max)).collect();
    assert_eq!(crates.len(), 6);
    for p in crates.iter().filter(|p| p[1] < 30.0) {
        assert!(crates.iter().any(|q| distance(&crate::vec3::add(p, &off), q) < 1e-3), "{crates:.2?}");
    }
    // Each copy's in the room it stands in.
    let owned = crate::interior::contents::owners(s.design(), s.companion()).unwrap();
    let whose: std::collections::BTreeSet<String> = s.design().parts.iter().filter(|p| p.ty == MESH).filter_map(|p| owned.get(&p.id)).map(|o| o.0.to_string()).collect();
    assert_eq!(whose.len(), 6);
    assert!(sets_in(&e).iter().all(|s| s.rooms.len() == 2) && linked_with(s.companion(), &key(s, "Way")).len() == 1);
    is_sound("bent up", s);
}

/// A door that the user made and hung is copied. Drydock's plain one is never put in its place.
#[test]
fn a_door_of_the_users_own_is_in_every_copy() {
    let place = door([0.0, 6.0, 0.0], [0.0, -1.0, 0.0], UP);
    let way = |kind: &str, more: &str| format!(r#"{{"op":"addRoomLink","args":[{{"kind":"{kind}","from":"$Shop","to":"$Hall","at":{place:?},"outline":[{{"at":[-1.5,0]}},{{"at":[1.5,0]}},{{"at":[1.5,7]}},{{"at":[-1.5,7]}}]{more}}}]}}"#);
    let doors = |s: &State| s.design().parts.iter().filter(|p| p.ty == crate::format::part_types::DOOR).map(|p| p.id).collect::<Vec<_>>();
    let copy = format!(r#"{{"op":"duplicateRooms","args":[["$Shop"],{:?},{{"linked":true}}]}}"#, at([20.0, 0.0, 0.0]));
    for hung_first in [true, false] {
        let mut d = doc(&super::kit::also(&shop(), &made("box", "Hall", [100.0, 10.0, 9.0], &at([0.0, 11.0, 0.0]))));
        if !hung_first {
            step(&mut d, &[&way("opening", "")]);
            step(&mut d, &[&copy]);
        }
        let had: Vec<PartId> = d.state().design().parts.iter().map(|p| p.id).collect();
        step(&mut d, &[r#"{"op":"addPartOfType","args":["Mesh",{"faces":{"shapes":[{"shape":"box","args":[[-1.5,5.9,0],[1.5,6.1,7]]}]}}]}"#]);
        let slab = d.state().design().parts.iter().map(|p| p.id).find(|id| !had.contains(id)).unwrap();
        step(&mut d, &[&format!(r#"{{"op":"makeDoorFromPart","args":[{slab}]}}"#)]);
        let own = doors(d.state())[0];
        if hung_first {
            step(&mut d, &[&way("door", &format!(r#","door":{own}"#))]);
            step(&mut d, &[&copy]);
        } else {
            let first = rooms(d.state()).links.iter().find(|(_, l)| crate::interior::links::rooms_of(l).contains(&key(d.state(), "Shop"))).unwrap().0.clone();
            step(&mut d, &[&format!(r#"{{"op":"setRoomLink","args":["{first}",{{"door":{own}}}]}}"#)]);
        }
        let s = d.state();
        let l = links(s);
        assert!(l.len() == 2 && l.iter().all(|l| l.kind == RoomLinkKind::Door && l.gap.is_none() && l.part.is_some()), "{hung_first}: {:?}", l.iter().map(|l| (l.kind, l.part, l.gap)).collect::<Vec<_>>());
        assert!(l.iter().all(|l| crate::interior::keep::made_of(l).held.iter().all(|h| !h.shaped)), "no door of Drydock's");
        assert_eq!(doors(s).len(), 2);
        let mut x: Vec<f64> = doors(s).iter().map(|id| part_bounds(s.design().parts.held(*id).unwrap()).unwrap()).map(|b| (b.min[0] + b.max[0]) / 2.0).collect();
        x.sort_by(f64::total_cmp);
        assert!(x[0].abs() < 1e-3 && (x[1] - 20.0).abs() < 1e-3, "{x:?}");
        is_sound("hung", s);
    }
}

// ------------------------------------------------------------------ platforms

/// A platform 10 ft square, its floor's middle at a place in the hall.
fn stage(name: &str, at_: Vec3) -> String {
    made("box", name, [10.0, 10.0, 4.0], &at(at_)).replace(&format!(r#"{{"name":"{name}"}}"#), &format!(r#"{{"name":"{name}","platform":{{"in":"$Hall"}}}}"#))
}

/// A hall 60 by 40 ft and 30 high with these platforms in it.
fn hall(stages: &[String]) -> State {
    let hall = made("box", "Hall", [60.0, 40.0, 30.0], &at([0.0; 3]));
    ship([-150.0; 3], [150.0; 3], &[vec![hall], stages.to_vec()].concat())
}

fn copied(names: &str, by: Vec3, linked: bool) -> String {
    format!(r#"{{"op":"duplicateRooms","args":[[{names}],{:?},{{"linked":{linked}}}]}}"#, at(by))
}

#[test]
fn a_copied_platform_stands_in_the_same_room() {
    let s = also(&hall(&[stage("Stage", [-15.0, 0.0, 10.0])]), r#"{"op":"setRoomEdge","args":["$Stage","p1.1",false]}"#);
    for linked in [false, true] {
        let mut d = doc(&s);
        step(&mut d, &[&copied(r#""$Stage""#, [30.0, 0.0, 0.0], linked)]);
        let now = d.state();
        let e = rooms(now);
        let [hall, one, two] = ["Hall", "Stage", "Stage 2"].map(|n| key(now, n));
        assert_eq!((platforms_in(&e, &hall), host_of(&e, &two)), (vec![one, two], Some(hall)));
        // Whoever is on it is in it and not in the hall, and nobody is in its slab.
        for x in [-15.0, 15.0] {
            assert_eq!(holding(now, &[x, 0.0, 13.0]), [if x < 0.0 { "Stage" } else { "Stage 2" }]);
            assert!(holding(now, &[x, 0.0, 9.5]).is_empty());
        }
        assert_eq!(held_edges(&room(now, "Stage 2")), [Text::from("p1.1")]);
        is_sound("a platform copied", now);
        // What is changed of a linked one goes on, and both still stand there.
        step(&mut d, &[r#"{"op":"resizeRoom","args":["$Stage","p1.0",3]}"#]);
        let now = d.state();
        let [a, b] = ["Stage", "Stage 2"].map(|n| outline(&room(now, n)));
        assert_eq!(a.iter().zip(&b).all(|(p, q)| distance(p, q) < 1e-4), linked);
        assert_eq!(platforms_in(&rooms(now), &key(now, "Hall")).len(), 2);
        is_sound("and one changed", now);
    }
}

/// One that is made or copied in one of two linked halls comes into the other as the platform it is, whichever of the two that was.
#[test]
fn a_platform_new_in_one_linked_hall_stands_in_the_other() {
    let mut d = doc(&hall(&[stage("Stage", [-15.0, 0.0, 10.0])]));
    step(&mut d, &[&copied(r#""$Hall""#, [0.0, 60.0, 0.0], true)]);
    let bare = d.state().clone();
    let whole = |what: &str, s: &State, count: [usize; 2]| {
        let e = rooms(s);
        for (name, count) in ["Hall", "Hall 2"].iter().zip(count) {
            let all = platforms_in(&e, &key(s, name));
            assert_eq!(all.len(), count, "{what}: in {name}");
            for r in all.iter().map(|k| e.rooms.get(k).unwrap()) {
                let [x, y, z] = [r.frame[3], r.frame[7], r.frame[11]];
                assert!(r.parts.iter().any(|p| p.key == "under" && p.part.is_some()), "{what}: {} has no underside", r.name);
                assert_eq!(holding(s, &[x, y, z + 1.0]), [r.name.to_string()], "{what}: over {}", r.name);
                assert!(holding(s, &[x, y, z - 0.5]).is_empty(), "{what}: in the slab of {}", r.name);
            }
        }
        is_sound(what, s);
    };
    whole("linked", &bare, [1, 1]);
    for (what, edit) in [
        ("made in the first", stage("Shelf", [15.0, 0.0, 14.0])),
        ("made in the second", stage("Shelf", [15.0, 60.0, 14.0]).replace("$Hall\"", "$Hall 2\"")),
        ("copied in the first", copied(r#""$Stage""#, [30.0, 0.0, 4.0], false)),
    ] {
        let mut d = doc(&bare);
        step(&mut d, &[&edit]);
        let made = d.state().clone();
        whole(what, &made, [2, 2]);
        // The new one of each hall, by its height.
        let shelf = |s: &State, hall: &str| -> Text { let e = rooms(s); platforms_in(&e, &key(s, hall)).into_iter().find(|k| e.rooms.get(k).unwrap().frame[11] > 13.0).unwrap() };
        let stands = |s: &State, k: &Text| -> Vec3 { let m = rooms(s).rooms.get(k).unwrap().frame; [m[3], m[7], m[11]] };
        let [one, two] = ["Hall", "Hall 2"].map(|h| shelf(&made, h));
        assert!(distance(&stands(&made, &one), &[15.0, 0.0, 14.0]) < 1e-6 && distance(&stands(&made, &two), &[15.0, 60.0, 14.0]) < 1e-6);
        let moved = |k: &Text, by: Vec3| format!(r#"{{"op":"moveRooms","args":[["{k}"],{:?}]}}"#, at(by));
        for k in [&one, &two] {
            step(&mut d, &[&moved(k, [-2.0, 3.0, 1.0])]);
            whole(what, d.state(), [2, 2]);
            assert!(distance(&stands(d.state(), &one), &[13.0, 3.0, 15.0]) < 1e-6 && distance(&stands(d.state(), &two), &[13.0, 63.0, 15.0]) < 1e-6, "{what}: moved");
            d.undo().unwrap();
            assert!(d.state().same(&made));
        }
        // A hall goes by itself, with its own two.
        step(&mut d, &[&moved(&key(&made, "Hall 2"), [0.0, 5.0, 0.0])]);
        whole(what, d.state(), [2, 2]);
        assert!(distance(&stands(d.state(), &one), &[15.0, 0.0, 14.0]) < 1e-6 && distance(&stands(d.state(), &two), &[15.0, 65.0, 14.0]) < 1e-6, "{what}: the second hall moved");
        d.undo().unwrap();
        // Deleted in one, it stays in the other.
        for (k, count) in [(&one, [1, 2]), (&two, [2, 1])] {
            step(&mut d, &[&format!(r#"{{"op":"removeRoom","args":["{k}"]}}"#)]);
            whole(what, d.state(), count);
            d.undo().unwrap();
        }
        d.undo().unwrap();
        assert!(d.state().same(&bare), "{what}: undone");
    }
}

/// What stood on a platform that is deleted stays in its hall, and doesn't come into the linked one, where the platform with its own things is.
#[test]
fn what_stood_on_a_deleted_platform_isnt_doubled_in_the_linked_hall() {
    let s = also(&hall(&[stage("Stage", [-15.0, 0.0, 10.0])]), &super::following::crate_at([-15.0, 1.0, 10.5], ""));
    let mut d = doc(&s);
    step(&mut d, &[&copied(r#""$Hall""#, [0.0, 60.0, 0.0], true)]);
    let crates = |s: &State| -> Vec<Vec3> {
        let all = s.design().parts.iter().filter(|p| p.ty == MESH).filter_map(|p| part_bounds(p)).filter(|b| (0..3).all(|k| (b.max[k] - b.min[k] - 1.0).abs() < 1e-3));
        let mut l: Vec<Vec3> = all.map(|b| crate::vec3::mid(&b.min, &b.max)).collect();
        l.sort_by(|a, b| a[1].total_cmp(&b[1]));
        l
    };
    let there = crates(d.state());
    assert_eq!(there.len(), 2);
    for name in ["Stage", "Stage 2"] {
        step(&mut d, &[&format!(r#"{{"op":"removeRoom","args":["${name}"]}}"#)]);
        assert_eq!(crates(d.state()), there, "{name} deleted");
        is_sound(name, d.state());
    }
}

#[test]
fn a_platform_copied_with_its_room_stands_in_the_rooms_copy() {
    let (s, _) = says(&hall(&[stage("Stage", [0.0, 0.0, 10.0])]), &copied(r#""$Hall","$Stage""#, [0.0, 60.0, 0.0], false)).unwrap();
    let e = rooms(&s);
    for (hall, stage) in [("Hall", "Stage"), ("Hall 2", "Stage 2")] {
        assert_eq!(platforms_in(&e, &key(&s, hall)), [key(&s, stage)], "{hall}");
        assert!(platform_of(&room(&s, stage)).is_some());
    }
    is_sound("both copied", &s);
}

#[test]
fn a_platform_is_made_one_with_a_platform_alone() {
    let s = hall(&[stage("Stage", [-5.0, 0.0, 10.0]), stage("Wing", [5.0, 0.0, 10.0])]);
    let why = says(&s, r#"{"op":"mergeRooms","args":[["$Hall","$Stage"]]}"#).err().unwrap();
    assert!(why.contains("Stage is a platform") && why.contains("Hall") && why.ends_with("Nothing was changed."), "{why}");
    let (one, _) = says(&s, r#"{"op":"mergeRooms","args":[["$Stage","$Wing"]]}"#).unwrap();
    assert_eq!(platforms_in(&rooms(&one), &key(&one, "Hall")), [key(&one, "Stage")]);
    is_sound("two platforms made one", &one);
    // In two rooms they stay two.
    let (far, _) = says(&s, &copied(r#""$Hall","$Stage""#, [0.0, 60.0, 0.0], false)).unwrap();
    let why = says(&far, r#"{"op":"mergeRooms","args":[["$Stage","$Stage 2"]]}"#).err().unwrap();
    assert!(why.contains("stand in different rooms"), "{why}");
}
