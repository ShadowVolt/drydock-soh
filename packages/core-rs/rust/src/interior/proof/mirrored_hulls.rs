// SPDX-License-Identifier: MIT
//! A hull part with a room in it, mirrored by itself: all there is in the room and in its walls is mirrored with it (follow.rs `insides_turned_over`). What that has to give is what comes out
//! when everything is picked and mirrored, so the two are compared, part by part.

use super::kit::{at, axes, door, edit_on, ends, gaps, holding, links, made, room, rooms, ship};
use super::{bytes, moved_off};
use crate::build::path_frames::col;
use crate::build::room_owned::{owned_states, OwnedState};
use crate::companion::drop::solid_object;
use crate::companion::{RoomLinkKind, Space};
use crate::format::part_types::{BARRIER, DOOR, HULL, ROOM_VOID};
use crate::format::parts::{part_type_name, Part, PartId};
use crate::interior::extent::part_bounds;
use crate::js::jsmath::{cos, sin};
use crate::model::bodies::path_ends;
use crate::model::change::Who;
use crate::model::document::DesignDocument;
use crate::model::edit::{Command, Cx, State};
use crate::model::mat4::{multiply, scaling, Mat4};
use crate::vec3::{add_scaled, box_of, distance, Vec3};
use std::sync::Arc;

const UP: Vec3 = [0.0, 0.0, 1.0];
const HULL_PART: PartId = PartId(1);

struct Ship {
    doc: DesignDocument,
}

