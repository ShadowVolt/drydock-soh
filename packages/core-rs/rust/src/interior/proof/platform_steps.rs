// SPDX-License-Identifier: MIT
//! Stairs and ladders between two platforms in a room where people float (steps.rs), walked by the game's own step rule: up and down without a break, off the side and back, and
//! held where the platform's edges are held. And what steps open of the rooms they are in: a ceiling only where they lead through it.

use super::far_doors::{orders, stopped};
use super::kit::{also, at, gaps, links, made, room, rooms, ship};
use super::sound;
use crate::build::rooms::num_setting;
use crate::checks::geometry_checks::room_void_containing_loc;
use crate::companion::{LinkEnd, OwnedJob, RoomLinkKind};
use crate::format::design::Design;
use crate::format::parts::PartId;
use crate::format::units::FEET_PER_METER;
use crate::geometry::movement::height_above_floor;
use crate::geometry::state::flight_state;
use crate::geometry::voids::open_edges;
use crate::interior::steps::steps_problems;
use crate::model::edit::State;
use crate::vec3::{distance, lerp, Vec3};
use std::sync::Arc;

/// Every walk goes in steps of so many feet: longer ones jump over gaps.
const STEP_FT: f64 = 0.02;
/// The default human's middle over the floor.
const MIDDLE: f64 = 3.0;
/// Off the round numbers, by less than a step. A middle in the very plane of a space's side is in no space, and a step that ends in the plane of a barrier isn't stopped by it: only a test puts
/// anybody there.
const OFF_FT: f64 = 0.0073;

