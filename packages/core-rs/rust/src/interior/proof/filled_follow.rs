// SPDX-License-Identifier: MIT
//! Rooms from a hull part go with it (keeps_to_part.rs, follow.rs): moved, turned and back to the same bytes, scaled, reshaped, joined to another, sliced and deleted; and a part that
//! can't be filled any more, whose room keeps the space it had and says so. A room is made again at the end of a step, so all of this goes through a document.

use super::following::crate_at;
use super::kit::{at, axes, door, edit_on, gaps, made, room, rooms, ship};
use super::{bytes, moved_off};
use crate::build::hull::kernel::signed_volume;
use crate::companion::index::{read_companion, write_companion};
use crate::companion::{OwnedJob, RoomRecord, Space, Walked};
use crate::format::part_types::HULL;
use crate::format::parts::PartId;
use crate::geometry::walls::{skin_distance, skin_of_faces, skin_winding};
use crate::interior::contents::reference_point;
use crate::interior::costs::hull_inset_ft;
use crate::interior::cuts::whole_of;
use crate::interior::extent::{part_bounds, piece_corners, walked_space};
use crate::interior::platforms::{host_of, platforms_in};
use crate::interior::shape::pieces_of;
use crate::js::jsmath::{cos, sin};
use crate::mesh::Mesh;
use crate::model::body_common::describe_part;
use crate::model::change::Who;
use crate::model::document::DesignDocument;
use crate::model::edit::{Command, Cx, State};
use crate::model::mat4::{apply_point, invert_affine, multiply, scaling, Mat4};
use crate::vec3::{box_of, distance, sub, Bounds, Vec3};
use std::sync::Arc;

const LO: Vec3 = [-30.0, -20.0, -15.0];
const HI: Vec3 = [30.0, 20.0, 15.0];
/// The middle of the stage's floor, of a crate on it, and of one that floats.
const STAGE: Vec3 = [6.0, 0.0, -5.0];
const ON_IT: Vec3 = [7.0, 1.0, -4.5];
const LOOSE: Vec3 = [-16.0, -8.0, 4.0];

struct Ship {
    doc: DesignDocument,
}