impl Ship {
    /// A hull part that is a box, 60 by 40 and 30 high, and the room in it, with gravity.
    fn new(more: &[String]) -> Ship {
        let s = ship([-30.0, -20.0, -15.0], [30.0, 20.0, 15.0], &[]);
        let mut x = Ship { doc: DesignDocument::new(s.design().clone(), Some(s.companion().clone())).unwrap() };
        x.go(r#"{"op":"makeRoom","args":[{"inside":1},{"name":"Cabin","gravity":[{"mode":"on","down":{"kind":"flat","dir":[0,0,-1]},"middle":"nobody","pieces":null}]}]}"#);
        more.iter().for_each(|e| drop(x.go(e)));
        x
    }

    /// The same with one of everything that goes through its walls or from floor to floor, and none of it the same on both its sides: a door, a window, an opening in the floor and an entrance,
    /// two platforms with stairs from one to the other and a ladder down; and things that stand in it.
    fn furnished() -> Ship {
        let low = made("box", "Low", [8.0, 10.0, 7.0], &at([-14.0, 0.0, -9.0])).replace(r#"{"name":"Low"}"#, r#"{"name":"Low","platform":{"in":"$Cabin"}}"#);
        let high = format!(
            r#"{{"op":"makeRoom","args":[{{"seen":{{"kind":"pieces","pieces":[{{"id":"p1","outline":{},"floor":{{"z":0,"x":0,"y":0}},"ceiling":{{"z":7,"x":0,"y":0}}}}]}},"frame":{:?}}},{{"name":"High","platform":{{"in":"$Cabin"}}}}]}}"#,
            line(&[[-4.0, -5.0], [6.0, -5.0], [6.0, 1.0], [1.0, 1.0], [1.0, 5.0], [-4.0, 5.0]]),
            at([0.0, 0.0, -5.0])
        );
        let mut x = Ship::new(&[
            low,
            high,
            r#"{"op":"addSteps","args":[{"kind":"stairs","from":{"room":"$Low","at":[-10,1,-9]},"to":{"room":"$High","at":[-4,1,-5]},"width":4}]}"#.to_owned(),
            r#"{"op":"addSteps","args":[{"kind":"ladder","from":{"room":"$Cabin","at":[-14,7,-15]},"to":{"room":"$Low","at":[-14,4,-9]}}]}"#.to_owned(),
            joint("door", &door([-30.0, -10.0, -14.0], [1.0, 0.0, 0.0], UP), &[[-2.0, 0.0], [2.0, 0.0], [2.0, 7.0], [-2.0, 7.0]]),
            joint("window", &door([15.0, 20.0, 0.0], [0.0, -1.0, 0.0], UP), &[[-2.0, 0.0], [4.0, 0.0], [1.0, 3.0], [-1.0, 3.0]]),
            joint("opening", &at([15.0, -10.0, -15.0]), &[[-1.0, -2.0], [4.0, -2.0], [4.0, 3.0], [-1.0, 3.0]]),
            format!(r#"{{"op":"addEntrance","args":[{{"room":"$Cabin","at":{:?},"outline":{}}},{{"by":"none"}}]}}"#, door([30.0, 8.0, -14.0], [-1.0, 0.0, 0.0], UP), line(&[[-2.0, 0.0], [2.0, 0.0], [2.0, 7.0], [-2.0, 7.0]])),
            r#"{"op":"addPartOfType","args":["StationHelm",{"at":[20,-14,-15],"facing":[1,0,0]}]}"#.to_owned(),
            r#"{"op":"addPartOfType","args":["Mesh",{"faces":{"shapes":[{"shape":"box","args":[[3,-4,-5],[5,-2,-4]]}]}}]}"#.to_owned(),
        ]);
        // What stops people at the crate, and a screen that hangs on it.
        let crate_ = x.s().design().parts.iter().last().unwrap().id;
        x.go(&format!(r#"{{"op":"setSolid","args":[[{crate_}],"block"]}}"#));
        x.go(&format!(r#"{{"op":"addUse","args":["$High",{{"kind":"screen","type":"StatusAlert","at":{:?},"attachTo":{crate_}}}]}}"#, door([4.0, -4.0, -4.5], [0.0, -1.0, 0.0], UP)));
        assert_eq!(gaps(x.s()), [None; 6]);
        x
    }

    /// One step, and what it said.
    #[track_caller]
    fn go(&mut self, edit: &str) -> Vec<String> {
        let e = edit_on(self.s(), edit);
        let moved = self.doc.apply(&Command::one(e), Who(0), &mut Cx::default()).unwrap_or_else(|why| panic!("{edit}: {}", why.message));
        moved.event.notes.clone()
    }

    #[track_caller]
    fn put(&mut self, ids: &[PartId], m: &Mat4) -> Vec<String> {
        let ids: Vec<String> = ids.iter().map(PartId::to_string).collect();
        self.go(&format!(r#"{{"op":"transformParts","args":[[{}],{m:?}]}}"#, ids.join(",")))
    }

    fn s(&self) -> &State {
        self.doc.state()
    }

    /// The same ship with its hull part mirrored, and with everything mirrored.
    #[track_caller]
    fn both(s: &State, picked: &[PartId], m: &Mat4) -> [(Ship, Vec<String>); 2] {
        let all: Vec<PartId> = s.design().parts.iter().map(|p| p.id).collect();
        [picked, &all[..]].map(|ids| {
            let mut x = Ship { doc: DesignDocument::new(s.design().clone(), Some(s.companion().clone())).unwrap() };
            let notes = x.put(ids, m);
            (x, notes)
        })
    }

    /// What stops people at the crate is where the crate is.
    #[track_caller]
    fn stops_at_the_crate(&self, what: &str) {
        let l = stops(self.s());
        assert_eq!(l.len(), 1, "{what}");
        let [a, b] = [l[0].0, l[0].1].map(|id| part_bounds(self.s().design().parts.held(id).unwrap()).unwrap());
        assert!(distance(&a.min, &b.min) < 0.01 && distance(&a.max, &b.max) < 0.01, "{what}: the block is at {:?}, the crate at {:?}", a.min, b.min);
    }

    /// Every part Drydock keeps is as it made it.
    #[track_caller]
    fn all_follow(&self, what: &str) {
        let e = rooms(self.s());
        for k in e.rooms.iter().map(|x| x.0).chain(e.links.iter().map(|x| x.0)) {
            for x in owned_states(self.s().design(), self.s().companion(), &k.to_string()).unwrap() {
                assert_eq!(x.state, OwnedState::Follows, "{what}, {k}: {:?} {}", x.job, x.key);
            }
        }
    }
}

fn line(l: &[[f64; 2]]) -> String {
    format!("[{}]", l.iter().map(|p| format!(r#"{{"at":{p:?}}}"#)).collect::<Vec<_>>().join(","))
}

fn joint(kind: &str, place: &Mat4, outline: &[[f64; 2]]) -> String {
    format!(r#"{{"op":"addRoomLink","args":[{{"kind":"{kind}","from":"$Cabin","to":"outside","at":{place:?},"outline":{}}}]}}"#, line(outline))
}

/// The barriers that stop people at things, each with the thing.
fn stops(s: &State) -> Vec<(PartId, PartId)> {
    rooms(s).rooms.values().flat_map(|r| r.parts.iter().filter_map(|p| Some((p.part?, solid_object(p)?))).collect::<Vec<_>>()).collect()
}

/// What a ship has that another one hasn't: a part of its type, from where it begins to where it ends. Without what stops people at things: picked by hand with all the rest, that stays behind.
fn unlike(a: &State, b: &State) -> Vec<String> {
    const SAME_FT: f64 = 0.01;
    let boxes = |s: &State| -> Vec<(u8, [Vec3; 2])> {
        let points = |p: &Arc<Part>| -> Vec<Vec3> { p.meshes().flat_map(|m| m.shape.pos.view().iter().copied().collect::<Vec<_>>()).chain(path_ends(p).into_iter().flatten().copied()).collect() };
        let stops = stops(s);
        s.design().parts.iter().filter(|p| !stops.iter().any(|x| x.0 == p.id)).map(|p| (p.ty, box_of(&points(p)).map_or([[0.0; 3]; 2], |b| [b.min, b.max]))).collect()
    };
    let (mut left, mut out) = (boxes(b), vec![]);
    let words = |of: &str, x: &(u8, [Vec3; 2])| format!("{of}: {} at {:.2?} to {:.2?}", part_type_name(x.0), x.1[0], x.1[1]);
    for x in boxes(a) {
        match left.iter().position(|y| y.0 == x.0 && (0..2).all(|i| distance(&y.1[i], &x.1[i]) < SAME_FT)) {
            Some(i) => drop(left.remove(i)),
            None => out.push(words("the first", &x)),
        }
    }
    out.extend(left.iter().map(|x| words("the second", x)));
    out
}

fn mirrors() -> [(&'static str, Mat4); 5] {
    let (s, c) = (sin(33.0_f64.to_radians()), cos(33.0_f64.to_radians()));
    let turned = axes([c, s, 0.0], [-s, c, 0.0], UP, [5.0, -3.0, 2.0]);
    let over = axes([1.0, 0.0, 0.0], [0.0, c, s], [0.0, -s, c], [0.0, 4.0, 0.0]);
    let [x, y] = [scaling(&[-1.0, 1.0, 1.0]), scaling(&[1.0, -1.0, 1.0])];
    [("x", x), ("y", y), ("z", scaling(&[1.0, 1.0, -1.0])), ("x and turned", multiply(&turned, &x)), ("y and tilted", multiply(&over, &y))]
}

/// Every kind, along every axis, and with a turn as well.
#[test]
fn all_in_it_is_mirrored_with_it() {
    let x = Ship::furnished();
    for (what, m) in mirrors() {
        let [(mut one, notes), (all, _)] = Ship::both(x.s(), &[HULL_PART], &m);
        assert_eq!(gaps(one.s()), [None; 6], "{what}: {notes:?}");
        assert_eq!(unlike(one.s(), all.s()), Vec::<String>::new(), "{what}");
        one.stops_at_the_crate(what);
        one.all_follow(what);
        for (l, k) in links(one.s()).iter().zip(links(all.s())) {
            let (a, b) = (ends(one.s(), l)[0], ends(all.s(), &k)[0]);
            assert!([2, 3].iter().all(|i| distance(&col(&a, *i), &col(&b, *i)) < 1e-6), "{what}, {:?}: {a:?} isn't {b:?}", l.kind);
            // What is in a wall looks into the room.
            if !matches!(l.kind, RoomLinkKind::Stairs | RoomLinkKind::Ladder) {
                let in_it = add_scaled(&add_scaled(&col(&a, 3), &col(&a, 2), 5.0), &col(&a, 1), 1.0);
                assert_eq!(holding(one.s(), &in_it), ["Cabin"], "{what}, {:?}", l.kind);
            }
        }
        one.doc.undo();
        assert!(bytes(one.s()).unwrap() == bytes(x.s()).unwrap(), "{what}: undo gives other bytes");
    }
}

/// With what one sees of it picked as well, nothing is mirrored twice.
#[test]
fn picked_with_what_one_sees_of_it() {
    let x = Ship::furnished();
    let seen: Vec<PartId> = x.s().design().parts.iter().filter(|p| p.ty != ROOM_VOID && p.ty != BARRIER).map(|p| p.id).collect();
    let doors: Vec<PartId> = x.s().design().parts.iter().filter(|p| [HULL, DOOR].contains(&p.ty)).map(|p| p.id).collect();
    for (what, m) in mirrors() {
        for picked in [&seen, &doors] {
            let [(one, notes), (all, _)] = Ship::both(x.s(), picked, &m);
            assert_eq!(gaps(one.s()), [None; 6], "{what}: {notes:?}");
            assert_eq!(unlike(one.s(), all.s()), Vec::<String>::new(), "{what}, {} parts picked", picked.len());
            one.stops_at_the_crate(what);
        }
    }
}

#[test]
fn mirrored_and_back() {
    let mut x = Ship::furnished();
    let start = x.s().clone();
    for (what, m) in mirrors().into_iter().take(3) {
        x.put(&[HULL_PART], &m);
        x.put(&[HULL_PART], &m);
        assert_eq!(unlike(x.s(), &start), Vec::<String>::new(), "{what}");
        assert_eq!(gaps(x.s()), [None; 6], "{what}");
        x.stops_at_the_crate(what);
        x.all_follow(what);
    }
}

/// The stairs run in line with a side of the platform they lead to. The crew's way up them ends on it all the same, however the hull part is turned.
#[test]
fn the_way_up_ends_on_the_platform() {
    let x = Ship::furnished();
    for k in 0..13 {
        let (s, c) = (sin((7.0 * f64::from(k)).to_radians()), cos((7.0 * f64::from(k)).to_radians()));
        for (what, turn) in [("turned", axes([c, s, 0.0], [-s, c, 0.0], UP, [5.0, -3.0, 2.0])), ("tilted", axes([1.0, 0.0, 0.0], [0.0, c, s], [0.0, -s, c], [0.0, 4.0, 0.0]))] {
            let mut y = Ship { doc: DesignDocument::new(x.s().design().clone(), Some(x.s().companion().clone())).unwrap() };
            y.put(&[HULL_PART], &turn);
            y.put(&[HULL_PART], &at([1.0, 2.0, 3.0]));
            let l = links(y.s()).into_iter().find(|l| l.kind == RoomLinkKind::Stairs).unwrap();
            let way = l.parts.iter().find(|p| p.key == *"path").and_then(|p| p.part).unwrap();
            let [low, high] = *path_ends(y.s().design().parts.held(way).unwrap()).unwrap();
            let on = [low, high].map(|p| holding(y.s(), &p));
            assert!(on[0].contains(&"Low".to_owned()) && on[1].contains(&"High".to_owned()), "{what} by {} degrees: the way ends in {on:?}", 7 * k);
        }
    }
}

/// In one step as in two: what is in the room is mirrored where its place is, and keeps its size.
#[test]
fn stretched_and_mirrored() {
    let x = Ship::furnished();
    let [mut one, mut two] = [(); 2].map(|()| Ship { doc: DesignDocument::new(x.s().design().clone(), Some(x.s().companion().clone())).unwrap() });
    one.put(&[HULL_PART], &scaling(&[-1.5, 1.0, 1.0]));
    two.put(&[HULL_PART], &scaling(&[-1.0, 1.0, 1.0]));
    two.put(&[HULL_PART], &scaling(&[1.5, 1.0, 1.0]));
    assert_eq!(gaps(one.s()), [None; 6]);
    assert_eq!(unlike(one.s(), two.s()), Vec::<String>::new());
    one.stops_at_the_crate("x by -1.5");
    one.all_follow("x by -1.5");
}

/// A mirror from top to bottom has people walk on what was the floor, over their heads now: that is said.
#[test]
fn upside_down_is_said() {
    let said = |x: &mut Ship, by: Vec3| x.put(&[HULL_PART], &scaling(&by)).iter().any(|n| n.contains("Cabin is upside down now"));
    assert!(said(&mut Ship::new(&[]), [1.0, 1.0, -1.0]));
    assert!(!said(&mut Ship::new(&[]), [-1.0, 1.0, 1.0]));
    let floating = r#"{"op":"setRoom","args":["$Cabin",{"gravity":[{"mode":"none","down":{"kind":"floor"},"middle":"nobody","pieces":null}]}]}"#.to_owned();
    assert!(!said(&mut Ship::new(&[floating]), [1.0, 1.0, -1.0]));
}

/// The hallway to a room that stays bends after its doorway, and comes apart, with a note, where the doorway went to the other side of the ship.
#[test]
fn a_hallway_follows_its_doorway() {
    let (from, to) = (door([6.0, 20.0, -5.0], [0.0, -1.0, 0.0], UP), door([6.0, 60.0, -5.0], [0.0, 1.0, 0.0], UP));
    let hallway = format!(r#"{{"op":"addCorridor","args":[{{"join":[{from:?},{to:?}],"rooms":["$Cabin","$North"],"width":6.5,"height":9,"name":"Hallway"}}]}}"#);
    let mut x = Ship::new(&[made("box", "North", [16.0, 14.0, 10.0], &at([6.0, 67.0, -5.0])), hallway]);
    let legs = |x: &Ship| if let Space::Run(run) = &room(x.s(), "Hallway").seen { run.legs.len() } else { 0 };
    assert_eq!((gaps(x.s()), legs(&x)), (vec![None; 2], 1));
    let start = x.s().clone();
    let across = scaling(&[-1.0, 1.0, 1.0]);
    assert_eq!(x.put(&[HULL_PART], &across), Vec::<String>::new());
    assert_eq!((gaps(x.s()), legs(&x) > 1), (vec![None; 2], true));
    assert!(distance(&col(&ends(x.s(), &links(x.s())[0])[0], 3), &[-6.0, 20.0, -5.0]) < 1e-6);
    assert_eq!(room(x.s(), "North").frame, room(&start, "North").frame);
    x.all_follow("x");
    x.put(&[HULL_PART], &across);
    assert_eq!((gaps(x.s()), legs(&x), moved_off(&start, x.s())), (vec![None; 2], 1, None));

    let along = scaling(&[1.0, -1.0, 1.0]);
    let notes = x.put(&[HULL_PART], &along);
    assert!(notes.iter().any(|n| n.contains("Hallway") && n.contains("came apart")), "{notes:?}");
    assert_eq!(gaps(x.s()).iter().filter(|g| g.is_some()).count(), 1);
    x.put(&[HULL_PART], &along);
    assert_eq!(gaps(x.s()), [None; 2]);
    assert_eq!(unlike(x.s(), &start), Vec::<String>::new());
}
