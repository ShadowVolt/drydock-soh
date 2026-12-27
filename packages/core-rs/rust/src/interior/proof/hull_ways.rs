// SPDX-License-Identifier: MIT
//! A room that is the inside of a hull part, with a hallway pulled out of the hull's wall: every one that is made can be walked in and out, whatever way the wall leans; and the part is worked on after it
//! as before it. It is bent, tapered, sliced, shaped beside the hallway, moved and turned, the room follows, and the hallway stays joined. Walked by the game's own step rule.

use super::far_doors::{orders, stopped};
use super::hands::{ask, by, key};
use super::joints::standing;
use super::kit::{door, edit_on, gaps, links, room, rooms};
use super::{after, bytes, edits_of, empty_ship};
use crate::build::hull::kernel::signed_volume;
use crate::companion::{LinkEnd, OwnedJob, RoomRecord, Space};
use crate::format::parts::PartId;
use crate::geometry::movement::height_above_floor;
use crate::geometry::rasterise::mesh_tris;
use crate::geometry::rays::find_nearest_face;
use crate::geometry::state::flight_state;
use crate::geometry::voids::{is_inside_faces, open_edges};
use crate::geometry::walls::{skin_distance, skin_of_faces, skin_winding};
use crate::interior::checks::interior_problems;
use crate::interior::costs::HULL_INSET_FT;
use crate::interior::cuts::whole_of;
use crate::interior::given::RoomRef;
use crate::interior::hands::grab::room_grab;
use crate::interior::hands::{As, GrabAsk, Held, PullRoom, PullTo};
use crate::js::jsmath::{cos, pow, sin};
use crate::mesh::Mesh;
use crate::model::change::Who;
use crate::model::document::DesignDocument;
use crate::model::edit::{Command, Cx, Edit, State};
use crate::model::mat4::{apply_point, multiply, Mat4};
use crate::vec3::{add_scaled, box_of, cross, distance, length, lerp, scale, sub, Vec3};
use std::sync::Arc;

const BALL: &str = r#"{"shape":"sphere","args":[[0,0,0],40,48,24]}"#;
const BOX: &str = r#"{"shape":"box","args":[[-20,-40,-12],[20,40,12]]}"#;
/// A freighter's hull: broad at the bottom, narrower toward the bow and the top, so every side leans inward.
const WEDGE: &str = r#"{"shape":"mesh","args":[[[-30,-45,-12],[30,-45,-12],[16,50,-8],[-16,50,-8],[-18,-45,14],[18,-45,14],[8,40,8],[-8,40,8]],[[3,2,1,0],[4,5,6,7],[0,1,5,4],[1,2,6,5],[2,3,7,6],[3,0,4,7]]]}"#;
const DOWN: &str = r#"{"mode":"on","down":{"kind":"flat","dir":[0,0,-1]},"middle":"nobody","pieces":null}"#;
const HULL: PartId = PartId(1);
/// So far behind a hull's wall somebody is in the room on the level: a round wall leans, and its space ends a few feet farther in than people stay from it.
const INTO_FT: f64 = HULL_INSET_FT + 8.0;

struct Ship {
    doc: DesignDocument,
}

impl Ship {
    /// A hull part of a shape, all of its inside the room Big.
    fn new(shape: &str, gravity: bool) -> Ship {
        Ship::apart(shape, gravity, HULL_INSET_FT)
    }