impl Ship {
    /// A hull part that is a box, and the room in it.
    fn new(edits: &[String]) -> Ship {
        let s = ship(LO, HI, &[]);
        let mut x = Ship { doc: DesignDocument::new(s.design().clone(), Some(s.companion().clone())).unwrap() };
        let hull = x.hulls()[0];
        x.go(&format!(r#"{{"op":"makeRoom","args":[{{"inside":{hull}}},{{"name":"Cabin"}}]}}"#));
        edits.iter().for_each(|e| drop(x.go(e)));
        x
    }

    /// The same with a stage in it, a crate on the stage, and one that floats.
    fn furnished() -> Ship {
        let stage = format!(r#"{{"op":"makeRoom","args":[{{"starter":"box","size":[8,10,9],"frame":{:?}}},{{"name":"Stage","platform":{{"in":"$Cabin"}}}}]}}"#, at(STAGE));
        Ship::new(&[stage, crate_at(ON_IT, ""), crate_at(LOOSE, "")])
    }

    /// One step, and what it said.
    #[track_caller]
    fn go(&mut self, edit: &str) -> Vec<String> {
        self.step(&[edit])
    }

    #[track_caller]
    fn step(&mut self, edits: &[&str]) -> Vec<String> {
        let l = edits.iter().map(|e| edit_on(self.s(), e)).collect();
        let moved = self.doc.apply(&Command::list(l, "Step").unwrap(), Who(0), &mut Cx::default()).unwrap_or_else(|why| panic!("{edits:?}: {}", why.message));
        moved.event.notes.clone()
    }

    /// One step: its notes, and what of them the app's status bar shows whichever tool made it.
    #[track_caller]
    fn told(&mut self, edit: &str) -> [Vec<String>; 2] {
        let e = edit_on(self.s(), edit);
        let moved = self.doc.apply(&Command::one(e), Who(0), &mut Cx::default()).unwrap_or_else(|why| panic!("{edit}: {}", why.message));
        [moved.event.notes.clone(), moved.event.warnings.iter().map(|w| w.short.clone()).collect()]
    }

    #[track_caller]
    fn put(&mut self, id: PartId, m: &Mat4) -> Vec<String> {
        self.go(&format!(r#"{{"op":"transformParts","args":[[{id}],{m:?}]}}"#))
    }

    fn s(&self) -> &State {
        self.doc.state()
    }

    fn hulls(&self) -> Vec<PartId> {
        self.s().design().parts.iter().filter(|p| p.ty == HULL).map(|p| p.id).collect()
    }

    fn cabin(&self) -> Arc<RoomRecord> {
        room(self.s(), "Cabin")
    }

    /// The part, other than a room's own, whose middle is nearest a place.
    fn thing(&self, p: &Vec3) -> PartId {
        let own: Vec<PartId> = rooms(self.s()).rooms.values().flat_map(|r| r.parts.iter().filter_map(|p| p.part).collect::<Vec<_>>()).collect();
        let far = |id: PartId| distance(&self.middle(id), p);
        self.s().design().parts.iter().filter(|p| p.ty != HULL && !own.contains(&p.id)).map(|p| p.id).min_by(|a, b| far(*a).total_cmp(&far(*b))).unwrap()
    }

    fn middle(&self, id: PartId) -> Vec3 {
        let d = self.s().design();
        reference_point(d, d.parts.held(id).unwrap()).unwrap().unwrap()
    }

    fn walked(&self, name: &str) -> Vec<Arc<Mesh>> {
        room(self.s(), name).parts.iter().filter(|p| p.job == OwnedJob::Walked).filter_map(|p| self.s().design().parts.held(p.part?)).flat_map(|p| p.meshes()).cloned().collect()
    }

    /// The box round where people can be.
    fn space(&self, name: &str) -> Bounds {
        box_of(self.walked(name).iter().flat_map(|m| m.shape.pos.view().iter())).unwrap_or_else(|| panic!("nobody can be in {name}"))
    }

    /// The middle of a room's floor in the ship, and how large its floor is.
    fn floor(&self, name: &str) -> (Vec3, [f64; 2]) {
        let r = room(self.s(), name);
        let corners: Vec<Vec3> = pieces_of(&r.seen).iter().flat_map(piece_corners).collect();
        let b = box_of(&corners).unwrap();
        (apply_point(&r.frame, &[(b.min[0] + b.max[0]) / 2.0, (b.min[1] + b.max[1]) / 2.0, b.min[2]]), [0, 1].map(|k| b.max[k] - b.min[k]))
    }

    /// The room is all of the inside of this one hull part: nowhere outside it, nowhere nearer to it than the game's step needs, and near it all round. That is asked along the room's
    /// own axes: a box that is turned has its corners farther off along the ship's.
    #[track_caller]
    fn fills(&self, name: &str, hull: PartId) {
        let r = room(self.s(), name);
        let inset = match walked_space(&r) {
            Some(Space::Filled { of, inset_ft }) if of[..] == [hull] => *inset_ft,
            _ => panic!("{name} is made from {:?}", r.walked),
        };
        assert!(!matches!(&r.seen, Space::Hull { ids, .. } if ids[..] != [hull]));
        let whole = whole_of(self.s(), hull).unwrap().unwrap();
        let skin = skin_of_faces(&whole).unwrap();
        for m in self.walked(name) {
            for p in m.shape.pos.view().iter() {
                assert!(skin_winding(&skin, p, false).abs() > 0.5, "{name} reaches out of part {hull} at {p:?}");
                assert!(skin_distance(&skin, p, f64::INFINITY) > 0.6, "{name} is too near part {hull} at {p:?}");
            }
        }
        let to = invert_affine(&r.frame).unwrap();
        let round = |l: Vec<Arc<Mesh>>| box_of(&l.iter().flat_map(|m| m.shape.pos.view().iter()).map(|p| apply_point(&to, p)).collect::<Vec<Vec3>>()).unwrap();
        let (space, part) = (round(self.walked(name)), round(vec![whole]));
        for k in 0..3 {
            assert!(space.min[k] - part.min[k] < inset + 0.4 && part.max[k] - space.max[k] < inset + 0.4, "{name} ends at {:?} to {:?}, part {hull} at {:?} to {:?}", space.min, space.max, part.min, part.max);
        }
    }

    /// Every part Drydock keeps in a room is as it made it.
    #[track_caller]
    fn all_follow(&self) {
        for (k, r) in rooms(self.s()).rooms.iter() {
            for x in crate::build::room_owned::owned_states(self.s().design(), self.s().companion(), &k.to_string()).unwrap() {
                assert_eq!(x.state, crate::build::room_owned::OwnedState::Follows, "{}: {:?} {}", r.name, x.job, x.key);
            }
        }
    }

    /// The record is read again as it was written.
    #[track_caller]
    fn is_kept(&self) {
        let text = bytes(self.s()).unwrap().1;
        let read = read_companion(&text, &Default::default()).companion;
        assert!(read.unused.as_ref().is_none_or(|u| u.rooms.is_none() && u.rooms_value.is_none()), "{text}");
        assert_eq!(write_companion(&read, None), text);
    }
}

fn hull(lo: Vec3, hi: Vec3) -> String {
    format!(r#"{{"op":"addPartOfType","args":["Hull",{{"faces":{{"shapes":[{{"shape":"box","args":[{lo:?},{hi:?}]}}]}}}}]}}"#)
}

/// A hull part made another box.
fn reshaped(id: PartId, lo: Vec3, hi: Vec3) -> String {
    format!(r#"{{"op":"replaceGeometry","args":[{id},{{"shapes":[{{"shape":"box","args":[{lo:?},{hi:?}]}}]}}]}}"#)
}

#[track_caller]
fn near(a: &Vec3, b: &Vec3) {
    assert!(distance(a, b) < 1e-6, "{a:?} isn't {b:?}");
}

#[test]
fn moved_turned_and_back() {
    let mut x = Ship::furnished();
    let id = x.hulls()[0];
    x.fills("Cabin", id);
    let (on_it, loose) = (x.thing(&ON_IT), x.thing(&LOOSE));
    let start = x.s().clone();
    let was = bytes(&start).unwrap();
    let floor = x.floor("Stage");
    // A quarter turn about the upright, and one about the ship's length, by numbers that lose nothing.
    let quarter = axes([0.0, 1.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0; 3]);
    let back = axes([0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0; 3]);
    let over = axes([0.0, 0.0, -1.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0; 3]);
    let over_back = axes([0.0, 0.0, 1.0], [0.0, 1.0, 0.0], [-1.0, 0.0, 0.0], [0.0; 3]);
    let mut all = crate::model::mat4::identity();
    for m in [at([10.0, 4.0, 6.0]), quarter, over] {
        assert_eq!(x.put(id, &m), Vec::<String>::new());
        all = multiply(&m, &all);
        x.fills("Cabin", id);
        x.all_follow();
        near(&x.floor("Stage").0, &apply_point(&all, &floor.0));
        near(&x.middle(on_it), &apply_point(&all, &ON_IT));
        near(&x.middle(loose), &apply_point(&all, &LOOSE));
        near(&[x.cabin().frame[3], x.cabin().frame[7], x.cabin().frame[11]], &apply_point(&all, &{
            let f = room(&start, "Cabin").frame;
            [f[3], f[7], f[11]]
        }));
    }
    for m in [over_back, back, at([-10.0, -4.0, -6.0])] {
        x.put(id, &m);
    }
    let now = bytes(x.s()).unwrap();
    assert!(now.0 == was.0, "the parts have other bytes: {:?}", moved_off(&start, x.s()));
    assert_eq!(now.1, was.1);

    // By any angle there and back, but for rounding.
    let turn = |deg: f64| {
        let (s, c) = (sin(deg.to_radians()), cos(deg.to_radians()));
        axes([c, s, 0.0], [-s, c, 0.0], [0.0, 0.0, 1.0], [0.0; 3])
    };
    x.put(id, &turn(33.0));
    x.fills("Cabin", id);
    x.all_follow();
    x.put(id, &turn(-33.0));
    assert_eq!(moved_off(&start, x.s()), None);
}

/// What a preview shows has gone along as well: the edit by itself, without the end of a step.
#[test]
fn a_preview_has_it_too() {
    let x = Ship::furnished();
    let (id, on_it) = (x.hulls()[0], x.thing(&ON_IT));
    let e = edit_on(x.s(), &format!(r#"{{"op":"transformParts","args":[[{id}],{:?}]}}"#, at([10.0, 4.0, 6.0])));
    let shown = Command::one(e).run(x.s(), &mut Cx::default()).unwrap().state;
    let y = Ship { doc: DesignDocument::new(shown.design().clone(), Some(shown.companion().clone())).unwrap() };
    y.fills("Cabin", id);
    y.all_follow();
    near(&y.middle(on_it), &[17.0, 5.0, 1.5]);
    near(&sub(&y.floor("Stage").0, &x.floor("Stage").0), &[10.0, 4.0, 6.0]);
}

#[test]
fn scaled_keeps_the_platforms_size() {
    let mut x = Ship::furnished();
    let id = x.hulls()[0];
    let (on_it, loose) = (x.thing(&ON_IT), x.thing(&LOOSE));
    let inset = |x: &Ship| if let Some(Space::Filled { inset_ft, .. }) = walked_space(&x.cabin()) { *inset_ft } else { panic!("no inside of a hull part") };
    let (first, floor) = (inset(&x), x.floor("Stage"));
    let size = |x: &Ship, id: PartId| part_bounds(x.s().design().parts.held(id).unwrap()).map(|b| sub(&b.max, &b.min)).unwrap();
    // A stretch along a line aslant between the ship's length and the upright.
    let aslant = {
        let n = [0.0, 0.6, 0.8];
        let mut m = crate::model::mat4::identity();
        (0..3).for_each(|i| (0..3).for_each(|j| m[4 * i + j] += 0.5 * n[i] * n[j]));
        m
    };
    let mut all = crate::model::mat4::identity();
    let mut on_stage = sub(&ON_IT, &STAGE);
    for m in [scaling(&[2.0; 3]), scaling(&[1.5, 1.0, 1.0]), aslant, scaling(&[-1.0, 1.0, 1.0])] {
        x.put(id, &m);
        // A mirror takes the stage and what stands on it as one.
        on_stage[0] *= if m[0] < 0.0 { -1.0 } else { 1.0 };
        all = multiply(&m, &all);
        x.all_follow();
        assert_eq!(inset(&x), first);
        let now = x.floor("Stage");
        near(&now.0, &apply_point(&all, &floor.0));
        near(&[now.1[0], now.1[1], 0.0], &[8.0, 10.0, 0.0]);
        // What stands on it stands where it stood on it. What floats has its place in the hull.
        near(&sub(&x.middle(on_it), &now.0), &on_stage);
        near(&x.middle(loose), &apply_point(&all, &LOOSE));
        near(&size(&x, on_it), &[1.0; 3]);
        near(&size(&x, loose), &[1.0; 3]);
        // Nothing leans for a stretch.
        let f = x.cabin().frame;
        near(&[f[2], f[6], f[10]], &[0.0, 0.0, 1.0]);
        let e = rooms(x.s());
        let stage = e.rooms.iter().find(|(_, r)| r.name == *"Stage").unwrap().0.clone();
        let cabin = host_of(&e, &stage).unwrap();
        assert_eq!((e.rooms.get(&cabin).unwrap().name.to_string(), platforms_in(&e, &cabin)), ("Cabin".to_owned(), vec![stage]));
    }
    x.is_kept();

    // Only stretched along the ship's axes it is a box still, and the space reaches all its sides.
    let mut y = Ship::furnished();
    y.put(id, &scaling(&[2.0, 1.5, 1.25]));
    y.fills("Cabin", id);
    // The whole ship: the platform grows with it, and how far people stay from the hull doesn't.
    let mut z = Ship::furnished();
    z.go(r#"{"op":"scaleShip","args":[2]}"#);
    z.fills("Cabin", id);
    z.all_follow();
    assert_eq!(inset(&z), first);
    near(&[z.floor("Stage").1[0], z.floor("Stage").1[1], 0.0], &[16.0, 20.0, 0.0]);
}

/// With gravity a thing stands on the floor, however high the hull is made.
#[test]
fn what_stands_on_the_hulls_floor_stands_on_it_scaled() {
    let mut x = Ship::new(&[r#"{"op":"setRoom","args":["$Cabin",{"gravity":[{"mode":"on","down":{"kind":"flat","dir":[0,0,-1]},"middle":"nobody","pieces":null}]}]}"#.to_owned(), crate_at([4.0, 4.0, -14.5], "")]);
    let (id, thing) = (x.hulls()[0], x.thing(&[4.0, 4.0, -14.5]));
    x.put(id, &scaling(&[1.0, 1.0, 2.0]));
    near(&x.middle(thing), &[4.0, 4.0, -29.5]);
}

#[test]
fn pushed_is_worked_out_again() {
    let mut x = Ship::furnished();
    let id = x.hulls()[0];
    let (floor, loose, before) = (x.floor("Stage"), x.thing(&LOOSE), x.space("Cabin"));
    let m = x.s().design().parts.held(id).unwrap().meshes().next().unwrap().clone();
    let side: Vec<u32> = (0..m.faces()).filter(|f| m.corners(*f).all(|c| m.shape.pos.view().at(c)[0] == HI[0])).collect();
    x.go(&format!(r#"{{"op":"pushPull","args":[{id},{{"faces":{side:?}}},{{"distance":12}}]}}"#));
    x.fills("Cabin", id);
    x.all_follow();
    assert!((x.space("Cabin").max[0] - before.max[0] - 12.0).abs() < 0.2, "{:?}", x.space("Cabin"));
    // Nothing in it moved.
    near(&x.floor("Stage").0, &floor.0);
    near(&x.middle(loose), &LOOSE);
    // One step, taken back whole.
    x.doc.undo();
    assert_eq!(x.space("Cabin"), before);
    x.fills("Cabin", id);
}

#[test]
fn united_with_another() {
    let more = hull([20.0, -12.0, -10.0], [50.0, 12.0, 10.0]);
    // Into its own part, and its own part into the other.
    for own_stays in [true, false] {
        let mut x = Ship::new(&[more.clone()]);
        let (own, other) = (x.hulls()[0], x.hulls()[1]);
        let (into, by) = if own_stays { (own, other) } else { (other, own) };
        let before = x.space("Cabin");
        x.go(&format!(r#"{{"op":"cutPart","args":[{into},{{"part":{by}}},{{"mode":"union","keepCutter":false}}]}}"#));
        assert_eq!(x.hulls(), [into]);
        x.fills("Cabin", into);
        x.all_follow();
        x.is_kept();
        assert!(x.space("Cabin").max[0] > before.max[0] + 15.0);
        // It goes with that one from then on.
        let at_first = x.space("Cabin");
        x.put(into, &at([0.0, 0.0, 5.0]));
        near(&sub(&x.space("Cabin").min, &at_first.min), &[0.0, 0.0, 5.0]);
        x.doc.undo();
        x.doc.undo();
        x.fills("Cabin", own);
    }
}

/// Two parts with a room each, made one: neither room is lost, and no two are made from one part.
#[test]
fn two_rooms_whose_parts_are_united() {
    let mut x = Ship::new(&[hull([20.0, -12.0, -10.0], [50.0, 12.0, 10.0])]);
    let (own, other) = (x.hulls()[0], x.hulls()[1]);
    x.go(&format!(r#"{{"op":"makeRoom","args":[{{"inside":{other}}},{{"name":"Annex"}}]}}"#));
    let notes = x.go(&format!(r#"{{"op":"cutPart","args":[{own},{{"part":{other}}},{{"mode":"union","keepCutter":false}}]}}"#));
    // The other room's space is cut out of its own.
    assert!(matches!(walked_space(&x.cabin()), Some(Space::Filled { of, .. }) if of[..] == [own]) && !x.walked("Cabin").is_empty());
    assert!(!x.walked("Annex").is_empty() && !matches!(walked_space(&room(x.s(), "Annex")), Some(Space::Filled { .. })));
    assert!(notes.iter().any(|n| n.contains("Annex")), "{notes:?}");
    x.is_kept();
}

#[test]
fn sliced_keeps_the_half_with_its_place() {
    let mut x = Ship::new(&[]);
    let id = x.hulls()[0];
    let r = x.cabin();
    let Space::Hull { at: place, .. } = &r.seen else { panic!("it is seen as the hull") };
    let place = apply_point(&r.frame, place);
    // The room's place is in the half that becomes a part of its own.
    let way = if place[0] >= 0.0 { 1.0 } else { -1.0 };
    let cut = [place[0] - 8.0 * way, 0.0, 0.0];
    let new = PartId(x.s().design().parts.iter().map(|p| p.id.0).max().unwrap() + 1);
    let slice = |id: PartId, way: f64| format!(r#"{{"op":"slicePart","args":[{id},{{"point":{cut:?},"normal":[{way:?},0,0]}}]}}"#);
    x.step(&[&format!(r#"{{"op":"duplicatePart","args":[{id}]}}"#), &slice(id, way), &slice(new, -way)]);
    assert_eq!(x.hulls().len(), 2);
    x.fills("Cabin", new);
    x.all_follow();
    x.is_kept();
    // The other half goes without it.
    let before = x.space("Cabin");
    x.put(id, &at([-40.0 * way, 0.0, 0.0]));
    assert_eq!(x.space("Cabin"), before);

    // Where the room's own part keeps the place, it stays with it.
    let mut y = Ship::new(&[]);
    y.step(&[&format!(r#"{{"op":"duplicatePart","args":[{id}]}}"#), &slice(id, -way), &slice(new, way)]);
    y.fills("Cabin", id);
}

#[test]
fn deleted_keeps_the_parts_and_says_so() {
    // One hull round it all, which is no other half of the part that goes.
    let mut x = Ship::new(&[hull([-90.0; 3], [90.0; 3])]);
    let id = x.hulls()[0];
    let before = bytes(x.s()).unwrap();
    let was = x.walked("Cabin");
    let notes = x.go(&format!(r#"{{"op":"deletePart","args":[{id}]}}"#));
    assert!(notes.iter().any(|n| n.contains("Cabin")), "{notes:?}");
    let r = x.cabin();
    let Walked::Space(space) = &r.walked else { panic!("{:?}", r.walked) };
    let Space::Parts(ids) = &**space else { panic!("{space:?}") };
    let own: Vec<PartId> = r.parts.iter().filter(|p| p.job == OwnedJob::Walked && p.users).filter_map(|p| p.part).collect();
    assert_eq!((ids, was.len()), (&own, own.len()));
    let now = x.walked("Cabin");
    assert!(was.iter().zip(&now).all(|(a, b)| a.shape.pos.view().iter().eq(b.shape.pos.view().iter())), "the parts it had are as they were");
    x.is_kept();
    // It is a room as any now, and moves.
    x.go(&format!(r#"{{"op":"moveRooms","args":[["$Cabin"],{:?}]}}"#, at([3.0, 0.0, 0.0])));
    assert_eq!(x.walked("Cabin").len(), was.len());
    x.doc.undo();
    x.doc.undo();
    assert!(bytes(x.s()).unwrap() == before);
}

#[test]
fn what_cannot_be_filled_keeps_the_space_and_says_so() {
    let mut x = Ship::furnished();
    let id = x.hulls()[0];
    let was = x.walked("Cabin");
    let same = |x: &Ship| {
        let now = x.walked("Cabin");
        now.len() == was.len() && was.iter().zip(&now).all(|(a, b)| a.shape.pos.view().iter().eq(b.shape.pos.view().iter()))
    };
    // Too low for anybody.
    let flat = reshaped(id, [-30.0, -20.0, -1.0], [30.0, 20.0, 1.0]);
    let part = describe_part(x.s().design().parts.held(id).unwrap());
    let notes = x.go(&flat);
    assert!(notes.iter().any(|n| n.contains("Cabin") && n.contains(&part)), "{notes:?}");
    assert!(signed_volume(x.s().design().parts.held(id).unwrap().meshes().next().unwrap()) < 5000.0, "the hull is as it was asked for");
    assert!(same(&x) && matches!(walked_space(&x.cabin()), Some(Space::Filled { of, .. }) if of[..] == [id]));
    x.is_kept();
    // It still goes along.
    x.put(id, &at([0.0, 0.0, 7.0]));
    assert!(x.walked("Cabin").iter().zip(&was).all(|(a, b)| a.shape.pos.view().iter().zip(b.shape.pos.view().iter()).all(|(p, q)| distance(p, &[q[0], q[1], q[2] + 7.0]) < 1e-9)));
    x.put(id, &at([0.0, 0.0, -7.0]));
    // Large enough again, it is filled again.
    x.go(&reshaped(id, LO, HI));
    x.fills("Cabin", id);
    x.all_follow();
}

/// Walls are copied from the hull, so a room whose part has become too complex for a walkable space gets them all the same, and keeps the space it had.
#[test]
fn a_part_too_complex_to_fill_still_gives_inner_walls() {
    let mut x = Ship::new(&[]);
    let id = x.hulls()[0];
    // Three arms of 100 ft from one middle, their ends round.
    let mut o: Vec<[f64; 2]> = vec![];
    for arm in 0..3 {
        let a = f64::from(arm) * 120f64.to_radians();
        let place = |x: f64, y: f64| [x * cos(a) - y * sin(a), x * sin(a) + y * cos(a)];
        o.extend((0..=48).map(|i| (f64::from(i) * 3.75 - 90.0).to_radians()).map(|t| place(100.0 + 6.0 * cos(t), 6.0 * sin(t))));
        o.push(place(6.0 / 60f64.to_radians().tan(), 6.0));
    }
    let notes = x.go(&format!(r#"{{"op":"replaceGeometry","args":[{id},{{"shapes":[{{"shape":"extrude","args":[{o:?},0,12,"z"]}}]}}]}}"#));
    assert!(notes.iter().any(|n| n.contains("too complex")), "{notes:?}");
    let was = x.walked("Cabin");
    x.go(r#"{"op":"setRoom","args":["$Cabin",{"innerWalls":true}]}"#);
    let cabin = x.cabin();
    let Space::Parts(walls) = &cabin.seen else { panic!("no inner walls") };
    assert!(x.s().design().parts.held(walls[0]).is_some_and(|p| p.meshes().next().is_some_and(|m| m.faces() > 100)));
    let now = x.walked("Cabin");
    assert!(now.len() == was.len() && was.iter().zip(&now).all(|(a, b)| a.shape.pos.view().iter().eq(b.shape.pos.view().iter())), "the space is another");
}

/// A part made so low that nobody has room at the distance the room keeps from the hull: people come nearer it, and the room stays.
#[test]
fn a_part_made_small_keeps_its_room() {
    let mut x = Ship::new(&[]);
    let id = x.hulls()[0];
    x.go(&reshaped(id, [-30.0, -20.0, -2.0], [30.0, 20.0, 2.0]));
    x.fills("Cabin", id);
    x.all_follow();
    assert!(matches!(walked_space(&x.cabin()), Some(Space::Filled { inset_ft, .. }) if (*inset_ft - hull_inset_ft(4.0)).abs() < 0.01));
}

/// Walls copied from the hull are copied again when it is reshaped, with the doorway through them, and stretched with it when it is.
#[test]
fn inner_walls_go_with_the_hull() {
    let mut x = with_hallway();
    let id = x.hulls()[0];
    x.go(r#"{"op":"setRoom","args":["$Cabin",{"innerWalls":true}]}"#);
    let walls = |x: &Ship| if let Space::Parts(ids) = &x.cabin().seen { x.s().design().parts.held(ids[0]).unwrap().clone() } else { panic!("no inner walls") };
    let fit = |x: &Ship| {
        let (a, b) = (part_bounds(&walls(x)).unwrap(), part_bounds(x.s().design().parts.held(id).unwrap()).unwrap());
        distance(&a.min, &b.min) < 0.5 && distance(&a.max, &b.max) < 0.5
    };
    let holes = |x: &Ship| crate::geometry::voids::open_edges(walls(x).meshes().next().unwrap()).len();
    assert!(fit(&x) && holes(&x) > 0, "fit={} holes={}", fit(&x), holes(&x));
    x.go(&reshaped(id, [-50.0, -20.0, -15.0], [30.0, 20.0, 25.0]));
    assert!(fit(&x) && holes(&x) > 0, "fit={} holes={}", fit(&x), holes(&x));
    assert_eq!(gaps(x.s()), [None; 2]);
    x.fills("Cabin", id);
    let notes = x.put(id, &[1.0, 0.0, 0.0, 0.0, 0.0, 1.5, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]);
    assert!(fit(&x), "{notes:?}");
}

/// Paint on inner walls goes when their hull part is reshaped, when they are turned off and when their room is deleted. Each step says so, and the app shows it by itself but for the second, about which it asks
/// first. Of walls that nobody painted there is nothing to say.
#[test]
fn paint_on_inner_walls_never_goes_without_a_word() {
    let set = |on: bool| format!(r#"{{"op":"setRoom","args":["$Cabin",{{"innerWalls":{on}}}]}}"#);
    for painted in [false, true] {
        for (what, shown) in [("reshaped", true), ("off", false), ("deleted", true)] {
            let mut x = Ship::new(&[set(true)]);
            let r = x.cabin();
            let Space::Parts(ids) = &r.seen else { panic!("no inner walls") };
            if painted {
                x.go(&format!(r#"{{"op":"setFaceAttributes","args":[{},"all",{{"colorTheme":5}}]}}"#, ids[0]));
            }
            let edit = match what {
                "reshaped" => reshaped(x.hulls()[0], [-50.0, -20.0, -15.0], [30.0, 20.0, 25.0]),
                "off" => set(false),
                _ => r#"{"op":"removeRoom","args":["$Cabin"]}"#.to_owned(),
            };
            let [notes, short] = x.told(&edit);
            assert_eq!(notes.iter().any(|n| n.contains("the paint on ") && n.contains("Undo brings it back")), painted, "{what}: {notes:?}");
            assert_eq!(short.iter().any(|n| n.contains("paint on the inner walls") && n.contains("Cabin")), painted && shown, "{what}: {short:?}");
        }
    }
}

#[test]
fn a_neighbor_changed() {
    let beam = hull([10.0, -30.0, -2.0], [14.0, 30.0, 2.0]);
    let mut x = Ship::new(&[beam]);
    let (id, beam) = (x.hulls()[0], x.hulls()[1]);
    let stops = |x: &Ship| -> Vec<Bounds> {
        let r = x.cabin();
        r.parts.iter().filter(|p| p.job == OwnedJob::Solid).filter_map(|p| part_bounds(x.s().design().parts.held(p.part?)?)).collect()
    };
    let reach = |x: &Ship| stops(x).iter().fold([f64::INFINITY, f64::NEG_INFINITY], |m, b| [m[0].min(b.min[0]), m[1].max(b.max[0])]);
    assert!(stops(&x).len() == 1 && distance(&[reach(&x)[0], reach(&x)[1], 0.0], &[10.0, 14.0, 0.0]) < 0.2, "{:?}", stops(&x));
    // What stops people at it goes where it goes, and goes with it.
    x.put(beam, &at([-20.0, 0.0, 0.0]));
    assert!(distance(&[reach(&x)[0], reach(&x)[1], 0.0], &[-10.0, -6.0, 0.0]) < 0.2, "{:?}", stops(&x));
    x.put(beam, &at([200.0, 0.0, 0.0]));
    assert!(stops(&x).is_empty());
    x.put(beam, &at([-180.0, 0.0, 0.0]));
    assert_eq!(stops(&x).len(), 1);
    x.go(&format!(r#"{{"op":"deletePart","args":[{beam}]}}"#));
    assert!(stops(&x).is_empty());
    x.fills("Cabin", id);

    // A room in a part that runs into this one gives way to it, and has its space back when that is gone.
    let mut y = Ship::new(&[hull([20.0, -12.0, -10.0], [60.0, 12.0, 10.0])]);
    let (id, other) = (y.hulls()[0], y.hulls()[1]);
    y.go(&format!(r#"{{"op":"makeRoom","args":[{{"inside":{other}}},{{"name":"Annex"}}]}}"#));
    let short = y.space("Annex");
    assert!(short.min[0] > y.space("Cabin").max[0], "{short:?}");
    y.go(&reshaped(id, LO, [10.0, 20.0, 15.0]));
    y.fills("Annex", other);
    y.go(&reshaped(id, LO, HI));
    near(&y.space("Annex").min, &short.min);
}

/// A ship with a room beside the hull part, and a hallway from one to the other.
fn with_hallway() -> Ship {
    let (from, to) = (door([30.0, 0.0, -5.0], [-1.0, 0.0, 0.0], [0.0, 0.0, 1.0]), door([60.0, 0.0, -5.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]));
    let hallway = format!(r#"{{"op":"addCorridor","args":[{{"join":[{from:?},{to:?}],"rooms":["$Cabin","$East"],"width":6.5,"height":9,"name":"Hallway"}}]}}"#);
    Ship::new(&[made("box", "East", [14.0, 16.0, 10.0], &at([67.0, 0.0, -5.0])), hallway])
}

fn legs(x: &Ship) -> usize {
    if let Space::Run(run) = &room(x.s(), "Hallway").seen { run.legs.len() } else { 0 }
}

#[test]
fn a_hallway_bends_after_it() {
    let mut x = with_hallway();
    let id = x.hulls()[0];
    assert_eq!((gaps(x.s()), legs(&x)), (vec![None; 2], 1));
    let start = x.s().clone();
    for by in [[0.0, 4.0, 0.0], [-9.0, 0.0, 0.0], [3.0, -6.0, 0.0]] {
        x.put(id, &at(by));
        assert_eq!(gaps(x.s()), [None; 2], "{by:?}");
        assert_eq!(legs(&x) > 1, by[1] != 0.0, "{by:?}");
        x.fills("Cabin", id);
        x.all_follow();
        near(&{ let f = room(x.s(), "East").frame; [f[3], f[7], f[11]] }, &[67.0, 0.0, -5.0]);
        x.put(id, &at(by.map(|v| -v)));
        assert_eq!((gaps(x.s()), legs(&x), moved_off(&start, x.s())), (vec![None; 2], 1, None), "{by:?} and back");
    }
}

/// A doorway keeps its size in a hull made larger, at the place it has on it, and the hull has the one hole.
#[test]
fn a_doorway_keeps_its_size_in_a_larger_hull() {
    let mut x = with_hallway();
    let id = x.hulls()[0];
    let hole = |x: &Ship| {
        let (cut, whole) = (x.s().design().parts.held(id).unwrap().meshes().next().unwrap().clone(), whole_of(x.s(), id).unwrap().unwrap());
        let area = |m: &Arc<Mesh>| crate::geometry::rasterise::mesh_tris(m).map(|t| crate::vec3::length(&crate::vec3::cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0]))) / 2.0).sum::<f64>();
        area(&whole) - area(&cut)
    };
    let was = hole(&x);
    assert!(was > 30.0, "the hull has a hole of {was} square feet");
    // About a place on the hallway's floor, so that it stays level.
    x.put(id, &[1.25, 0.0, 0.0, 0.0, 0.0, 1.25, 0.0, 0.0, 0.0, 0.0, 1.25, 1.25, 0.0, 0.0, 0.0, 1.0]);
    assert_eq!(gaps(x.s()), [None; 2]);
    assert!((hole(&x) - was).abs() < 0.01, "{} square feet, not {was}", hole(&x));
    x.fills("Cabin", id);
    x.all_follow();
}

/// Inner walls still reline when a hull edit leaves filled() returning Narrow (too low to walk).
#[test]
fn relines_inner_walls_even_when_filled_fails() {
    let mut x = Ship::new(&[r#"{"op":"setRoom","args":["$Cabin",{"innerWalls":true}]}"#.to_owned()]);
    let id = x.hulls()[0];
    let lining_id = match &x.cabin().seen {
        Space::Parts(ids) => ids[0],
        _ => panic!("expected inner walls"),
    };
    let notes = x.go(&reshaped(id, [-30.0, -20.0, -1.0], [30.0, 20.0, 1.0]));
    assert!(notes.iter().any(|n| n.contains("Cabin")), "{notes:?}");
    let wall_box = part_bounds(x.s().design().parts.held(lining_id).unwrap()).unwrap();
    let hull_box = part_bounds(x.s().design().parts.held(id).unwrap()).unwrap();
    assert!((wall_box.max[2] - hull_box.max[2]).abs() < 0.5 && (wall_box.min[2] - hull_box.min[2]).abs() < 0.5, "wall_box={wall_box:?}, hull_box={hull_box:?}");
}

/// Detaching inner walls flips them to Custom while preserving header.group, and hull edits leave them untouched.
#[test]
fn custom_lining_is_left_alone_on_hull_edit() {
    let mut x = Ship::new(&[r#"{"op":"setRoom","args":["$Cabin",{"innerWalls":true}]}"#.to_owned()]);
    let id = x.hulls()[0];
    let lining_id = match &x.cabin().seen {
        Space::Parts(ids) => ids[0],
        _ => panic!("expected inner walls"),
    };
    let group_before = crate::build::rooms::group_text(x.s().design().parts.held(lining_id).unwrap());
    let bounds_before = part_bounds(x.s().design().parts.held(lining_id).unwrap()).unwrap();
    x.go(&format!(r#"{{"op":"detachRoomPart","args":["$Cabin",{lining_id}]}}"#));
    let group_after = crate::build::rooms::group_text(x.s().design().parts.held(lining_id).unwrap());
    assert_eq!(group_after, group_before, "detach must preserve header.group");
    let notes = x.go(&reshaped(id, [-50.0, -20.0, -15.0], [30.0, 20.0, 25.0]));
    let bounds_after = part_bounds(x.s().design().parts.held(lining_id).unwrap()).unwrap();
    assert!(distance(&bounds_before.min, &bounds_after.min) < 1e-6 && distance(&bounds_before.max, &bounds_after.max) < 1e-6, "custom lining must not move on hull edit");
    assert!(notes.iter().any(|n| n.contains("Regenerate Inner Walls")), "{notes:?}");
}

/// Painted inner walls remain Auto (Follows, painted: true) until geometry is edited or detached.
#[test]
fn painted_lining_stays_auto_until_geometry_edited_or_detached() {
    let mut x = Ship::new(&[r#"{"op":"setRoom","args":["$Cabin",{"innerWalls":true}]}"#.to_owned()]);
    let lining_id = match &x.cabin().seen {
        Space::Parts(ids) => ids[0],
        _ => panic!("expected inner walls"),
    };
    let key = x.s().companion().rooms.as_ref().unwrap().rooms.iter().find(|(_, r)| r.name == "Cabin").unwrap().0.to_string();
    x.go(&format!(r#"{{"op":"setFaceAttributes","args":[{lining_id},"all",{{"colorTheme":5}}]}}"#));
    let states = crate::build::room_owned::owned_states(x.s().design(), x.s().companion(), &key).unwrap();
    let row = states.iter().find(|s| s.job == OwnedJob::Lining && s.part == Some(lining_id)).expect("lining owned state");
    assert_eq!(row.state, crate::build::room_owned::OwnedState::Follows);
    assert!(row.painted, "painted lining must report painted=true");
    // Now move a vertex on the lining mesh; ownership must flip to Edited.
    let p0 = *x.s().design().parts.held(lining_id).unwrap().meshes().next().unwrap().shape.pos.view().iter().next().unwrap();
    x.go(&format!(r#"{{"op":"moveElements","args":[{lining_id},{{"points":[{p0:?}]}},{:?}]}}"#, at([0.5, 0.0, 0.0])));
    let states = crate::build::room_owned::owned_states(x.s().design(), x.s().companion(), &key).unwrap();
    let row = states.iter().find(|s| s.job == OwnedJob::Lining && s.part == Some(lining_id)).expect("lining owned state after edit");
    assert_eq!(row.state, crate::build::room_owned::OwnedState::Edited);
}

/// regenerateInnerWalls works on a drawn room inside a hull without replacing r.seen, and resets detached Hull Interior lining to Auto.
#[test]
fn regenerate_inner_walls_on_drawn_room_keeps_seen_intact() {
    // 1. Drawn box room inside a larger closed hull.
    let s = ship(LO, HI, &[]);
    let mut x = Ship { doc: DesignDocument::new(s.design().clone(), Some(s.companion().clone())).unwrap() };
    let hull_id = x.hulls()[0];
    x.go(r#"{"op":"makeRoom","args":[{"starter":"box","size":[12,12,10]},{"name":"Box"}]}"#);
    x.go(&format!(r#"{{"op":"regenerateInnerWalls","args":["$Box",{{"hull":{hull_id}}}]}}"#));
    let box_rec = room(x.s(), "Box");
    assert!(matches!(box_rec.seen, Space::Pieces(_)), "drawn room must keep Space::Pieces");
    let lining = box_rec.parts.iter().find(|p| p.job == OwnedJob::Lining && p.key == "lining").expect("lining owned part");
    assert!(!lining.users);
    assert_eq!(box_rec.extra.as_ref().and_then(|e| e.get("liningHull")).and_then(|v| match v { crate::wire::Value::Num(n) => Some(PartId(*n as u16)), _ => None }), Some(hull_id));
    assert!(lining.part.and_then(|id| x.s().design().parts.held(id)).is_some());

    // 2. Detached lining on a Hull Interior resets back to Auto (users: false) and warns when painted.
    let mut y = Ship::new(&[r#"{"op":"setRoom","args":["$Cabin",{"innerWalls":true}]}"#.to_owned()]);
    let lining_id = match &y.cabin().seen {
        Space::Parts(ids) => ids[0],
        _ => panic!("expected inner walls"),
    };
    y.go(&format!(r#"{{"op":"setFaceAttributes","args":[{lining_id},"all",{{"colorTheme":5}}]}}"#));
    y.go(&format!(r#"{{"op":"detachRoomPart","args":["$Cabin",{lining_id}]}}"#));
    let notes = y.go(r#"{"op":"regenerateInnerWalls","args":["$Cabin"]}"#);
    assert!(notes.iter().any(|n| n.contains("paint") && n.contains("Undo brings it back")), "{notes:?}");
    let cabin = y.cabin();
    let lining_entry = cabin.parts.iter().find(|p| p.job == OwnedJob::Lining && p.key == "lining").expect("cabin lining entry");
    assert!(!lining_entry.users, "regenerate must reset lining to Auto");
}

/// removeRoom with explicit parts: false keeps painted inner wall Mesh intact while deleting RoomRecord and managed void/light.
#[test]
fn remove_room_parts_false_keeps_painted_inner_wall_mesh() {
    let mut x = Ship::new(&[r#"{"op":"setRoom","args":["$Cabin",{"innerWalls":true}]}"#.to_owned()]);
    let lining_id = match &x.cabin().seen {
        Space::Parts(ids) => ids[0],
        _ => panic!("expected inner walls"),
    };
    let void_id = x.cabin().parts.iter().find(|p| p.job == OwnedJob::Walked).and_then(|p| p.part).unwrap();
    x.go(&format!(r#"{{"op":"setFaceAttributes","args":[{lining_id},"all",{{"colorTheme":5}}]}}"#));
    let attr_before = x.s().design().parts.held(lining_id).unwrap().meshes().next().unwrap().attr(0).to_vec();
    let notes = x.go(r#"{"op":"removeRoom","args":["$Cabin",{"parts":false}]}"#);
    assert!(x.s().companion().rooms.as_ref().is_none_or(|e| e.rooms.is_empty()), "room record must be deleted");
    assert!(x.s().design().parts.held(void_id).is_none(), "managed void must be deleted");
    let kept = x.s().design().parts.held(lining_id).expect("inner wall Mesh must survive parts: false");
    assert_eq!(kept.meshes().next().unwrap().attr(0), attr_before.as_slice(), "paint must remain intact");
    assert!(!notes.iter().any(|n| n.contains("paint on the inner walls") && n.contains("gone")), "{notes:?}");
}

/// Omitted opts.parts on removeRoom keeps detached/custom inner wall meshes while still deleting unpainted Auto ones.
#[test]
fn remove_room_omitted_parts_keeps_custom_lining_and_deletes_auto_lining() {
    // 1. Detached/custom lining survives omitted opts.parts.
    let mut x = Ship::new(&[r#"{"op":"setRoom","args":["$Cabin",{"innerWalls":true}]}"#.to_owned()]);
    let lining_id = match &x.cabin().seen {
        Space::Parts(ids) => ids[0],
        _ => panic!("expected inner walls"),
    };
    x.go(&format!(r#"{{"op":"detachRoomPart","args":["$Cabin",{lining_id}]}}"#));
    x.go(r#"{"op":"removeRoom","args":["$Cabin"]}"#);
    assert!(x.s().design().parts.held(lining_id).is_some(), "detached custom inner wall must survive omitted opts.parts");

    // 2. Unpainted Auto lining is still deleted when opts.parts is omitted.
    let mut y = Ship::new(&[r#"{"op":"setRoom","args":["$Cabin",{"innerWalls":true}]}"#.to_owned()]);
    let auto_lining_id = match &y.cabin().seen {
        Space::Parts(ids) => ids[0],
        _ => panic!("expected inner walls"),
    };
    y.go(r#"{"op":"removeRoom","args":["$Cabin"]}"#);
    assert!(y.s().design().parts.held(auto_lining_id).is_none(), "unpainted Auto inner wall must be deleted when opts.parts is omitted");
}
