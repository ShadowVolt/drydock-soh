// SPDX-License-Identifier: MIT
//! The cases other tools can't make, each from an empty ship by one makeRoom and pulls after it (interior/hands/ways.rs).

use super::hands::{by, held, pulled, space, tried};
use super::kit::{also, at, gaps, links, made, room, rooms, UPRIGHT};
use super::sound;
use crate::build::rooms::list_mesh;
use crate::checks::geometry_checks::{room_void_containing_loc, room_void_gravity_up};
use crate::companion::{GravityDown, OwnedJob, RoomLinkKind, Run, Space};
use crate::format::parts::PartId;
use crate::geometry::voids::open_edges;
use crate::interior::hands::means::pull_means;
use crate::interior::hands::{As, PullTo};
use crate::interior::runs::{run_faults, run_length, run_place};
use crate::model::edit::State;
use crate::model::mat4::{apply_point, apply_vector};
use crate::build::path_frames::col;
use crate::vec3::{add_scaled, dot, Vec3};

const M: f64 = crate::format::units::FEET_PER_METER;

fn bend(side: f64, up: f64) -> PullTo {
    PullTo { bend_deg: Some([side, up]), ..PullTo::default() }
}

fn run_of(s: &State, name: &str) -> Run {
    let Space::Run(run) = &room(s, name).seen else { panic!("{name} has no path") };
    run.clone()
}

fn walked(s: &State, name: &str) -> usize {
    room(s, name).parts.iter().filter(|p| p.job == OwnedJob::Walked && p.part.is_some()).count()
}

/// People stand at some places along a hallway, each under the down of the floor there: a body's middle is in a room whose up is within 15 degrees of the floor's.
fn stand_along(s: &State, name: &str, places: u32) {
    let (r, run) = (room(s, name), run_of(s, name));
    for k in 0..places {
        let f = run_place(&run, run_length(&run) * (f64::from(k) + 0.37) / f64::from(places)).unwrap().frame;
        let p = apply_point(&r.frame, &add_scaled(&col(&f, 3), &col(&f, 2), 3.0));
        let id = room_void_containing_loc(s.design(), &p, 0.1).unwrap();
        assert_ne!(id, PartId(0), "nobody can stand at {p:?}, place {k}");
        let up: Vec3 = apply_vector(&r.frame, &col(&f, 2));
        assert!(dot(&room_void_gravity_up(s.design(), id).unwrap(), &up) > 15f64.to_radians().cos(), "another down at place {k}");
    }
}

fn boxed(size: Vec3) -> State {
    space(&[made("box", "Room", size, &UPRIGHT)])
}

#[test]
fn a_cylinder_from_a_room() {
    let s = boxed([60.0, 20.0, 7.0]);
    let g = held(&s, "Room", "l1", None, false);
    let half = pulled(&s, &g, &bend(0.0, 180.0));
    assert!(!run_of(&half, "Room").closed);
    let to = bend(0.0, 360.0);
    assert_eq!(pull_means(s.design(), s.companion(), &g, &to).unwrap().what, As::Closed);
    let now = pulled(&s, &g, &to);
    let run = run_of(&now, "Room");
    assert!(run.closed && run.width == 20.0);
    // The floor is as long as it was, now all round.
    assert!((run_length(&run) - 60.0).abs() < 1e-6);
    let r = room(&now, "Room");
    assert!(matches!(&r.gravity[..], [a] if a.weightless && matches!(a.down, GravityDown::Line { inward: false, .. })));
    stand_along(&now, "Room", 8);
    assert_eq!(sound(&now).unwrap(), Vec::<String>::new());
    // Its middle stayed where it was.
    assert!((crate::interior::extent::room_bounds(None, &r).unwrap().min[2]).abs() < 0.5);
}

