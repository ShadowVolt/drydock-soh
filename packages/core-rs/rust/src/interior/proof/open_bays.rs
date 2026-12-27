// SPDX-License-Identifier: MIT
//! Openings to space without a door: a floor, a ceiling and a wall, any outline, who is held at the rim, the crew's way round, and ships that come in (interior/rim.rs, bays.rs).

use super::crew::LAY;
use super::joints::{facing, joint, sent, standing};
use super::kit::links;
use super::room_edits::{key, made, then, told};
use super::rooms::{at, hull, rect, room};
use crate::build::hull::kernel::inside2;
use crate::checks::diagnostics_pathing::explain_route;
use crate::companion::room_look::with_key;
use crate::companion::{OwnedJob, RoomLink, Text};
use crate::format::part_types::{HULL, PATH_WALK};
use crate::format::parts::PartId;
use crate::geometry::movement::path_blocked;
use crate::geometry::paths::path_segment_ends;
use crate::geometry::state::flight_state;
use crate::geometry::voids::open_edges;
use crate::interior::bays::{bay_fit, BayFit, BayTry, Craft};
use crate::interior::checks::interior_problems;
use crate::interior::openings::Opening;
use crate::model::edit::State;
use crate::vec3::{distance, lerp, Vec2, Vec3};
use std::sync::Arc;

