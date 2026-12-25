// SPDX-License-Identifier: MIT
//! Lane 1's proof rooms, and the few cases `sound` can't see.

use super::{after, bytes, edits_of, build, sound, Proof};
use crate::build::hull::kernel::signed_volume;
use crate::build::room_owned::{owned_states, OwnedState};
use crate::build::shapes::reverse_facing;
use crate::companion::{OwnedJob, RoomRecord};
use crate::format::geometry::{decode_face_attr, encode_face_attr, FaceAttr};
use crate::format::parts::PartId;
use crate::geometry::rasterise::{mesh_tris, tri_normal};
use crate::geometry::state::flight_state;
use crate::geometry::voids::is_inside_void;
use crate::interior::void_rules::{void_troubles, VoidFault};
use crate::mesh::{Mesh, MeshBuilder};
use crate::model::commands::{replace_geometry, ReplaceGeometryOpts};
use crate::model::edit::State;
use crate::model::mat4::apply_point;
use crate::vec3::{add_scaled, lerp, Vec3};
use crate::wire::Value;
use std::sync::Arc;

/// A closed Hull box round the rooms.
pub(super) fn hull(min: &str, max: &str) -> String {
    format!(r#"{{"op":"addPartOfType","args":["Hull",{{"faces":{{"shapes":[{{"shape":"box","args":[{min},{max}]}}]}}}}]}}"#)
}

pub(super) fn at(x: f64, y: f64, z: f64) -> String {
    format!("[1,0,0,{x},0,1,0,{y},0,0,1,{z},0,0,0,1]")
}

pub(super) fn rect(id: &str, [x0, y0, x1, y1]: [f64; 4], floor: f64, top: f64) -> String {
    format!(r#"{{"id":"{id}","outline":[{{"at":[{x0},{y0}]}},{{"at":[{x1},{y0}]}},{{"at":[{x1},{y1}]}},{{"at":[{x0},{y1}]}}],"floor":{{"z":{floor},"x":0,"y":0}},"ceiling":{{"z":{top},"x":0,"y":0}}}}"#)
}

pub(super) fn room(name: &str, frame: &str, pieces: &[String]) -> String {
    format!(r#"{{"op":"makeRoom","args":[{{"seen":{{"kind":"pieces","pieces":[{}]}},"frame":{frame}}},{{"name":"{name}"}}]}}"#, pieces.join(","))
}

pub(super) fn list(all: &[String]) -> Vec<Value> {
    edits_of(&format!("[{}]", all.join(",")))
}

/// A box cabin, an L-shaped mess of two pieces, and a round room under a dome.
fn plain() -> Vec<Value> {
    list(&[
        hull("[-40,-40,-6]", "[60,40,24]"),
        format!(r#"{{"op":"makeRoom","args":[{{"starter":"box","size":[13,16,10],"frame":{}}},{{"name":"Cabin"}}]}}"#, at(-25.0, 0.0, 0.0)),
        room("Mess", &at(0.0, 0.0, 0.0), &[rect("p1", [0.0, 0.0, 26.0, 12.0], 0.0, 10.0), rect("p2", [0.0, 12.0, 11.0, 27.0], 0.0, 10.0)]),
        format!(r#"{{"op":"makeRoom","args":[{{"starter":"dome","size":[24,24,16],"frame":{}}},{{"name":"Dome"}}]}}"#, at(42.0, 10.0, 0.0)),
    ])
}

/// A hall leaning 20 degrees with three floor heights, one of them sloping.
pub(super) fn lean() -> Vec<Value> {
    let (c, s) = (20f64.to_radians().cos(), 20f64.to_radians().sin());
    let frame = format!("[{c},0,{s},0,0,1,0,0,{},0,{c},0,0,0,0,1]", -s);
    let slope = rect("p4", [-14.0, 18.0, 30.0, 26.0], 0.0, 14.0).replace(r#""floor":{"z":0,"x":0"#, r#""floor":{"z":1.4,"x":0.1"#);
    list(&[hull("[-60,-30,-40]", "[70,50,50]"), room("Hall", &frame, &[rect("p1", [-14.0, 0.0, 4.0, 18.0], 0.0, 14.0), rect("p2", [4.0, 0.0, 16.0, 18.0], 1.5, 14.0), rect("p3", [16.0, 0.0, 30.0, 18.0], 3.0, 14.0), slope])])
}

/// A cabin with a cockpit over two steps, and a bunk loft over it with a slab between.
fn split() -> Vec<Value> {
    let pieces = [
        rect("p1", [0.0, 0.0, 14.0, 12.0], 0.0, 8.5),
        rect("p2", [14.0, 0.0, 17.0, 12.0], 1.1, 9.5),
        rect("p3", [17.0, 0.0, 20.0, 12.0], 2.2, 10.5),
        rect("p4", [20.0, 0.0, 32.0, 12.0], 3.28, 11.5),
        rect("p5", [0.0, 0.0, 9.0, 12.0], 9.6, 17.0),
    ];
    list(&[hull("[-8,-8,-6]", "[40,20,24]"), room("Cabin", &at(0.0, 0.0, 0.0), &pieces)])
}

fn proves(p: &Proof) {
    let s = build(p).unwrap_or_else(|e| panic!("{}: {}", p.key, e.message));
    let faults = sound(&s).unwrap_or_else(|e| panic!("{}: {}", p.key, e.message));
    assert!(faults.is_empty(), "{}:\n{}", p.key, faults.join("\n"));
}

#[test]
fn a_cabin_a_mess_and_a_dome_are_sound() {
    proves(&Proof { key: "plain", edits: plain });
}

#[test]
fn a_leaning_hall_of_three_heights_is_sound() {
    proves(&Proof { key: "lean", edits: lean });
}

#[test]
fn floors_apart_and_over_one_another_are_sound() {
    proves(&Proof { key: "split", edits: split });
}

/// Four pieces round one point, or three with solid in the fourth place, level or leaning.
fn quarters(count: usize, deg: f64) -> Vec<Value> {
    let (c, s) = (deg.to_radians().cos(), deg.to_radians().sin());
    let frame = format!("[{c},0,{s},0,0,1,0,0,{},0,{c},0,0,0,0,1]", -s);
    let all = [[-10.0, -10.0, 0.0, 0.0], [0.0, -10.0, 10.0, 0.0], [-10.0, 0.0, 0.0, 10.0], [0.0, 0.0, 10.0, 10.0]];
    let pieces: Vec<String> = all.iter().take(count).enumerate().map(|(i, r)| rect(&format!("p{}", i + 1), *r, 0.0, 10.0)).collect();
    list(&[hull("[-30,-30,-20]", "[30,30,30]"), room("Quarters", &frame, &pieces)])
}

#[test]
fn a_corner_four_pieces_share_is_walked_and_a_solid_one_is_not() {
    for deg in [0.0, 20.0] {
        for count in [4, 3] {
            let s = after(&super::empty_ship().unwrap(), quarters(count, deg)).unwrap();
            assert_eq!(sound(&s).unwrap(), Vec::<String>::new(), "{count} pieces at {deg} degrees");
            let r = record(&s);
            let walked = s.design().parts.held(r.parts.iter().find(|p| p.job == OwnedJob::Walked).unwrap().part.unwrap()).unwrap().clone();
            let near = |x: f64, y: f64| is_inside_void(s.design(), &walked, &apply_point(&r.frame, &[x, y, 2.963]), flight_state()).unwrap();
            // Diagonally off the point: by the solid corner nobody is let nearer than the set-in, by an open one everybody is.
            assert_eq!((near(-1.0, -1.0), near(-1.0, -3.0), near(-3.0, -1.0)), (count == 4, true, true), "{count} pieces at {deg} degrees");
        }
    }
}

// ------------------------------------------------------------------ what `sound` can't see

/// A cabin alone, 12 by 16 and 10 high, its Room part, and its record.
fn cabin() -> (State, PartId, Arc<RoomRecord>) {
    let s = after(&super::empty_ship().unwrap(), list(&[hull("[-40,-40,-6]", "[40,40,30]"), r#"{"op":"makeRoom","args":[{"starter":"box","size":[12,16,10]},{"name":"Cabin"}]}"#.to_owned()])).unwrap();
    let r = record(&s);
    let part = r.parts.iter().find(|p| p.job == OwnedJob::Surfaces).and_then(|p| p.part).unwrap();
    (s, part, r)
}

fn record(s: &State) -> Arc<RoomRecord> {
    s.companion().rooms.as_ref().unwrap().rooms.values().next().unwrap().clone()
}

/// The cabin's key.
fn key(s: &State) -> String {
    s.companion().rooms.as_ref().unwrap().rooms.iter().next().unwrap().0.to_string()
}

fn mesh_of(s: &State, id: PartId) -> Arc<Mesh> {
    s.design().parts.held(id).unwrap().meshes().next().unwrap().clone()
}

pub(super) fn with_mesh(s: &State, id: PartId, m: &Arc<Mesh>) -> State {
    State::new(replace_geometry(s.design(), id, m, &ReplaceGeometryOpts::default()).unwrap().0, s.companion().clone())
}

fn normal(m: &Mesh, f: u32) -> Vec3 {
    tri_normal(&m.shape.pos.view().tris_of(m.tris(f)).next().unwrap().map(|p| *p))
}

fn reshape(s: &State, size: &str) -> State {
    after(s, edits_of(&format!(r#"[{{"op":"reshapeRoom","args":["{}",{{"starter":"box","size":{size}}}]}}]"#, key(s)))).unwrap()
}

/// The faces of a mesh with those `is` picks changed by `by`, each triangle's corners at once.
pub(super) fn changed(m: &Arc<Mesh>, is: &dyn Fn(u32) -> bool, by: &dyn Fn(&Vec3) -> Vec3) -> Arc<Mesh> {
    let mut b = MeshBuilder::new(0, 0);
    for f in 0..m.faces() {
        if !is(f) {
            b.copy_face(m, f);
            continue;
        }
        for c in m.corners(f) {
            b.corner(by(m.shape.pos.view().at(c)), *m.nrm.view().at(c), m.uv.at(c), m.trailer(c));
        }
        b.face(m.kind(f), m.attr(f), &[], None);
    }
    b.finish(None)
}

#[test]
fn a_stripe_keeps_its_width_when_its_wall_grows() {
    let (s, part, _) = cabin();
    let m = mesh_of(&s, part);
    // The wall at the far y, which looks back along -y, in three upright strips, the middle one painted: x from 1 to 2.
    let wall = (0..m.faces()).find(|f| normal(&m, *f)[1] < -0.9).unwrap();
    let paint = encode_face_attr(&FaceAttr { opacity: Some(0.5), ..decode_face_attr(m.attr(wall)).unwrap() });
    let mut b = MeshBuilder::new(0, 0);
    (0..m.faces()).filter(|f| *f != wall).for_each(|f| {
        b.copy_face(&m, f);
    });
    let n = normal(&m, wall);
    let mut tri = |t: [Vec3; 3], painted: bool| {
        // u runs along x here and v up, two feet to a texture.
        t.iter().for_each(|p| b.corner(*p, n, [-p[0] / 2.0, p[2] / 2.0], &[]));
        b.face(1, if painted { &paint } else { m.attr(wall) }, &[], None);
    };
    for (x0, x1, painted) in [(-6.0, 1.0, false), (1.0, 2.0, true), (2.0, 6.0, false)] {
        // Clockwise seen from inside the room, looking along +y with x to the right.
        let [a, c, d, e] = [[x0, 8.0, 0.0], [x0, 8.0, 10.0], [x1, 8.0, 10.0], [x1, 8.0, 0.0]];
        tri([a, c, d], painted);
        tri([a, d, e], painted);
    }
    let s = with_mesh(&s, part, &b.finish(None));
    let states = owned_states(s.design(), s.companion(), &key(&s)).unwrap();
    assert!(states.iter().all(|x| x.state == OwnedState::Follows) && states.iter().filter(|x| x.painted).count() == 1, "the painted wall is still Drydock's");

    let s = reshape(&s, "[20,16,12]");
    let now = mesh_of(&s, part);
    let stripe: Vec<Vec3> = (0..now.faces()).filter(|f| now.attr(*f) == paint).flat_map(|f| now.shape.pos.view().iter_of(now.corners(f)).copied().collect::<Vec<_>>()).collect();
    let span = |k: usize| stripe.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), p| (a.min(p[k]), b.max(p[k])));
    assert_eq!((span(0), span(2)), ((1.0, 2.0), (0.0, 12.0)), "the stripe is where it was, and as high as the wall");
    let states = owned_states(s.design(), s.companion(), &key(&s)).unwrap();
    assert!(states.iter().all(|x| x.state == OwnedState::Follows) && states.iter().filter(|x| x.painted).count() == 1, "still painted, still Drydock's");
    assert_eq!(sound(&s).unwrap(), Vec::<String>::new());
}

#[test]
fn a_wall_pushed_by_hand_stays_and_the_others_follow() {
    let (s, part, _) = cabin();
    let m = mesh_of(&s, part);
    let is_wall = |m: &Arc<Mesh>, f: u32| normal(m, f)[0] < -0.9;
    let s = with_mesh(&s, part, &changed(&m, &|f| is_wall(&m, f), &|p| add_scaled(p, &[1.0, 0.0, 0.0], 0.7)));
    let s = reshape(&s, "[12,16,13]");
    let now = mesh_of(&s, part);
    let tall = |f: u32| now.shape.pos.view().iter_of(now.corners(f)).map(|p| p[2]).fold(0.0, f64::max);
    let pushed: Vec<u32> = (0..now.faces()).filter(|f| is_wall(&now, *f)).collect();
    assert!(!pushed.is_empty() && pushed.iter().all(|f| tall(*f) == 10.0 && now.shape.pos.view().iter_of(now.corners(*f)).all(|p| p[0] == 6.7)), "the pushed wall is as the user left it");
    assert!((0..now.faces()).filter(|f| normal(&now, *f)[1].abs() > 0.9).all(|f| tall(f) == 13.0), "its neighbors are as high as the room");
    let edited: Vec<String> = owned_states(s.design(), s.companion(), &key(&s)).unwrap().into_iter().filter(|x| x.state == OwnedState::Edited).map(|x| x.key).collect();
    assert_eq!(edited, ["wall p1.1"]);
    // Handed back, it is Drydock's as if nobody had touched it.
    let back = after(&s, edits_of(&format!(r#"[{{"op":"letDrydockKeep","args":["{}","surfaces","wall p1.1"]}}]"#, key(&s)))).unwrap();
    assert_eq!(sound(&back).unwrap(), Vec::<String>::new());
    let (fresh, ..) = cabin();
    assert_eq!(bytes(&back).unwrap().1, bytes(&reshape(&fresh, "[12,16,13]")).unwrap().1);
}

#[test]
fn each_fault_of_a_hidden_part_is_named() {
    let (s, _, r) = cabin();
    let id = r.parts.iter().find(|p| p.job == OwnedJob::Walked).and_then(|p| p.part).unwrap();
    let good = mesh_of(&s, id);
    let kinds = |m: &Arc<Mesh>| -> Vec<VoidFault> { void_troubles(s.design(), s.companion(), id, m).unwrap().iter().map(|t| t.kind).collect() };
    assert_eq!(kinds(&good), []);
    assert!(signed_volume(&good) > 0.0 && mesh_tris(&good).count() == 12);
    let some = |of: &[u32]| {
        let mut b = MeshBuilder::new(0, 0);
        of.iter().for_each(|f| {
            b.copy_face(&good, *f);
        });
        b.finish(None)
    };
    assert_eq!(kinds(&some(&[0, 1, 2, 3, 4])), [VoidFault::Open]);
    assert_eq!(kinds(&reverse_facing(&good)), [VoidFault::InsideOut]);
    assert_eq!(kinds(&some(&[0, 1, 2, 3, 4, 5, 5])), [VoidFault::Coincides]);
    // One corner drawn in toward the middle bends the faces round it; the whole drawn out leaves the room.
    let corner = *good.shape.pos.view().at(0);
    let mid = [0.0, 0.0, 5.0];
    let bent = changed(&good, &|_| true, &|p| if *p == corner { lerp(p, &mid, 0.2) } else { *p });
    assert_eq!(kinds(&bent), [VoidFault::Bent]);
    assert_eq!(kinds(&changed(&good, &|_| true, &|p| [p[0] * 1.5, p[1], p[2]])), [VoidFault::OutsideRoom]);
}
