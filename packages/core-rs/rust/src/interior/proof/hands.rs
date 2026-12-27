// SPDX-License-Identifier: MIT
//! What a hand takes hold of and what a pull makes (interior/hands): rooms of pieces, openings, bodies' rooms aside. Each pull is made in an upright room, in one that leans and in one
//! upside down, and has to come to the same numbers in the room's own frame.

use super::following::{crate_at, with};
use super::kit::{also, at, gaps, links, made, room, rooms, ship, UPRIGHT};
use super::{bytes, sound};
use crate::companion::{Ceiling, OwnedJob, Piece, RoomLinkKind, RoomRecord, Slope, Space, Text};
use crate::format::parts::PartId;
use crate::interior::given::RoomRef;
use crate::interior::hands::grab::room_grab;
use crate::interior::hands::means::{pull_made, pull_means};
use crate::interior::hands::{As, Grab, GrabAsk, Held, PullRoom, PullTo};
use crate::model::edit::{Command, Cx, Edit, State};
use crate::model::mat4::{apply_point, apply_vector, invert_affine, multiply, Mat4};
use crate::vec3::{add, add_scaled, box_of, dot, scale, Bounds, Vec3};
use std::sync::Arc;

/// Leaning by 40 degrees about y, and hanging head down.
pub(super) fn frames() -> [Mat4; 3] {
    let (c, s) = (40f64.to_radians().cos(), 40f64.to_radians().sin());
    [UPRIGHT, [c, 0.0, s, 3.0, 0.0, 1.0, 0.0, -2.0, -s, 0.0, c, 5.0, 0.0, 0.0, 0.0, 1.0], [1.0, 0.0, 0.0, 0.0, 0.0, -1.0, 0.0, 0.0, 0.0, 0.0, -1.0, 20.0, 0.0, 0.0, 0.0, 1.0]]
}

pub(super) fn space(edits: &[String]) -> State {
    ship([-300.0; 3], [300.0; 3], edits)
}

pub(super) fn key(s: &State, name: &str) -> Text {
    rooms(s).rooms.iter().find(|(_, r)| r.name == *name).unwrap_or_else(|| panic!("no room {name}")).0.clone()
}

pub(super) fn ask(at: Vec3, toward: Vec3) -> GrabAsk {
    GrabAsk { at, toward, near_ft: 0.5, room: None, whole: None, of: None, stretch: None, space: None }
}

/// A thing of a room by its name.
pub(super) fn held(s: &State, name: &str, of: &str, stretch: Option<[f64; 2]>, whole: bool) -> Grab {
    let a = GrabAsk { room: Some(RoomRef::Key(key(s, name))), of: Some(of.into()), stretch, whole: Some(whole), ..ask([0.0; 3], [0.0, 0.0, 1.0]) };
    room_grab(s.design(), s.companion(), &a).unwrap().unwrap_or_else(|| panic!("{name} has no {of}"))
}

pub(super) fn tried(s: &State, grab: &Grab, to: &PullTo) -> Result<State, String> {
    let op = PullRoom { grab: grab.clone(), to: to.clone() };
    Command::one(Edit::internal(Arc::new(op))).run(s, &mut Cx::default()).map(|d| d.state).map_err(|e| e.message)
}

pub(super) fn pulled(s: &State, grab: &Grab, to: &PullTo) -> State {
    let means = pull_means(s.design(), s.companion(), grab, to).unwrap();
    assert_eq!(means.why, None);
    tried(s, grab, to).unwrap_or_else(|e| panic!("{} of {}: {e}", grab.held.name(), grab.of))
}

/// So far out of the thing, and so far up there.
pub(super) fn by(g: &Grab, out: f64, up: f64) -> PullTo {
    PullTo { by: Some(add(&scale(&g.out, out), &scale(&g.up, up))), ..PullTo::default() }
}

pub(super) fn pieces(r: &RoomRecord) -> Vec<Piece> {
    let Space::Pieces(l) = &r.seen else { panic!("{} isn't drawn", r.name) };
    l.clone()
}

pub(super) fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

pub(super) fn level(p: &Piece) -> [f64; 2] {
    let Ceiling::Slope(c) = &p.ceiling else { panic!("a dome") };
    [p.floor.z, c.z]
}

pub(super) fn hall(size: Vec3, frame: &Mat4) -> State {
    space(&[made("box", "Hall", size, frame)])
}

pub(super) fn well(s: &State) {
    assert_eq!(sound(s).unwrap(), Vec::<String>::new());
    assert!(gaps(s).iter().all(Option::is_none), "{:?}", gaps(s));
}

/// A room of 40 by 30 by 20 with a ledge at +x, and a slope with a landing at -x.
fn full(frame: &Mat4) -> State {
    let s = hall([40.0, 30.0, 20.0], frame);
    let wall = held(&s, "Hall", "p1.1", None, true);
    let ledge = PullTo { what: Some(As::Ledge), ..by(&wall, -8.0, 0.0) };
    pulled(&s, &wall, &ledge)
}

#[test]
fn each_thing_is_found() {
    for frame in frames() {
        let s = full(&frame);
        let there = |p: Vec3, toward: Vec3| room_grab(s.design(), s.companion(), &ask(apply_point(&frame, &p), apply_vector(&frame, &toward))).unwrap();
        let what = |p: Vec3, toward: Vec3| there(p, toward).map(|g| (g.held, g.of.to_string()));
        assert_eq!(what([0.0, -15.0, 5.0], [0.0, 1.0, 0.0]), Some((Held::Wall, "p1.0".to_owned())));
        assert_eq!(what([-5.0, 2.0, 0.0], [0.0, 0.0, 1.0]), Some((Held::Floor, "p1.floor".to_owned())));
        assert_eq!(what([-5.0, 2.0, 20.0], [0.0, 0.0, -1.0]), Some((Held::Ceiling, "p1.ceiling".to_owned())));
        assert_eq!(what([-5.0, -15.0, 0.3], [0.0, 1.0, 0.0]), Some((Held::Edge, "p1.0/floor".to_owned())));
        assert_eq!(what([-5.0, -15.0, 19.8], [0.0, 1.0, 0.0]), Some((Held::Edge, "p1.0/ceiling".to_owned())));
        // Just past the reach of the edge it is the wall.
        assert_eq!(what([-5.0, -15.0, 0.6], [0.0, 1.0, 0.0]).map(|x| x.0), Some(Held::Wall));
        // The ledge's open edge, taken on the front of its slab: of the piece over it.
        let edge = there([12.0, 3.0, 9.8], [-1.0, 0.0, 0.0]).unwrap();
        assert_eq!(edge.held, Held::Edge);
        assert!(dot(&edge.out, &apply_vector(&frame, &[-1.0, 0.0, 0.0])) > 0.999);
        // Found again by its name.
        assert_eq!(held(&s, "Hall", &edge.of.to_string(), None, false).of, edge.of);
        assert!(there([0.0, 0.0, 9.0], [0.0, 0.0, 1.0]).is_none(), "nothing in the middle of the air");
    }
}