#[test]
fn a_drum_walked_outside() {
    let s = boxed([90.0, 20.0, 9.0]);
    let now = pulled(&s, &held(&s, "Room", "l1", None, false), &bend(0.0, -360.0));
    assert!(run_of(&now, "Room").closed);
    assert!(matches!(room(&now, "Room").gravity[0].down, GravityDown::Line { inward: true, .. }));
    stand_along(&now, "Room", 8);
}

#[test]
fn a_ring_opens_when_its_ceiling_comes_to_the_middle() {
    let s = boxed([240.0, 60.0, 9.0]);
    let ring = pulled(&s, &held(&s, "Room", "l1", None, false), &bend(0.0, 360.0));
    let g = held(&ring, "Room", "l1.ceiling", None, false);
    let now = pulled(&ring, &g, &PullTo { by: Some(crate::vec3::scale(&g.up, 35.0)), ..PullTo::default() });
    assert!(matches!(&room(&now, "Room").seen, Space::Pieces(l) if l.len() == 1));
    let r = room(&now, "Room");
    // In the very middle one is in the room, and weighs nothing.
    let id = room_void_containing_loc(now.design(), &col(&r.frame, 3), 0.1).unwrap();
    assert_ne!(id, PartId(0));
}

/// Told in a release build, where it is under 2 s.
#[test]
fn a_colony() {
    let around = 2.0 * std::f64::consts::PI * 795.0 * M;
    let s = super::after(&super::empty_ship().unwrap(), super::edits_of(&format!("[{}]", made("box", "Room", [around, 1500.0 * M, 300.0], &UPRIGHT)))).unwrap();
    let from = std::time::Instant::now();
    let now = pulled(&s, &held(&s, "Room", "l1", None, false), &bend(0.0, 360.0));
    let took = from.elapsed().as_secs_f64();
    println!("{took:.2} s, {} walked parts", walked(&now, "Room"));
    stand_along(&now, "Room", 24);
    assert!(took < if cfg!(debug_assertions) { 60.0 } else { 2.0 });
}