    /// The same with people so many feet from the hull.
    fn apart(shape: &str, gravity: bool, inset_ft: f64) -> Ship {
        let s = after(&empty_ship().unwrap(), edits_of(&format!(r#"[{{"op":"addPartOfType","args":["Hull",{{"faces":{{"shapes":[{shape}]}}}}]}}]"#))).unwrap();
        let mut x = Ship { doc: DesignDocument::new(s.design().clone(), Some(s.companion().clone())).unwrap() };
        let more = if gravity { format!(r#","gravity":[{DOWN}]"#) } else { String::new() };
        x.go(&format!(r#"{{"op":"makeRoom","args":[{{"inside":{HULL},"insetFt":{inset_ft}}},{{"name":"Big"{more}}}]}}"#));
        x
    }

    fn s(&self) -> &State {
        self.doc.state()
    }

    fn try_edit(&mut self, e: Edit) -> Result<Vec<String>, String> {
        let done = self.doc.apply(&Command::one(e), Who(0), &mut Cx::default()).map_err(|why| why.message)?;
        Ok(done.event.notes.clone())
    }

    #[track_caller]
    fn go(&mut self, edit: &str) -> Vec<String> {
        let e = edit_on(self.s(), edit);
        self.try_edit(e).unwrap_or_else(|why| panic!("{edit}: {why}"))
    }

    /// A hallway pulled 22 ft out of the hull's wall, taken at a place on it.
    fn pull(&mut self, p: Vec3) -> Result<Vec<String>, String> {
        self.pull_by(p, 22.0)
    }

    fn pull_by(&mut self, p: Vec3, ft: f64) -> Result<Vec<String>, String> {
        let toward = sub(&[0.0, p[1], p[2]], &p);
        let a = GrabAsk { room: Some(RoomRef::Key(key(self.s(), "Big"))), of: Some("hull".into()), ..ask(p, scale(&toward, 1.0 / length(&toward))) };
        let g = room_grab(self.s().design(), self.s().companion(), &a).unwrap().unwrap_or_else(|| panic!("no wall at {p:?}"));
        assert_eq!(g.held, Held::Wall, "{p:?}");
        let to = PullTo { what: Some(As::Hallway), ..by(&g, ft, 0.0) };
        self.try_edit(Edit::internal(Arc::new(PullRoom { grab: g, to })))
    }

    /// The same, at one that has to go.
    #[track_caller]
    fn with(shape: &str, gravity: bool, p: Vec3) -> Ship {
        let mut x = Ship::new(shape, gravity);
        x.pull(p).unwrap_or_else(|why| panic!("{p:?}: {why}"));
        x.walks_in(&format!("{p:?}"));
        x
    }

    fn walked(&self) -> Vec<Arc<Mesh>> {
        self.walked_of("Big")
    }

    fn walked_of(&self, name: &str) -> Vec<Arc<Mesh>> {
        let r = room(self.s(), name);
        r.parts.iter().filter(|p| p.job == OwnedJob::Walked).filter_map(|p| self.s().design().parts.held(p.part?)).flat_map(|p| p.meshes()).cloned().collect()
    }

    /// From near the hallway's far end along its middle to INTO_FT into the room and back, at the height of somebody's middle, whatever the order of the parts in the file.
    #[track_caller]
    fn walks_in(&self, what: &str) {
        assert_eq!(gaps(self.s()), [None], "{what}");
        let r = room(self.s(), "Hallway");
        let way = middle_line(&r);
        for (i, d) in orders(self.s().design()).iter().enumerate() {
            for l in way.windows(2) {
                assert_eq!(stopped(d, &l[0], &l[1], 0.02, flight_state()), None, "{what}, order {i}, going in from {:?}", l[0]);
                assert_eq!(stopped(d, &l[1], &l[0], 0.02, flight_state()), None, "{what}, order {i}, going out from {:?}", l[1]);
            }
        }
        let inside = way.last().unwrap();
        assert!(self.walked().iter().any(|m| is_inside_faces(m, inside)), "{what}: {inside:?} is in no space of the room");
    }

    /// The room has the shape its hull part has now: nowhere outside it, and near it on every side. One with gravity stands on the hull's bottom.
    #[track_caller]
    fn fills(&self, what: &str) {
        let whole = whole_of(self.s(), HULL).unwrap().unwrap();
        let skin = skin_of_faces(&whole).unwrap();
        let over = if room(self.s(), "Big").gravity.iter().any(|g| g.on) { 1.0 } else { 0.0 };
        for p in self.walked().iter().flat_map(|m| m.shape.pos.view().iter()).map(|p| [p[0], p[1], p[2] + over]) {
            assert!(skin_winding(&skin, &p, false).abs() > 0.5 && skin_distance(&skin, &p, f64::INFINITY) > 0.6, "{what}: the room reaches to {p:?}");
        }
        let round = |l: &[Arc<Mesh>]| box_of(l.iter().flat_map(|m| m.shape.pos.view().iter())).unwrap();
        let (space, part) = (round(&self.walked()), round(&[whole]));
        for k in 0..3 {
            assert!(space.min[k] - part.min[k] < INTO_FT && part.max[k] - space.max[k] < INTO_FT, "{what}: the room ends at {:?} to {:?}, its part at {:?} to {:?}", space.min, space.max, part.min, part.max);
        }
        let said: Vec<String> = interior_problems(self.s().design(), self.s().companion()).unwrap().into_iter().map(|p| p.title.to_string()).filter(|t| t.contains("follow")).collect();
        assert_eq!(said, Vec::<String>::new(), "{what}");
    }

    /// How much of the hull is open, of the holes Drydock knows.
    fn hole(&self) -> f64 {
        area(&whole_of(self.s(), HULL).unwrap().unwrap()) - area(&hull_of(self))
    }
}

fn area(m: &Arc<Mesh>) -> f64 {
    mesh_tris(m).map(|t| length(&cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0]))) / 2.0).sum()
}

/// The middle of a straight or bent hallway at the height of somebody's middle, from near its far end, and on into the room.
fn middle_line(r: &RoomRecord) -> Vec<Vec3> {
    let Space::Run(run) = &r.seen else { panic!("no path") };
    let mut l: Vec<Vec3> = std::iter::once(run.start).chain(run.legs.iter().map(|x| x.to)).map(|p| apply_point(&r.frame, &[p[0], p[1], p[2] + 3.1])).rev().collect();
    l[0] = lerp(&l[0], &l[1], 0.15);
    let (a, b) = (l[l.len() - 2], l[l.len() - 1]);
    l.push(add_scaled(&b, &sub(&b, &a), INTO_FT / distance(&a, &b)));
    l
}

fn moved(by: Vec3) -> Mat4 {
    [1.0, 0.0, 0.0, by[0], 0.0, 1.0, 0.0, by[1], 0.0, 0.0, 1.0, by[2], 0.0, 0.0, 0.0, 1.0]
}

/// About the ship's x, y or z, through its zero point.
fn turned(axis: usize, deg: f64) -> Mat4 {
    let (c, s) = (cos(deg.to_radians()), sin(deg.to_radians()));
    match axis {
        0 => [1.0, 0.0, 0.0, 0.0, 0.0, c, -s, 0.0, 0.0, s, c, 0.0, 0.0, 0.0, 0.0, 1.0],
        1 => [c, 0.0, s, 0.0, 0.0, 1.0, 0.0, 0.0, -s, 0.0, c, 0.0, 0.0, 0.0, 0.0, 1.0],
        _ => [c, -s, 0.0, 0.0, s, c, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0],
    }
}

/// Where the ball's skin is at a height, some degrees round from +x.
fn on_ball(deg: f64, z: f64) -> Vec3 {
    let r = (39.8_f64 * 39.8 - z * z).sqrt();
    [r * cos(deg.to_radians()), r * sin(deg.to_radians()), z]
}

/// Low in a ball its wall leans out over the hallway, and high up it leans in.
#[test]
fn a_hallway_out_of_any_wall_can_be_walked() {
    for gravity in [false, true] {
        for (deg, z) in [(3.0, 0.0), (4.0, 12.0), (10.0, 20.0), (184.0, 22.0), (3.0, -12.0), (190.0, -18.0), (12.0, -22.0)] {
            Ship::with(BALL, gravity, on_ball(deg, z));
        }
        for (y, z) in [(-20.0, 0.0), (5.0, 6.0), (20.0, 3.0), (-30.0, 9.0)] {
            // On the side of the wedge.
            let (k, u) = ((y + 45.0) / 95.0, (z + 12.0) / 26.0);
            let x = (30.0 - 14.0 * k) * (1.0 - u) + (18.0 - 10.0 * k) * u;
            Ship::with(WEDGE, gravity, [x, y, z]);
        }
    }
}

/// A hull round the ship's length: rings of so many corners, each at a place along it with its radius.
fn round_hull(rings: &[[f64; 2]], round: usize) -> String {
    let long = rings.len();
    let (mut at, mut faces) = (vec![], vec![]);
    for [y, r] in rings {
        at.extend((0..round).map(|k| std::f64::consts::TAU * k as f64 / round as f64).map(|a| [r * cos(a), *y, r * sin(a)]));
    }
    at.extend([[0.0, rings[0][0], 0.0], [0.0, rings[long - 1][0], 0.0]]);
    for k in 0..round {
        let id = |i: usize, k: usize| i * round + k % round;
        faces.push(vec![long * round, id(0, k), id(0, k + 1)]);
        faces.push(vec![long * round + 1, id(long - 1, k + 1), id(long - 1, k)]);
        faces.extend((0..long - 1).map(|i| vec![id(i, k), id(i + 1, k), id(i + 1, k + 1), id(i, k + 1)]));
    }
    format!(r#"{{"shape":"mesh","args":[{at:?},{faces:?}]}}"#)
}

/// A long round hull that tapers to both ends.
fn spindle() -> String {
    round_hull(&(0..41).map(|i| -1.0 + f64::from(i) / 20.0).map(|u: f64| [90.0 * u, (13.0 * (1.0 - pow(u.abs(), 1.6))).max(0.05)]).collect::<Vec<_>>(), 32)
}

/// A pipe 28 ft thick with half a ball at both ends.
fn pill() -> String {
    let end: Vec<[f64; 2]> = (0..12).map(|i| std::f64::consts::FRAC_PI_2 * (f64::from(i) + 0.5) / 12.0).map(|a| [31.0 + 14.0 * sin(a), 14.0 * cos(a)]).collect();
    round_hull(&end.iter().rev().map(|[y, r]| [-y, *r]).chain(end.iter().copied()).collect::<Vec<_>>(), 36)
}

/// A ball of flat faces with a point at both ends of the ship's length.
fn ball() -> String {
    let end: Vec<[f64; 2]> = (0..16).map(|i| std::f64::consts::FRAC_PI_2 * (f64::from(i) + 0.5) / 16.0).map(|a| [40.0 * sin(a), 40.0 * cos(a)]).collect();
    round_hull(&end.iter().rev().map(|[y, r]| [-y, *r]).chain(end.iter().copied()).collect::<Vec<_>>(), 48)
}

/// Thick at both ends and narrow between them.
fn waist() -> String {
    let r = |u: f64| 7.0 + 15.0 * pow(sin(std::f64::consts::PI * (u.abs() * 1.15).min(1.0)), 2.0) * if u.abs() < 0.95 { 1.0 } else { 0.6 };
    round_hull(&(0..41).map(|i| -1.0 + f64::from(i) / 20.0).map(|u: f64| [60.0 * u, r(u)]).collect::<Vec<_>>(), 36)
}

/// The hull part as it is, holes and all.
fn hull_of(x: &Ship) -> Arc<Mesh> {
    x.s().design().parts.held(HULL).unwrap().meshes().next().unwrap().clone()
}

/// Where the hole's side crosses a face that slants far away from it, its corner there lay a little beside that face, and the hull stayed open for good.
#[test]
fn a_hole_in_a_round_hull_closes_again() {
    let end = |x: f64, z: f64| ([x, -42.7, z], [0.0, -1.0, 0.0]);
    let side = ([-4.523062814723989, 55.281207203865044, 3.452553497511067], [-0.9788128936203161, 0.2047567319592294, 0.0]);
    for (shape, kind, (at, out), w, h) in [
        (pill(), "opening", end(-5.0, 5.8), 4.0, 7.0),
        (pill(), "opening", end(-5.0, 5.5), 4.0, 7.0),
        (pill(), "opening", end(-4.9, 5.8), 4.0, 7.0),
        (waist(), "window", side, 3.250729560852051, 3.772416114807129),
    ] {
        let what = format!("a {kind} at {at:?}");
        let mut x = Ship::new(&shape, false);
        let was = hull_of(&x);
        assert!(open_edges(&was).is_empty(), "{what}");
        x.go(&format!(r#"{{"op":"addRoomLink","args":[{{"kind":"{kind}","from":"$Big","to":"outside","at":{:?},"outline":{}}}]}}"#, door(at, scale(&out, -1.0), [0.0, 0.0, 1.0]), standing(w, h)));
        assert_eq!(gaps(x.s()), [None], "{what}");
        assert!(!open_edges(&hull_of(&x)).is_empty(), "{what}: no hole");
        // What the room is made from: with an open edge in it, the room stops following.
        assert_eq!(open_edges(&whole_of(x.s(), HULL).unwrap().unwrap()).len(), 0, "{what}: the hull isn't closed but for its hole");
        x.go(r##"{"op":"removeRoomLink","args":["#0"]}"##);
        let now = hull_of(&x);
        assert_eq!(open_edges(&now).len(), 0, "{what}: the hull stays open");
        assert_eq!((now.faces(), now.corners_len()), (was.faces(), was.corners_len()), "{what}: the hull isn't as it was");
        assert!((signed_volume(&now) / signed_volume(&was) - 1.0).abs() < 1e-9, "{what}: the hull has another volume");
    }
}

/// The room with a platform pulled so many feet out of its wall, and what was said.
#[track_caller]
fn with_platform(room_alone: &Ship, p: Vec3, ft: f64) -> (Ship, Vec<String>) {
    let s = room_alone.s();
    let mut x = Ship { doc: DesignDocument::new(s.design().clone(), Some(s.companion().clone())).unwrap() };
    let a = GrabAsk { room: Some(RoomRef::Key(key(s, "Big"))), ..ask(p, scale(&p, -1.0 / length(&p))) };
    let g = room_grab(s.design(), s.companion(), &a).unwrap().unwrap_or_else(|| panic!("no wall at {p:?}"));
    let notes = x.try_edit(Edit::internal(Arc::new(PullRoom { to: by(&g, -ft, 0.0), grab: g }))).unwrap_or_else(|why| panic!("{p:?}: {why}"));
    (x, notes)
}

/// Low in a round hull the wall leans out by unlike amounts along a platform's back, and the outline that goes on to it crossed itself: the pull was refused, for a "cutter" that wasn't closed.
#[test]
fn a_platform_out_of_a_wall_that_leans_out() {
    let bare = Ship::new(&pill(), true);
    for (p, ft) in [([-1.84, -40.51, -10.07], 6.2), ([1.21, 40.39, -10.26], 8.2)] {
        let (x, _) = with_platform(&bare, p, ft);
        let on = apply_point(&room(x.s(), "Platform").frame, &[0.0, 0.0, 1.5]);
        let held = ["Platform", "Big"].map(|name| x.walked_of(name).iter().any(|m| is_inside_faces(m, &on)));
        assert_eq!(held, [true, false], "{p:?}: who is on the platform, at {on:?}, is on it alone");
    }
}

/// Where three corners of a room's space lay in one line, it had a face as thin as a line there, and nothing could be cut out of that space, wherever it was: whoever stood on a platform was in the room
/// as well, and fell through now and then.
#[test]
fn a_platform_out_of_a_round_wall_has_its_place_to_itself() {
    /// Where one steps across from one space into the other both go on by less than this.
    const HAIR_FT: f64 = 0.06;
    type Pull = (Vec3, f64);
    let hulls: [(&str, String, &[Pull]); 4] = [
        ("ball", ball(), &[([23.82, 31.20, -7.30], 16.3), ([-14.76, 32.19, -18.56], 26.7), ([2.09, -39.94, 0.03], 18.5)]),
        ("spindle", spindle(), &[([2.84, 75.55, -1.38], 27.0), ([-7.88, -39.10, -5.42], 22.5), ([-8.86, 12.76, -8.69], 4.0), ([-3.97, -67.31, -2.74], 11.8)]),
        ("waist", waist(), &[([7.34, 41.10, -10.38], 11.1)]),
        ("pill", pill(), &[([0.0, -44.97, 0.30], 24.0)]),
    ];
    for (hull, shape, pulls) in hulls {
        let bare = Ship::new(&shape, true);
        for t in bare.walked().iter().flat_map(|m| mesh_tris(m).collect::<Vec<_>>()) {
            let longest = distance(&t[0], &t[1]).max(distance(&t[1], &t[2])).max(distance(&t[2], &t[0]));
            assert!(length(&cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0]))) > 1e-4 * longest, "{hull}: a face as thin as a line, {t:?}");
        }
        for (p, ft) in pulls {
            let what = format!("{hull}, {p:?} by {ft} ft");
            let (x, notes) = with_platform(&bare, *p, *ft);
            assert!(!notes.iter().any(|n| n.contains("couldn't cut")), "{what}: {notes:?}");
            let (own, big) = (x.walked_of("Platform"), x.walked_of("Big"));
            let deep_in = |l: &[Arc<Mesh>], q: &Vec3| l.iter().any(|m| is_inside_faces(m, q) && skin_of_faces(m).is_some_and(|s| skin_distance(&s, q, 1.0) > HAIR_FT));
            let mut on_it = 0;
            for m in &own {
                let b = box_of(m.shape.pos.view().iter()).unwrap();
                for i in 0..12 * 12 * 6 {
                    let t = [i % 12, i / 12 % 12, i / 144].map(f64::from);
                    let q: Vec3 = std::array::from_fn(|k| b.min[k] + (b.max[k] - b.min[k]) * (t[k] + 0.47) / [12.0, 12.0, 6.0][k]);
                    if deep_in(&own, &q) {
                        on_it += 1;
                        assert!(!deep_in(&big, &q), "{what}: {q:?} is on the platform and in the room");
                    }
                }
            }
            // The one near the spindle's end has only the tip of the room over it, 1 ft by 0.2 ft.
            assert!(on_it > 30, "{what}: {on_it}");
            // Nor does the check take the hair for more.
            assert!(!interior_problems(x.s().design(), x.s().companion()).unwrap().iter().any(|p| p.id == "rooms-overlap"), "{what}");
        }
    }
}

/// Before a wall at a slant, high over the room's floor: the way goes as far in at every height up its sides, so there is floor under people until they are in the room.
#[test]
fn a_way_before_a_slanting_wall_is_as_deep_at_every_height() {
    let x = Ship::with(&spindle(), true, [-12.03, -15.43, 1.91]);
    for l in middle_line(&room(x.s(), "Hallway")).windows(2) {
        for k in 0..=100 {
            let p = lerp(&l[0], &l[1], f64::from(k) / 100.0);
            let over = height_above_floor(x.s().design(), &p, flight_state(), None).unwrap();
            assert!(over > 2.9, "at {p:?} the floor is {over} ft under people's middle");
        }
    }
}

/// With people half as far from the hull as they are by themselves, the game lets them through it beside a hole. There the room holds them at its edge with a barrier 12 ft high; under a mouth over the
/// floor it ends there, and whoever comes by the hallway gets in.
#[test]
fn a_hallway_that_begins_over_the_floor() {
    let mut barriers = 0;
    for gravity in [false, true] {
        for z in [-7.0, -6.5, -5.0, -3.0] {
            for ft in [14.0, 18.0, 22.0, 24.0, 30.0] {
                let mut x = Ship::apart(BOX, gravity, HULL_INSET_FT / 2.0);
                x.pull_by([20.0, 0.0, z], ft).unwrap();
                let what = format!("{ft} ft at {z}, gravity {gravity}");
                x.walks_in(&what);
                barriers += room(x.s(), "Big").parts.iter().filter(|p| p.job == OwnedJob::Edge && p.part.is_some()).count();
                // Under the mouth, beside it and far from it.
                for y in [0.0, 6.0, -30.0] {
                    let d = x.s().design();
                    assert!(stopped(d, &[15.0, y, -8.9], &[27.0, y, -8.9], 0.02, flight_state()).is_some(), "{what}: nobody is held at y {y}");
                }
            }
        }
    }
    assert!(barriers > 0);
}

/// One that would open onto nothing is refused, and why is said.
#[test]
fn a_hallway_that_opens_onto_nothing_is_refused() {
    // So near the end of this hull nobody has room.
    let mut x = Ship::new(&spindle(), false);
    let was = x.s().clone();
    let why = x.pull([2.71, 67.11, -4.05]).unwrap_err();
    assert!(why.contains("the hallway wouldn't open into Big: "), "{why}");
    assert!(x.s().same(&was));
}

#[test]
fn a_part_moved_or_turned_keeps_its_hallway() {
    for shape in [BALL, BOX] {
        let at = if shape == BALL { on_ball(2.0, 0.0) } else { [20.0, 0.0, 1.0] };
        for (what, m) in [("up a hair", moved([0.0, 0.0, 0.3])), ("up", moved([0.0, 0.0, 1.0])), ("down", moved([0.0, 0.0, -2.0])), ("aside", moved([0.0, 3.0, 0.0])), ("out", moved([-3.0, 0.0, 0.0])), ("up and out", moved([-2.0, 0.0, 1.0])), ("turned", turned(2, 2.0)), ("rolled", turned(1, 2.0))] {
            let mut x = Ship::with(shape, false, at);
            let was = x.hole();
            x.go(&format!(r#"{{"op":"transformParts","args":[[{HULL}],{m:?}]}}"#));
            x.walks_in(what);
            x.fills(what);
            assert!((x.hole() - was).abs() < 0.2 * was, "{what}: a hole of {} square feet, and {was} before", x.hole());
        }
    }
}

/// Moved so far that what is left of the opening lies over everyone's head, or ends under it, the two are told to have come apart; moved back they are joined.
#[test]
fn a_hallway_nobody_gets_through_comes_apart() {
    for (up, open) in [(10.0, true), (17.0, false), (-5.0, true), (-8.5, false)] {
        let mut x = Ship::with(BOX, false, [20.0, 0.0, 1.0]);
        let step = |z: f64| format!(r#"{{"op":"transformParts","args":[[{HULL}],{:?}]}}"#, moved([0.0, 0.0, z]));
        let told = x.go(&step(up));
        if open {
            x.walks_in(&format!("moved by {up}"));
            continue;
        }
        assert!(gaps(x.s())[0].is_some() && told.iter().any(|t| t.contains("came apart")), "moved by {up}: {told:?}");
        x.go(&step(-up));
        x.walks_in(&format!("moved by {up} and back"));
    }
}

/// A long platform before a mouth in a round or a leaning wall: moved up or down, the hallway can be walked by the lowest and the highest body, or it is apart and that is said. A slab at the height of people's
/// middle holds them up there, and the way under it has a leaning end, which takes nobody up over it.
#[test]
fn a_slab_before_a_mouth_in_a_leaning_wall_is_told() {
    const LEANS: &str = r#"{"shape":"mesh","args":[[[-36,-30,-20],[36,-30,-20],[36,30,-20],[-36,30,-20],[-30,-30,20],[30,-30,20],[30,30,20],[-30,30,20]],[[3,2,1,0],[4,5,6,7],[0,1,5,4],[1,2,6,5],[2,3,7,6],[3,0,4,7]]]}"#;
    let (mut apart, mut joined_up) = (0, 0);
    for (shape, wall) in [(BALL, 39.8), (LEANS, 32.9)] {
        for gravity in [true, false] {
            let mut x = Ship::new(shape, gravity);
            x.pull_by([wall, 0.0, 0.0], 30.0).unwrap();
            // Along the hallway's own way, which goes out square to the wall.
            let f = room(x.s(), "Hallway").frame;
            let deck = multiply(&f, &moved([-22.5, 0.0, 0.0]));
            x.go(&format!(r##"{{"op":"makeRoom","args":[{{"starter":"box","size":[45,8,5],"frame":{deck:?}}},{{"name":"Stage","platform":{{"in":"$Big","joint":"#0"}}}}]}}"##));
            let start = bytes(x.s()).unwrap();
            for up in [0.0, -3.3, 1.0, 2.0, 2.6, 3.0, 3.3, 3.6, 4.0, 5.0] {
                let what = format!("{wall}, gravity {gravity}, up by {up}");
                let told = if up == 0.0 { vec![] } else { x.go(&format!(r#"{{"op":"transformParts","args":[[{HULL}],{:?}]}}"#, moved([0.0, 0.0, up]))) };
                let ships = orders(x.s().design());
                let free = |h: f64, y: f64| {
                    let [a, b] = [12.0, -14.0].map(|along| apply_point(&f, &[along, y, h]));
                    ships.iter().all(|d| stopped(d, &a, &b, 0.02, flight_state()).is_none() && stopped(d, &b, &a, 0.02, flight_state()).is_none())
                };
                let walks = [2.95, 3.15].into_iter().all(|h| [0.0, 1.1, -1.1].into_iter().any(|y| free(h, y)));
                let joined = gaps(x.s()) == [None];
                assert_eq!(joined, walks, "{what}: {told:?}");
                assert_eq!(joined, !told.iter().any(|t| t.contains("came apart")), "{what}: {told:?}");
                if joined { joined_up += 1 } else { apart += 1 }
                assert!(up == 0.0 || x.doc.undo().is_some());
                assert!(bytes(x.s()).unwrap() == start, "{what}: undone, it is another ship");
            }
        }
    }
    assert!(apart > 0 && joined_up > 0, "{apart} apart, {joined_up} joined");
}

#[test]
fn a_part_bent_or_tapered_keeps_its_room_and_its_hallway() {
    for shape in [BALL, BOX, WEDGE] {
        let at = match shape { BALL => on_ball(2.0, 0.0), BOX => [20.0, 0.0, 1.0], _ => [20.3, 0.0, 0.0] };
        for (what, how, range) in [("tapered", r#"{"taper":{"scale":0.6}}"#, "10,\"to\":40"), ("bent", r#"{"bend":{"angleDeg":10,"toward":[1,0,0]}}"#, "10,\"to\":40"), ("twisted", r#"{"twist":{"angleDeg":8}}"#, "10,\"to\":40")] {
            let mut x = Ship::with(shape, false, at);
            x.go(&format!(r#"{{"op":"deformPart","args":[{HULL},{how},{{"axis":"y","from":{range}}}]}}"#));
            x.fills(what);
            x.walks_in(what);
        }
    }
}

#[test]
fn a_part_is_sliced_beside_its_hallway() {
    for shape in [BALL, WEDGE] {
        let at = if shape == BALL { on_ball(2.0, 0.0) } else { [20.3, 0.0, 0.0] };
        for (y, side) in [(8.0, 1.0), (20.0, 1.0), (-15.0, -1.0)] {
            let mut x = Ship::with(shape, false, at);
            x.go(&format!(r#"{{"op":"slicePart","args":[{HULL},{{"point":[0,{y},0],"normal":[0,{side},0]}}]}}"#));
            x.fills(&format!("sliced at {y}"));
            x.walks_in(&format!("sliced at {y}"));
        }
        // Right through its mouth: the slice goes, and what is left of the opening is told. Before the mouth, the hallway is told to have come apart.
        for (y, joined, says) in [(1.0, true, "The opening between Big and Hallway is only"), (-20.0, false, "The connection between Big and Hallway came apart")] {
            let mut x = Ship::with(shape, false, at);
            let told = x.go(&format!(r#"{{"op":"slicePart","args":[{HULL},{{"point":[0,{y},0],"normal":[0,1,0]}}]}}"#));
            x.fills(&format!("sliced at {y}"));
            assert!(gaps(x.s())[0].is_none() == joined && told.iter().any(|t| t.contains(says)), "sliced at {y}: {told:?}");
        }
    }
}

/// The hole isn't as it was cut any more, and stays as the user made it; the room goes by the hull as if it were closed there.
#[test]
fn a_wall_shaped_at_the_hallways_mouth() {
    let mut x = Ship::with(BOX, false, [20.0, 0.0, 1.0]);
    let before = box_of(x.walked().iter().flat_map(|m| m.shape.pos.view().iter())).unwrap();
    x.go(&format!(r#"{{"op":"moveElements","args":[{HULL},{{"box":[[-99,-99,-99],[99,99,99]]}},[1,0,0,0,0,1,0,2,0,0,1.1,0,0,0,0,1]]}}"#));
    let whole = x.s().design().parts.held(HULL).unwrap().meshes().next().unwrap().clone();
    assert!(!open_edges(&whole).is_empty());
    let after = box_of(x.walked().iter().flat_map(|m| m.shape.pos.view().iter())).unwrap();
    assert!((after.max[1] - before.max[1] - 2.0).abs() < 0.1 && after.max[2] > before.max[2] + 1.0, "the room went from {before:?} to {after:?}");
    let said: Vec<String> = interior_problems(x.s().design(), x.s().companion()).unwrap().into_iter().map(|p| p.title.to_string()).filter(|t| t.contains("follow")).collect();
    assert_eq!(said, Vec::<String>::new());
    assert!(links(x.s())[0].ends.iter().all(|e| matches!(e, LinkEnd::Room { .. })) && rooms(x.s()).rooms.len() == 2);
}

/// The +x wall of the box moved out by some feet (in, below 0) with all that is in it: in Edit Mode, or pushed and pulled.
fn wall_by(ft: f64, push: bool) -> String {
    let wall = r#"{"box":[[19.9,-99,-99],[20.1,99,99]]}"#;
    if push { format!(r#"{{"op":"pushPull","args":[{HULL},{wall},{{"distance":{ft}}}]}}"#) } else { format!(r#"{{"op":"moveElements","args":[{HULL},{wall},{:?}]}}"#, moved([ft, 0.0, 0.0])) }
}

/// Farther than a hole was ever looked for: it is closed where it was and there in the wall's new place, the door goes along and so does the room.
#[test]
fn a_wall_with_a_door_moved_in_and_out() {
    for kind in ["door", "opening", "window"] {
        for (ft, push) in [(-6.0, false), (-2.5, true), (-0.5, false), (3.0, true), (9.0, false), (12.0, true)] {
            let what = format!("a {kind}, its wall moved by {ft}");
            let mut x = Ship::new(BOX, true);
            x.go(&format!(r#"{{"op":"addRoomLink","args":[{{"kind":"{kind}","from":"$Big","to":"outside","at":{:?},"outline":{}}}]}}"#, door([20.0, -10.0, -10.5], [-1.0, 0.0, 0.0], [0.0, 0.0, 1.0]), standing(4.0, 7.0)));
            let (start, was) = (bytes(x.s()).unwrap(), x.hole());
            x.go(&wall_by(ft, push));
            assert_eq!(gaps(x.s()), [None], "{what}");
            x.fills(&what);
            assert!((x.hole() - was).abs() < 1e-3 * was, "{what}: a hole of {} square feet, and {was} before", x.hole());
            let hull = |x: &Ship| x.s().design().parts.held(HULL).unwrap().meshes().next().unwrap().clone();
            let met = |x: &Ship| find_nearest_face(&hull(x), &[99.0, -10.0, -7.0], &[-1.0, 0.0, 0.0]).unwrap().loc[0];
            assert!(met(&x) < 0.0, "{what}: the wall is whole before it");
            let after = bytes(x.s()).unwrap();
            // Without it the wall is whole again, where it is now.
            x.go(r##"{"op":"removeRoomLink","args":["#0"]}"##);
            assert!(open_edges(&hull(&x)).is_empty() && (met(&x) - 20.0 - ft).abs() < 1e-6, "{what}: the wall is at {}", met(&x));
            assert!(x.doc.undo().is_some() && bytes(x.s()).unwrap() == after && x.doc.undo().is_some());
            assert!(bytes(x.s()).unwrap() == start, "{what}: undone, it is another ship");
        }
    }
}

#[test]
fn a_wall_with_a_hallway_moved_in_and_out() {
    for (ft, push) in [(-4.0, false), (-2.5, true), (3.0, false), (4.0, true)] {
        let what = format!("moved by {ft}");
        let mut x = Ship::with(BOX, true, [20.0, 0.0, 1.0]);
        let (start, was) = (bytes(x.s()).unwrap(), x.hole());
        x.go(&wall_by(ft, push));
        x.walks_in(&what);
        x.fills(&what);
        assert!((x.hole() - was).abs() < 0.01 * was, "{what}: a hole of {} square feet, and {was} before", x.hole());
        assert!(x.doc.undo().is_some() && bytes(x.s()).unwrap() == start);
    }
}

/// Where only the top edge of a wall goes, or the wall goes by shares, it bends round the hole, and its faces meet nowhere under it: the hole is closed straight across.
#[test]
fn a_hole_in_a_wall_that_was_bent_closes_again() {
    let top = r#"{"points":[[20,-40,12],[20,40,12]]}"#;
    for kind in ["door", "opening", "window", "hallway"] {
        for (by, more) in [([-5.0, 0.0, 0.0], ""), ([4.0, 0.0, 0.0], ""), ([-5.0, 0.0, 0.0], r#",{"falloff":{"reach":30}}"#)] {
            let what = format!("a {kind}, the wall's top moved by {by:?}{more}");
            let mut x = if kind == "hallway" { Ship::with(BOX, true, [20.0, 0.0, 1.0]) } else { Ship::new(BOX, true) };
            if kind != "hallway" {
                x.go(&format!(r#"{{"op":"addRoomLink","args":[{{"kind":"{kind}","from":"$Big","to":"outside","at":{:?},"outline":{}}}]}}"#, door([20.0, -10.0, -10.5], [-1.0, 0.0, 0.0], [0.0, 0.0, 1.0]), standing(4.0, 7.0)));
            }
            x.go(&format!(r#"{{"op":"moveElements","args":[{HULL},{top},{:?}{more}]}}"#, moved(by)));
            assert_eq!(open_edges(&whole_of(x.s(), HULL).unwrap().unwrap()).len(), 0, "{what}: the hull isn't closed but for its hole");
            x.go(r##"{"op":"removeRoomLink","args":["#0"]}"##);
            assert_eq!(open_edges(&hull_of(&x)).len(), 0, "{what}: the hull stays open");
        }
    }
}

/// Who moves the points of the hole alone has shaped it: it stays as they made it, and when its opening goes too.
#[test]
fn a_hole_shaped_by_hand_stays() {
    let mut x = Ship::new(BOX, false);
    let whole = area(&hull_of(&x));
    x.go(&format!(r#"{{"op":"addRoomLink","args":[{{"kind":"opening","from":"$Big","to":"outside","at":{:?},"outline":{}}}]}}"#, door([20.0, -10.0, -10.5], [-1.0, 0.0, 0.0], [0.0, 0.0, 1.0]), standing(4.0, 7.0)));
    assert!((whole - area(&hull_of(&x)) - 28.0).abs() < 0.01);
    x.go(&format!(r#"{{"op":"moveElements","args":[{HULL},{{"points":[[20,-12,-3.5],[20,-8,-3.5]]}},{:?}]}}"#, moved([0.0, 0.0, 2.0])));
    let shaped = whole - area(&hull_of(&x));
    assert!((shaped - 36.0).abs() < 0.01, "a hole of {shaped} square feet");
    x.go(r##"{"op":"removeRoomLink","args":["#0"]}"##);
    assert!((whole - area(&hull_of(&x)) - shaped).abs() < 1e-6, "with the opening gone, {} square feet of it are left", whole - area(&hull_of(&x)));
}
