// SPDX-License-Identifier: MIT
//! Openings and windows to the outside that keep to the hull's skin (interior/outer.rs). The hull is followed at the end of a step, so these go through a document.

use super::kit::{at, edit_on, links, made, room};
use super::{bytes, empty_ship, sound};
use crate::companion::body::{BodyArea, BodyDrawing, BodyLine, BodyPoint};
use crate::companion::drawings::{write_drawing, Drawing};
use crate::companion::{GapReason, OwnedJob, RoomLink};
use crate::format::part_types::{BARRIER, HULL};
use crate::format::parts::PartId;
use crate::geometry::rays::find_nearest_face;
use crate::geometry::voids::open_edges;
use crate::build::hull::kernel::closest_on_tri;
use crate::geometry::rasterise::mesh_tris;
use crate::js::json::stringify;
use crate::mesh::Mesh;
use crate::model::change::Who;
use crate::model::document::DesignDocument;
use crate::model::edit::{Command, Cx, State};
use crate::vec3::{distance, Vec3};
use std::collections::BTreeSet;
use std::sync::Arc;

/// A body that is a box, its corners 1 to 8, the last four the top.
fn body_box(lo: Vec3, hi: Vec3) -> String {
    let mut b = BodyDrawing::empty();
    for z in [lo[2], hi[2]] {
        for [x, y] in [[lo[0], lo[1]], [hi[0], lo[1]], [hi[0], hi[1]], [lo[0], hi[1]]] {
            let id = b.new_id();
            b.points.push(BodyPoint { id, at: [x, y, z], corner: false });
        }
    }
    let rings: [[u32; 4]; 6] = [[4, 3, 2, 1], [5, 6, 7, 8], [1, 2, 6, 5], [2, 3, 7, 6], [3, 4, 8, 7], [4, 1, 5, 8]];
    let mut seen = BTreeSet::new();
    for r in rings {
        for k in 0..4 {
            let (p, q) = (r[k].min(r[(k + 1) % 4]), r[k].max(r[(k + 1) % 4]));
            if seen.insert((p, q)) {
                let id = b.new_id();
                b.lines.push(BodyLine { id, ends: [p, q], straight: true, hard: true, handles: None, held: false, steps: None });
            }
        }
    }
    for r in rings {
        let id = b.new_id();
        b.areas.push(BodyArea { id, ring: r.to_vec(), inner: None, turned: false });
    }
    format!(r#"{{"op":"addBody","args":[{},{{}}]}}"#, stringify(&write_drawing(&Drawing::Body(b)), None))
}

struct Ship {
    doc: DesignDocument,
}

impl Ship {
    fn new(edits: &[String]) -> Ship {
        let s = empty_ship().unwrap();
        let mut ship = Ship { doc: DesignDocument::new(s.design().clone(), Some(s.companion().clone())).unwrap() };
        edits.iter().for_each(|e| drop(ship.go(e)));
        ship
    }

    /// One step, and what it said.
    #[track_caller]
    fn go(&mut self, edit: &str) -> Vec<String> {
        let e = edit_on(self.doc.state(), edit);
        let moved = self.doc.apply(&Command::one(e), Who(0), &mut Cx::default()).unwrap_or_else(|why| panic!("{edit}: {}", why.message));
        moved.event.notes.clone()
    }

    fn s(&self) -> &State {
        self.doc.state()
    }

    fn hull(&self) -> PartId {
        self.s().design().parts.iter().find(|p| p.ty == HULL).unwrap().id
    }

    fn mesh(&self, id: PartId) -> Arc<Mesh> {
        self.s().design().parts.held(id).unwrap().meshes().next().unwrap().clone()
    }

    fn link(&self) -> Arc<RoomLink> {
        links(self.s())[0].clone()
    }

    fn own(&self, key: &str) -> Arc<Mesh> {
        let l = self.link();
        let id = l.parts.iter().find(|p| p.job == OwnedJob::Lining && p.key == *key).and_then(|p| p.part).unwrap_or_else(|| panic!("no {key}"));
        self.mesh(id)
    }

    fn whole_hull(&self) -> Arc<Mesh> {
        crate::interior::cuts::whole_of(self.s(), self.hull()).unwrap().unwrap()
    }
}

/// How far a place is from a mesh.
fn off(m: &Arc<Mesh>, p: &Vec3) -> f64 {
    mesh_tris(m).map(|t| distance(&closest_on_tri(p, &t), p)).fold(f64::INFINITY, f64::min)
}

/// Every open edge of the shaft lies on the rim of the hole in the room's ceiling or on that of the hole in the hull, and every edge of the hole in the hull on the shaft; the glass lies in the skin.
fn watertight(ship: &Ship, ceiling: f64) {
    let (shaft, hull) = (ship.own("lining"), ship.mesh(ship.hull()));
    let whole = ship.whole_hull();
    let rim = open_edges(&hull);
    assert!(!rim.is_empty(), "the hull has no hole");
    for e in &rim {
        for p in [e.a, e.b] {
            assert!(off(&shaft, &p) < 0.01, "the hull's hole at {p:?} is {} off the shaft", off(&shaft, &p));
        }
    }
    let mut ends = [0, 0];
    for e in open_edges(&shaft) {
        for p in [e.a, e.b] {
            let at_room = (p[2] - ceiling).abs() < 0.01;
            let at_hull = off(&hull, &p) < 0.01;
            assert!(at_room || at_hull, "the shaft ends in the open at {p:?}");
            ends[usize::from(at_hull)] += 1;
        }
    }
    assert!(ends.iter().all(|n| *n > 3), "{ends:?}");
    let glass = ship.own("glass");
    // It has a side to the room as well, a hair under the skin.
    assert!(glass.shape.pos.view().iter().all(|p| off(&whole, p) < 0.021));
    assert!(rim.iter().all(|e| off(&glass, &e.a) < 0.01));
}

const TOP: [Vec3; 4] = [[-30.0, -30.0, 22.0], [30.0, -30.0, 22.0], [30.0, 30.0, 22.0], [-30.0, 30.0, 22.0]];

fn square(half: f64) -> String {
    format!(r#"[{{"at":[-{half},-{half}]}},{{"at":[{half},-{half}]}},{{"at":[{half},{half}]}},{{"at":[-{half},{half}]}}]"#)
}

/// A room 10 ft high whose ceiling is 12 ft under the top of a hull, and a window up through it: 6 ft across at the ceiling, 10 at the skin.
fn skylight() -> Ship {
    // Into the room is down.
    let window = format!(r#"{{"op":"addRoomLink","args":[{{"kind":"window","from":"$Hall","to":"outside","at":[1,0,0,0,0,-1,0,0,0,0,-1,10,0,0,0,1],"outline":{},"outer":{}}}]}}"#, square(3.0), square(5.0));
    Ship::new(&[body_box([-30.0, -30.0, -20.0], [30.0, 30.0, 22.0]), made("box", "Hall", [20.0, 20.0, 10.0], &at([0.0; 3])), window])
}

fn moves(id: PartId, points: &[Vec3], by: f64) -> String {
    format!(r#"{{"op":"moveElements","args":[{id},{{"points":{points:?}}},[1,0,0,0,0,1,0,0,0,0,1,{by:?},0,0,0,1]]}}"#)
}

#[test]
fn a_skylight_keeps_to_the_skin() {
    let mut ship = skylight();
    assert!(ship.link().gap.is_none());
    watertight(&ship, 10.0);
    let hull = ship.hull();
    let (glass, first) = (ship.link().parts.iter().find(|p| p.key == *"glass").and_then(|p| p.part), bytes(ship.s()).unwrap());
    // The top 5 ft up.
    ship.go(&moves(hull, &TOP, 5.0));
    watertight(&ship, 10.0);
    assert!((ship.own("glass").shape.pos.view().iter().map(|p| p[2]).fold(f64::NEG_INFINITY, f64::max) - 27.0).abs() < 1e-6);
    assert_eq!(ship.link().parts.iter().find(|p| p.key == *"glass").and_then(|p| p.part), glass, "it is the same part");
    // Down by 4, and one corner further, so that the top bends.
    let up: Vec<Vec3> = TOP.iter().map(|p| [p[0], p[1], 27.0]).collect();
    ship.go(&moves(hull, &up, -4.0));
    ship.go(&moves(hull, &[[30.0, 30.0, 23.0]], -3.0));
    watertight(&ship, 10.0);
    // The old hole is healed: with the one there is now closed, the hull is.
    assert!(open_edges(&ship.whole_hull()).is_empty());
    // Each was one step: three back is where it began.
    for _ in 0..3 {
        assert!(ship.doc.undo().is_some());
    }
    assert!(bytes(ship.s()).unwrap() == first, "undone, it is as it was");
}

#[test]
fn a_step_elsewhere_leaves_it_alone() {
    let mut ship = skylight();
    let hull = ship.hull();
    // Another hull further out in the way, over the skin, has no hole: nothing is made again when it changes, not even to the same.
    ship.go(&body_box([-30.0, -30.0, 40.0], [30.0, 30.0, 50.0]));
    let other = ship.s().design().parts.iter().filter(|p| p.ty == HULL).map(|p| p.id).find(|id| *id != hull).unwrap();
    let was = (ship.own("lining"), ship.own("glass"));
    let roof: Vec<Vec3> = TOP.iter().map(|p| [p[0], p[1], 50.0]).collect();
    ship.go(&moves(other, &roof, 5.0));
    assert!(Arc::ptr_eq(&was.0, &ship.own("lining")) && Arc::ptr_eq(&was.1, &ship.own("glass")));
    // A tool on the hull itself closes the holes in it and cuts them again, with what is in them: the same parts, in the same places.
    let ids = |ship: &Ship| ship.link().parts.iter().map(|p| p.part).collect::<Vec<_>>();
    let parts = ids(&ship);
    let floor: Vec<Vec3> = TOP.iter().map(|p| [p[0], p[1], -20.0]).collect();
    ship.go(&moves(hull, &floor, -2.0));
    assert_eq!(ids(&ship), parts);
    let same = |a: &Arc<Mesh>, b: &Arc<Mesh>| a.corners_len() == b.corners_len() && a.shape.pos.view().iter().zip(b.shape.pos.view().iter()).all(|(p, q)| distance(p, q) < 1e-9);
    assert!(same(&was.0, &ship.own("lining")) && same(&was.1, &ship.own("glass")));
    watertight(&ship, 10.0);
}

#[test]
fn a_hangar_floor() {
    // Open to space through the floor, with a barrier of the user's own over the hole.
    let opening = format!(r#"{{"op":"addRoomLink","args":[{{"kind":"opening","from":"$Hangar","to":"outside","at":[1,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1],"outline":{}}}]}}"#, square(6.0));
    let barrier = r#"{"op":"addPartOfType","args":["Barrier",{"faces":{"shapes":[{"shape":"box","args":[[-6,-6,-0.2],[6,6,0]]}]}}]}"#.to_owned();
    let mut ship = Ship::new(&[body_box([-30.0, -30.0, -20.0], [30.0, 30.0, 22.0]), made("box", "Hangar", [24.0, 24.0, 12.0], &at([0.0; 3])), opening, barrier]);
    // The rim has one too, Drydock's own, which is made again with the opening.
    let own = |ship: &Ship| ship.link().parts.iter().filter_map(|p| p.part).collect::<Vec<_>>();
    let kept = |ship: &Ship| ship.s().design().parts.iter().filter(|p| p.ty == BARRIER && !own(ship).contains(&p.id)).map(|p| (p.id, p.rev)).collect::<Vec<_>>();
    let barriers = kept(&ship);
    assert_eq!(barriers.len(), 1);
    let down = |ship: &Ship| {
        // Straight down through the opening nothing is met but the barrier.
        let of = |p: &&Arc<crate::format::parts::Part>| p.ty != BARRIER && matches!(p.ty, HULL | crate::format::part_types::MESH | crate::format::part_types::ROOM);
        let s = ship.s().clone();
        let hits = s.design().parts.iter().filter(of).flat_map(|p| p.meshes().cloned().collect::<Vec<_>>()).filter_map(|m| find_nearest_face(&m, &[0.31, 0.17, 5.0], &[0.0, 0.0, -1.0])).count();
        (hits, open_edges(&ship.mesh(ship.hull())).len() > 3, ship.link().gap.is_none())
    };
    assert_eq!(down(&ship), (0, true, true));
    let hull = ship.hull();
    let floor: Vec<Vec3> = TOP.iter().map(|p| [p[0], p[1], -20.0]).collect();
    ship.go(&moves(hull, &floor, -5.0));
    assert_eq!(down(&ship), (0, true, true));
    assert_eq!(kept(&ship), barriers);
    let low = ship.own("lining").shape.pos.view().iter().map(|p| p[2]).fold(f64::INFINITY, f64::min);
    assert!((low + 25.0).abs() < 1e-6, "the shaft goes down to {low}");
}

#[test]
fn through_no_hull() {
    let mut ship = skylight();
    let hull = ship.hull();
    // The hull is taken away from it sideways, then put back.
    let away = |x: f64| format!(r#"{{"op":"transformParts","args":[[{hull}],[1,0,0,{x},0,1,0,0,0,0,1,0,0,0,0,1]]}}"#);
    let notes = ship.go(&away(200.0));
    assert_eq!(ship.link().gap.map(|g| g.why), Some(GapReason::NoWall));
    assert!(notes.iter().any(|n| n.contains("no hull")), "{notes:?}");
    assert!(open_edges(&ship.mesh(hull)).is_empty(), "the old hole is healed");
    assert!(!room(ship.s(), "Hall").parts.is_empty());
    ship.go(&away(-200.0));
    assert!(ship.link().gap.is_none());
    watertight(&ship, 10.0);
}

#[test]
fn a_hull_without_joints() {
    let mut ship = Ship::new(&[body_box([-30.0, -30.0, -20.0], [30.0, 30.0, 22.0]), made("box", "Hall", [20.0, 20.0, 10.0], &at([0.0; 3]))]);
    let rooms = ship.s().companion().rooms.clone().unwrap();
    let hull = ship.hull();
    ship.go(&moves(hull, &TOP, 5.0));
    let now = ship.s().companion().rooms.clone().unwrap();
    assert!(rooms.rooms.iter().all(|(k, r)| now.rooms.get(k).is_some_and(|x| Arc::ptr_eq(r, x))));
}

#[test]
fn it_is_made_the_same_again() {
    // `sound` makes every room and joint again and compares the bytes.
    assert_eq!(sound(skylight().s()).unwrap(), Vec::<String>::new());
}

#[test]
fn outlines_of_other_counts_of_corners_are_lofted() {
    use crate::interior::outer::lofted;
    use crate::interior::openings::at_z;
    let ring = |n: usize, r: f64| (0..n).map(|i| (std::f64::consts::TAU * i as f64 / n as f64).sin_cos()).map(|(s, c)| [r * c, r * s]).collect::<Vec<_>>();
    for (n, m) in [(4, 4), (4, 24), (24, 6)] {
        let (a, b) = (ring(n, 3.0), ring(m, 5.0));
        let pairs = lofted(&at_z(&a, 0.0), &a, &at_z(&b, -12.0), &b);
        assert!(pairs.len() >= n.max(m) && pairs.len() <= n + m);
        // Each goes about the way it lies in, none across the shaft.
        assert!(pairs.iter().all(|[p, q]| p[0] * q[0] + p[1] * q[1] > 0.8 * p[0].hypot(p[1]) * q[0].hypot(q[1])), "{n} to {m}");
    }
}

/// The ship as an older Drydock left it: its links say nothing of keeping to a hull.
fn from_before(ship: &Ship) -> Ship {
    let s = ship.s();
    let mut c = (**s.companion()).clone();
    let mut e = (*c.rooms.clone().unwrap()).clone();
    for (k, l) in e.links.clone().iter() {
        let l = RoomLink { extra: crate::companion::room_look::with_key(l.extra.clone(), "keepsToHull", None), ..(**l).clone() };
        e.links.insert(k.clone(), Arc::new(l));
    }
    c.rooms = Some(Arc::new(e));
    Ship { doc: DesignDocument::new(s.design().clone(), Some(Arc::new(c))).unwrap() }
}

/// A window or an opening in a ceiling 10 ft up, 4 ft across, with no outline of its own at the hull.
fn upward(kind: &str) -> String {
    format!(r#"{{"op":"addRoomLink","args":[{{"kind":"{kind}","from":"$Hall","to":"outside","at":[1,0,0,0,0,-1,0,0,0,0,-1,10,0,0,0,1],"outline":{}}}]}}"#, square(2.0))
}

fn hall() -> String {
    made("box", "Hall", [20.0, 20.0, 10.0], &at([0.0; 3]))
}

/// The top of a hull that is 8 ft over the hall's ceiling.
fn near_top(z: f64) -> Vec<Vec3> {
    TOP.iter().map(|p| [p[0], p[1], z]).collect()
}

#[test]
fn an_older_joint_stays_as_it_was() {
    for kind in ["window", "opening"] {
        // Made with no hull there, so that nothing is cut yet, as an older Drydock did it 8 ft behind one.
        let mut ship = from_before(&Ship::new(&[hall(), upward(kind)]));
        ship.go(&body_box([-30.0, -30.0, -20.0], [30.0, 30.0, 18.0]));
        let hull = ship.hull();
        let own = |ship: &Ship| -> Vec<(OwnedJob, String, Option<PartId>)> { ship.link().parts.iter().map(|p| (p.job, p.key.to_string(), p.part)).collect() };
        let was = own(&ship);
        let whole = |ship: &Ship, what: &str| {
            assert!(ship.link().gap.is_none(), "{kind}, {what}");
            assert_eq!(own(ship), was, "{kind}, {what}");
            assert!(open_edges(&ship.mesh(hull)).is_empty(), "{kind}, {what}: the hull is cut");
            assert!(!ship.link().parts.iter().any(|p| p.key == *"lining"), "{kind}, {what}: a shaft");
        };
        whole(&ship, "with a hull");
        ship.go(&moves(hull, &near_top(18.0), 3.0));
        whole(&ship, "the hull changed");
        let glass = |ship: &Ship| (kind == "window").then(|| ship.own("glass").shape.pos.view().iter().copied().collect::<Vec<Vec3>>());
        let pane = glass(&ship);
        ship.go(r#"{"op":"resizeRoom","args":["$Hall","p1.1",2]}"#);
        whole(&ship, "the room changed");
        assert_eq!(glass(&ship), pane);
        // Set anew, it keeps to the hull from then on.
        ship.go(&format!(r##"{{"op":"setRoomLink","args":["#0",{{"outline":{}}}]}}"##, square(2.5)));
        assert!(!open_edges(&ship.mesh(hull)).is_empty(), "{kind}: set anew, the hull isn't cut");
    }
}

#[test]
fn a_new_joint_reaches_the_hull() {
    let mut ship = Ship::new(&[body_box([-30.0, -30.0, -20.0], [30.0, 30.0, 18.0]), hall(), upward("window")]);
    watertight(&ship, 10.0);
    let hull = ship.hull();
    ship.go(&moves(hull, &near_top(18.0), 3.0));
    watertight(&ship, 10.0);
}

#[test]
fn a_room_between_stops_it() {
    let loft = |x: f64| made("box", "Loft", [12.0, 12.0, 5.0], &at([x, 0.0, 11.0]));
    let hull_box = body_box([-30.0, -30.0, -20.0], [30.0, 30.0, 22.0]);
    let mut ship = Ship::new(&[hull_box.clone(), hall(), loft(0.0)]);
    let notes = ship.go(&upward("window"));
    assert!(notes.iter().any(|n| n.contains("Loft is between")), "{notes:?}");
    let hull = ship.hull();
    let untouched = |ship: &Ship| open_edges(&ship.mesh(hull)).is_empty() && !ship.link().parts.iter().any(|p| p.key == *"lining");
    assert!(ship.link().gap.is_none() && untouched(&ship));
    ship.go(&moves(hull, &TOP, 2.0));
    assert!(ship.link().gap.is_none() && untouched(&ship));
    // Out of the way the window goes on to the hull; back in it, it is a gap that says why, and the hull is whole again.
    ship.go(r#"{"op":"moveRooms","args":[["$Loft"],[1,0,0,20,0,1,0,0,0,0,1,0,0,0,0,1]]}"#);
    watertight(&ship, 10.0);
    ship.go(r#"{"op":"moveRooms","args":[["$Loft"],[1,0,0,-20,0,1,0,0,0,0,1,0,0,0,0,1]]}"#);
    assert_eq!(ship.link().gap.map(|g| g.why), Some(GapReason::ThroughRoom));
    assert!(untouched(&ship));
}

/// A hull's wall that comes into the room, by a little or by much, has its door, opening and window in it again at once, and none of them is called a gap. When the hull is gone, each is.
#[test]
fn only_what_is_a_gap_is_called_one() {
    let joint = |kind: &str, y: f64| format!(r#"{{"op":"addRoomLink","args":[{{"kind":"{kind}","from":"$Cabin","to":"outside","at":[0,0,1,-20,1,0,0,{y},0,1,0,-8,0,0,0,1],"outline":[{{"at":[-2,0]}},{{"at":[2,0]}},{{"at":[2,7]}},{{"at":[-2,7]}}]}}]}}"#);
    let edits = [
        r#"{"op":"addPartOfType","args":["Hull",{"faces":{"shapes":[{"shape":"box","args":[[-20,-40,-12],[20,40,12]]}]}}]}"#.to_owned(),
        r#"{"op":"makeRoom","args":[{"inside":1},{"name":"Cabin"}]}"#.to_owned(),
        joint("door", -10.0),
        joint("opening", 0.0),
        joint("window", 10.0),
    ];
    let wall = |x: &Ship| -> Vec<Vec3> {
        let mut l: Vec<Vec3> = x.mesh(PartId(1)).shape.pos.view().iter().filter(|p| (p[0] + 20.0).abs() < 1e-6).copied().collect();
        l.sort_by(|a, b| a.partial_cmp(b).unwrap());
        l.dedup();
        l
    };
    let gaps = |x: &Ship| links(x.s()).iter().map(|l| l.gap.map(|g| g.why)).collect::<Vec<_>>();
    let called = |notes: &[String]| notes.iter().filter(|n| n.contains("is a gap now")).cloned().collect::<Vec<_>>();
    let points = wall(&Ship::new(&edits));
    for step in [
        format!(r#"{{"op":"moveElements","args":[1,{{"points":{points:?}}},{:?}]}}"#, at([0.5, 0.0, 0.0])),
        r#"{"op":"slicePart","args":[1,{"point":[-19.5,0,0],"normal":[-1,0,0]}]}"#.to_owned(),
        r#"{"op":"slicePart","args":[1,{"point":[-15,0,0],"normal":[-1,0,0]}]}"#.to_owned(),
    ] {
        let mut x = Ship::new(&edits);
        let notes = x.go(&step);
        assert_eq!((called(&notes), gaps(&x)), (vec![], vec![None; 3]), "{}", &step[..40]);
    }
    let mut x = Ship::new(&edits);
    let notes = x.go(r#"{"op":"deletePart","args":[1]}"#);
    assert_eq!((called(&notes).len(), gaps(&x)), (3, vec![Some(GapReason::NoWall); 3]), "{notes:?}");
}