#[test]
fn a_ball() {
    for size in [[52.0; 3], [70.0, 50.0, 50.0]] {
        let s = space(&[made("ball", "Room", size, &UPRIGHT)]);
        let r = room(&s, "Room");
        assert!(matches!(r.seen, Space::Body(_)));
        assert!(matches!(&r.gravity[..], [g] if g.weightless && matches!(g.down, GravityDown::Point { inward: false, .. })));
        for id in r.parts.iter().filter(|p| p.job == OwnedJob::Walked).filter_map(|p| p.part) {
            assert!(open_edges(list_mesh(s.design().parts.held(id).unwrap()).unwrap()).is_empty());
        }
        // On its floor, on its side and under its roof the up is toward the middle.
        let c = [0.0, 0.0, size[2] / 2.0];
        for way in [[0.0, 0.0, -1.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [0.0, -0.6, 0.8]] {
            let p = add_scaled(&c, &way, size[2] / 2.0 - 3.5);
            let id = room_void_containing_loc(s.design(), &p, 0.1).unwrap();
            assert_ne!(id, PartId(0), "nobody can stand at {p:?}");
            assert!(dot(&room_void_gravity_up(s.design(), id).unwrap(), &way) < -(15f64.to_radians().cos()));
        }
    }
}

/// Twelve legs round a ring, the last of them pulled round until the ends meet, and twisted by half a turn or a whole one.
#[test]
fn a_loop_that_turns_over() {
    for deg in [180.0, 360.0] {
        let s = boxed([377.0, 10.0, 10.0]);
        let long = pulled(&s, &held(&s, "Room", "l1", None, false), &bend(340.0, 0.0));
        let end = held(&long, "Room", "end", None, false);
        let twisted = pulled(&long, &end, &PullTo { turn_deg: Some(deg), ..PullTo::default() });
        let end = held(&twisted, "Room", "end", None, false);
        let now = pulled(&twisted, &end, &PullTo { what: Some(As::Closed), ..PullTo::default() });
        let run = run_of(&now, "Room");
        assert!(run.closed && (run.legs.iter().filter_map(|l| l.roll).sum::<f64>().to_degrees() - deg).abs() < 1e-6);
        assert!(crate::interior::runs::seam_step(&run).unwrap() == 0.0);
        stand_along(&now, "Room", 12);
    }
    // A quarter doesn't line up, and it says so.
    let s = boxed([377.0, 10.0, 8.0]);
    let long = pulled(&s, &held(&s, "Room", "l1", None, false), &bend(340.0, 0.0));
    let quarter = pulled(&long, &held(&long, "Room", "end", None, false), &PullTo { turn_deg: Some(90.0), ..PullTo::default() });
    assert!(tried(&quarter, &held(&quarter, "Room", "end", None, false), &PullTo { what: Some(As::Closed), ..PullTo::default() }).err().unwrap().contains("line up"));
}

/// Eight corners, each an end pulled up along its way and round: two turns up, and it never meets itself.
#[test]
fn a_spiral() {
    let mut s = space(&[made("box", "Room", [30.0, 8.0, 9.0], &UPRIGHT)]);
    s = pulled(&s, &held(&s, "Room", "l1", None, false), &bend(1.0, 0.0));
    s = pulled(&s, &held(&s, "Room", "l1", None, false), &bend(-1.0, 0.0));
    for _ in 0..8 {
        let g = held(&s, "Room", "end", None, false);
        let left = crate::vec3::cross(&g.up, &g.out);
        let to = add_scaled(&add_scaled(&crate::vec3::scale(&g.out, 4.0), &left, 40.0), &g.up, 4.0);
        s = pulled(&s, &g, &PullTo { by: Some(to), ..PullTo::default() });
    }
    let run = run_of(&s, "Room");
    assert!(run_faults(&run).unwrap().is_empty());
    assert!((run.legs[run.legs.len() - 1].to[2] - run.start[2] - 32.0).abs() < 1e-6);
    assert_eq!(sound(&s).unwrap(), Vec::<String>::new());
}

/// A corner so short that no leg comes after it still climbs as far as it was pulled.
#[test]
fn a_short_corner_climbs() {
    let mut s = boxed([30.0, 8.0, 9.0]);
    s = pulled(&s, &held(&s, "Room", "l1", None, false), &bend(1.0, 0.0));
    s = pulled(&s, &held(&s, "Room", "l1", None, false), &bend(-1.0, 0.0));
    let g = held(&s, "Room", "end", None, false);
    let left = crate::vec3::cross(&g.up, &g.out);
    let to = add_scaled(&add_scaled(&crate::vec3::scale(&g.out, 4.0), &left, 8.2), &g.up, 2.0);
    let run = run_of(&pulled(&s, &g, &PullTo { by: Some(to), ..PullTo::default() }), "Room");
    assert_eq!(run.legs.len(), 2);
    assert!((run.legs[1].to[2] - run.start[2] - 2.0).abs() < 1e-6, "{run:?}");
}

#[test]
fn twisted_180_over_72_ft() {
    let s = space(&[made("box", "Room", [40.0, 30.0, 12.0], &UPRIGHT)]);
    let wall = held(&s, "Room", "p1.0", Some([-4.0, 4.0]), false);
    let way = pulled(&s, &wall, &by(&wall, 72.0, 0.0));
    let end = held(&way, "Hallway", "end", None, false);
    let to = PullTo { turn_deg: Some(180.0), ..PullTo::default() };
    let means = pull_means(way.design(), way.companion(), &end, &to).unwrap();
    assert_eq!((means.what, means.feet), (As::Twist, 180.0));
    let now = pulled(&way, &end, &to);
    let n = walked(&now, "Hallway");
    assert!((12..=40).contains(&n), "{n} walked parts");
    assert!(matches!(room(&now, "Hallway").gravity[0].down, GravityDown::Floor));
    assert!(gaps(&now).iter().all(Option::is_none));
    let crew = also(&now, r#"{"op":"setRoom","args":["$Hallway",{"crew":true}]}"#);
    assert!(room(&crew, "Hallway").crew);
}

#[test]
fn upside_down_above_another() {
    let over = [1.0, 0.0, 0.0, 0.0, 0.0, -1.0, 0.0, 0.0, 0.0, 0.0, -1.0, 24.0, 0.0, 0.0, 0.0, 1.0];
    let s = space(&[made("box", "Under", [30.0, 30.0, 11.0], &UPRIGHT), made("box", "Over", [30.0, 30.0, 11.0], &over)]);
    let now = also(&s, r#"{"op":"addSteps","args":[{"kind":"ladder","from":{"room":"$Under","at":[0,0,0]},"to":{"room":"$Over","at":[0,0,24]}}]}"#);
    assert_eq!(links(&now).iter().map(|l| l.kind).collect::<Vec<_>>(), [RoomLinkKind::Ladder]);
    // The upper one is pulled as the lower one is: a bay out of its wall hangs head down beside it.
    let g = held(&now, "Over", "p1.0", Some([-4.0, 4.0]), false);
    let bay = pulled(&now, &g, &by(&g, 5.0, 0.0));
    for (p, up) in [([5.0, 5.0, 3.0], 1.0), ([5.0, 5.0, 21.0], -1.0), (add_scaled(&[0.0, 0.0, 21.0], &g.out, 17.0), -1.0)] {
        let id = room_void_containing_loc(bay.design(), &p, 0.1).unwrap();
        assert!(id != PartId(0) && room_void_gravity_up(bay.design(), id).unwrap()[2] * up > 0.99, "{p:?}");
    }
}

#[test]
fn an_atrium_with_a_ledge_all_round() {
    let mut s = boxed([60.0, 60.0, 30.0]);
    for wall in ["p1.0", "p1.1", "p1.2", "p1.3"] {
        let g = held(&s, "Room", wall, None, true);
        s = pulled(&s, &g, &PullTo { what: Some(As::Ledge), ..by(&g, -8.0, 0.0) });
    }
    let Space::Pieces(l) = &room(&s, "Room").seen else { panic!("no pieces") };
    let up: Vec<f64> = l.iter().map(|p| p.floor.z).filter(|z| *z > 1.0).collect();
    assert!(up.len() == 4 && up.iter().all(|z| *z == up[0]), "{up:?}");
    assert_eq!(sound(&s).unwrap(), Vec::<String>::new());
}

#[test]
fn a_walkway_without_walls() {
    let s = boxed([60.0, 8.0, 9.0]);
    let bare = also(&s, r#"{"op":"setRoom","args":["$Room",{"surfaces":{"floor":"none","walls":"none","ceiling":"none"}}]}"#);
    let now = pulled(&bare, &held(&bare, "Room", "l1", None, false), &bend(40.0, 0.0));
    assert!(walked(&now, "Room") > 0);
    let r = room(&now, "Room");
    assert!(!r.surfaces.floor && !r.surfaces.walls && !r.surfaces.ceiling);
    stand_along(&now, "Room", 6);
}

#[test]
fn seen_larger_than_walked() {
    let s = boxed([20.0, 20.0, 10.0]);
    let mut g = held(&s, "Room", "p1.0", None, true);
    g.space = Some(crate::interior::hands::Which::Walked);
    let now = pulled(&s, &g, &by(&g, -4.0, 0.0));
    let r = room(&now, "Room");
    let least = |s: &Space| crate::interior::shape::pieces_of(s).iter().flat_map(|p| &p.outline).map(|c| c.at[1]).fold(f64::INFINITY, f64::min);
    let crate::companion::Walked::Space(own) = &r.walked else { panic!("still one space") };
    // From where they walked, behind the wall, and not from the wall.
    assert!(least(&r.seen) == -10.0 && (least(own) + 6.0 - crate::interior::shape::SET_IN_FT).abs() < 0.002, "{}", least(own));
}

#[test]
fn a_ring_inside_a_ball() {
    let s = space(&[made("ball", "Ball", [200.0; 3], &UPRIGHT), made("box", "Room", [240.0, 10.0, 9.0], &at([0.0, 0.0, 60.0]))]);
    let ring = pulled(&s, &held(&s, "Room", "l1", None, false), &bend(0.0, 360.0));
    let now = also(&ring, r#"{"op":"keepInside","args":["$Room","$Ball"]}"#);
    assert_eq!(rooms(&now).rooms.values().map(|r| r.inside.len()).sum::<usize>(), 1);
    stand_along(&now, "Room", 8);
}

/// The outside of a ring let go in a ball is walked by whoever is in the ball, and is meant.
#[test]
fn the_outside_of_a_ring_in_a_ball_is_meant() {
    let mut told = vec![];
    // Round the ball's middle, 64 ft long before it was bent.
    for (high, off) in [(8.2, 0.0), (9.0, 0.0), (8.2, 3.0)] {
        let z = 26.2467 + off - 64.0 / std::f64::consts::TAU;
        let s = space(&[made("ball", "Ball", [52.4934; 3], &UPRIGHT), made("box", "Room", [64.0, 10.0, high], &at([0.0, 0.0, z]))]);
        let ring = pulled(&s, &held(&s, "Room", "l1", None, false), &bend(0.0, 360.0));
        let now = also(&ring, r#"{"op":"keepInside","args":["$Room","$Ball"]}"#);
        let all = crate::interior::checks::interior_problems(now.design(), now.companion()).unwrap();
        told.extend(all.into_iter().filter(|p| p.id == "floor-not-meant").map(|p| (high, off, p.detail, p.points)));
    }
    assert!(told.is_empty(), "{told:?}");
}

#[test]
fn bends_tighter_than_wide_are_refused() {
    // Past half a circle the way round is 38 ft long, so its radius is 10.8 ft, less than half the width.
    let s = boxed([24.0, 23.0, 9.0]);
    let g = held(&s, "Room", "l1", None, false);
    for to in [bend(200.0, 0.0), bend(0.0, 360.0)] {
        let why = tried(&s, &g, &to).err().unwrap();
        assert!(why.ends_with("Nothing was changed."), "{why}");
        assert!(pull_means(s.design(), s.companion(), &g, &to).unwrap().why.is_some());
    }
}

/// A straight hallway of three legs along y at some x, in the ship.
fn three_legs(name: &str, x: f64) -> String {
    format!(r#"{{"op":"addCorridor","args":[{{"run":{{"start":[{x},-50,0],"legs":[{{"id":"l1","to":[{x},-20,0]}},{{"id":"l2","to":[{x},20,0]}},{{"id":"l3","to":[{x},50,0]}}],"closed":false,"width":8,"height":9}},"name":"{name}"}}]}}"#)
}

fn crate_in(s: &State, name: &str, p: Vec3) -> (State, PartId) {
    let (s, id) = super::following::with(s, &super::following::crate_at(p, ""));
    (also(&s, &format!(r#"{{"op":"placeOn","args":[[{}],{{"room":"${name}","side":"floor"}}]}}"#, id.0)), id)
}

fn middle(s: &State, id: PartId) -> Vec3 {
    crate::interior::extent::middle_of(&crate::interior::extent::part_bounds(s.design().parts.held(id).unwrap()).unwrap())
}

/// One of two twins is bent by its middle leg: the other is bent as well, both keep their other legs, and what stands in them stands there on both sides.
#[test]
fn twins_are_bent_together() {
    use crate::interior::hands::PullRoom;
    use crate::model::edit::{Command, Cx, Edit};
    let s = space(&[three_legs("East", 30.0), three_legs("West", -30.0), r#"{"op":"pairRooms","args":["$East","$West"]}"#.to_owned()]);
    let mut crates = vec![];
    let mut s = s;
    for y in [8.0, 40.0] {
        for (name, x) in [("East", 28.0), ("West", -28.0)] {
            let (next, id) = crate_in(&s, name, [x, y, 2.0]);
            (s, _) = (next, crates.push(id));
        }
    }
    for (side, up) in [(0.0, 60.0), (0.0, -60.0), (50.0, 0.0)] {
        let g = held(&s, "East", "l2", None, false);
        let op = PullRoom { grab: g, to: bend(side, up) };
        let done = Command::one(Edit::internal(std::sync::Arc::new(op))).run(&s, &mut Cx::default()).unwrap();
        let done = crate::interior::twins::follow_twins(&s, done).unwrap();
        let (now, notes) = (done.state, done.told.notes);
        let e = rooms(&now);
        let n = if up == 0.0 { 2 } else { 6 };
        assert_eq!(e.rooms.len(), n, "{side} {up}");
        assert!(e.rooms.iter().all(|(k, _)| crate::interior::twins::twin_of(&e, k).unwrap().is_some()), "{side} {up}: some have no twin, {notes:?}");
        for pair in crates.chunks(2) {
            let (a, b) = (middle(&now, pair[0]), middle(&now, pair[1]));
            assert!((a[0] + b[0]).abs() < 0.05 && (a[1] - b[1]).abs() < 0.05 && (a[2] - b[2]).abs() < 0.05, "{side} {up}: {a:?} {b:?}");
        }
        assert!(gaps(&now).iter().all(Option::is_none), "{:?}", gaps(&now));
    }
}

/// A leg that becomes a hallway of its own keeps its paint, its note, who may go in and how it is lit.
#[test]
fn the_other_legs_keep_what_they_had() {
    use crate::build::room_owned::{held_surfaces, owner_of};
    let s = space(&[three_legs("Way", 0.0), r#"{"op":"setRoom","args":["$Way",{"note":{"text":"Mind the step","pictures":[]},"access":2,"crawl":true}]}"#.to_owned()]);
    let painted = |s: &State| -> Vec<String> {
        let mut out = vec![];
        for (k, r) in rooms(s).rooms.iter() {
            let all = held_surfaces(s.design(), &owner_of(s.companion(), &k.to_string()).unwrap()).unwrap();
            out.extend(all.iter().filter(|h| h.painted).map(|h| format!("{} {}", r.name, h.key)));
        }
        out
    };
    let key = super::hands::key(&s, "Way");
    let mut s = s;
    for wall in ["wall l1.left", "wall l3.right"] {
        let h = held_surfaces(s.design(), &owner_of(s.companion(), &key.to_string()).unwrap()).unwrap().into_iter().find(|h| *h.key.to_string() == *wall).unwrap();
        s = also(&s, &format!(r#"{{"op":"setFaceAttributes","args":[{},{:?},{{"texIndex":3}}]}}"#, h.part.0, h.faces));
    }
    assert_eq!(painted(&s).len(), 2);
    let now = pulled(&s, &held(&s, "Way", "l2", None, false), &bend(0.0, 60.0));
    let e = rooms(&now);
    assert_eq!(e.rooms.len(), 3);
    let mut has = painted(&now);
    has.sort();
    assert_eq!(has, ["Way 2 wall l1.left", "Way 3 wall l3.right"]);
    for r in e.rooms.values() {
        assert!(r.access == 2 && r.crawl && r.note.as_ref().is_some_and(|n| n.text == *"Mind the step"), "{}", r.name);
    }
    assert!(gaps(&now).iter().all(Option::is_none), "{:?}", gaps(&now));
    assert_eq!(links(&now).len(), 2);
}