/// A bay 60 by 100 ft and 30 high in a hull whose skin is 20 ft under it, 30 over it and 13 beyond its bow end.
fn bay() -> Vec<String> {
    vec![hull("[-60,-90,-20]", "[60,63,60]"), room("Bay", &at(0.0, 0.0, 0.0), &[rect("p1", [-30.0, -50.0, 30.0, 50.0], 0.0, 30.0)])]
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum In {
    Floor,
    Ceiling,
    Wall,
}
const ALL: [In; 3] = [In::Floor, In::Ceiling, In::Wall];

/// The opening's place: +z into the bay, on its middle; in the wall on the floor.
fn place(at_: In) -> String {
    match at_ {
        In::Floor => at(0.0, 0.0, 0.0),
        In::Ceiling => "[1,0,0,0,0,-1,0,0,0,0,-1,30,0,0,0,1]".to_owned(),
        In::Wall => facing([0.0, -1.0], [0.0, 50.0, 0.0]),
    }
}

fn about(w: f64, h: f64) -> String {
    let (x, y) = (w / 2.0, h / 2.0);
    format!(r#"[{{"at":[-{x},-{y}]}},{{"at":[{x},-{y}]}},{{"at":[{x},{y}]}},{{"at":[-{x},{y}]}}]"#)
}

/// `more`: further fields, as `,"hold":false`.
fn opening(at_: In, outline: &str, more: &str) -> String {
    format!(r#"{{"op":"addRoomLink","args":[{{"kind":"opening","from":"@Bay","to":"outside","at":{},"outline":{outline}{more}}}]}}"#, place(at_))
}

fn with(at_: In, outline: &str, more: &str) -> State {
    made(&[bay(), vec![opening(at_, outline, more)]].concat())
}

fn the_link(s: &State) -> Arc<RoomLink> {
    links(s).into_iter().find(|l| l.ends.len() == 2 && l.kind == crate::companion::RoomLinkKind::Opening).expect("an opening")
}

fn rim(s: &State) -> Option<PartId> {
    the_link(s).parts.iter().find(|p| p.job == OwnedJob::Edge && p.key == *"rim").and_then(|p| p.part)
}

fn blocked(s: &State, a: Vec3, b: Vec3) -> bool {
    path_blocked(s.design(), &a, &b, flight_state()).unwrap()
}

fn free_both_ways(s: &State, a: Vec3, b: Vec3) -> bool {
    !blocked(s, a, b) && !blocked(s, b, a)
}

/// A line through the opening, from inside the bay to outside the hull. `off`: beside its middle. The game stops a single move that passes a hull's middle, here z 20, and
/// ends outside it, open or not, so the one through the ceiling begins past it.
fn through(at_: In, off: Vec2) -> [Vec3; 2] {
    match at_ {
        In::Floor => [[off[0], off[1], 15.0], [off[0], off[1], -40.0]],
        In::Ceiling => [[off[0], off[1], 25.0], [off[0], off[1], 80.0]],
        In::Wall => [[off[0], 30.0, 8.0], [off[0], 80.0, 8.0]],
    }
}

/// How many steps over the sides of an outline in the floor nothing stops, and how many were tried: from outside it to inside, at three heights of a body's middle.
fn steps_off(s: &State, line: &[Vec2]) -> [usize; 2] {
    let mut out = [0, 0];
    for (i, a) in line.iter().enumerate() {
        let b = line[(i + 1) % line.len()];
        let long = (b[0] - a[0]).hypot(b[1] - a[1]);
        let d = [(b[0] - a[0]) / long, (b[1] - a[1]) / long];
        for t in [0.3, 0.5, 0.7] {
            for z in [1.65, 3.2, 4.5] {
                for by in [0.1, 0.45] {
                    // The outline is counterclockwise, so its inside is to the left.
                    let q = |k: f64| [a[0] + d[0] * long * t - d[1] * k, a[1] + d[1] * long * t + d[0] * k, z];
                    out[0] += usize::from(!blocked(s, q(-by), q(by)));
                    out[1] += 1;
                }
            }
        }
    }
    out
}

fn straight(s: &State) -> Vec<Vec2> {
    Opening { at: crate::model::mat4::identity(), outline: the_link(s).outline.clone() }.straight()
}

#[test]
fn an_open_bay_in_a_floor_a_ceiling_and_a_wall() {
    let before = made(&bay());
    for at_ in ALL {
        let outline = if at_ == In::Wall { standing(20.0, 16.0) } else { about(20.0, 40.0) };
        let notes = told(&before, &opening(at_, &outline, ""));
        assert!(!notes.iter().any(|n| n.contains("ladder") || n.contains("hatch")), "{at_:?}: {notes:?}");
        assert_eq!(notes.iter().any(|n| n.contains("can't step off its rim")), at_ == In::Floor, "{at_:?}: {notes:?}");
        let s = with(at_, &outline, "");
        assert!(the_link(&s).gap.is_none(), "{at_:?}");
        let skin = s.design().parts.iter().find(|p| p.ty == HULL).unwrap().meshes().next().unwrap().clone();
        assert!(!open_edges(&skin).is_empty(), "{at_:?}: the hull is not cut");
        let [a, b] = through(at_, [0.0, 0.0]);
        assert!(free_both_ways(&s, a, b), "{at_:?}: the way through is shut");
        assert_eq!(rim(&s).is_some(), at_ == In::Floor, "{at_:?}");
        assert_eq!(interior_problems(s.design(), s.companion()).unwrap().iter().map(|p| p.id.to_string()).collect::<Vec<_>>(), Vec::<String>::new(), "{at_:?}");
    }
}

/// The middle of the box round it is its inner corner.
const AN_L: &str = r#"[{"at":[-10,-15]},{"at":[10,-15]},{"at":[10,0]},{"at":[0,0]},{"at":[0,15]},{"at":[-10,15]}]"#;
const A_WEDGE: &str = r#"[{"at":[-10,-15]},{"at":[10,-15]},{"at":[0,15]}]"#;

#[test]
fn any_outline() {
    let round = r#"[{"at":[10,0],"bulge":0.41421356237},{"at":[0,10],"bulge":0.41421356237},{"at":[-10,0],"bulge":0.41421356237},{"at":[0,-10],"bulge":0.41421356237}]"#;
    // Each with a place in it, and one in the box round it that isn't.
    for (name, outline, inside, beside) in [("an L", AN_L, [-5.0, -5.0], [5.0, 8.0]), ("a circle", round, [3.0, -3.0], [8.5, 8.5]), ("a wedge", A_WEDGE, [0.0, 0.0], [8.0, 10.0])] {
        for at_ in [In::Floor, In::Ceiling] {
            let s = with(at_, outline, "");
            assert!(the_link(&s).gap.is_none(), "{name}, {at_:?}");
            // The ceiling's place is seen from below, its y the other way.
            let k = if at_ == In::Ceiling { -1.0 } else { 1.0 };
            let [a, b] = through(at_, [inside[0], k * inside[1]]);
            assert!(free_both_ways(&s, a, b), "{name}, {at_:?}: shut");
            let [a, b] = through(at_, [beside[0], k * beside[1]]);
            assert!(blocked(&s, a, b), "{name}, {at_:?}: open beside its outline");
        }
        let s = with(In::Floor, outline, "");
        let [loose, tried] = steps_off(&s, &straight(&s));
        assert!(tried > 50 && loose * 50 <= tried, "{name}: {loose} of {tried} steps go off its rim");
    }
    let arch = r#"[{"at":[-8,0]},{"at":[8,0]},{"at":[8,10],"bulge":0.41421356237},{"at":[0,18],"bulge":0.41421356237},{"at":[-8,10]}]"#;
    let s = with(In::Wall, arch, "");
    let [a, b] = through(In::Wall, [0.0, 0.0]);
    assert!(the_link(&s).gap.is_none() && free_both_ways(&s, a, b));
}

/// The ship as one from before there were rims: its opening says nothing of who is held.
fn from_before(s: &State) -> State {
    let mut c = (**s.companion()).clone();
    let mut e = (**c.rooms.as_ref().unwrap()).clone();
    for (k, l) in e.links.clone().iter() {
        e.links.insert(k.clone(), Arc::new(RoomLink { extra: with_key(l.extra.clone(), "hold", None), ..(**l).clone() }));
    }
    c.rooms = Some(Arc::new(e));
    State::new(s.design().clone(), Arc::new(c))
}

#[test]
fn held_at_its_rim_and_open_when_asked() {
    let set = |s: &State, patch: &str| format!(r#"{{"op":"setRoomLink","args":["{}",{patch}]}}"#, links_key(s));
    let held = with(In::Floor, &about(20.0, 40.0), "");
    let line = straight(&held);
    assert_eq!(steps_off(&held, &line)[0], 0, "people step off the rim");
    // Over the barrier a pivot goes to any side.
    assert!(free_both_ways(&held, [0.0, 0.0, 7.0], [18.0, 0.0, 7.0]));
    let open = then(&held, &set(&held, r#"{"hold":false}"#));
    let [loose, tried] = steps_off(&open, &line);
    assert_eq!((rim(&open), loose), (None, tried));
    assert!(told(&held, &set(&held, r#"{"hold":false}"#)).iter().any(|n| n.contains("fall out here, into space")));
    let again = then(&open, &set(&open, r#"{"hold":true}"#));
    assert_eq!(steps_off(&again, &line)[0], 0);
    assert_eq!(rim(&with(In::Floor, &about(20.0, 40.0), r#","hold":false"#)), None);
    // What was said stays when it is moved.
    let moved = then(&open, &set(&open, &format!(r#"{{"at":{}}}"#, at(5.0, 0.0, 0.0))));
    assert_eq!(rim(&moved), None);

    // One from before stays open when its room is made again, and is held once it is moved itself.
    let old = from_before(&open);
    let old = then(&old, r#"{"op":"setRoom","args":["@Bay",{"access":1}]}"#);
    assert_eq!(rim(&old), None);
    assert!(rim(&then(&old, &set(&old, &format!(r#"{{"at":{}}}"#, at(5.0, 0.0, 0.0))))).is_some());

    // In a wall it is open, with the crew's path; held, people stop at its foot, no path leads out, and over the barrier it is free.
    let wall = with(In::Wall, &standing(20.0, 16.0), "");
    let shut = with(In::Wall, &standing(20.0, 16.0), r#","hold":true"#);
    let path = |s: &State| the_link(s).parts.iter().any(|p| p.job == OwnedJob::Path && p.part.is_some());
    assert_eq!((rim(&wall), path(&wall), path(&shut)), (None, true, false));
    for x in [-6.0, 0.0, 5.0] {
        for z in [1.65, 3.2, 4.5] {
            for by in [0.1, 0.45, 1.0] {
                assert!(!blocked(&wall, [x, 50.0 - by, z], [x, 50.0 + by, z]));
                assert!(blocked(&shut, [x, 50.0 - by, z], [x, 50.0 + by, z]), "one step of {by} ft at ({x}, {z}) goes out");
            }
        }
        assert!(free_both_ways(&shut, [x, 40.0, 7.0], [x, 80.0, 7.0]));
    }
    // Nothing else has a rim.
    let start = made(&bay());
    let window = opening(In::Floor, &about(4.0, 4.0), r#","hold":true"#).replace("\"opening\"", "\"window\"");
    let why = sent(&start, &[window]).err().expect("a window has no rim").message;
    assert!(why.contains("rim") && why.ends_with("Nothing was changed."), "{why}");
}

fn links_key(s: &State) -> String {
    let e = s.companion().rooms.clone().unwrap();
    let k = e.links.iter().next().unwrap().0.to_string();
    k
}

fn tried(s: &State, size: Vec3) -> BayFit {
    bay_fit(s.design(), s.companion(), &Text::from(key(s, "Bay").as_str()), &Craft::Box(size), &BayTry::default()).unwrap_or_else(|e| panic!("{}", e.message))
}

fn why(f: &BayFit) -> String {
    let names: Vec<_> = f.game.why.iter().map(|w| w.name()).collect();
    format!("joins {}, rests {}, {names:?}; clear {}, {} ft at {:?}, along {:?}, by {:?}; of {} places; way {:?}", f.game.joins, f.game.rests, f.hull.clear, f.hull.tightest_ft, f.hull.at, f.hull.along_ft, f.hull.hits, f.tried, f.way)
}

/// Its pivot rests 3 ft over the floor, lower than the barrier is high.
#[test]
fn a_ship_comes_in_past_the_rim() {
    let s = with(In::Floor, &about(20.0, 40.0), "");
    let f = tried(&s, [8.0, 14.0, 6.0]);
    assert!(f.game.joins && f.game.rests && f.hull.clear, "{}", why(&f));
    let way = f.way.clone().unwrap();
    assert!(way[0][2] < -20.0 && way.last().unwrap()[2] < 3.5 && way.iter().any(|p| p[2] > 6.0), "from under the hull, over the barrier and down: {way:?}");
    // As the game moves it, a little at a time.
    for l in way.windows(2) {
        let n = (distance(&l[0], &l[1]) / 0.7).ceil();
        for i in 0..n as usize {
            let [a, b] = [i as f64 / n, (i + 1) as f64 / n].map(|t| lerp(&l[0], &l[1], t));
            assert!(!blocked(&s, a, b), "stopped from {a:?} to {b:?}");
        }
    }
    // Through a ceiling, and through a wall with a barrier at its foot, 13 ft behind the skin.
    for s in [with(In::Ceiling, &about(20.0, 40.0), ""), with(In::Wall, &standing(20.0, 16.0), r#","hold":true"#)] {
        let f = tried(&s, [8.0, 10.0, 6.0]);
        assert!(f.game.joins && f.game.rests && f.hull.clear, "{}", why(&f));
    }
}

#[test]
fn a_ship_comes_through_where_the_outline_has_room_for_it() {
    for (name, outline) in [("an L", AN_L), ("a wedge", A_WEDGE)] {
        for at_ in [In::Floor, In::Ceiling] {
            let s = with(at_, outline, "");
            let f = tried(&s, [6.0, 10.0, 5.0]);
            assert!(f.game.joins && f.game.rests && f.hull.clear, "{name}, {at_:?}: {}", why(&f));
            // All of it, a foot off the edge.
            let by = f.way.unwrap()[0];
            let k = if at_ == In::Ceiling { -1.0 } else { 1.0 };
            let line = straight(&s);
            for [x, y] in [[-4.0, -6.0], [4.0, -6.0], [4.0, 6.0], [-4.0, 6.0]].map(|c| [by[0] + c[0] * 0.99, by[1] + c[1] * 0.99]) {
                assert!(inside2(&[x, k * y], &line), "{name}, {at_:?}: it comes in by {by:?}");
            }
            // It fits the box round the outline and not the outline.
            assert!(!tried(&s, [16.0, 26.0, 5.0]).hull.clear, "{name}, {at_:?}");
        }
    }
}

/// Another hull hangs under the middle of the opening.
#[test]
fn a_ship_comes_through_beside_what_is_in_the_way() {
    let s = then(&with(In::Floor, &about(20.0, 40.0), ""), &hull("[-2,-3,-26]", "[2,3,-22]"));
    let f = tried(&s, [6.0, 8.0, 5.0]);
    assert!(f.game.joins && f.game.rests && f.hull.clear, "{}", why(&f));
}

#[test]
fn a_ship_beside_a_belly_opening_fits() {
    let s = with(In::Floor, &about(20.0, 40.0), "");
    let f = tried(&s, [14.0, 30.0, 8.0]);
    assert!(f.game.joins && f.game.rests && f.hull.clear, "{}", why(&f));
    let p = f.way.unwrap().pop().unwrap();
    assert!(p[0].abs() - 7.0 >= 10.0 || p[1].abs() - 15.0 >= 20.0, "it stands over the opening: {p:?}");
    assert!((p[2] - 4.0).abs() < 0.01 && p[0].abs() + 7.0 < 30.0 && p[1].abs() + 15.0 < 50.0, "it stands on the floor, in the bay: {p:?}");
    // The nearest that does: hard by the opening.
    assert!(p[0].abs() < 19.0 && p[1].abs() < 1.0, "{p:?}");
}

#[test]
fn one_too_long_does_not_and_says_why() {
    let s = with(In::Floor, &about(20.0, 40.0), "");
    let skin = s.design().parts.iter().find(|p| p.ty == HULL).unwrap().id;
    // There is room for it on the floor, but the opening is 40 ft long.
    let f = tried(&s, [12.0, 60.0, 8.0]);
    assert!(!f.hull.clear && f.hull.hits.contains(&skin) && f.hull.along_ft.is_some() && f.tried > 1, "{}", why(&f));
    // One that comes through and has no room beside the opening or anywhere: higher than the bay.
    let f = tried(&s, [8.0, 14.0, 34.0]);
    assert!(!f.hull.clear && f.hull.at.is_some() && f.tried > 1, "{}", why(&f));
}

/// The bay between two cabins, its opening on the straight way from one to the other.
#[test]
fn a_path_goes_round_it() {
    let cabin = |name: &str, y: f64| room(name, &at(0.0, 0.0, 0.0), &[rect("p1", [-10.0, y, 10.0, y + 11.0], 0.0, 10.0)]);
    let doors = [
        joint("opening", "Bay", "Fore", &facing([0.0, -1.0], [0.0, 50.2, 0.0]), &standing(5.0, 8.0)),
        joint("opening", "Bay", "Aft", &facing([0.0, 1.0], [0.0, -50.2, 0.0]), &standing(5.0, 8.0)),
    ];
    for hold in ["true", "false"] {
        let s = made(&[bay(), vec![cabin("Fore", 50.4), cabin("Aft", -61.4)], doors.to_vec(), vec![opening(In::Floor, &about(20.0, 40.0), &format!(r#","hold":{hold}"#))]].concat());
        let hole = [[-10.0, -20.0], [10.0, -20.0], [10.0, 20.0], [-10.0, 20.0]];
        let s = then(&s, LAY);
        let mut legs = 0;
        for p in s.design().parts.iter().filter(|p| p.ty == PATH_WALK) {
            let [a, b] = path_segment_ends(p).unwrap().unwrap();
            legs += 1;
            for i in 0..=100 {
                let q = lerp(&a, &b, f64::from(i) / 100.0);
                assert!(!inside2(&[q[0], q[1]], &hole), "hold {hold}: a path from {a:?} to {b:?} goes over the opening");
            }
        }
        assert!(legs > 3, "{legs} legs");
        let r = explain_route(s.design(), &[0.0, 56.0, 3.0], &[0.0, -56.0, 3.0], None).unwrap();
        assert!(r.ok, "hold {hold}: no way from one cabin to the other");
    }
}
