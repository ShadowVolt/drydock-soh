// SPDX-License-Identifier: MIT
//! Platforms and hallways pulled out of walls by hand (hands/): what `pull_means` says is what is made, out of straight and round walls, and what is joined to a platform goes with it.

use super::far_doors::{orders, stopped};
use super::hands::{ask, by, frames, hall, held, key, level, near, pieces, pulled, space, taken, tried, well, ys};
use super::kit::{also, at, gaps, links, made, moves, room, rooms, UPRIGHT};
use super::platforms::{feet_after, found_hall};
use super::{after, bytes, edits_of, empty_ship};
use crate::build::path_frames::col;
use crate::companion::{LinkEnd, OwnedJob, RoomLink, Space, Text};
use crate::geometry::state::flight_state;
use crate::interior::given::RoomRef;
use crate::interior::hands::grab::room_grab;
use crate::interior::hands::means::{pull_made, pull_means};
use crate::interior::hands::{As, Grab, GrabAsk, Held, PullRoom, PullTo};
use crate::interior::platforms::{host_of, platform_of};
use crate::interior::runs::run_length;
use crate::interior::shape::heights_at;
use crate::js::jsmath::{cos, hypot2, sin};
use crate::model::change::Who;
use crate::model::document::DesignDocument;
use crate::model::edit::{Command, Cx, Edit, State};
use crate::model::mat4::{apply_point, apply_vector, invert_affine, multiply, Mat4};
use crate::vec3::{add_scaled, distance, dot, scale, Vec3};
use std::sync::Arc;