#[test]
fn a_hallways_things_are_found() {
    let run = r#"{"start":[0,0,0],"legs":[{"id":"l1","to":[40,0,0]},{"id":"l2","to":[40,40,0]}],"closed":false,"width":8,"height":9}"#;
    let s = space(&[format!(r#"{{"op":"addCorridor","args":[{{"run":{run},"name":"Way"}}]}}"#)]);
    let what = |p: Vec3, toward: Vec3| room_grab(s.design(), s.companion(), &ask(p, toward)).unwrap().map(|g| (g.held, g.of.to_string()));
    assert_eq!(what([20.0, 4.0, 4.0], [0.0, -1.0, 0.0]), Some((Held::Wall, "l1.left".to_owned())));
    assert_eq!(what([40.0, 40.0, 4.0], [0.0, -1.0, 0.0]), Some((Held::End, "end".to_owned())));
    assert_eq!(what([43.8, 40.0, 4.0], [0.0, -1.0, 0.0]), Some((Held::Post, "end".to_owned())));
    assert_eq!(what([0.0, 0.0, 4.0], [1.0, 0.0, 0.0]), Some((Held::End, "start".to_owned())));
    let mid = held(&s, "Way", "l1", None, false);
    assert_eq!((mid.held, mid.stretch), (Held::Middle, [-20.0, 20.0]));
    assert!(near(mid.at[0], 20.0) && near(mid.out[1], 1.0));
}

#[test]
fn a_first_stretch() {
    let s = hall([30.0, 9.0, 10.0], &UPRIGHT);
    let on = |p: Vec3, toward: Vec3| room_grab(s.design(), s.companion(), &ask(p, toward)).unwrap().unwrap().stretch;
    let long = on([4.0, -4.5, 5.0], [0.0, 1.0, 0.0]);
    assert!(near(long[0], 0.0) && near(long[1], 8.0), "{long:?}");
    // It stops at the corner, and a short wall is taken whole.
    let end = on([14.0, -4.5, 5.0], [0.0, 1.0, 0.0]);
    assert!(near(end[1], 15.0) && near(end[0], 7.0), "{end:?}");
    let short = on([15.0, 1.0, 5.0], [-1.0, 0.0, 0.0]);
    assert!(near(short[0], -4.5) && near(short[1], 4.5), "{short:?}");
    // It never goes over a bay that is there.
    let bay = pulled(&s, &held(&s, "Hall", "p1.0", Some([-4.0, 4.0]), false), &PullTo { by: Some([0.0, -5.0, 0.0]), ..PullTo::default() });
    let beside = room_grab(bay.design(), bay.companion(), &ask([5.0, -4.5, 5.0], [0.0, 1.0, 0.0])).unwrap().unwrap().stretch;
    assert!(beside[0] > 4.0 - 1e-6 && beside[1] < 15.0 + 1e-6, "{beside:?}");
}

#[test]
fn the_nearest_of_two() {
    let s = space(&[made("box", "West", [20.0, 20.0, 10.0], &at([-10.0, 0.0, 0.0])), made("box", "East", [20.0, 20.0, 10.0], &at([10.0, 0.0, 0.0]))]);
    let from = |x: f64| room_grab(s.design(), s.companion(), &ask([0.0, 1.0, 5.0], [x, 0.0, 0.0])).unwrap().unwrap().room;
    assert_eq!((from(-1.0), from(1.0)), (RoomRef::Key(key(&s, "West")), RoomRef::Key(key(&s, "East"))));
}

/// Told in a release build, where it is under 4 ms.
#[test]
fn quick_in_a_city() {
    let edits: Vec<String> = (0..200).map(|i| made("box", &format!("Room {i}"), [18.0, 18.0, 10.0], &at([f64::from(i % 20) * 25.0 - 240.0, f64::from(i / 20) * 25.0 - 120.0, 0.0]))).collect();
    let s = space(&edits);
    let one = |x: f64| room_grab(s.design(), s.companion(), &ask([x, -9.0, 4.0], [0.0, 1.0, 0.0])).unwrap();
    one(0.0);
    let from = std::time::Instant::now();
    (0..500).for_each(|i| drop(one(f64::from(i) - 250.0)));
    let each = from.elapsed().as_secs_f64() * 1000.0 / 500.0;
    println!("{each:.3} ms each");
    assert!(each < if cfg!(debug_assertions) { 60.0 } else { 4.0 });
}

#[test]
fn a_found_room_is_held_and_says_so() {
    let kept = hall([20.0, 20.0, 10.0], &UPRIGHT);
    let s = State::new(kept.design().clone(), crate::companion::empty_companion());
    let g = room_grab(s.design(), s.companion(), &ask([0.0, -10.0, 5.0], [0.0, 1.0, 0.0])).unwrap().unwrap();
    assert!(g.found && matches!(g.room, RoomRef::Part(_)));
    assert_eq!(pull_means(s.design(), s.companion(), &g, &by(&g, 5.0, 0.0)).unwrap().what, As::Bay);
    let RoomRef::Part(id) = g.room else { return };
    let adopted = also(&s, &format!(r#"{{"op":"adoptRoom","args":[[{id}]]}}"#));
    let bay = pulled(&adopted, &g, &by(&g, 5.0, 0.0));
    assert_eq!(rooms(&bay).rooms.values().map(|r| pieces(r).len()).collect::<Vec<_>>(), [2]);
}

#[test]
fn a_bay() {
    for frame in frames() {
        let s = space(&[made("box", "Hall", [40.0, 30.0, 12.0], &frame), made("box", "Far", [10.0, 10.0, 8.0], &at([200.0, 200.0, 0.0]))]);
        let g = held(&s, "Hall", "p1.0", Some([-4.0, 4.0]), false);
        let to = by(&g, 6.0, 0.0);
        let now = pulled(&s, &g, &to);
        let l = pieces(&room(&now, "Hall"));
        assert_eq!(l.len(), 2);
        assert_eq!(level(&l[1]), [0.0, 12.0]);
        let ys: Vec<f64> = l[1].outline.iter().map(|c| c.at[1]).collect();
        assert!(near(ys.iter().copied().fold(f64::INFINITY, f64::min), -21.0));
        well(&now);
        // What is beside it is as it was, to the very parts.
        for p in &room(&s, "Far").parts {
            let id = p.part.unwrap();
            assert!(Arc::ptr_eq(s.design().parts.held(id).unwrap(), now.design().parts.held(id).unwrap()));
        }
        let made = pull_made(now.design(), now.companion(), &g, &to).unwrap().unwrap();
        assert!(made.whole && made.of.to_string().starts_with(&format!("{}.", l[1].id)), "{}", made.of);
        assert!(near(made.stretch[1] - made.stretch[0], 8.0));
    }
}

#[test]
fn a_bay_becomes_a_hallway() {
    for frame in frames() {
        let s = hall([40.0, 30.0, 12.0], &frame);
        let g = held(&s, "Hall", "p1.0", Some([-4.0, 4.0]), false);
        let to = by(&g, 8.01, 0.0);
        let now = pulled(&s, &g, &to);
        assert_eq!((rooms(&now).rooms.len(), pieces(&room(&now, "Hall")).len()), (2, 1));
        let Space::Run(run) = &room(&now, "Hallway").seen else { panic!("no path") };
        // As wide as the stretch, and no higher than ten feet.
        assert_eq!((run.width, run.height), (8.0, 10.0));
        assert_eq!(links(&now).iter().map(|l| l.kind).collect::<Vec<_>>(), [RoomLinkKind::Opening]);
        well(&now);
        assert_eq!(pull_made(now.design(), now.companion(), &g, &to).unwrap().unwrap().held, Held::End);
        // Told to stay a bay, it does.
        let bay = pulled(&s, &g, &PullTo { what: Some(As::Bay), ..to.clone() });
        assert_eq!((rooms(&bay).rooms.len(), pieces(&room(&bay, "Hall")).len()), (1, 2));
        let own = pulled(&s, &g, &PullTo { what: Some(As::Room), ..to });
        assert_eq!((rooms(&own).rooms.len(), links(&own).len()), (2, 1));
        well(&own);
    }
}

#[test]
fn a_hallway_goes_to_the_room_it_meets() {
    let s = space(&[made("box", "Hall", [20.0, 20.0, 10.0], &UPRIGHT), made("box", "Mess", [20.0, 20.0, 10.0], &at([50.0, 0.0, 0.0]))]);
    let g = held(&s, "Hall", "p1.1", Some([-4.0, 4.0]), false);
    let to = by(&g, 31.0, 0.0);
    assert_eq!(pull_means(s.design(), s.companion(), &g, &to).unwrap().joins, Some(key(&s, "Mess")));
    let now = pulled(&s, &g, &to);
    assert_eq!(links(&now).len(), 2);
    well(&now);
}

#[test]
fn a_ledge() {
    for frame in frames() {
        let s = full(&frame);
        let l = pieces(&room(&s, "Hall"));
        assert_eq!(l.iter().map(level).collect::<Vec<_>>(), [[0.0, 20.0], [0.0, 9.0], [10.0, 20.0]]);
        assert_eq!(l[0].id, *"p1");
        well(&s);
        let deeper = |g: &Grab| pulled(&s, g, &by(g, 3.0, 0.0));
        let to_room = |v: Vec3| apply_vector(&frame, &v);
        let edge = room_grab(s.design(), s.companion(), &ask(apply_point(&frame, &[12.0, 0.0, 10.0]), to_room([-1.0, 0.0, 0.0]))).unwrap().unwrap();
        let x: Vec<f64> = pieces(&room(&deeper(&edge), "Hall"))[2].outline.iter().map(|c| c.at[0]).collect();
        assert!(near(x.iter().copied().fold(f64::INFINITY, f64::min), 9.0), "{x:?}");
    }
}

#[test]
fn a_wall_moves_with_what_hangs_on_it() {
    for frame in frames() {
        let s = hall([40.0, 30.0, 12.0], &frame);
        let bay = pulled(&s, &held(&s, "Hall", "p1.0", Some([-4.0, 4.0]), false), &by(&held(&s, "Hall", "p1.0", None, true), 6.0, 0.0));
        let g = held(&bay, "Hall", "p1.0", None, true);
        let now = pulled(&bay, &g, &by(&g, 5.0, 0.0));
        let l = pieces(&room(&now, "Hall"));
        let least = |p: &Piece| p.outline.iter().map(|c| c.at[1]).fold(f64::INFINITY, f64::min);
        assert!(near(least(&l[0]), -20.0) && near(least(&l[1]), -26.0), "{} {}", least(&l[0]), least(&l[1]));
        well(&now);
    }
}

#[test]
fn a_shared_wall() {
    let s = space(&[made("box", "West", [20.0, 20.0, 10.0], &at([-10.0, 0.0, 0.0])), made("box", "East", [20.0, 20.0, 10.0], &at([10.0, 0.0, 0.0]))]);
    let g = held(&s, "West", "p1.1", None, true);
    let now = pulled(&s, &g, &by(&g, 4.0, 0.0));
    let xs = |name: &str| pieces(&room(&now, name))[0].outline.iter().map(|c| c.at[0]).fold([f64::INFINITY, f64::NEG_INFINITY], |[a, b], x| [a.min(x), b.max(x)]);
    assert_eq!((xs("West"), xs("East")), ([-10.0, 14.0], [-6.0, 10.0]));
}

#[test]
fn a_floor_slopes() {
    for frame in frames() {
        let s = hall([20.0, 36.0, 12.0], &frame);
        let g = held(&s, "Hall", "p1.2/floor", None, false);
        let now = pulled(&s, &g, &by(&g, 0.0, -5.0));
        let f = pieces(&room(&now, "Hall"))[0].floor;
        assert!(near(f.y, -5.0 / 36.0) && near(f.x, 0.0) && near(f.z, -2.5), "{f:?}");
        well(&now);
    }
}

/// Three pulls from a level floor: 5 ft down, and a landing of 8 ft at both ends.
fn two_landings_in(frame: &Mat4) -> State {
    let mut s = hall([20.0, 36.0, 12.0], frame);
    let pull = |s: &State, of: &str, out: f64, up: f64| { let g = held(s, "Hall", of, None, false); pulled(s, &g, &by(&g, out, up)) };
    s = pull(&s, "p1.2/floor", 0.0, -5.0);
    assert_eq!(held(&s, "Hall", "p1.2/floor", None, false).held, Held::Break);
    s = pull(&s, "p1.2/floor", -8.0, 0.0);
    pull(&s, "p1.0/floor", -8.0, 0.0)
}

#[test]
fn two_landings() {
    for frame in frames() {
        let s = two_landings_in(&frame);
        let mut l = pieces(&room(&s, "Hall"));
        l.sort_by(|a, b| a.outline.iter().map(|c| c.at[1]).sum::<f64>().total_cmp(&b.outline.iter().map(|c| c.at[1]).sum::<f64>()));
        let floors: Vec<Slope> = l.iter().map(|p| p.floor).collect();
        assert!(near(floors[0].z, 0.0) && near(floors[0].y, 0.0), "{floors:?}");
        assert!(near(floors[1].y, -0.25), "{floors:?}");
        assert!(near(floors[2].z, -5.0) && near(floors[2].y, 0.0), "{floors:?}");
        well(&s);
    }
}

#[test]
fn tiers_from_a_slope() {
    for frame in frames() {
        let s = two_landings_in(&frame);
        let slope = pieces(&room(&s, "Hall")).into_iter().find(|p| p.floor.y != 0.0).unwrap();
        let g = held(&s, "Hall", &format!("{}.floor", slope.id), None, false);
        for (what, most) in [(As::Tiers, 1.5), (As::Stairs, 0.6)] {
            let now = pulled(&s, &g, &PullTo { what: Some(what), ..PullTo::default() });
            let mut z: Vec<f64> = pieces(&room(&now, "Hall")).iter().map(|p| { assert!(p.floor.x == 0.0 && p.floor.y == 0.0); p.floor.z }).collect();
            z.sort_by(f64::total_cmp);
            assert!(z.windows(2).all(|w| w[1] - w[0] < most + 1e-6) && near(z[0], -5.0) && near(z[z.len() - 1], 0.0), "{z:?}");
            assert_eq!(gaps(&now), []);
        }
    }
}

#[test]
fn stairs_from_a_ledge() {
    for frame in frames() {
        let s = full(&frame);
        let g = room_grab(s.design(), s.companion(), &ask(apply_point(&frame, &[12.0, 0.0, 10.0]), apply_vector(&frame, &[-1.0, 0.0, 0.0]))).unwrap().unwrap();
        let now = pulled(&s, &g, &by(&g, 0.0, -6.0));
        assert_eq!(links(&now).iter().map(|l| l.kind).collect::<Vec<_>>(), [RoomLinkKind::Stairs]);
        well(&now);
    }
}

/// A hall 24 ft high and a room beside it 12 ft up, with an opening between.
fn upper_and_hall(frame: &Mat4) -> State {
    let there = |p: Vec3| multiply(frame, &at(p));
    let place = multiply(frame, &super::kit::door([0.0, 0.0, 12.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]));
    let open = format!(r#"{{"op":"addRoomLink","args":[{{"kind":"opening","from":"$Hall","to":"$Upper","at":{place:?},"outline":[{{"at":[-4,0]}},{{"at":[4,0]}},{{"at":[4,8]}},{{"at":[-4,8]}}]}}]}}"#);
    space(&[made("box", "Hall", [40.0, 40.0, 24.0], &there([20.0, 0.0, 0.0])), made("box", "Upper", [20.0, 20.0, 10.0], &there([-10.0, 0.0, 12.0])), open])
}

#[test]
fn a_balcony_over_a_hall() {
    for frame in frames() {
        let s = upper_and_hall(&frame);
        let link = rooms(&s).links.iter().next().unwrap().0.clone();
        for from in ["Hall", "Upper"] {
            let g = held(&s, from, &format!("{link}.bottom"), None, false);
            assert_eq!(g.held, Held::Sill);
            let to = by(&g, 6.0, 0.0);
            assert_eq!(pull_means(s.design(), s.companion(), &g, &to).unwrap().what, As::Balcony);
            let now = pulled(&s, &g, &to);
            let l = pieces(&room(&now, "Hall"));
            assert_eq!(l.iter().map(level).collect::<Vec<_>>(), [[0.0, 24.0], [0.0, 11.0], [12.0, 24.0]]);
            well(&now);
        }
    }
}

#[test]
fn an_opening_slides_and_widens() {
    let s = upper_and_hall(&UPRIGHT);
    let link = rooms(&s).links.iter().next().unwrap().0.clone();
    let size = |s: &State| crate::interior::openings::size_of(&links(s)[0].outline);
    for (side, wide, high) in [("left", 10.0, 8.0), ("right", 10.0, 8.0), ("top", 8.0, 10.0)] {
        for from in ["Hall", "Upper"] {
            let g = held(&s, from, &format!("{link}.{side}"), None, false);
            let left = crate::vec3::cross(&g.up, &g.out);
            let way = match side { "left" => left, "right" => scale(&left, -1.0), _ => g.up };
            let now = pulled(&s, &g, &PullTo { by: Some(scale(&way, 2.0)), ..PullTo::default() });
            let [a, b] = size(&now);
            assert!(near(a, wide) && near(b, high), "{from} {side}: {a} {b}");
        }
    }
    let g = held(&s, "Hall", &format!("{link}.top"), None, false);
    let now = pulled(&s, &g, &PullTo { by: Some([0.0, 5.0, 0.0]), ..PullTo::default() });
    assert_eq!(size(&now), size(&s));
    assert!(near(super::kit::ends(&now, &links(&now)[0])[0][7], 5.0));
    well(&now);
}

#[test]
fn on_both_sides() {
    let s = hall([40.0, 30.0, 12.0], &UPRIGHT);
    let g = held(&s, "Hall", "p1.1", Some([-4.0, 4.0]), false);
    let both = |far: f64| pulled(&s, &g, &PullTo { twin: Some(true), ..by(&g, far, 0.0) });
    let bays = both(6.0);
    assert_eq!(pieces(&room(&bays, "Hall")).len(), 3);
    well(&bays);
    let ways = both(20.0);
    assert_eq!((rooms(&ways).rooms.len(), links(&ways).len()), (3, 2));
    let e = rooms(&ways);
    let new: Vec<&Text> = e.rooms.iter().map(|(k, _)| k).skip(1).collect();
    assert_eq!(crate::interior::twins::twin_of(&e, new[0]).unwrap().as_ref(), Some(new[1]));
    // Made longer on one side, it is longer on the other once the step is done.
    let name = e.rooms.get(new[0]).unwrap().name.to_string();
    let end = held(&ways, &name, "end", None, false);
    let op = PullRoom { grab: end.clone(), to: by(&end, 10.0, 0.0) };
    let done = Command::one(Edit::internal(Arc::new(op))).run(&ways, &mut Cx::default()).unwrap();
    let after = crate::interior::twins::follow_twins(&ways, done).unwrap().state;
    let now = rooms(&after);
    let long = |k: &Text| { let Space::Run(run) = &now.rooms.get(k).unwrap().seen else { panic!("no path") }; crate::interior::runs::run_length(run) };
    assert!(near(long(new[0]), 30.0) && near(long(new[1]), 30.0), "{} {}", long(new[0]), long(new[1]));
}

fn part(s: &State, job: OwnedJob) -> PartId {
    room(s, "Hall").parts.iter().find(|p| p.job == job).and_then(|p| p.part).unwrap()
}

/// A bay beside them: paint on a wall, and a wall that somebody changed by hand.
#[test]
fn paint_and_the_users_part_stay() {
    let s = hall([40.0, 30.0, 12.0], &UPRIGHT);
    let id = part(&s, OwnedJob::Surfaces);
    let painted = also(&s, &format!(r#"{{"op":"setFaceAttributes","args":[{id},[0,1],{{"paint":{{"spec":0,"a":255,"r":200,"g":20,"b":20,"pad":0}}}}]}}"#));
    let reds = |s: &State| { let m = s.design().parts.held(part(s, OwnedJob::Surfaces)).unwrap().meshes().next().unwrap().clone(); (0..m.faces()).filter(|f| m.attr(*f) != m.attr(m.faces() - 1)).count() };
    let had = reds(&painted);
    let g = held(&painted, "Hall", "p1.2", Some([-4.0, 4.0]), false);
    let now = pulled(&painted, &g, &by(&g, 6.0, 0.0));
    assert!(had > 0 && reds(&now) >= had, "{had} then {}", reds(&now));

    // The walked space made another by hand stays the user's until the room under it is pulled, and then goes along with the hand.
    let g = held(&s, "Hall", "p1.0", None, true);
    let wider = pulled(&s, &g, &by(&g, 3.0, 0.0));
    assert_eq!(part(&wider, OwnedJob::Walked), part(&s, OwnedJob::Walked), "a part that is made again keeps its number");
}

#[test]
fn nonsense_is_refused() {
    for frame in frames() {
        let s = hall([40.0, 30.0, 8.0], &frame);
        let was = bytes(&s).unwrap();
        let whole = held(&s, "Hall", "p1.0", None, true);
        let some = held(&s, "Hall", "p1.0", Some([-4.0, 4.0]), false);
        for (g, to) in [(&whole, by(&whole, -35.0, 0.0)), (&some, by(&some, 0.05, 0.0))] {
            let why = tried(&s, g, &to).err().unwrap();
            assert!(why.ends_with("Nothing was changed."), "{why}");
            // The line at the pointer says the same.
            let means = pull_means(s.design(), s.companion(), g, &to).unwrap();
            assert!(why.starts_with(&means.why.clone().unwrap()), "{why} / {means:?}");
        }
        assert!(bytes(&s).unwrap() == was);
    }
}

/// For every row of the plan's table, what is said before is what is made.
#[test]
fn means_says_what_pull_does() {
    let s = full(&UPRIGHT);
    let edge = room_grab(s.design(), s.companion(), &ask([12.0, 0.0, 10.0], [-1.0, 0.0, 0.0])).unwrap().unwrap();
    let wall = held(&s, "Hall", "p1.0", Some([-4.0, 4.0]), false);
    let low = taken(&s, "p1.0", [-4.0, 4.0], 3.0);
    let whole = held(&s, "Hall", "p1.0", None, true);
    let foot = held(&s, "Hall", "p1.0/floor", None, false);
    let head = held(&s, "Hall", "p1.0/ceiling", None, false);
    let floor = held(&s, "Hall", "p1.floor", None, false);
    let rows = [
        (&wall, by(&wall, 5.0, 0.0), As::Bay, "Pull Bay"), (&wall, by(&wall, 12.0, 0.0), As::Hallway, "Pull Hallway"), (&wall, by(&wall, -5.0, 0.0), As::Ledge, "Pull Ledge"),
        (&low, by(&low, -5.0, 0.0), As::Raised, "Pull Raised Floor"), (&whole, by(&whole, 5.0, 0.0), As::Wall, "Move Wall"), (&foot, by(&foot, 0.0, 2.0), As::Slope, "Slope Floor"), (&foot, by(&foot, 2.0, 0.0), As::Wall, "Move Wall"),
        (&head, by(&head, 0.0, 2.0), As::Height, "Change Height"), (&edge, by(&edge, 2.0, 0.0), As::Ledge, "Pull Ledge"), (&edge, by(&edge, 0.0, -2.0), As::Stairs, "Pull Stairs"),
        (&floor, PullTo { by: Some([5.0, 0.0, 0.0]), ..PullTo::default() }, As::Move, "Move Room"),
    ];
    for (g, to, what, label) in rows {
        let means = pull_means(s.design(), s.companion(), g, &to).unwrap();
        assert_eq!((means.what, means.why), (what, None), "{} {}", g.held.name(), g.of);
        let op = PullRoom { grab: g.clone(), to: to.clone() };
        if g.of != edge.of {
            assert_eq!(crate::model::edit::Op::label(&op), label);
        }
        assert!(!pulled(&s, g, &to).same(&s));
    }
}

/// A stretch of a wall taken so high over its foot.
pub(super) fn taken(s: &State, of: &str, stretch: [f64; 2], high: f64) -> Grab {
    let g = held(s, "Hall", of, Some(stretch), false);
    let foot = crate::vec3::mid(&g.lines[0][0], &g.lines[0][g.lines[0].len() - 1]);
    Grab { at: add_scaled(&foot, &g.up, high), ..g }
}

pub(super) fn ys(p: &Piece) -> [f64; 2] {
    p.outline.iter().map(|c| c.at[1]).fold([f64::INFINITY, f64::NEG_INFINITY], |[a, b], y| [a.min(y), b.max(y)])
}

#[test]
fn a_raised_floor() {
    for frame in frames() {
        for high in [12.0, 20.0] {
            let s = hall([40.0, 30.0, high], &frame);
            let g = taken(&s, "p1.0", [-4.0, 4.0], 3.0);
            let to = by(&g, -6.0, 0.0);
            let means = pull_means(s.design(), s.companion(), &g, &to).unwrap();
            // A low ledge is the user's to want: players come in all sizes (players.rs).
            assert_eq!((means.what, means.others, means.feet), (As::Raised, vec![As::Ledge, As::Platform], 6.0));
            assert_eq!(crate::model::edit::Op::label(&PullRoom { grab: g.clone(), to: to.clone() }), "Pull Raised Floor");
            let now = pulled(&s, &g, &to);
            let l = pieces(&room(&now, "Hall"));
            assert_eq!(l.iter().map(level).collect::<Vec<_>>(), [[0.0, high], [3.0, high]]);
            assert!(l[0].id == *"p1" && near(ys(&l[1])[0], -15.0) && near(ys(&l[1])[1], -9.0), "{:?}", ys(&l[1]));
            let xs: Vec<f64> = l[1].outline.iter().map(|c| c.at[0]).collect();
            assert!(near(xs.iter().copied().fold(f64::NEG_INFINITY, f64::max) - xs.iter().copied().fold(f64::INFINITY, f64::min), 8.0), "{xs:?}");
            well(&now);
            // What is held next is its front edge.
            let edge = pull_made(now.design(), now.companion(), &g, &to).unwrap().unwrap();
            assert!(edge.held == Held::Edge && edge.of.to_string().starts_with(&format!("{}.", l[1].id)), "{}", edge.of);
            let higher = pulled(&now, &edge, &by(&edge, 0.0, 1.0));
            assert_eq!(level(&pieces(&room(&higher, "Hall"))[1]), [4.0, high]);
            well(&higher);
            let deeper = pulled(&now, &edge, &by(&edge, 2.0, 0.0));
            assert!(near(ys(&pieces(&room(&deeper, "Hall"))[1])[1], -7.0));
            well(&deeper);
            // Down to nothing, and no farther.
            let gone = pulled(&now, &edge, &by(&edge, 0.0, -9.0));
            assert!(pieces(&room(&gone, "Hall")).iter().all(|p| level(p) == [0.0, high]));
            well(&gone);
            if high > 14.0 {
                let ledge = pulled(&s, &g, &PullTo { what: Some(As::Ledge), ..to });
                assert_eq!(pieces(&room(&ledge, "Hall")).iter().map(level).collect::<Vec<_>>(), [[0.0, 20.0], [0.0, 6.0], [7.0, 20.0]]);
            }
        }
    }
}

#[test]
fn a_raised_floor_from_wall_to_wall() {
    for frame in frames() {
        let s = hall([40.0, 30.0, 12.0], &frame);
        let g = taken(&s, "p1.1", [-15.0, 15.0], 3.0);
        let now = pulled(&s, &g, &by(&g, -10.0, 0.0));
        let l = pieces(&room(&now, "Hall"));
        assert_eq!(l.iter().map(|p| p.outline.len()).collect::<Vec<_>>(), [4, 4]);
        assert_eq!(l.iter().map(level).collect::<Vec<_>>(), [[0.0, 12.0], [3.0, 12.0]]);
        well(&now);
        // Through the far wall, and too low to be one.
        for (high, far) in [(3.0, -45.0), (0.2, -10.0)] {
            let g = taken(&s, "p1.1", [-15.0, 15.0], high);
            assert!(tried(&s, &g, &by(&g, far, 0.0)).err().unwrap().ends_with("Nothing was changed."));
        }
    }
}

/// How high the opening in the wall at -y stands over the lower floor, and how high it is.
fn opening(s: &State, frame: &Mat4) -> [f64; 2] {
    let l = links(s).into_iter().next().unwrap();
    let at = multiply(&invert_affine(frame).unwrap(), &super::kit::ends(s, &l)[0]);
    let z = l.outline.iter().map(|c| apply_point(&at, &[c.at[0], c.at[1], 0.0])[2]);
    let [lo, hi] = z.fold([f64::INFINITY, f64::NEG_INFINITY], |[a, b], z| [a.min(z), b.max(z)]);
    [lo, hi - lo]
}

#[test]
fn a_raised_floor_keeps_the_room_behind_it() {
    for frame in frames() {
        let there = |p: Vec3| multiply(&frame, &at(p));
        let place = multiply(&frame, &super::kit::door([0.0, -15.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]));
        let open = format!(r#"{{"op":"addRoomLink","args":[{{"kind":"opening","from":"$Hall","to":"$Behind","at":{place:?},"outline":[{{"at":[-4,0]}},{{"at":[4,0]}},{{"at":[4,8]}},{{"at":[-4,8]}}]}}]}}"#);
        let s = space(&[made("box", "Hall", [40.0, 30.0, 12.0], &frame), made("box", "Behind", [20.0, 10.0, 12.0], &there([0.0, -20.0, 0.0])), open]);
        let is = |s: &State, want: [f64; 2]| {
            let has = opening(s, &frame);
            assert!((has[0] - want[0]).abs() < 0.01 && (has[1] - want[1]).abs() < 0.01, "{has:?}, not {want:?}");
            assert!(gaps(s).iter().all(Option::is_none), "{:?}", gaps(s));
        };
        is(&s, [0.0, 8.0]);
        let g = taken(&s, "p1.0", [-6.0, 6.0], 3.0);
        let to = by(&g, -6.0, 0.0);
        let now = pulled(&s, &g, &to);
        is(&now, [3.0, 8.0]);
        // Higher up the ceiling is in its way, and down again it stands on the floor it stood on.
        let edge = pull_made(now.design(), now.companion(), &g, &to).unwrap().unwrap();
        is(&pulled(&now, &edge, &by(&edge, 0.0, 2.0)), [5.0, 7.0]);
        is(&pulled(&now, &edge, &by(&edge, 0.0, -3.0)), [0.0, 8.0]);
    }
}

#[test]
fn a_hallway_climbs_to_a_raised_floor() {
    for frame in frames() {
        let s = hall([40.0, 30.0, 14.0], &frame);
        let wall = held(&s, "Hall", "p1.0", Some([-4.0, 4.0]), false);
        let way = pulled(&s, &wall, &by(&wall, 30.0, 0.0));
        let g = taken(&way, "p1.0", [-6.0, 6.0], 3.0);
        let now = pulled(&way, &g, &by(&g, -6.0, 0.0));
        assert!(gaps(&now).iter().all(Option::is_none), "{:?}", gaps(&now));
        assert!((opening(&now, &frame)[0] - 3.0).abs() < 0.01);
        let Space::Run(run) = &room(&now, "Hallway").seen else { panic!("no path") };
        assert!(near((run.start[2] - run.legs[0].to[2]).abs(), 3.0), "{run:?}");
    }
}

/// The box round a part along a frame's axes.
fn box_in(s: &State, id: PartId, frame: &Mat4) -> Bounds {
    let to = invert_affine(frame).unwrap();
    let all: Vec<Vec3> = s.design().parts.held(id).unwrap().meshes().flat_map(|m| m.shape.pos.view().iter().map(|p| apply_point(&to, p)).collect::<Vec<_>>()).collect();
    box_of(&all).unwrap()
}

/// A crate a foot wide with its middle there in a room, put on the floor or the ceiling.
fn with_crate(s: &State, frame: &Mat4, name: &str, p: Vec3, side: &str) -> (State, PartId) {
    let (s, id) = with(s, &crate_at(apply_point(frame, &p), ""));
    (also(&s, &format!(r#"{{"op":"placeOn","args":[[{}],{{"room":"${name}","side":"{side}"}}]}}"#, id.0)), id)
}

#[test]
fn what_stands_on_a_floor_goes_with_it() {
    for frame in frames() {
        let s = hall([20.0, 36.0, 12.0], &frame);
        let (s, stands) = with_crate(&s, &frame, "Hall", [3.0, 9.0, 4.0], "floor");
        let (s, hangs) = with_crate(&s, &frame, "Hall", [-3.0, 9.0, 8.0], "ceiling");
        let (was, lamp) = (box_in(&s, stands, &frame), box_in(&s, hangs, &frame));
        assert!(was.min[2].abs() < 0.01 && (lamp.max[2] - 12.0).abs() < 0.01, "{was:?} {lamp:?}");
        let same = |a: &Bounds, b: &Bounds| (0..3).all(|k| (a.min[k] - b.min[k]).abs() < 0.01 && (a.max[k] - b.max[k]).abs() < 0.01);
        let g = held(&s, "Hall", "p1.2/floor", None, false);
        let down = pulled(&s, &g, &by(&g, 0.0, -5.0));
        // Upright, on the higher side of what of the slope is under it, at its place in plan.
        let b = box_in(&down, stands, &frame);
        let z = -5.0 * (was.min[1] + 18.0) / 36.0;
        assert!((b.min[2] - z).abs() < 0.01 && (b.max[2] - b.min[2] - 1.0).abs() < 0.01, "{b:?}, not {z}");
        assert!((b.min[0] - was.min[0]).abs() < 0.01 && (b.min[1] - was.min[1]).abs() < 0.01, "{b:?}");
        assert!(same(&box_in(&down, hangs, &frame), &lamp));
        let g = held(&down, "Hall", "p1.2/floor", None, false);
        assert!(same(&box_in(&pulled(&down, &g, &by(&g, 0.0, 5.0)), stands, &frame), &was));
        // And up onto a raised floor.
        let g = taken(&s, "p1.1", [-18.0, 18.0], 3.0);
        let up = box_in(&pulled(&s, &g, &by(&g, -12.0, 0.0)), stands, &frame);
        assert!((up.min[2] - 3.0).abs() < 0.01 && (up.min[1] - was.min[1]).abs() < 0.01, "{up:?}");
    }
}

/// Bent up, closed to a ring, and bent to the side: a crate a quarter of the way in stays there and stands on the floor, by the down there.
#[test]
fn what_stands_in_a_room_is_bent_with_it() {
    use crate::build::path_frames::col;
    use crate::interior::runs::{run_length, run_place};
    for frame in frames() {
        let s = hall([60.0, 20.0, 7.0], &frame);
        let (s, id) = with_crate(&s, &frame, "Hall", [15.0, 4.0, 3.0], "floor");
        for bend in [[0.0, 90.0], [0.0, -90.0], [0.0, 360.0], [90.0, 0.0]] {
            let g = held(&s, "Hall", "l1", None, false);
            let now = pulled(&s, &g, &PullTo { bend_deg: Some(bend), ..PullTo::default() });
            let r = room(&now, "Hall");
            let Space::Run(run) = &r.seen else { panic!("no path") };
            // Which way along the path goes isn't said.
            let sections = [0.25, 0.75].map(|t| multiply(&r.frame, &run_place(run, run_length(run) * t).unwrap().frame));
            let middle = |f: &Mat4| crate::interior::extent::middle_of(&box_in(&now, id, f));
            let f = sections.iter().min_by(|a, b| crate::vec3::length(&middle(a)).total_cmp(&crate::vec3::length(&middle(b)))).unwrap();
            let m = middle(f);
            assert!(m[0].abs() < 0.3 && (m[1].abs() - 4.0).abs() < 0.3 && (0.4..0.9).contains(&m[2]), "{bend:?}: {m:?}");
            let place = add_scaled(&col(f, 3), &col(f, 1), m[1]);
            let up = crate::interior::arrange::up_at(now.design(), now.companion(), Some(&key(&now, "Hall")), &add_scaled(&place, &col(f, 2), 0.5)).unwrap();
            let high = now.design().parts.held(id).unwrap().meshes().flat_map(|m| m.shape.pos.view().iter().map(|p| dot(p, &up)).collect::<Vec<_>>()).fold([f64::INFINITY, f64::NEG_INFINITY], |[a, b], z| [a.min(z), b.max(z)]);
            assert!((high[1] - high[0] - 1.0).abs() < 0.01, "{bend:?}: it leans, {high:?}");
        }
    }
}

/// A twist turns what stands there with the floor, and a longer hallway leaves it where it is.
#[test]
fn what_stands_in_a_hallway_is_twisted_with_it() {
    use crate::build::path_frames::col;
    use crate::interior::runs::{run_length, run_place};
    for frame in frames() {
        let s = hall([40.0, 30.0, 12.0], &frame);
        let wall = held(&s, "Hall", "p1.0", Some([-4.0, 4.0]), false);
        let way = pulled(&s, &wall, &by(&wall, 72.0, 0.0));
        let of = room(&way, "Hallway").frame;
        let (way, id) = with_crate(&way, &of, "Hallway", [54.0, 0.0, 3.0], "floor");
        let was = box_in(&way, id, &of);
        let end = held(&way, "Hallway", "end", None, false);
        let long = pulled(&way, &end, &by(&end, 10.0, 0.0));
        assert_eq!(box_in(&long, id, &of).min, was.min);
        let now = pulled(&way, &end, &PullTo { turn_deg: Some(180.0), ..PullTo::default() });
        let r = room(&now, "Hallway");
        let Space::Run(run) = &r.seen else { panic!("no path") };
        let f = multiply(&r.frame, &run_place(run, run_length(run) * 0.75).unwrap().frame);
        let m = crate::interior::extent::middle_of(&box_in(&now, id, &f));
        assert!(m[0].abs() < 0.3 && m[1].abs() < 0.3 && (0.4..0.9).contains(&m[2]), "{m:?}");
        // A roll is eased along its leg: three quarters of the way it has 27/32 of its half turn.
        assert!((dot(&col(&f, 2), &col(&of, 2)) - (180.0f64 * 27.0 / 32.0).to_radians().cos()).abs() < 0.01);
    }
}

#[test]
fn what_one_sees_is_pulled_by_itself() {
    for frame in frames() {
        let s = hall([40.0, 30.0, 12.0], &frame);
        let g = Grab { space: Some(crate::interior::hands::Which::Seen), ..held(&s, "Hall", "p1.0", None, true) };
        let to = by(&g, 4.0, 0.0);
        let now = pulled(&s, &g, &to);
        let r = room(&now, "Hall");
        let crate::companion::Walked::Space(own) = &r.walked else { panic!("still one space") };
        assert!(near(ys(&pieces(&r)[0])[0], -19.0) && (ys(&crate::interior::shape::pieces_of(own)[0])[0] + 15.0 - crate::interior::shape::SET_IN_FT).abs() < 0.002);
        // Where they walked they walk: behind the walls and under the ceiling, not in them.
        let (was, is) = (box_in(&s, part(&s, OwnedJob::Walked), &frame), box_in(&now, part(&now, OwnedJob::Walked), &frame));
        assert!((0..3).all(|k| (was.min[k] - is.min[k]).abs() < 0.002 && (was.max[k] - is.max[k]).abs() < 0.002), "{was:?} {is:?}");
        assert_eq!(pull_made(now.design(), now.companion(), &g, &to).unwrap().unwrap().space, g.space);
        // Bent up, the two can't be apart, and the line says so as well.
        let mid = Grab { space: g.space, ..held(&s, "Hall", "l1", None, false) };
        let up = PullTo { bend_deg: Some([0.0, 90.0]), ..PullTo::default() };
        assert!(tried(&s, &mid, &up).is_err() && pull_means(s.design(), s.companion(), &mid, &up).unwrap().why.is_some());
        // Picked whole, both go.
        let both = pulled(&s, &Grab { space: None, ..g }, &to);
        assert_eq!(room(&both, "Hall").walked, crate::companion::Walked::Seen);
    }
}

/// Of a room with a bay and of a bent hallway too, people's own space is what they walked in.
#[test]
fn a_walked_space_of_its_own_is_where_they_walked() {
    use crate::interior::shape::{own_walked, pieces_of};
    let s = hall([40.0, 30.0, 12.0], &UPRIGHT);
    let g = held(&s, "Hall", "p1.0", Some([-4.0, 4.0]), false);
    let bay = pulled(&s, &g, &by(&g, 6.0, 0.0));
    let own = own_walked(&room(&bay, "Hall")).unwrap().unwrap();
    let l = pieces_of(&own);
    let set = crate::interior::shape::SET_IN_FT;
    // The bay's space reaches as far in as the hall's begins.
    let [a, b] = ys(l.iter().find(|p| p.id != *"p1").unwrap());
    assert!((a + 21.0 - set).abs() < 0.002 && (b + 15.0).abs() < 0.002 || (b + 15.0 - set).abs() < 0.002, "{a} {b}");
    let walls = Grab { space: Some(crate::interior::hands::Which::Seen), ..held(&bay, "Hall", "p1.1", None, true) };
    let now = pulled(&bay, &walls, &by(&walls, 3.0, 0.0));
    let (was, is) = (box_in(&bay, part(&bay, OwnedJob::Walked), &UPRIGHT), box_in(&now, part(&now, OwnedJob::Walked), &UPRIGHT));
    assert!((0..3).all(|k| (was.min[k] - is.min[k]).abs() < 0.002 && (was.max[k] - is.max[k]).abs() < 0.002), "{was:?} {is:?}");
}

/// With Symmetry on, what lies across the middle goes once, and what is on both sides goes on both.
#[test]
fn across_the_middle_it_goes_once() {
    let (c, k) = (40f64.to_radians().cos(), 40f64.to_radians().sin());
    let lean = [1.0, 0.0, 0.0, 0.0, 0.0, c, -k, 2.0, 0.0, k, c, 5.0, 0.0, 0.0, 0.0, 1.0];
    for frame in [UPRIGHT, lean, frames()[2]] {
        let s = hall([40.0, 30.0, 12.0], &frame);
        let ship = |v: Vec3| apply_vector(&frame, &v);
        let pull = |of: &str, p: Vec3, whole: bool, way: Vec3, ft: f64| {
            let g = Grab { at: apply_point(&frame, &p), ..held(&s, "Hall", of, None, whole) };
            pulled(&s, &g, &PullTo { by: Some(scale(&ship(way), ft)), twin: Some(true), ..PullTo::default() })
        };
        let moved = pull("p1.floor", [7.0, 2.0, 0.0], true, [0.0, 1.0, 0.0], 10.0);
        let o = apply_point(&invert_affine(&frame).unwrap(), &crate::build::path_frames::col(&room(&moved, "Hall").frame, 3));
        assert!(near(o[1], 10.0) && near(o[0], 0.0), "{o:?}");
        let high = pull("p1.ceiling", [7.0, 2.0, 12.0], true, [0.0, 0.0, 1.0], 0.2);
        assert!(near(level(&pieces(&room(&high, "Hall"))[0])[1], 12.2));
        let front = pull("p1.0", [7.0, -15.0, 6.0], true, [0.0, -1.0, 0.0], 0.2);
        assert!(near(ys(&pieces(&room(&front, "Hall"))[0])[0], -15.2));
        // Two bays in the one wall across the middle, and two raised floors.
        let two = |g: Grab, to: PullTo| pieces(&room(&pulled(&s, &g, &PullTo { twin: Some(true), ..to }), "Hall"));
        let g = held(&s, "Hall", "p1.0", Some([6.0, 12.0]), false);
        assert_eq!(two(g.clone(), by(&g, 5.0, 0.0)).len(), 3);
        let g = taken(&s, "p1.0", [6.0, 12.0], 3.0);
        assert_eq!(two(g.clone(), by(&g, -5.0, 0.0)).iter().map(level).filter(|l| l[0] == 3.0).count(), 2);
    }
}

/// A hallway a little off the middle finds nothing at its mirrored place, and that is said.
#[test]
fn one_side_alone_is_said() {
    let s = space(&[made("box", "Hall", [10.0, 30.0, 12.0], &at([0.2, 0.0, 0.0]))]);
    let g = held(&s, "Hall", "p1.1", None, true);
    let op = PullRoom { grab: g.clone(), to: PullTo { twin: Some(true), ..by(&g, 3.0, 0.0) } };
    let done = Command::one(Edit::internal(Arc::new(op))).run(&s, &mut Cx::default()).unwrap();
    assert!(done.told.notes.iter().any(|n| n.contains("one side alone")), "{:?}", done.told.notes);
}

/// A room lifted along the wall it is open to keeps the opening, as a step.
#[test]
fn a_lifted_room_stays_open() {
    for frame in frames() {
        let there = |p: Vec3| multiply(&frame, &at(p));
        let place = multiply(&frame, &super::kit::door([0.0, -15.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]));
        let open = format!(r#"{{"op":"addRoomLink","args":[{{"kind":"opening","from":"$Hall","to":"$Behind","at":{place:?},"outline":[{{"at":[-4,0]}},{{"at":[4,0]}},{{"at":[4,8]}},{{"at":[-4,8]}}]}}]}}"#);
        let s = space(&[made("box", "Hall", [40.0, 30.0, 12.0], &frame), made("box", "Behind", [20.0, 10.0, 12.0], &there([0.0, -20.0, 0.0])), open]);
        let lift = |ft: f64| also(&s, &super::kit::moves("Behind", crate::interior::extent::turned(&frame, &[0.0, 0.0, ft])));
        let up = lift(3.0);
        assert!(gaps(&up).iter().all(Option::is_none), "{:?}", gaps(&up));
        let has = opening(&up, &frame);
        assert!((has[0] - 3.0).abs() < 0.01 && (has[1] - 5.0).abs() < 0.01, "{has:?}");
        // Over the opening there is nothing left in common.
        assert!(gaps(&lift(7.0)).iter().all(Option::is_some));
        // Down again it is whole, by steps, past a gap, and whichever of the two goes.
        let moved = |s: &State, name: &str, ft: f64| also(s, &super::kit::moves(name, crate::interior::extent::turned(&frame, &[0.0, 0.0, ft])));
        for (name, path) in [("Behind", vec![3.0, -3.0]), ("Behind", vec![3.0, 2.0, -5.0]), ("Behind", vec![3.0, 6.0, -9.0]), ("Hall", vec![-3.0, 3.0]), ("Hall", vec![3.0, -3.0])] {
            let now = path.iter().fold(s.clone(), |s, ft| moved(&s, name, *ft));
            assert!(gaps(&now).iter().all(Option::is_none), "{name} {path:?}");
            let (was, has) = (opening(&s, &frame), opening(&now, &frame));
            assert!((0..2).all(|i| (was[i] - has[i]).abs() < 1e-6), "{name} {path:?}: {has:?}");
            assert_eq!(links(&now)[0].extra, links(&s)[0].extra);
        }
    }
}

/// An opening as low as a crawlspace is meant, and so is every floor of a hallway that turns over.
#[test]
fn what_was_meant_is_no_problem() {
    let s = hall([20.0, 30.0, 9.0], &UPRIGHT);
    let g = held(&s, "Hall", "p1.1", Some([-4.0, 4.0]), false);
    let way = pulled(&s, &g, &by(&g, 20.0, 0.0));
    let top = held(&way, "Hallway", "l1.ceiling", None, false);
    let low = pulled(&way, &top, &by(&top, 0.0, -4.3));
    let says = |s: &State, id: &str| crate::interior::checks::interior_problems(s.design(), s.companion()).unwrap().iter().filter(|p| p.id == id).count();
    assert_eq!(says(&low, "door-low"), 1);
    assert_eq!(says(&also(&low, r#"{"op":"setRoom","args":["$Hallway",{"crawl":true}]}"#), "door-low"), 0);
    let long = pulled(&s, &g, &by(&g, 72.0, 0.0));
    let twisted = pulled(&long, &held(&long, "Hallway", "end", None, false), &PullTo { turn_deg: Some(180.0), ..PullTo::default() });
    let all: Vec<_> = crate::interior::checks::interior_problems(twisted.design(), twisted.companion()).unwrap().into_iter().filter(|p| p.id == "floor-not-meant").map(|p| (p.detail, p.points)).collect();
    assert!(all.is_empty(), "{all:?}");
}

#[test]
fn copies_of_copies_count_on() {
    let mut s = space(&[made("box", "Room 1", [10.0, 10.0, 9.0], &at([-250.0, -250.0, 0.0]))]);
    let row = |s: &State, step: [f64; 3]| {
        let keys: Vec<String> = rooms(s).rooms.iter().map(|(k, _)| format!("\"{k}\"")).collect();
        also(s, &format!(r#"{{"op":"arrayRooms","args":[[{}],{{"line":{{"count":3,"step":{step:?}}}}}]}}"#, keys.join(",")))
    };
    s = row(&s, [20.0, 0.0, 0.0]);
    s = row(&s, [0.0, 20.0, 0.0]);
    let mut names: Vec<u32> = rooms(&s).rooms.values().map(|r| r.name.to_string().strip_prefix("Room ").and_then(|n| n.parse().ok()).unwrap_or_else(|| panic!("{}", r.name))).collect();
    names.sort_unstable();
    assert_eq!(names, (1..=9).collect::<Vec<_>>());
}

/// The pointer's answers on a room shaped by its points are kept, and go with the room.
#[test]
fn a_shaped_room_is_held_where_it_is() {
    let s = also(&hall([40.0, 30.0, 12.0], &UPRIGHT), r#"{"op":"roomToBody","args":["$Hall"]}"#);
    let on = |s: &State, x: f64| room_grab(s.design(), s.companion(), &ask([x, -15.0, 6.0], [0.0, 1.0, 0.0])).unwrap();
    let was = on(&s, 0.0).unwrap();
    assert_eq!(on(&s, 0.0).unwrap().lines, was.lines);
    let now = also(&s, &super::kit::moves("Hall", [100.0, 0.0, 0.0]));
    assert!(on(&now, 0.0).is_none());
    let is = on(&now, 100.0).unwrap();
    assert!(is.of == was.of && near(is.lines[0][0][0], was.lines[0][0][0] + 100.0));
    let line = room_grab(s.design(), s.companion(), &ask([0.0, -15.0, 0.2], [0.0, 1.0, 0.0])).unwrap().unwrap();
    assert!(line.held == Held::Edge && line.of.to_string().starts_with('n'));
}