/// A room 80 ft square and 60 high in which people float, its floor at 0, in a hull.
fn floating(more: &[String]) -> State {
    let space = made("box", "Space", [80.0, 80.0, 60.0], &at([0.0; 3])).replace(r#"{"name":"Space"}"#, r#"{"name":"Space","gravity":[{"mode":"none","down":{"kind":"floor"},"middle":"nobody","pieces":null}]}"#);
    ship([-60.0, -60.0, -20.0], [60.0, 60.0, 80.0], &[&[space], more].concat())
}

/// A platform 12 ft wide between two places along y, its top at z.
fn platform(name: &str, y: [f64; 2], z: f64) -> String {
    made("box", name, [12.0, y[1] - y[0], 5.0], &at([0.0, (y[0] + y[1]) / 2.0, z])).replace(&format!(r#"{{"name":"{name}"}}"#), &format!(r#"{{"name":"{name}","platform":{{"in":"$Space"}}}}"#))
}

fn steps(kind: &str, from: Vec3, to: Vec3) -> String {
    format!(r#"{{"op":"addSteps","args":[{{"kind":"{kind}","from":{{"room":"$Low","at":{from:?}}},"to":{{"room":"$High","at":{to:?}}},"width":5}}]}}"#)
}

/// Low with its top at 10 ft and High at 20, with stairs of some degrees from edge to edge, and how long those are.
fn two(deg: f64) -> (State, f64) {
    let run = 10.0 / deg.to_radians().tan();
    let s = floating(&[platform("Low", [-30.0, -10.0], 10.0), platform("High", [-10.0 + run, 10.0 + run], 20.0), steps("stairs", [0.0, -10.0, 10.0], [0.0, -10.0 + run, 20.0])]);
    assert!(links(&s)[0].gap.is_none());
    (s, run)
}

/// Whether what the game takes for the room at a place has gravity.
fn held(d: &Arc<Design>, p: &Vec3) -> bool {
    let id = room_void_containing_loc(d, p, 0.1).unwrap();
    id != PartId(0) && d.parts.held(id).is_some_and(|v| num_setting(v, "gravity") == Some(1.0))
}

/// Goes from place to place: nothing stops one, and gravity never lets go, whatever the order of the parts in the file.
#[track_caller]
fn walks(s: &State, way: &[Vec3]) {
    for (i, d) in orders(s.design()).iter().enumerate() {
        for l in way.windows(2) {
            assert_eq!(stopped(d, &l[0], &l[1], STEP_FT, flight_state()), None, "order {i}, from {:?} to {:?}", l[0], l[1]);
            let n = (distance(&l[0], &l[1]) / STEP_FT).ceil();
            let off = (0..=n as u32).map(|k| lerp(&l[0], &l[1], f64::from(k) / n)).find(|p| !held(d, p));
            assert_eq!(off, None, "order {i}: floats off between {:?} and {:?}", l[0], l[1]);
        }
    }
}

fn keys(s: &State) -> Vec<String> {
    links(s)[0].parts.iter().filter(|p| p.part.is_some()).map(|p| p.key.to_string()).collect()
}

#[test]
fn up_and_down_without_a_break() {
    // The highest a tall body's middle comes over a slope, walked in the game's preview.
    for (deg, tall) in [(25.0, 1.06), (35.0, 1.26), (45.0, 1.58)] {
        let (s, run) = two(deg);
        let tall = tall * FEET_PER_METER;
        for x in [0.0, 2.3] {
            let up = [[x, -20.0, 10.0 + MIDDLE], [x, -10.0, 10.0 + MIDDLE], [x, -10.0 + run, 20.0 + MIDDLE], [x, 0.0 + run, 20.0 + MIDDLE]];
            walks(&s, &up);
            // Down one goes on level over the edge first, follows the slope, and comes off its foot in the air.
            let on = (tall - MIDDLE) * run / 10.0;
            let down = [[x, run, 20.0 + MIDDLE], [x, -10.0 + run - on, 20.0 + MIDDLE], [x, -10.0, 10.0 + tall], [x, -12.9, 10.0 + tall], [x, -12.9, 10.0 + MIDDLE], [x, -20.0, 10.0 + MIDDLE]];
            walks(&s, &down);
        }
        for d in orders(s.design()) {
            for t in [0.1, 0.5, 0.9] {
                let p = [0.4, -10.0 + run * t, 10.0 + 10.0 * t + MIDDLE];
                assert!((height_above_floor(&d, &p, flight_state(), None).unwrap() - MIDDLE).abs() < 0.1, "{deg} degrees, at {p:?}");
            }
        }
        assert!(!keys(&s).iter().any(|k| ["lining", "left", "right"].contains(&k.as_str())), "{:?}", keys(&s));
        assert_eq!(sound(&s).unwrap(), Vec::<String>::new());
    }
}

/// Flat ones and steep ones, with their feet a hair in from the edges: the place each takes in the room is cut out of it, or whoever goes down floats off.
#[test]
fn flat_or_steep_down_as_well_as_up() {
    for (rise, run) in [(3.0, 5.0), (3.0, 9.0), (4.0, 10.0), (5.0, 10.0), (5.0, 12.5), (6.0, 12.0), (6.0, 18.0), (7.0, 17.5), (9.0, 14.0)] {
        for (width, wide) in [(4.0, 8.0), (5.0, 9.3), (8.0, 8.0)] {
            let small = |name: &str, y: f64, z: f64| platform(name, [y, y + 8.0], z).replace("[12.0,", &format!("[{wide:?},"));
            let stairs = steps("stairs", [0.0, -10.1, 10.0], [0.0, -9.9 + run, 10.0 + rise]).replace(r#""width":5"#, &format!(r#""width":{width}"#));
            let s = floating(&[small("Low", -18.0, 10.0), small("High", -10.0 + run, 10.0 + rise), stairs]);
            let what = format!("{rise} ft up in {run}, {width} wide");
            assert_eq!(gaps(&s), [None], "{what}");
            assert!(steps_problems(s.design(), s.companion()).unwrap().is_empty(), "{what}");
            for x in [0.3, 0.4 * width] {
                let way = [[-16.0, 0.0], [-10.1, 0.0], [-9.9 + run, rise], [-4.0 + run, rise]].map(|[y, z]| [x, y + OFF_FT, 10.0 + z + MIDDLE]);
                walks(&s, &way);
                walks(&s, &way.iter().rev().copied().collect::<Vec<_>>());
            }
        }
    }
}

#[test]
fn off_its_side_and_back() {
    let (s, run) = two(35.0);
    let on = [0.0, -10.0 + run / 2.0, 15.0 + MIDDLE];
    for d in orders(s.design()) {
        for x in [-8.0, 8.0] {
            let off = [x + OFF_FT, on[1], on[2]];
            assert_eq!(stopped(&d, &on, &off, STEP_FT, flight_state()), None);
            assert_eq!(stopped(&d, &off, &on, STEP_FT, flight_state()), None);
            assert!(held(&d, &on) && !held(&d, &off));
        }
        // From under it nobody comes up through the steps.
        assert!(stopped(&d, &[0.0, on[1], 8.0], &on, STEP_FT, flight_state()).is_some());
    }
}

#[test]
fn held_edges_hold_there_too() {
    let (s, run) = two(35.0);
    let s = also(&s, r#"{"op":"setRoomEdge","args":["$Low","all",false]}"#);
    let on = [0.0, -10.0 + run / 2.0, 15.0 + MIDDLE];
    assert!(["left", "right"].iter().all(|k| keys(&s).iter().any(|x| x == k)), "{:?}", keys(&s));
    for d in orders(s.design()) {
        for x in [-8.0, 8.0] {
            assert!(stopped(&d, &[OFF_FT, on[1], on[2]], &[x, on[1], on[2]], STEP_FT, flight_state()).is_some());
        }
    }
    // The edge it leaves by lets people onto it all the same. Its barrier has a gap there, but stops whoever begins a way in its very plane.
    walks(&s, &[[0.0, -20.0, 10.0 + MIDDLE], [0.0, -9.993, 10.0 + MIDDLE], [0.0, -10.0 + run, 20.0 + MIDDLE], [0.0, run, 20.0 + MIDDLE]]);
    // It goes by the edge that it leaves, which is the one toward +y, and by no other.
    let s = also(&s, r#"{"op":"setRoomEdge","args":["$Low","all",true]}"#);
    let sides = |s: &State| keys(s).iter().filter(|k| *k == "left" || *k == "right").count();
    let of = |edge: &str| sides(&also(&s, &format!(r#"{{"op":"setRoomEdge","args":["$Low","{edge}",false]}}"#)));
    assert_eq!((sides(&s), of("p1.0"), of("p1.2")), (0, 0, 2));
}

/// One beside the upper platform, and one up through it.
#[test]
fn a_ladder() {
    let beside = floating(&[platform("Low", [-30.0, -10.0], 10.0), platform("High", [-9.0, 10.0], 25.0), steps("ladder", [0.0, -12.0, 10.0], [0.0, -7.5, 25.0])]);
    assert_eq!(links(&beside)[0].kind, RoomLinkKind::Ladder);
    let up = -12.0 + OFF_FT;
    let way = [[0.0, -20.0, 10.0 + MIDDLE], [0.0, up, 10.0 + MIDDLE], [0.0, up, 25.0 + MIDDLE], [0.0, 0.0, 25.0 + MIDDLE]];
    walks(&beside, &way);
    walks(&beside, &way.iter().rev().copied().collect::<Vec<_>>());
    let through = floating(&[platform("Low", [-30.0, -10.0], 10.0), platform("High", [-25.0, 10.0], 25.0), steps("ladder", [0.0, -15.0, 10.0], [0.0, -15.0, 25.0])]);
    let up = -15.0 + OFF_FT;
    let way = [[0.0, -28.0, 10.0 + MIDDLE], [0.0, up, 10.0 + MIDDLE], [0.0, up, 25.0 + MIDDLE], [0.0, 0.0, 25.0 + MIDDLE]];
    walks(&through, &way);
}

/// Taken away again, the room round them is what it was.
#[test]
fn deleted_and_the_room_is_as_it_was() {
    let none = floating(&[platform("Low", [-30.0, -10.0], 10.0), platform("High", [5.0, 25.0], 20.0)]);
    let with = also(&none, &steps("stairs", [0.0, -10.0, 10.0], [0.0, 5.0, 20.0]));
    let without = also(&with, r##"{"op":"removeRoomLink","args":["#0"]}"##);
    let space = |s: &State| {
        let r = room(s, "Space");
        let parts = r.parts.iter().filter_map(|p| s.design().parts.held(p.part?));
        parts.flat_map(|p| p.meshes().flat_map(|m| m.shape.pos.view().iter().copied().collect::<Vec<_>>()).collect::<Vec<Vec3>>()).collect::<Vec<_>>()
    };
    assert!(space(&none) != space(&with) && space(&none) == space(&without));
}

/// A platform that reaches its room's wall has its edge in that wall: a hallway that begins there at its floor opens onto the platform, and one higher up into the room.
#[test]
fn a_hallway_at_a_platforms_edge_joins_the_platform() {
    let low = made("box", "Low", [20.0, 20.0, 5.0], &at([30.0, 0.0, 10.0])).replace(r#"{"name":"Low"}"#, r#"{"name":"Low","platform":{"in":"$Space"}}"#);
    for (z, joins, other) in [(10.0, "Low", "Space"), (14.0, "Space", "Low")] {
        let way = format!(r#"{{"op":"addCorridor","args":[{{"run":{{"start":[40,0,{z}],"legs":[{{"id":"l1","to":[58,0,{z}]}}],"closed":false,"width":7,"height":9.84}},"name":"Way"}}]}}"#);
        let s = floating(&[low.clone(), way]);
        let e = rooms(&s);
        let of: Vec<String> = links(&s)[0].ends.iter().filter_map(|x| if let LinkEnd::Room { room, .. } = x { e.rooms.get(room).map(|r| r.name.to_string()) } else { None }).collect();
        assert!(links(&s).len() == 1 && of.iter().any(|n| n == joins) && !of.iter().any(|n| n == other), "at {z} ft: {of:?}");
    }
}

// ------------------------------------------------------------------ what they open

/// A box room, its floor's middle here.
fn a_room(name: &str, size: Vec3, on: Vec3) -> String {
    made("box", name, size, &at(on))
}

/// A platform 10 ft square in the Hall, the middle of its top here.
fn deck(name: &str, on: Vec3) -> String {
    a_room(name, [10.0, 10.0, 5.0], on).replace(&format!(r#"{{"name":"{name}"}}"#), &format!(r#"{{"name":"{name}","platform":{{"in":"$Hall"}}}}"#))
}

fn climb(kind: &str, [a, b]: [&str; 2], from: Vec3, to: Vec3) -> String {
    format!(r#"{{"op":"addSteps","args":[{{"kind":"{kind}","from":{{"room":"${a}","at":{from:?}}},"to":{{"room":"${b}","at":{to:?}}},"width":4}}]}}"#)
}

fn in_hull(edits: &[String]) -> State {
    ship([-60.0, -60.0, -20.0], [60.0, 60.0, 80.0], edits)
}

/// How many edges at a height are open in what one sees of a room: the rim of a hole in its floor or its ceiling.
fn rim(s: &State, name: &str, z: f64) -> usize {
    let r = room(s, name);
    let seen = r.parts.iter().filter(|p| p.job == OwnedJob::Surfaces).filter_map(|p| s.design().parts.held(p.part?));
    let edges = seen.flat_map(|p| p.meshes()).flat_map(open_edges);
    edges.filter(|e| (e.a[2] - z).abs() < 0.01 && (e.b[2] - z).abs() < 0.01).count()
}

/// Each kind of steps with the way it needs to climb 3 ft.
const KINDS: [(&str, f64); 3] = [("ladder", 0.5), ("stairs", 4.5), ("slope", 9.0)];

#[test]
fn steps_to_a_platform_leave_the_ceiling_whole() {
    for (kind, run) in KINDS {
        for high in [8.0, 14.0] {
            // Drawn, and shaped by its points, whose record says no height of a ceiling.
            for by_points in [false, true] {
                let what = format!("{kind} in a room {high} ft high, by its points: {by_points}");
                let mut s = in_hull(&[a_room("Hall", [40.0, 40.0, high], [0.0; 3])]);
                if by_points {
                    s = also(&s, r#"{"op":"roomToBody","args":["$Hall"]}"#);
                }
                let s = also(&also(&s, &deck("Deck", [0.0, 8.0, 3.0])), &climb(kind, ["Hall", "Deck"], [0.0, 3.0 - run, 0.0], [0.0, 3.0, 3.0]));
                assert_eq!(gaps(&s), [None], "{what}");
                assert_eq!((rim(&s, "Hall", high), rim(&s, "Hall", 0.0)), (0, 0), "{what}");
                assert!(steps_problems(s.design(), s.companion()).unwrap().is_empty(), "{what}");
            }
        }
    }
}

/// A ladder at the edge of the lower one opens neither the room over it nor the floor it stands on.
#[test]
fn steps_between_two_platforms_open_nothing_of_the_lower() {
    for (kind, run) in KINDS {
        let s = in_hull(&[a_room("Hall", [40.0, 40.0, 14.0], [0.0; 3]), deck("Low", [0.0, -12.0, 3.0]), deck("High", [0.0, run - 2.0, 6.0]), climb(kind, ["Low", "High"], [0.0, -7.0, 3.0], [0.0, run - 7.0, 6.0])]);
        assert_eq!((rim(&s, "Hall", 14.0), rim(&s, "Hall", 0.0), rim(&s, "Low", 3.0), rim(&s, "Low", 2.0)), (0, 0, 0, 0), "{kind}");
    }
}

/// The floor of a room inside another one is no way out through the ceiling of that.
#[test]
fn steps_to_a_raised_floor_leave_the_ceiling_whole() {
    for (kind, run) in KINDS {
        let s = in_hull(&[a_room("Hall", [60.0, 60.0, 30.0], [0.0; 3]), a_room("Cabin", [16.0, 16.0, 10.0], [0.0, 12.0, 3.0]), climb(kind, ["Hall", "Cabin"], [0.0, 5.0 - run, 0.0], [0.0, 5.0, 3.0])]);
        assert_eq!(rim(&s, "Hall", 30.0), 0, "{kind}");
    }
}

#[test]
fn steps_up_into_a_room_above_go_through_the_ceiling() {
    for (kind, _) in KINDS {
        let to = |y: f64| if kind == "ladder" { y } else { 10.0 };
        // Over a slab, and where the upper room reaches down into the lower one a little.
        for floor in [16.0, 13.0] {
            let s = in_hull(&[a_room("Hall", [40.0, 40.0, 14.0], [0.0; 3]), a_room("Up", [40.0, 40.0, 10.0], [0.0, 0.0, floor]), climb(kind, ["Hall", "Up"], [0.0, -12.0, 0.0], [0.0, to(-12.0), floor])]);
            assert!(rim(&s, "Hall", 14.0) >= 4 && rim(&s, "Up", floor) >= 4, "{kind} to a floor at {floor} ft");
        }
        // From a platform the ceiling over them is its room's, and whole again without them.
        let bare = in_hull(&[a_room("Hall", [40.0, 40.0, 14.0], [0.0; 3]), a_room("Up", [40.0, 40.0, 10.0], [0.0, 0.0, 16.0]), deck("Low", [0.0, -12.0, 3.0])]);
        let s = also(&bare, &climb(kind, ["Low", "Up"], [0.0, to(-12.0).min(-7.0), 3.0], [0.0, to(-12.0), 16.0]));
        assert!(rim(&s, "Hall", 14.0) >= 4 && rim(&s, "Up", 16.0) >= 4, "{kind} from a platform");
        assert_eq!(rim(&s, "Low", 3.0), 0, "{kind} from a platform");
        let without = also(&s, r##"{"op":"removeRoomLink","args":["#0"]}"##);
        assert_eq!((rim(&without, "Hall", 14.0), rim(&without, "Up", 16.0)), (0, 0), "{kind} taken away");
    }
}