/// The same room with nobody's feet on the floor.
fn floating(s: &State, name: &str) -> State {
    also(s, &format!(r#"{{"op":"setRoom","args":["${name}",{{"gravity":[{{"mode":"none","down":{{"kind":"flat","dir":[0,0,-1]}},"middle":"nobody","pieces":null}}]}}]}}"#))
}

const SIDES: f64 = 64.0;

/// One more hull part of this shape, and all of its inside a room.
fn with_filled(s: &State, shape: &str, name: &str) -> State {
    let s = after(s, edits_of(&format!(r#"[{{"op":"addPartOfType","args":["Hull",{{"faces":{{"shapes":[{shape}]}}}}]}}]"#))).unwrap();
    let hull = s.design().parts.iter().map(|p| p.id.0).max().unwrap();
    also(&s, &format!(r#"{{"op":"makeRoom","args":[{{"inside":{hull}}},{{"name":"{name}"}}]}}"#))
}

/// Upright tanks of 40 ft around and 40 high, each a hull part of its own with its middle there, and all of the inside of each a room: Tank, Tank 2.
fn tanks(middles: &[Vec3]) -> State {
    let shape = |[x, y, z]: &Vec3| format!(r#"{{"shape":"cylinder","args":[[{x},{y},{}],40,40,{SIDES}]}}"#, z - 20.0);
    let name = |i: usize| if i == 0 { "Tank".to_owned() } else { format!("Tank {}", i + 1) };
    middles.iter().enumerate().fold(empty_ship().unwrap(), |s, (i, m)| with_filled(&s, &shape(m), &name(i)))
}

/// The middle of one of a tank's flat sides, so many of them round from +x, so high over its middle; and the way out there.
fn on_tank(middle: Vec3, side: f64, high: f64) -> (Vec3, Vec3) {
    let turn = (side + 0.5) / SIDES * 2.0 * std::f64::consts::PI;
    let out = [cos(turn), sin(turn), 0.0];
    let on = add_scaled(&middle, &out, 40.0 * cos(std::f64::consts::PI / SIDES));
    ([on[0], on[1], on[2] + high], out)
}

/// What is at a place of a room's wall, seen from inside.
fn wall_at(s: &State, name: &str, p: Vec3, out: Vec3) -> Grab {
    let a = GrabAsk { room: Some(RoomRef::Key(key(s, name))), ..ask(p, scale(&out, -1.0)) };
    let g = room_grab(s.design(), s.companion(), &a).unwrap().unwrap_or_else(|| panic!("nothing of {name} at {p:?}"));
    assert!(g.held == Held::Wall && dot(&g.out, &out) > 0.98, "{} {:?}", g.of, g.out);
    g
}

fn on_tank_wall(s: &State, high: f64) -> Grab {
    let (p, out) = on_tank([0.0; 3], 5.0, high);
    wall_at(s, "Tank", p, out)
}

/// The rooms of a ship that weren't in it before.
fn new_rooms(was: &State, now: &State) -> Vec<Text> {
    rooms(now).rooms.iter().map(|(k, _)| k).filter(|k| rooms(was).rooms.get(k).is_none()).cloned().collect()
}

/// The one platform that came, and the room it stands in.
fn new_platform(was: &State, now: &State) -> (Text, Text) {
    let e = rooms(now);
    let new: Vec<Text> = new_rooms(was, now).into_iter().filter(|k| platform_of(e.rooms.get(k).unwrap()).is_some()).collect();
    assert_eq!(new.len(), 1, "{new:?}");
    (new[0].clone(), host_of(&e, &new[0]).unwrap())
}

/// What came of a wall or a sill that was pulled in, by the ship alone.
fn made_of(was: &State, now: &State, name: &str) -> As {
    if !new_rooms(was, now).is_empty() {
        new_platform(was, now);
        return As::Platform;
    }
    let l = pieces(&room(now, name));
    // A ledge and a balcony have a part of the room under them.
    let over = |p: &crate::companion::Piece| {
        let c = crate::interior::moves::inner_point(&crate::interior::extent::rough_outline(&p.outline));
        heights_at(&l, &c).iter().any(|h| h[0] < p.floor.z - 0.5)
    };
    if l.iter().any(|p| p.floor.z > 0.5 && over(p)) { As::Ledge } else { As::Raised }
}

/// A hallway out of a wall high over the floor, and the foot of its mouth as it is held from inside the room.
fn sill_of(s: &State, name: &str, wall: &Grab) -> (State, Grab) {
    let now = pulled(s, wall, &PullTo { what: Some(As::Hallway), ..by(wall, 20.0, 0.0) });
    let link = rooms(&now).links.iter().next().unwrap().0.clone();
    let g = held(&now, name, &format!("{link}.bottom"), None, false);
    assert_eq!(g.held, Held::Sill, "{name}");
    assert!(dot(&g.out, &wall.out) < -0.9, "{:?}", g.out);
    (now, g)
}

/// The plan's table: what is held, pulled inward, by the room it is of. What is said before is what is made, by itself and as each of the others.
#[test]
fn each_row_of_the_table() {
    let round = |s: &State, high: f64| wall_at(s, "Hall", [20.0 * cos(-0.7), 20.0 * sin(-0.7), high], [cos(-0.7), sin(-0.7), 0.0]);
    let straight = |s: &State, high: f64| taken(s, "p1.0", [-4.0, 4.0], high);
    let run = r#"{"start":[0,0,0],"legs":[{"id":"l1","to":[60,0,0]}],"closed":false,"width":30,"height":20}"#;
    let hallway = space(&[format!(r#"{{"op":"addCorridor","args":[{{"run":{run},"name":"Hall"}}]}}"#)]);
    let drawn = hall([40.0, 30.0, 20.0], &UPRIGHT);
    use As::{Balcony, Ledge, Platform, Raised};
    type Row<'a> = (&'a str, State, &'a str, &'a dyn Fn(&State, f64) -> Grab, [(As, Vec<As>); 3]);
    let rows: [Row; 5] = [
        ("drawn", drawn.clone(), "Hall", &straight, [(Raised, vec![Ledge, Platform]), (Ledge, vec![Platform]), (Balcony, vec![Platform])]),
        ("floating", floating(&drawn, "Hall"), "Hall", &straight, [(Platform, vec![Raised, Ledge]), (Platform, vec![Ledge]), (Platform, vec![Balcony])]),
        ("round", space(&[made("round", "Hall", [40.0, 40.0, 20.0], &UPRIGHT)]), "Hall", &round, [(Platform, vec![Raised, Ledge]), (Platform, vec![Ledge]), (Platform, vec![])]),
        ("hallway", hallway, "Hall", &|s, high| wall_at(s, "Hall", [30.0, -15.0, high], [0.0, -1.0, 0.0]), [(Platform, vec![]), (Platform, vec![]), (Platform, vec![])]),
        ("hull part", tanks(&[[0.0; 3]]), "Tank", &|s, high| on_tank_wall(s, high - 12.0), [(Platform, vec![]), (Platform, vec![]), (Platform, vec![])]),
    ];
    for (what, s, name, wall, [low, high, sill]) in rows {
        let (open, foot) = sill_of(&s, name, &wall(&s, 12.0));
        for (s, g, (is, others), deep) in [(&s, wall(&s, 3.0), low, -8.0), (&s, wall(&s, 12.0), high, -8.0), (&open, foot, sill, 8.0)] {
            let to = by(&g, deep, 0.0);
            let means = pull_means(s.design(), s.companion(), &g, &to).unwrap();
            assert_eq!((means.what, &means.others, means.why), (is, &others, None), "{what}, {}", g.held.name());
            assert!(near(means.feet, 8.0), "{}", means.feet);
            for (as_what, to) in std::iter::once((is, to.clone())).chain(others.iter().map(|w| (*w, PullTo { what: Some(*w), ..to.clone() }))) {
                let now = pulled(s, &g, &to);
                let made = made_of(s, &now, name);
                assert_eq!(made, if as_what == Balcony { Ledge } else { as_what }, "{what}, {} as {}", g.held.name(), as_what.name());
            }
        }
    }
}

/// Where a platform is in its room's frame, and its outline there.
fn lies(s: &State, platform: &Text, host: &Text) -> (Mat4, Vec<Vec3>) {
    let e = rooms(s);
    let (p, h) = (e.rooms.get(platform).unwrap(), e.rooms.get(host).unwrap());
    let m = multiply(&invert_affine(&h.frame).unwrap(), &p.frame);
    let corners = pieces(p)[0].outline.iter().map(|c| apply_point(&m, &[c.at[0], c.at[1], pieces(p)[0].floor.z])).collect();
    (m, corners)
}

#[test]
fn a_platform_out_of_a_round_wall() {
    for frame in frames() {
        let s = space(&[made("round", "Hall", [40.0, 40.0, 20.0], &frame)]);
        let out = [cos(-0.7), sin(-0.7), 0.0];
        let g = wall_at(&s, "Hall", apply_point(&frame, &[20.0 * out[0], 20.0 * out[1], 8.0]), apply_vector(&frame, &out));
        let to = by(&g, -10.0, 0.0);
        let now = pulled(&s, &g, &to);
        let (p, host) = new_platform(&s, &now);
        assert_eq!((host.clone(), &room(&now, "Hall").seen), (key(&s, "Hall"), &room(&s, "Hall").seen));
        let (m, corners) = lies(&now, &p, &host);
        assert!(dot(&col(&m, 2), &[0.0, 0.0, 1.0]) > 1.0 - 1e-9 && corners.iter().all(|c| (c[2] - 8.0).abs() < 1e-5), "{corners:?}");
        // Its back is on the wall, which is cut to flats, and its front 10 ft in from the middle of that.
        let far = |c: &Vec3| hypot2(c[0], c[1]);
        let (back, front): (Vec<&Vec3>, Vec<&Vec3>) = corners.iter().partition(|c| far(c) > 18.0);
        assert!(back.len() >= 2 && front.len() == 2 && back.iter().all(|c| (19.2..20.01).contains(&far(c))), "{corners:?}");
        let ends = back.iter().flat_map(|a| back.iter().map(|b| distance(a, b))).fold(0.0, f64::max);
        assert!((ends - 8.0).abs() < 0.3 && (distance(front[0], front[1]) - 8.0).abs() < 0.3, "{ends}");
        // What is held next is its front edge.
        let edge = pull_made(now.design(), now.companion(), &g, &to).unwrap().unwrap();
        assert!(edge.held == Held::Edge && edge.room == RoomRef::Key(p.clone()) && dot(&edge.out, &g.out) < -0.99, "{} {:?}", edge.of, edge.out);
    }
}

/// Where people walk by a part of the user's, a platform is pulled out of the wall only with their yes, and that is said before it is let go.
#[test]
fn a_platform_is_cut_out_of_the_users_walkable_space_with_their_yes() {
    let s = found_hall();
    let g = taken(&s, "p1.1", [-4.0, 4.0], 12.0);
    let means = |to: &PullTo| pull_means(s.design(), s.companion(), &g, to).unwrap();
    assert!(means(&by(&g, -8.0, 0.0)).others.contains(&As::Platform));
    let to = PullTo { what: Some(As::Platform), ..by(&g, -8.0, 0.0) };
    for why in [means(&to).why.map(|w| w.to_string()), tried(&s, &g, &to).err()] {
        assert!(why.as_ref().is_some_and(|w| w.contains("Choose Rebuild walkable space")), "{why:?}");
    }
    let now = pulled(&s, &g, &PullTo { walked_too: Some(true), ..to });
    assert_eq!(new_platform(&s, &now).1, key(&s, "Hall"));
    let walked = |s: &State| room(s, "Hall").parts.iter().filter(|p| p.job == OwnedJob::Walked).map(|p| p.users).collect::<Vec<_>>();
    assert!(walked(&s).contains(&true) && !walked(&now).contains(&true));
}

/// A ball's wall pulled in reshapes the ball, and is a platform when somebody says so.
#[test]
fn a_ball_is_reshaped_or_has_a_platform() {
    let s = floating(&space(&[made("ball", "Orb", [60.0, 60.0, 60.0], &UPRIGHT)]), "Orb");
    let out = [cos(0.1), sin(0.1), 0.0];
    let g = wall_at(&s, "Orb", [30.0 * out[0], 30.0 * out[1], 30.0], out);
    for (far, other) in [(-12.0, As::Platform), (15.0, As::Hallway)] {
        let to = by(&g, far, 0.0);
        let means = pull_means(s.design(), s.companion(), &g, &to).unwrap();
        assert_eq!((means.what, means.others, means.why), (As::Wall, vec![other], None));
        let now = pulled(&s, &g, &PullTo { what: Some(other), ..to });
        assert_eq!((&room(&now, "Orb").seen, new_rooms(&s, &now).len()), (&room(&s, "Orb").seen, 1));
        if other == As::Platform {
            let (p, host) = new_platform(&s, &now);
            assert!(lies(&now, &p, &host).1.iter().all(|c| (c[2] - 30.0).abs() < 0.01));
        } else {
            assert_eq!(gaps(&now), [None]);
        }
    }
}

fn leads_to(s: &State, l: &RoomLink) -> Vec<String> {
    let e = rooms(s);
    l.ends.iter().filter_map(|x| if let LinkEnd::Room { room, .. } = x { Some(e.rooms.get(room)?.name.to_string()) } else { None }).collect()
}

#[test]
fn a_mouth_pulled_in_and_the_platform_moved() {
    let round = floating(&space(&[made("round", "Tank", [80.0, 80.0, 40.0], &at([0.0, 0.0, -20.0]))]), "Tank");
    for s in [round, tanks(&[[0.0; 3]])] {
        let (p, out) = on_tank([0.0; 3], 5.0, 2.0);
        let (open, sill) = sill_of(&s, "Tank", &wall_at(&s, "Tank", p, out));
        let now = pulled(&open, &sill, &by(&sill, 8.0, 0.0));
        let (platform, host) = new_platform(&open, &now);
        assert_eq!(host, key(&s, "Tank"));
        // Level with the floor behind it, as wide as the opening, and joined to it.
        assert!(lies(&now, &platform, &host).1.iter().all(|c| (apply_point(&room(&now, "Tank").frame, c)[2] - sill.at[2]).abs() < 0.01));
        let ends = leads_to(&now, &links(&now)[0]);
        assert!(links(&now).len() == 1 && ends.contains(&"Platform".to_owned()) && ends.contains(&"Hallway".to_owned()), "{ends:?}");
        assert_eq!(gaps(&now), [None]);
        // Moved aside and a little into the room, it takes the hallway's end along.
        let run = |s: &State| { let Space::Run(run) = &room(s, "Hallway").seen else { panic!("no path") }; run.clone() };
        let aside = add_scaled(&scale(&crate::vec3::cross(&[0.0, 0.0, 1.0], &out), 5.0), &out, -1.0);
        let moved = also(&now, &moves("Platform", aside));
        assert_eq!((gaps(&moved), leads_to(&moved, &links(&moved)[0])), (vec![None], ends.clone()));
        assert!(run_length(&run(&moved)) > run_length(&run(&now)) + 0.5, "the hallway stayed behind");
        // Into the middle of the tank it can't: that would lead through the wall. It stays, and one comes out of it into the tank.
        let (away, notes) = super::kit::says(&now, &moves("Platform", scale(&out, -20.0))).unwrap();
        let on_tank = leads_to(&away, &links(&away)[0]);
        assert!(gaps(&away) == [None] && on_tank.contains(&"Tank".to_owned()) && on_tank.contains(&"Hallway".to_owned()), "{on_tank:?}, {:?}", gaps(&away));
        assert_eq!(run(&away), run(&now));
        assert!(notes.iter().any(|n| n.starts_with("Hallway opens into Tank now")), "{notes:?}");
        let back = also(&away, &moves("Platform", scale(&out, 20.0)));
        assert_eq!((gaps(&back), leads_to(&back, &links(&back)[0])), (vec![None], ends));
    }
}

/// In a wall of broad flats, wherever the mouth is on them, the platform is as wide as the mouth it is pulled out of. So the hallway leads onto it, and one steps off its sides and its end into the room and
/// comes back: a hallway that opened into the room behind it had its way go on as far as the platform does, and held people at the sides of that.
#[test]
fn a_mouth_in_a_wall_of_flats_pulled_in() {
    const FLATS: f64 = 24.0;
    let (ball, tank) = (r#"{"shape":"sphere","args":[[0,0,0],25,24,12]}"#, r#"{"shape":"cylinder","args":[[0,0,-20],25,40,24]}"#);
    // The height the wall is taken at, how far from the middle the flats meet there, and by how many degrees they lean out. Low in the ball the hallway ends some feet behind the wall's foot.
    for (what, shape, high, r, lean) in [("ball", ball, -2.0, 24.737, 7.5_f64), ("low in a ball", ball, -12.0, 21.858, 22.5), ("tank", tank, -2.0, 25.0, 0.0)] {
        let s = with_filled(&empty_ship().unwrap(), shape, "Pod");
        for along in [0.01, 0.23, 0.5] {
            let what = format!("{what}, {along} along a flat");
            let corner = |k: f64| { let turn = k / FLATS * 2.0 * std::f64::consts::PI; [cos(turn), sin(turn), 0.0] };
            let on = crate::vec3::lerp(&scale(&corner(3.0), r), &scale(&corner(4.0), r), along);
            let (level, down) = (cos(lean.to_radians()), sin(lean.to_radians()));
            let out = add_scaled(&scale(&corner(3.5), level), &[0.0, 0.0, -1.0], down);
            let (open, sill) = sill_of(&s, "Pod", &wall_at(&s, "Pod", [on[0], on[1], high], out));
            let now = pulled(&open, &sill, &by(&sill, 24.0, 0.0));
            let ends = leads_to(&now, &links(&now)[0]);
            assert!(links(&now).len() == 1 && gaps(&now) == [None] && ends.contains(&"Platform".to_owned()) && ends.contains(&"Hallway".to_owned()), "{what}: {ends:?}, {:?}", gaps(&now));
            // Its own +x leads into the room.
            let deck = room(&now, "Platform");
            let line: Vec<[f64; 2]> = pieces(&deck)[0].outline.iter().map(|c| c.at).collect();
            let far = |k: usize| line.iter().map(|p| p[k].abs()).fold(0.0, f64::max);
            let (long, wide) = (far(0), far(1));
            let over = |x: f64, y: f64| apply_point(&deck.frame, &[x, y, 3.05]);
            let mut ways = vec![("out of the hallway", over(-long - 8.0, 0.0), over(0.0, 0.0)), ("off its end", over(long - 2.0, 0.3), over(long + 6.0, 0.3))];
            for x in [-0.2, 0.2, 0.6] {
                ways.extend([-1.0, 1.0].map(|k| ("off its side", over(x * long, k * (wide - 2.0)), over(x * long, k * (wide + 4.0)))));
            }
            for d in orders(now.design()) {
                for (way, a, b) in &ways {
                    assert_eq!([stopped(&d, a, b, 0.02, flight_state()), stopped(&d, b, a, 0.02, flight_state())], [None, None], "{what}: {way}, {a:?} to {b:?}");
                }
            }
        }
    }
}

/// How high over the hall's floor a hallway out of its wall begins, and how high that is.
fn hallway_at(s: &State, high: f64) -> [f64; 2] {
    let g = taken(s, "p1.0", [-4.0, 4.0], high);
    let now = pulled(s, &g, &by(&g, 20.0, 0.0));
    assert_eq!(gaps(&now), [None]);
    let (hall, way) = (room(&now, "Hall"), room(&now, "Hallway"));
    let Space::Run(run) = &way.seen else { panic!("no path") };
    [apply_point(&invert_affine(&hall.frame).unwrap(), &apply_point(&way.frame, &run.start))[2], run.height]
}

#[test]
fn a_hallway_at_half_height() {
    for frame in frames() {
        let same = |a: [f64; 2], b: [f64; 2]| assert!(near(a[0], b[0]) && near(a[1], b[1]), "{a:?}, not {b:?}");
        let tall = hall([40.0, 30.0, 20.0], &frame);
        same(hallway_at(&tall, 10.0), [10.0, 10.0]);
        // Lower than a head it is the floor that is meant, and near the ceiling it has a head's room.
        same(hallway_at(&tall, 5.0), [0.0, 10.0]);
        same(hallway_at(&tall, 18.0), [13.0, 7.0]);
        same(hallway_at(&hall([40.0, 30.0, 12.0], &frame), 8.0), [0.0, 10.0]);
        // Where people float the floor is no nearer than any other place.
        let float = floating(&tall, "Hall");
        same(hallway_at(&float, 5.0), [5.0, 10.0]);
        same(hallway_at(&float, 1.0), [0.0, 10.0]);
        let g = taken(&tall, "p1.0", [-4.0, 4.0], 10.0);
        well(&pulled(&tall, &g, &by(&g, 20.0, 0.0)));
    }
}

#[test]
fn a_hallway_out_of_a_hull_part_at_the_height_it_was_taken() {
    let s = tanks(&[[0.0; 3]]);
    // The tank's floor is 20 ft under its middle.
    for (high, begins) in [(3.0, 3.0), (-10.0, -10.0), (-19.0, -20.0), (18.0, 13.0)] {
        let g = on_tank_wall(&s, high);
        let means = pull_means(s.design(), s.companion(), &g, &by(&g, 20.0, 0.0)).unwrap();
        assert_eq!((means.what, means.others, means.why), (As::Hallway, vec![], None));
        let now = pulled(&s, &g, &by(&g, 20.0, 0.0));
        let way = room(&now, "Hallway");
        assert!((way.frame[11] - begins).abs() < 0.03, "{high}: {}", way.frame[11]);
        assert!(way.surfaces.floor && way.surfaces.walls && way.surfaces.ceiling);
        assert_eq!(gaps(&now), [None]);
        let made = pull_made(now.design(), now.companion(), &g, &by(&g, 20.0, 0.0)).unwrap().unwrap();
        assert_eq!((made.held, made.room), (Held::End, RoomRef::Key(key(&now, "Hallway"))));
    }
}

/// A ball has a ring of corners round its middle, where the level of a place goes through corners and along edges alone.
#[test]
fn a_wall_is_held_at_its_very_corners() {
    let s = with_filled(&empty_ship().unwrap(), r#"{"shape":"sphere","args":[[0,0,0],30,48,24]}"#, "Orb");
    let half = std::f64::consts::PI / 48.0;
    for (turn, far) in [(0.0, 30.0), (half, 30.0 * cos(half)), (2.0 * half, 30.0)] {
        let out = [cos(turn), sin(turn), 0.0];
        let p = scale(&out, far);
        let g = wall_at(&s, "Orb", p, out);
        let foot = &g.lines[0];
        assert!((g.stretch[1] - g.stretch[0] - 8.0).abs() < 1e-6 && foot.iter().all(|q| q[2].abs() < 1e-6), "{:?} {foot:?}", g.stretch);
        // As much of it on both sides, and what is on the left of somebody who looks out comes last.
        let left = crate::vec3::cross(&[0.0, 0.0, 1.0], &out);
        let ends = [foot[0], foot[foot.len() - 1]].map(|q| dot(&crate::vec3::sub(&q, &p), &left));
        assert!(ends[0] < -3.9 && ends[1] > 3.9, "{ends:?}");
    }
}

/// The hull is Model's to shape, and the room goes where its part goes.
#[test]
fn what_is_done_in_model_is_refused() {
    let s = tanks(&[[0.0; 3]]);
    let wall = on_tank_wall(&s, 0.0);
    assert!((wall.stretch[1] - wall.stretch[0] - 8.0).abs() < 1e-6 && !wall.whole, "{:?}", wall.stretch);
    let floor = room_grab(s.design(), s.companion(), &ask([5.0, 3.0, -20.0], [0.0, 0.0, 1.0])).unwrap().unwrap();
    assert_eq!(floor.held, Held::Floor);
    let mut said = vec![];
    for (g, what) in [(&wall, Some(As::Wall)), (&wall, Some(As::Bay)), (&wall, Some(As::Height)), (&floor, None)] {
        let to = PullTo { what, ..by(g, 6.0, 0.0) };
        let why = pull_means(s.design(), s.companion(), g, &to).unwrap().why.unwrap();
        assert!(tried(&s, g, &to).err().unwrap().starts_with(&why));
        said.push(why);
    }
    assert!(said.iter().all(|w| *w == said[0]), "{said:?}");
}

#[test]
fn a_ledge_as_wide_as_its_stretch() {
    for frame in frames() {
        let s = hall([40.0, 30.0, 20.0], &frame);
        let g = taken(&s, "p1.0", [-6.0, 2.0], 10.0);
        let now = pulled(&s, &g, &by(&g, -6.0, 0.0));
        let l = pieces(&room(&now, "Hall"));
        assert_eq!(l.iter().map(level).collect::<Vec<_>>(), [[0.0, 20.0], [0.0, 9.0], [10.0, 20.0]]);
        for p in &l[1..] {
            let xs = p.outline.iter().map(|c| c.at[0]).fold([f64::INFINITY, f64::NEG_INFINITY], |[a, b], x| [a.min(x), b.max(x)]);
            assert!(near(xs[1] - xs[0], 8.0) && near(ys(p)[0], -15.0) && near(ys(p)[1], -9.0), "{xs:?} {:?}", ys(p));
        }
        well(&now);
        // One beside it takes its height, and the first stays as it is.
        let beside = taken(&now, "p1.0", [6.0, 12.0], 11.0);
        assert!(pieces(&room(&pulled(&now, &beside, &by(&beside, -6.0, 0.0)), "Hall")).iter().filter(|p| p.floor.z == 10.0).count() == 2);
    }
}

#[test]
fn a_hallway_stops_at_another_filled_room() {
    let s = tanks(&[[0.0; 3], [120.0, 0.0, 0.0]]);
    // Straight toward the other: the side that lies on +x begins at 0.
    let (p, out) = on_tank([0.0; 3], 0.0, 0.0);
    let g = wall_at(&s, "Tank", p, out);
    let to = by(&g, 45.0, 0.0);
    let means = pull_means(s.design(), s.companion(), &g, &to).unwrap();
    assert_eq!((means.what, means.joins), (As::Hallway, Some(key(&s, "Tank 2"))));
    assert!((means.feet - 40.0).abs() < 1.0, "{}", means.feet);
    let now = pulled(&s, &g, &to);
    assert_eq!((links(&now).len(), gaps(&now)), (2, vec![None, None]));
    // Too short to get there, it joins nothing.
    assert_eq!(pull_means(s.design(), s.companion(), &g, &by(&g, 20.0, 0.0)).unwrap().joins, None);
    // Out of a drawn room as well, and where two hull parts run into each other the wall between them opens.
    let drawn = also(&s, &made("box", "Hall", [20.0, 20.0, 12.0], &at([60.0, 80.0, 0.0])));
    let g = held(&drawn, "Hall", "p1.0", Some([-4.0, 4.0]), false);
    assert_eq!(pull_means(drawn.design(), drawn.companion(), &g, &by(&g, 200.0, 0.0)).unwrap().joins, None, "it goes between the two");
    let both = tanks(&[[0.0; 3], [70.0, 0.0, 0.0]]);
    let g = wall_at(&both, "Tank", p, out);
    assert_eq!(pull_means(both.design(), both.companion(), &g, &by(&g, 5.0, 0.0)).unwrap().joins, Some(key(&both, "Tank 2")));
}

/// By its floor it goes anywhere, by an edge of that aside, or up and down; its walls and its top are nobody's to hold.
#[test]
fn a_platform_is_held_by_its_floor() {
    for frame in frames() {
        let s = floating(&hall([40.0, 30.0, 20.0], &frame), "Hall");
        let g = taken(&s, "p1.0", [-6.0, 6.0], 8.0);
        let now = pulled(&s, &g, &by(&g, -10.0, 0.0));
        let (p, host) = new_platform(&s, &now);
        let there = |s: &State, at: Vec3, toward: Vec3| room_grab(s.design(), s.companion(), &GrabAsk { room: Some(RoomRef::Key(p.clone())), ..ask(apply_point(&frame, &at), apply_vector(&frame, &toward)) }).unwrap();
        assert_eq!(there(&now, [0.0, -10.0, 8.0], [0.0, 0.0, 1.0]).unwrap().held, Held::Floor);
        assert!(there(&now, [0.0, -5.0, 12.0], [0.0, 1.0, 0.0]).is_none(), "its front has no wall");
        let edge = there(&now, [0.0, -5.0, 8.0], [0.0, 0.0, 1.0]).unwrap();
        assert!(edge.held == Held::Edge && dot(&edge.out, &apply_vector(&frame, &[0.0, 1.0, 0.0])) > 0.999, "{} {:?}", edge.of, edge.out);
        // The side of the slab is its edge as well.
        assert_eq!(there(&now, [0.0, -5.0, 7.5], [0.0, 1.0, 0.0]).unwrap().of, edge.of);
        let front = |s: &State| lies(s, &p, &host).1.iter().map(|c| c[1]).fold(f64::NEG_INFINITY, f64::max);
        let floor = |s: &State| lies(s, &p, &host).1[0][2];
        assert!((front(&now) + 5.0).abs() < 1e-5);
        for (out, up, what) in [(3.0, 0.0, As::Wall), (0.0, 4.0, As::Move), (0.0, -3.0, As::Move)] {
            let to = by(&edge, out, up);
            assert_eq!(pull_means(now.design(), now.companion(), &edge, &to).unwrap().what, what);
            let next = pulled(&now, &edge, &to);
            assert!((front(&next) - front(&now) - out).abs() < 1e-5 && (floor(&next) - floor(&now) - up).abs() < 1e-5, "{} {}", front(&next), floor(&next));
        }
        // A slope and stairs are for floors of the room itself.
        assert!(pull_means(now.design(), now.companion(), &edge, &PullTo { what: Some(As::Slope), ..by(&edge, 0.0, 2.0) }).unwrap().why.is_some());
    }
}

/// Pulled in by less than people stay off the wall, it isn't made: the line at the pointer says so before, with how deep it has to be, and so deep somebody stands on it.
#[test]
fn too_little_pulled_in_it_says_how_deep_it_has_to_be() {
    let drawn = floating(&hall([40.0, 30.0, 20.0], &UPRIGHT), "Hall");
    let ball = with_filled(&empty_ship().unwrap(), r#"{"shape":"sphere","args":[[0,0,0],30,48,24]}"#, "Orb");
    let tank = tanks(&[[0.0; 3]]);
    for (what, s, g) in [
        ("drawn", &drawn, taken(&drawn, "p1.0", [-4.0, 4.0], 10.0)),
        ("a hull part", &tank, on_tank_wall(&tank, 0.0)),
        ("a ball", &ball, wall_at(&ball, "Orb", [30.0, 0.0, 0.0], [1.0, 0.0, 0.0])),
    ] {
        let why = |deep: f64| pull_means(s.design(), s.companion(), &g, &by(&g, -deep, 0.0)).unwrap().why;
        for deep in [1.0, 1.5] {
            let said = why(deep).unwrap_or_else(|| panic!("{what}: nothing said of {deep} ft"));
            assert!(tried(s, &g, &by(&g, -deep, 0.0)).err().unwrap().contains(&*said.to_string()), "{said}");
            assert!(said.to_string().contains("from the wall there"), "{what}: {said}");
            let least = feet_after(&said.to_string(), "at least ");
            assert_eq!(why(least + 0.01), None, "{what}: {least}");
            let now = pulled(s, &g, &by(&g, -least - 0.01, 0.0));
            let (p, _) = new_platform(s, &now);
            assert!(rooms(&now).rooms.get(&p).unwrap().parts.iter().any(|x| x.job == OwnedJob::Walked && x.part.is_some()), "{what}: nobody stands on it");
        }
    }
    // Taken low in a hull where people float, it is the height that is wrong.
    let bay = with_filled(&empty_ship().unwrap(), r#"{"shape":"box","args":[[-30,-30,-20],[30,30,20]]}"#, "Bay");
    let g = |high: f64| wall_at(&bay, "Bay", [30.0, 0.4, high - 20.0], [1.0, 0.0, 0.0]);
    let said = |high: f64| { let g = g(high); pull_means(bay.design(), bay.companion(), &g, &by(&g, -10.0, 0.0)).unwrap().why };
    let why = said(0.4).expect("nobody gets so low").to_string();
    assert!(why.contains("lower than people in Bay get"), "{why}");
    assert_eq!(said(0.45 + feet_after(&why, "at least ")), None);
}

/// With Symmetry on, a hull part's wall on both sides of the ship, though both have the one name.
#[test]
fn on_both_sides_of_a_hull_part() {
    let s = tanks(&[[0.0; 3]]);
    let g = on_tank_wall(&s, 0.0);
    for (far, links_then) in [(20.0, 2), (-10.0, 0)] {
        let now = pulled(&s, &g, &PullTo { twin: Some(true), ..by(&g, far, 0.0) });
        let new = new_rooms(&s, &now);
        assert_eq!((new.len(), links(&now).len()), (2, links_then));
        assert_eq!(crate::interior::twins::twin_of(&rooms(&now), &new[0]).unwrap().as_ref(), Some(&new[1]));
    }
}

/// Each pull is one step, whatever it is made of, and undo gives the very bytes from before.
#[test]
fn one_step_each() {
    let s = floating(&space(&[made("round", "Tank", [80.0, 80.0, 40.0], &at([0.0, 0.0, -20.0]))]), "Tank");
    let mut doc = DesignDocument::new(s.design().clone(), Some(s.companion().clone())).unwrap();
    let mut before = vec![];
    let mut step = |doc: &mut DesignDocument, g: &Grab, to: &PullTo, label: &str| {
        before.push(bytes(doc.state()).unwrap());
        let edit = Edit::internal(Arc::new(PullRoom { grab: g.clone(), to: to.clone() }));
        doc.apply(&Command::one(edit), Who(0), &mut Cx::default()).unwrap();
        assert_eq!(doc.undo_label().map(|l| &**l), Some(label));
    };
    let (p, out) = on_tank([0.0; 3], 5.0, 2.0);
    let g = wall_at(&s, "Tank", p, out);
    step(&mut doc, &g, &by(&g, 20.0, 0.0), "Pull Hallway");
    let link = rooms(doc.state()).links.iter().next().unwrap().0.clone();
    let sill = held(doc.state(), "Tank", &format!("{link}.bottom"), None, false);
    step(&mut doc, &sill, &by(&sill, 8.0, 0.0), "Pull Platform");
    let edge = pull_made(doc.state().design(), doc.state().companion(), &sill, &by(&sill, 8.0, 0.0)).unwrap().unwrap();
    step(&mut doc, &edge, &by(&edge, 4.0, 0.0), "Move Wall");
    let (p, out) = on_tank([0.0; 3], 30.0, -3.0);
    let g = wall_at(doc.state(), "Tank", p, out);
    step(&mut doc, &g, &by(&g, -8.0, 0.0), "Pull Platform");
    for was in before.iter().rev() {
        assert!(doc.undo().is_some());
        assert!(bytes(doc.state()).unwrap() == *was);
    }
}
