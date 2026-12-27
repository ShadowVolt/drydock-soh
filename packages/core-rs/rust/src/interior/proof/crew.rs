// SPDX-License-Identifier: MIT
//! Lane 5's proof rooms, its two layouts laid by hand, the skiff too wide for its bay, and one ship for each check about people and what
//! they ride in. All invented.

use super::people::laid_again;
use super::rooms::{at, hull, rect, room};
use super::{after, edits_of, empty_ship, sound};
use crate::build::room_owned::{owned_states, OwnedState};
use crate::checks::diagnostics_pathing::{explain_route, path_network};
use crate::companion::{Companion, OwnedJob, RoomRecord, Text};
use crate::format::errors::SohError;
use crate::format::part_types::{BERTH_CREW, PATH_WALK};
use crate::format::parts::PartId;
use crate::geometry::paths::{closest_path_node, path_segment_ends};
use crate::geometry::state::{flight_state, landed_state};
use crate::geometry::voids::is_inside_void;
use crate::interior::aboard::overboard;
use crate::interior::bays::{bay_fit, BayTry, Craft};
use crate::interior::checks_people::people_problems;
use crate::interior::paths::{keeps_paths, needed_spots, walked_ids};
use crate::interior::uses::{room_uses, UseKind};
use crate::model::commands::{replace_geometry, ReplaceGeometryOpts};
use crate::model::edit::State;
use crate::vec3::Vec3;
use std::sync::Arc;

/// Edits one after another, a room named by "@" and its name, since keys are given out as they come.
pub(super) fn sent(s: &State, edits: &[String]) -> Result<State, SohError> {
    let mut s = s.clone();
    for e in edits {
        let mut e = e.clone();
        for (k, r) in s.companion().rooms.iter().flat_map(|e| e.rooms.iter()) {
            e = e.replace(&format!("\"@{}\"", r.name), &format!("\"{k}\""));
        }
        s = after(&s, edits_of(&format!("[{e}]"))).map_err(|x| SohError::new(format!("{e}\n{}", x.message)))?;
    }
    Ok(s)
}

pub(super) fn ship(edits: &[String]) -> State {
    sent(&empty_ship().unwrap(), edits).unwrap_or_else(|e| panic!("{}", e.message))
}

pub(super) fn named<'c>(c: &'c Companion, name: &str) -> (&'c Text, &'c Arc<RoomRecord>) {
    c.rooms.as_ref().unwrap().rooms.iter().find(|(_, r)| r.name == *name).unwrap()
}

/// A crew member's berth, a foot over the floor.
pub(super) fn berth(of: &str, [x, y, z]: Vec3) -> String {
    format!(r#"{{"op":"addUse","args":["@{of}",{{"kind":"berth","type":"BerthCrew","place":{{"at":[{x},{y},{}],"facing":[0,1,0],"posture":"Sit"}}}}]}}"#, z + 1.0)
}

pub(super) fn station(of: &str, at: Vec3) -> String {
    format!(r#"{{"op":"addUse","args":["@{of}",{{"kind":"seat","type":"StationNavigator","place":{{"at":{at:?},"facing":[0,1,0],"posture":"Stand"}}}}]}}"#)
}

pub(super) fn steps(kind: &str, from: (&str, Vec3), to: (&str, Vec3)) -> String {
    format!(r#"{{"op":"addSteps","args":[{{"kind":"{kind}","from":{{"room":"@{}","at":{:?}}},"to":{{"room":"@{}","at":{:?}}}}}]}}"#, from.0, from.1, to.0, to.1)
}

/// An opening in an upright wall, its +z level along (x, y) toward the first room.
pub(super) fn joint(kind: &str, from: &str, to: &str, [x, y]: [f64; 2], [a, b, c]: Vec3, w: f64, h: f64) -> String {
    let half = w / 2.0;
    format!(
        r#"{{"op":"addRoomLink","args":[{{"kind":"{kind}","from":"@{from}","to":"@{to}","at":[{},0,{x},{a},{x},0,{y},{b},0,1,0,{c},0,0,0,1],"outline":[{{"at":[-{half},0]}},{{"at":[{half},0]}},{{"at":[{half},{h}]}},{{"at":[-{half},{h}]}}]}}]}}"#,
        -y
    )
}

pub(super) fn path(from: Vec3, to: Vec3) -> String {
    format!(r#"{{"op":"addPartOfType","args":["PathWalk",{{"from":{from:?},"to":{to:?}}}]}}"#)
}

/// A room's opts beside its name.
pub(super) fn with(room: String, more: &str) -> String {
    room.replace(r#""}]}"#, &format!(r#"",{more}}}]}}"#))
}

const BARE: &str = r#""surfaces":{"floor":"none","walls":"none","ceiling":"none"}"#;
pub(super) const LAY: &str = r#"{"op":"layCrewPaths","args":[]}"#;

fn has_no_faults(s: &State) {
    let faults = sound(s).unwrap_or_else(|e| panic!("{}", e.message));
    assert!(faults.is_empty(), "\n{}", faults.join("\n"));
}

/// Paths with an end in a room.
pub(super) fn paths_in(s: &State, name: &str) -> usize {
    let voids: Vec<_> = walked_ids(named(s.companion(), name).1).into_iter().map(|id| s.design().parts.held(id).unwrap().clone()).collect();
    let held = |p: &Vec3| voids.iter().any(|v| is_inside_void(s.design(), v, p, flight_state()).unwrap());
    s.design().parts.iter().filter(|p| p.ty == PATH_WALK).filter(|p| path_segment_ends(p).unwrap().is_some_and(|e| e.iter().any(held))).count()
}

// ------------------------------------------------------------------ the proof rooms

/// One room of four floors: a gallery on each round one open space, stairs across it from the first to the third, ladders to the others.
fn atrium() -> Vec<String> {
    let mut pieces = vec![];
    let mut put = |r: [f64; 4], z: f64, top: f64| pieces.push(rect(&format!("p{}", pieces.len() + 1), r, z, top));
    for k in 0..4 {
        let z = 11.0 * f64::from(k);
        for r in [[0.0, -20.0, 8.0, 20.0], [48.0, -20.0, 56.0, 20.0], [8.0, -20.0, 48.0, -12.0], [8.0, 12.0, 48.0, 20.0]] {
            put(r, z, z + 10.0);
        }
    }
    put([8.0, -12.0, 48.0, -1.64], 0.0, 43.0);
    put([8.0, 1.64, 48.0, 12.0], 0.0, 43.0);
    // What is open over the stairs begins inside the headroom they bring.
    pieces.push(rect("p19", [8.0, -1.64, 48.0, 1.64], 0.0, 43.0).replace(r#""floor":{"z":0,"x":0"#, r#""floor":{"z":-0.4,"x":0.55"#));
    let mut all = vec![
        hull("[-10,-30,-10]", "[66,30,53]"),
        room("Atrium", &at(0.0, 0.0, 0.0), &pieces),
        steps("stairs", ("Atrium", [8.0, 0.0, 0.0]), ("Atrium", [48.0, 0.0, 22.0])),
        steps("ladder", ("Atrium", [30.0, 11.0, 0.0]), ("Atrium", [30.0, 14.0, 11.0])),
        steps("ladder", ("Atrium", [20.0, -11.0, 0.0]), ("Atrium", [20.0, -14.0, 33.0])),
    ];
    for k in 0..4 {
        let z = 11.0 * f64::from(k);
        all.extend([[4.0, -16.0], [4.0, 16.0], [52.0, -16.0], [52.0, 16.0]].map(|[x, y]| berth("Atrium", [x, y, z])));
    }
    all.push(LAY.to_owned());
    all
}

#[test]
fn from_every_gallery_of_an_atrium_the_nearest_joint_is_on_it() {
    let s = ship(&atrium());
    has_no_faults(&s);
    let d = s.design();
    let net = path_network(d, flight_state()).unwrap();
    for spot in needed_spots(d, s.companion(), named(s.companion(), "Atrium").0).unwrap() {
        let n = closest_path_node(d, &spot, None).unwrap().unwrap() as usize;
        let joint = net.g.nodes[n].at;
        assert!((joint[2] - spot[2]).abs() < 3.0, "from {spot:.1?} the nearest joint in sight is {joint:.1?}, on another gallery");
        assert_eq!(f64::from(net.piece_of[n]), net.main, "the joint at {joint:.1?} leads nowhere");
    }
}

/// Two rooms with a tube of 1.1 m between them for crew, and a duct of 0.7 m under the first for players.
fn crawl() -> Vec<String> {
    let o = at(0.0, 0.0, 0.0);
    vec![
        hull("[-10,-20,-10]", "[62,20,20]"),
        room("Pumps", &o, &[rect("p1", [0.0, -8.0, 16.0, 8.0], 0.0, 10.0)]),
        room("Valves", &o, &[rect("p1", [36.0, -8.0, 52.0, 8.0], 0.0, 10.0)]),
        with(room("Tube", &o, &[rect("p1", [16.5, -1.8, 35.5, 1.8], 0.0, 3.6)]), r#""crawl":true"#),
        with(room("Duct", &o, &[rect("p1", [2.0, -1.15, 14.0, 1.15], -4.0, -1.7)]), r#""crawl":true,"crew":false"#),
        joint("opening", "Pumps", "Tube", [-1.0, 0.0], [16.0, 0.0, 0.0], 3.0, 3.5),
        joint("opening", "Valves", "Tube", [1.0, 0.0], [36.0, 0.0, 0.0], 3.0, 3.5),
        berth("Pumps", [3.0, 5.0, 0.0]),
        berth("Valves", [48.0, -5.0, 0.0]),
        LAY.to_owned(),
    ]
}

#[test]
fn crew_go_through_a_tube_and_not_into_a_duct() {
    let s = ship(&crawl());
    // `sound` keeps off the walls by more than a tube is wide: it has no place there to ask about.
    let faults: Vec<String> = sound(&s).unwrap().into_iter().filter(|f| !f.contains("no place in it was far enough")).collect();
    assert!(faults.is_empty(), "\n{}", faults.join("\n"));
    let r = explain_route(s.design(), &[3.0, 5.0, 1.0], &[48.0, -5.0, 1.0], None).unwrap();
    assert!(r.ok && r.legs.iter().any(|l| l.from[0] < 17.0 && l.to[0] > 35.0 || l.from[0] > 16.0 && l.from[0] < 36.0), "not through the tube");
    assert_eq!(paths_in(&s, "Duct"), 0);
}

/// A walkway on a hull's top, up through a hatch or by a ladder outside: crew's half in an aboard zone, the other for players, its end out
/// past the hull.
fn topside() -> Vec<String> {
    let o = at(0.0, 0.0, 0.0);
    vec![
        hull("[-30,-14,-2]", "[30,14,12]"),
        // A mast: the game tests no step outside the box round the hull and 2 ft (AuScParts::IsPathBlocked), so without one no barrier over
        // the hull's top would stop anybody.
        hull("[-30,10,12]", "[-28,12,26]"),
        room("Lock", &o, &[rect("p1", [-10.0, -8.0, 10.0, 8.0], 0.0, 9.5)]),
        with(room("Walk", &o, &[rect("p1", [-29.0, -4.0, 5.0, 4.0], 12.0, 21.0)]), BARE),
        with(room("Far walk", &o, &[rect("p1", [36.0, -4.0, 60.0, 4.0], 12.0, 21.0)]), &format!(r#"{BARE},"crew":false"#)),
        steps("ladder", ("Lock", [0.0, -2.0, 0.0]), ("Walk", [0.0, 1.0, 12.0])),
        r#"{"op":"addPartOfType","args":["PathLadder",{"from":[-31,0,0],"to":[-31,0,13.64],"facing":[1,0,0]}]}"#.to_owned(),
        path([-31.0, 0.0, 13.64], [-28.0, 0.0, 13.64]),
        berth("Lock", [6.0, 6.0, 0.0]),
        berth("Walk", [-26.0, 2.0, 12.0]),
        LAY.to_owned(),
        r#"{"op":"keepAboard","args":["@Walk"]}"#.to_owned(),
    ]
}

#[test]
fn crew_climb_out_onto_a_walkway_and_stay_aboard() {
    let s = ship(&topside());
    // Out past the hull the game tries no step against anything, so nothing can hold people at the far walk's edges.
    let faults: Vec<String> = sound(&s).unwrap().into_iter().filter(|f| !(f.starts_with("nothing holds people at") && f.ends_with("of Far walk"))).collect();
    // Over the ladder's open shaft, a meter each way, the game's floor is the Lock's: only being in reach of the ladder holds anyone there.
    let walk = named(s.companion(), "Walk").0;
    let faults: Vec<String> = faults.into_iter().filter(|f| !(f.starts_with(&format!("{walk}: 12 places are over a floor at another height")) || f.starts_with(&format!("{walk}: a middle 3.000 ft over the record's floor is 15.000 ft")))).collect();
    assert!(faults.is_empty(), "\n{}", faults.join("\n"));
    let (d, c) = (s.design(), s.companion());
    for state in [flight_state(), landed_state()] {
        assert!(explain_route(d, &[6.0, 6.0, 1.0], &[-26.0, 2.0, 13.0], Some(state)).unwrap().ok, "no way up the hatch");
    }
    assert_eq!(paths_in(&s, "Far walk"), 0);
    let off = |name: &str| overboard(d, c, named(c, name).0).unwrap().len();
    assert_eq!(off("Walk"), 0, "people leave the ship inside the shell");
    assert!(off("Far walk") > 0);
    let found: Vec<String> = people_problems(d, c).unwrap().iter().map(|p| format!("{}: {}", p.id, p.detail)).collect();
    assert!(found.len() == 1 && found[0].starts_with("walked-off-ship") && found[0].contains("Far walk"), "{found:?}");
}

// ------------------------------------------------------------------ paths against ones laid by hand

/// The bar: no worse than by hand, compared in PathScore's order. Crew pause at every joint, so fewer joints are better whatever the short
/// legs, which count only between equals.
fn no_worse(s: &State) {
    let (hand, laid) = laid_again(s.design());
    let fewer = laid.mean_joints < hand.mean_joints - 1e-9;
    let equal = (laid.mean_joints - hand.mean_joints).abs() <= 1e-9 && laid.short_legs <= hand.short_legs;
    assert!(hand.unreached == 0.0 && laid.unreached == 0.0 && (fewer || equal), "{laid:?} against {hand:?}");
}

/// A hall with four cabins off it, two a side, each with a berth, and two stations at its far end.
#[test]
fn a_hall_with_four_cabins_is_no_worse_than_by_hand() {
    let o = at(0.0, 0.0, 0.0);
    let mut all = vec![hull("[-10,-40,-10]", "[70,40,20]"), room("Hall", &o, &[rect("p1", [0.0, -5.0, 60.0, 5.0], 0.0, 10.0)])];
    for (i, (x, side)) in [(10.0, 1.0), (34.0, 1.0), (10.0, -1.0), (34.0, -1.0)].into_iter().enumerate() {
        let name = format!("Cabin {}", i + 1);
        let y: f64 = 5.5 * side;
        all.push(room(&name, &o, &[rect("p1", [x - 8.0, y.min(22.0 * side), x + 8.0, y.max(22.0 * side)], 0.0, 9.0)]));
        all.push(joint("door", &name, "Hall", [0.0, side], [x, y, 0.0], 4.0, 7.5));
        all.push(berth(&name, [x + 4.0, 17.0 * side, 0.0]));
    }
    all.extend([station("Hall", [54.0, 2.5, 0.0]), station("Hall", [54.0, -2.5, 0.0])]);
    // By hand: a line down the hall with a joint before each pair of doors.
    all.extend([path([10.0, 0.0, 1.64], [34.0, 0.0, 1.64]), path([34.0, 0.0, 1.64], [52.0, 0.0, 1.64])]);
    let s = joined_by_hand(&all, &[[10.0, 0.0, 1.64], [34.0, 0.0, 1.64]]);
    no_worse(&s);
}

/// An L-shaped mess with a door at each end of it, a berth behind each, and a station in the corner.
#[test]
fn an_l_shaped_mess_between_two_cabins_is_no_worse_than_by_hand() {
    let o = at(0.0, 0.0, 0.0);
    let all = vec![
        hull("[-10,-30,-10]", "[70,60,20]"),
        room("Mess", &o, &[rect("p1", [0.0, 0.0, 36.0, 12.0], 0.0, 10.0), rect("p2", [0.0, 12.0, 12.0, 36.0], 0.0, 10.0)]),
        room("East", &o, &[rect("p1", [36.5, 0.0, 52.0, 12.0], 0.0, 9.0)]),
        room("North", &o, &[rect("p1", [0.0, 36.5, 12.0, 52.0], 0.0, 9.0)]),
        joint("door", "East", "Mess", [1.0, 0.0], [36.5, 6.0, 0.0], 4.0, 7.5),
        joint("door", "North", "Mess", [0.0, 1.0], [6.0, 36.5, 0.0], 4.0, 7.5),
        berth("East", [48.0, 3.0, 0.0]),
        berth("North", [9.0, 48.0, 0.0]),
        station("Mess", [4.0, 3.0, 0.0]),
        station("Mess", [24.0, 9.0, 0.0]),
    ];
    no_worse(&joined_by_hand(&all, &[[6.0, 6.0, 1.64]]));
}

/// The ship with a path from every end of a door's own to the nearest of some joints.
fn joined_by_hand(edits: &[String], joints: &[Vec3]) -> State {
    let s = ship(edits);
    let mut more = vec![];
    let berths: Vec<Vec3> = s.design().parts.iter().filter(|p| p.ty == BERTH_CREW).filter_map(crate::checks::geometry_checks::screen_center).collect();
    let owned = s.companion().rooms.clone().unwrap();
    for p in owned.links.values().flat_map(|l| l.parts.iter()).filter(|p| p.job == OwnedJob::Path) {
        for e in path_segment_ends(s.design().parts.held(p.part.unwrap()).unwrap()).unwrap().unwrap() {
            let mut all: Vec<Vec3> = joints.to_vec();
            all.extend(&berths);
            all.sort_by(|a, b| crate::vec3::distance(a, &e).total_cmp(&crate::vec3::distance(b, &e)));
            // Into a cabin a stub toward its berth, else to the joint.
            let near = berths.iter().filter(|b| !crate::geometry::movement::path_blocked(s.design(), &e, b, flight_state()).unwrap()).min_by(|a, b| crate::vec3::distance(a, &e).total_cmp(&crate::vec3::distance(b, &e)));
            let joint = joints.iter().filter(|j| !crate::geometry::movement::path_blocked(s.design(), &e, j, flight_state()).unwrap()).min_by(|a, b| crate::vec3::distance(a, &e).total_cmp(&crate::vec3::distance(b, &e)));
            let to = joint.copied().or(near.map(|b| [b[0], b[1], e[2]]));
            more.extend(to.map(|to| path(e, to)));
        }
    }
    sent(&s, &more).unwrap()
}

// ------------------------------------------------------------------ a skiff

/// A bay behind a door 16 ft wide. A skiff 24 ft wide and 20 long comes in by its middle alone, so the game lets it, and its wings go through
/// the wall beside the door; one 10 ft wide is clear all the way.
#[test]
fn a_wide_skiff_passes_the_games_rule_and_fails_ours() {
    let s = ship(&[
        hull("[-40,-30,-6]", "[40,50,30]"),
        room("Bay", &at(0.0, 0.0, 0.0), &[rect("p1", [-25.0, -28.0, 25.0, 30.0], 0.0, 20.0)]),
        r#"{"op":"addEntrance","args":[{"room":"@Bay","at":[-1,0,0,0,0,0,1,-28.5,0,1,0,0,0,0,0,1],"outline":[{"at":[-8,0]},{"at":[8,0]},{"at":[8,14]},{"at":[-8,14]}]},{"by":"none"}]}"#.to_owned(),
    ]);
    let key = named(s.companion(), "Bay").0;
    let fit = |wide: f64| bay_fit(s.design(), s.companion(), key, &Craft::Box([wide, 20.0, 8.0]), &BayTry::default()).unwrap();
    let slim = fit(10.0);
    assert!(slim.game.joins && slim.game.rests && slim.hull.clear, "{:?}, tightest {} at {:?}", slim.game.why.len(), slim.hull.tightest_ft, slim.hull.at);
    let wide = fit(24.0);
    assert!(wide.game.joins && wide.game.rests && !wide.hull.clear, "the game's rule: {}, ours: {}", wide.game.joins, wide.hull.clear);
    let along = wide.hull.along_ft.expect("it is clear at rest: the wing meets the frame on the way");
    let way = wide.way.unwrap();
    let long = crate::vec3::distance(&way[0], &way[1]);
    assert!(along > 0.0 && along < long, "first at {along} of {long}");
}

// ------------------------------------------------------------------ the checks

/// The ids of what is wrong with a ship, about people and vehicles.
fn problems(s: &State) -> Vec<String> {
    people_problems(s.design(), s.companion()).unwrap_or_else(|e| panic!("{}", e.message)).iter().map(|p| p.id.to_string()).collect()
}

#[test]
fn a_floor_out_on_the_hull_is_walked_off_until_people_are_kept_aboard() {
    let s = ship(&[hull("[-20,-20,-10]", "[20,20,0]"), with(room("Deck", &at(0.0, 0.0, 0.0), &[rect("p1", [-10.0, -10.0, 10.0, 10.0], 4.0, 13.0)]), BARE)]);
    assert_eq!(problems(&s), ["walked-off-ship"]);
    assert_eq!(problems(&sent(&s, &[r#"{"op":"keepAboard","args":["@Deck"]}"#.to_owned()]).unwrap()), Vec::<String>::new());
}

#[test]
fn a_seat_across_from_its_last_joint_is_never_arrived_at() {
    let o = at(0.0, 0.0, 0.0);
    let s = ship(&[
        hull("[-10,-20,-10]", "[50,20,20]"),
        with(room("Left", &o, &[rect("p1", [0.0, -8.0, 20.0, 8.0], 0.0, 10.0)]), BARE),
        with(room("Right", &o, &[rect("p1", [20.0, -8.0, 40.0, 8.0], 0.0, 10.0)]), BARE),
        path([4.0, 0.0, 1.64], [18.0, 0.0, 1.64]),
        berth("Right", [24.0, 0.0, 0.0]),
    ]);
    assert_eq!(problems(&s), ["seat-arrival"]);
    let merged = sent(&s, &[r#"{"op":"mergeRooms","args":[["@Left","@Right"]]}"#.to_owned()]).unwrap();
    assert_eq!(problems(&merged), Vec::<String>::new());
}

#[test]
fn a_box_of_walked_space_nobody_drew_is_not_meant() {
    // Under a chair: a foot and a half each way, a foot and a half up. Drawn as a step it is meant.
    let cabin = |more: &[String]| ship(&[hull("[-20,-20,-10]", "[20,20,20]"), room("Cabin", &at(0.0, 0.0, 0.0), &[&[rect("p1", [-10.0, -10.0, 10.0, 10.0], 0.0, 10.0)], more].concat())]);
    let plain = cabin(&[]);
    let around = [[-10.0, -10.0, 2.0, 10.0], [3.5, -10.0, 10.0, 10.0], [2.0, -10.0, 3.5, 2.0], [2.0, 3.5, 3.5, 10.0]];
    let mut pieces: Vec<String> = around.iter().enumerate().map(|(i, r)| rect(&format!("p{}", i + 1), *r, 0.0, 10.0)).collect();
    pieces.push(rect("p5", [2.0, 2.0, 3.5, 3.5], 1.5, 10.0));
    let drawn = ship(&[hull("[-20,-20,-10]", "[20,20,20]"), room("Cabin", &at(0.0, 0.0, 0.0), &pieces)]);
    assert_eq!((problems(&plain), problems(&drawn)), (vec![], vec![]));
    let walked = |s: &State| walked_ids(named(s.companion(), "Cabin").1)[0];
    let faces = drawn.design().parts.held(walked(&drawn)).unwrap().meshes().next().unwrap().clone();
    let by_hand = replace_geometry(plain.design(), walked(&plain), &faces, &ReplaceGeometryOpts::default()).unwrap().0;
    let by_hand = State::new(by_hand, plain.companion().clone());
    assert_eq!(problems(&by_hand), ["floor-not-meant"]);
    // Where people float nobody climbs onto it.
    let floats = sent(&by_hand, &[r#"{"op":"setPartSettings","args":[__,{"gravity":2}]}"#.replace("__", &walked(&plain).0.to_string())]).unwrap();
    assert_eq!(problems(&floats), Vec::<String>::new());
    // A round hull part's inside has the hull's own floors, at many heights.
    let ball = r#"{"op":"addPartOfType","args":["Hull",{"faces":{"shapes":[{"shape":"sphere","args":[[0,0,0],45,48,24]}]}}]}"#.to_owned();
    let round = ship(&[ball, r#"{"op":"makeRoom","args":[{"inside":1},{"name":"Cupola","gravity":[{"mode":"on","down":{"kind":"flat","dir":[0,0,-1]},"middle":"nobody","pieces":null}]}]}"#.to_owned()]);
    assert_eq!(problems(&round), Vec::<String>::new());
}

/// The top of a booth kept inside a hall is a floor of the hall somebody put there. Any other small floor in that hall is told as before.
#[test]
fn what_a_room_inside_cuts_out_is_meant() {
    let hall = |more: &[String]| {
        let pieces = if more.is_empty() { vec![rect("p1", [-10.0, -10.0, 10.0, 10.0], 0.0, 10.0)] } else { more.to_vec() };
        ship(&[hull("[-20,-20,-10]", "[20,20,20]"), room("Hall", &at(0.0, 0.0, 0.0), &pieces), room("Booth", &at(-5.0, -5.0, 0.0), &[rect("p1", [-1.5, -1.5, 1.5, 1.5], 0.0, 7.0)]), r#"{"op":"keepInside","args":["@Booth","@Hall"]}"#.to_owned()])
    };
    let small = |s: &State| people_problems(s.design(), s.companion()).unwrap().into_iter().filter(|p| p.id == "floor-not-meant").map(|p| p.points.unwrap()[0]).collect::<Vec<_>>();
    let plain = hall(&[]);
    assert_eq!(small(&plain), Vec::<Vec3>::new());
    let around = [[-10.0, -10.0, 2.0, 10.0], [3.5, -10.0, 10.0, 10.0], [2.0, -10.0, 3.5, 2.0], [2.0, 3.5, 3.5, 10.0]];
    let mut pieces: Vec<String> = around.iter().enumerate().map(|(i, r)| rect(&format!("p{}", i + 1), *r, 0.0, 10.0)).collect();
    pieces.push(rect("p5", [2.0, 2.0, 3.5, 3.5], 1.5, 10.0));
    let drawn = hall(&pieces);
    let walked = |s: &State| walked_ids(named(s.companion(), "Hall").1)[0];
    let faces = drawn.design().parts.held(walked(&drawn)).unwrap().meshes().next().unwrap().clone();
    let by_hand = replace_geometry(plain.design(), walked(&plain), &faces, &ReplaceGeometryOpts::default()).unwrap().0;
    let told = small(&State::new(by_hand, plain.companion().clone()));
    assert!(matches!(&told[..], [p] if (p[2] - 1.5).abs() < 0.3 && p[0] > 1.9), "{told:?}");
}

/// A bay with launchers pointing along +y out of a hull that ends at y = 30, and what stands in it.
fn launching(hull_to: f64, more: &[String]) -> State {
    let mut all = vec![hull("[-40,-30,-6]", &format!("[40,{hull_to},24]")), room("Bay", &at(0.0, 0.0, 0.0), &[rect("p1", [-30.0, -25.0, 30.0, 28.0], 0.0, 16.0)])];
    all.extend_from_slice(more);
    ship(&all)
}

fn vehicle(kind: &str, ty: &str, at: Vec3, facing: Vec3) -> String {
    format!(r#"{{"op":"addUse","args":["@Bay",{{"kind":"{kind}","type":"{ty}","place":{{"at":{at:?},"facing":{facing:?},"posture":"Stand"}}}}]}}"#)
}

/// A door in the bay's far wall.
fn door(x0: f64, x1: f64) -> String {
    format!(r#"{{"op":"addDoor","args":[{{"shapes":[{{"shape":"box","args":[[{x0},28.5,0],[{x1},29.5,12]]}}]}},{{}}]}}"#)
}

#[test]
fn one_door_for_two_launchers_is_said_and_a_door_each_is_not() {
    let two = [-12.0, 12.0].map(|x| vehicle("launcher", "SpaceVehicleLauncher", [x, 0.0, 4.0], [0.0, 1.0, 0.0]));
    assert_eq!(problems(&launching(30.0, &[&two[..], &[door(-20.0, 20.0)]].concat())), ["launcher-door-shared"]);
    assert_eq!(problems(&launching(30.0, &[&two[..], &[door(-20.0, -4.0), door(4.0, 20.0)]].concat())), Vec::<String>::new());
}

#[test]
fn a_launchers_exit_in_the_hull_is_said() {
    let one = [vehicle("launcher", "SpaceVehicleLauncher", [0.0, 0.0, 4.0], [0.0, 1.0, 0.0])];
    assert_eq!(problems(&launching(400.0, &one)), ["launcher-exit-inside"]);
}

#[test]
fn a_runway_with_no_spot_is_said() {
    let runway = vehicle("runway", "SpaceVehicleLandingSystem", [0.0, 0.0, 4.0], [0.0, 1.0, 0.0]);
    assert_eq!(problems(&launching(30.0, std::slice::from_ref(&runway))), ["runway-no-spot"]);
    assert_eq!(problems(&launching(30.0, &[runway, vehicle("parking", "SpaceVehicleParkingSpot", [0.0, 0.0, 0.1], [0.0, 1.0, 0.0])])), Vec::<String>::new());
}

#[test]
fn a_parking_spot_in_no_room_is_said() {
    let spot = r#"{"op":"addPartOfType","args":["GroundVehicleParkingSpot",{"at":[0,60,0],"facing":[0,1,0]}]}"#.to_owned();
    assert_eq!(problems(&launching(30.0, &[spot])), ["parking-not-in-room"]);
}

// ------------------------------------------------------------------ kept up or not

/// A room of three arms with someone's place at the end of each, and its paths laid.
fn three_arms() -> State {
    let arms = room("Fork", &at(0.0, 0.0, 0.0), &[rect("p1", [0.0, 0.0, 10.0, 40.0], 0.0, 10.0), rect("p2", [10.0, 0.0, 40.0, 10.0], 0.0, 10.0), rect("p3", [10.0, 30.0, 40.0, 40.0], 0.0, 10.0)]);
    ship(&[hull("[-20,-20,-6]", "[60,60,20]"), arms, berth("Fork", [35.0, 5.0, 0.0]), station("Fork", [35.0, 35.0, 0.0]), LAY.to_owned()])
}

/// The paths laid in a room and not changed since, and those the user has changed: each with its two ends.
fn legs(s: &State, name: &str) -> [Vec<(PartId, [Vec3; 2])>; 2] {
    let (key, _) = named(s.companion(), name);
    let all: Vec<_> = owned_states(s.design(), s.companion(), &key.to_string()).unwrap().into_iter().filter(|x| x.job == OwnedJob::Path && x.part.is_some()).collect();
    [OwnedState::Follows, OwnedState::Edited].map(|state| all.iter().filter(|x| x.state == state).map(|x| (x.part.unwrap(), path_segment_ends(s.design().parts.held(x.part.unwrap()).unwrap()).unwrap().unwrap())).collect())
}

fn also(s: &State, edit: &str) -> State {
    sent(s, &[edit.to_owned()]).unwrap_or_else(|e| panic!("{}", e.message))
}

#[test]
fn paths_not_kept_up_stay_as_they_are_until_they_are_laid() {
    let s = three_arms();
    let laid = legs(&s, "Fork")[0].clone();
    assert!(laid.len() >= 2, "{laid:?}");
    // Without the third arm its paths lead nowhere: kept up they change, else they don't.
    let shorter = r#"{"op":"reshapeRoom","args":["@Fork",{"seen":{"kind":"pieces","pieces":["#.to_owned() + &[rect("p1", [0.0, 0.0, 10.0, 25.0], 0.0, 10.0), rect("p2", [10.0, 0.0, 40.0, 10.0], 0.0, 10.0)].join(",") + "]}}]}";
    assert_ne!(legs(&also(&s, &shorter), "Fork")[0], laid);
    let off = also(&s, r#"{"op":"keepCrewPaths","args":[false]}"#);
    assert_eq!(legs(&off, "Fork")[0], laid);
    let read = crate::companion::index::read_companion(&crate::companion::index::write_companion(off.companion(), None), &Default::default()).companion;
    assert!(!keeps_paths(read.rooms.as_ref().unwrap()), "the ship's file keeps it");
    let short = also(&off, &shorter);
    assert_eq!(legs(&short, "Fork"), [laid.clone(), vec![]]);
    let moved = also(&off, &format!(r#"{{"op":"moveRooms","args":[["@Fork"],{}]}}"#, at(3.0, 0.0, 2.0)));
    let by: Vec<_> = laid.iter().map(|(id, e)| (*id, e.map(|p| [p[0] + 3.0, p[1], p[2] + 2.0]))).collect();
    let now = legs(&moved, "Fork")[0].clone();
    assert!(now.len() == by.len() && now.iter().zip(&by).all(|(a, b)| a.0 == b.0 && a.1.iter().flatten().zip(b.1.iter().flatten()).all(|(x, y)| (x - y).abs() < 1e-9)), "{now:?}, not {by:?}");
    // Turned on again nothing is laid by that alone; laid on demand they are, also while it is off.
    let on = also(&short, r#"{"op":"keepCrewPaths","args":[true]}"#);
    assert!(keeps_paths(on.companion().rooms.as_ref().unwrap()) && legs(&on, "Fork")[0] == laid);
    assert_ne!(legs(&also(&short, LAY), "Fork")[0], laid);
}

#[test]
fn a_room_crew_leave_loses_its_laid_paths_but_for_one_moved_by_hand() {
    let s = three_arms();
    let (first, was) = (legs(&s, "Fork")[0][0].0, legs(&s, "Fork")[0].len());
    let by_hand = also(&s, &format!(r#"{{"op":"transformParts","args":[[{first}],{}]}}"#, at(0.0, 0.0, 0.5)));
    assert_eq!(legs(&by_hand, "Fork").map(|l| l.len()), [was - 1, 1]);
    for s in [by_hand.clone(), also(&by_hand, r#"{"op":"keepCrewPaths","args":[false]}"#)] {
        let none = also(&s, r#"{"op":"setRoom","args":["@Fork",{"crew":false}]}"#);
        assert_eq!(legs(&none, "Fork")[0], vec![]);
        assert_eq!(legs(&none, "Fork")[1], legs(&s, "Fork")[1]);
        assert_eq!(none.design().parts.iter().filter(|p| p.ty == PATH_WALK).count(), 1);
        // The next change of the room lays none again.
        assert_eq!(legs(&also(&none, r#"{"op":"setRoom","args":["@Fork",{"access":1}]}"#), "Fork"), legs(&none, "Fork"));
    }
}

#[test]
fn a_rooms_storage_is_what_it_holds_and_not_who_may_enter() {
    let s = three_arms();
    let holds = |access: u8| -> Vec<String> {
        let s = also(&s, &format!(r#"{{"op":"setRoom","args":["@Fork",{{"access":{access}}}]}}"#));
        let key = named(s.companion(), "Fork").0.clone();
        room_uses(s.design(), s.companion(), &key).unwrap().into_iter().filter(|u| u.kind == UseKind::Storage).map(|u| u.name).collect()
    };
    // Crew alone may enter; an armory; a hold for crew alone.
    assert_eq!([0x20, 0x01, 0x26].map(holds), [vec![], vec!["Armory".to_owned()], vec!["Hold".to_owned()]]);
}

/// Round a ring: 24 patches at 15 degrees, which crew keep; 36 at 10, which Drydock leaves to players unless the user has chosen.
#[test]
fn a_room_cut_into_more_than_24_patches_is_left_to_players() {
    let out = r#"{"kind":"line","at":[0,0,0],"along":[0,0,1],"to":"out"}"#;
    let turn = |deg: &str| format!(r#""gravity":[{{"mode":"on","down":{out},"middle":"nobody","pieces":null{deg}}}]"#);
    let half = r#"{"id":"l1","to":[-60,0,0],"bulge":1}"#;
    let shape = |legs: &str, closed: bool| format!(r#""seen":{{"kind":"run","run":{{"start":[60,0,0],"legs":[{legs}],"closed":{closed},"width":8,"height":10,"down":{out}}}}}"#);
    let whole = shape(&format!(r#"{half},{{"id":"l2","to":[60,0,0],"bulge":1}}"#), true);
    let ring = |seen: &str, more: &str| format!(r#"{{"op":"makeRoom","args":[{{{seen}}},{{"name":"Ring","corridor":true,{more}}}]}}"#);
    let base = [hull("[-80,-80,-30]", "[80,80,40]")];
    let made = |room: String| super::joints::sent(&empty_ship().unwrap(), &[&base[..], &[room]].concat()).unwrap_or_else(|e| panic!("{}", e.message));
    let does = |s: &State, edit: &str| -> (State, bool) {
        let key = named(s.companion(), "Ring").0.to_string();
        let e = crate::model::edit::read_list(edits_of(&format!("[{}]", edit.replace("@Ring", &key))), &mut Default::default()).unwrap().remove(0);
        let done = crate::model::edit::Command::one(e).run(s, &mut Default::default()).unwrap_or_else(|e| panic!("{edit}: {}", e.message));
        let told = done.told.notes.iter().filter(|n| n.starts_with("Crew don't use Ring")).count();
        assert!(told < 2);
        (done.state, told == 1)
    };
    let state = |s: &State| (walked_ids(named(s.companion(), "Ring").1).len(), named(s.companion(), "Ring").1.crew);
    let finer = format!(r#"{{"op":"setRoom","args":["@Ring",{{{}}}]}}"#, turn(r#","turnDeg":10"#));

    let wide = made(ring(&whole, &turn("")));
    assert_eq!(state(&wide), (24, true));
    let (s, told) = does(&wide, &finer);
    assert_eq!((state(&s), told), ((36, false), true));
    has_no_faults(&s);
    // Turned on by the user it stays on, whatever comes; and one that was over before isn't asked again.
    let (s, _) = does(&s, r#"{"op":"setRoom","args":["@Ring",{"crew":true}]}"#);
    let (s, told) = does(&s, &format!(r#"{{"op":"setRoom","args":["@Ring",{{{}}}]}}"#, turn(r#","turnDeg":7.5"#)));
    assert_eq!((state(&s), told), ((48, true), false));
    let (s, told) = does(&made(ring(&whole, &format!(r#"{},"crew":true"#, turn("")))), &finer);
    assert_eq!((state(&s), told), ((36, true), false));
    // Named in the same edit.
    let (s, told) = does(&wide, &finer.replace(r#""gravity""#, r#""crew":true,"gravity""#));
    assert_eq!((state(&s), told), ((36, true), false));
    // A room of an outline by its turn, and a corridor by its shape. The room's floor is at the rim, its up to the axis.
    let around = |deg: &str| format!(r#""gravity":[{{"mode":"on","down":{{"kind":"line","at":[0,0,60],"along":[0,1,0],"to":"out"}},"middle":"nobody","pieces":null{deg}}}]"#);
    let on_rim = made(room("Ring", "[0,0,-1,60,-1,0,0,0,0,1,0,0,0,0,0,1]", &[rect("p1", [-20.0, -10.0, 20.0, 10.0], 0.0, 10.0)]).replace(r#"{"name":"Ring""#, &format!(r#"{{"name":"Ring",{}"#, around(""))));
    let (few, crew) = state(&on_rim);
    assert!(few > 1 && few <= 24 && crew, "{few}");
    let (s, told) = does(&on_rim, &format!(r#"{{"op":"setRoom","args":["@Ring",{{{}}}]}}"#, around(r#","turnDeg":1"#)));
    assert!(state(&s).0 > 24 && !state(&s).1 && told, "{:?}", state(&s));
    let arc = made(ring(&shape(half, false), &turn(r#","turnDeg":10"#)));
    assert!(state(&arc).0 <= 24 && state(&arc).1);
    let (s, told) = does(&arc, &format!(r#"{{"op":"reshapeRoom","args":["@Ring",{{{whole}}}]}}"#));
    assert_eq!((state(&s), told), ((36, false), true));
    // Made so.
    assert_eq!(state(&made(ring(&whole, &turn(r#","turnDeg":10"#)))), (36, false));
}

/// A berth by the frame it is given, as Claude's add_use sends it.
fn berth_at(of: &str, m: [f64; 16]) -> String {
    format!(r#"{{"op":"addUse","args":["@{of}",{{"kind":"berth","type":"BerthCrew","at":{m:?}}}]}}"#)
}

/// A berth with the frame of a wall screen, its middle on the floor, is told and laid as it would be made now, its record too; one that
/// stands wholly over the floor is somebody's sleeping tube, and one that lies is right.
#[test]
fn a_berth_on_edge_in_the_floor_is_told_and_laid_flat() {
    use crate::build::repairs::Repair;
    use crate::checks::diagnostics_on_edge::on_edge;
    // Facing +x with its top up, and lying with its head to +x.
    let stands = |z: f64| [0.0, 0.0, 1.0, 8.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, z, 0.0, 0.0, 0.0, 1.0];
    let lies = [0.0, 1.0, 0.0, 8.0, -1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.05, 0.0, 0.0, 0.0, 1.0];
    let with = |m: [f64; 16]| ship(&[hull("[-10,-20,-10]", "[30,20,20]"), room("Bunks", &at(0.0, 0.0, 0.0), &[rect("p1", [0.0, -8.0, 16.0, 8.0], 0.0, 10.0)]), berth_at("Bunks", m)]);
    assert!(on_edge(with(lies).design()).unwrap().is_empty());
    assert!(on_edge(with(stands(4.0)).design()).unwrap().is_empty());
    let s = with(stands(0.0));
    let told = on_edge(s.design()).unwrap();
    assert_eq!(told.len(), 1);
    let id = told[0].parts[0];
    let (d, _) = Repair::of("lay-flat", told[0].clone()).unwrap().apply(s.design()).unwrap();
    let corners = |d: &crate::format::design::Design| d.parts.held(id).unwrap().meshes().next().unwrap().shape.pos.view().iter().copied().collect::<Vec<Vec3>>();
    for (a, b) in corners(&d).iter().zip(corners(with(lies).design())) {
        assert!(crate::vec3::distance(a, &b) < 1e-6, "{a:?} {b:?}");
    }
    assert!(on_edge(&d).unwrap().is_empty());
}

/// The check on nameless rooms: what it says of `d`, and what the cause weighs.
fn no_name(s: &State) -> Vec<(crate::checks::problem::Problem, crate::checks::problem::Weight)> {
    use crate::checks::{causes::causes_of, report::build_ship_report, ship_parts::{check_ship_parts, PartCheckOptions, NAMELESS_ROOM}};
    let found: Vec<_> = check_ship_parts(s.design(), &build_ship_report(s.design(), &Default::default()).unwrap().unwrap(), true, &PartCheckOptions { encoded: None }).unwrap().problems.into_iter().filter(|p| p.id == NAMELESS_ROOM).collect();
    let causes = causes_of(s.design(), s.companion(), &found).unwrap().causes;
    found.iter().enumerate().map(|(n, p)| (p.clone(), causes.iter().find(|c| c.problems.contains(&(n as u32))).unwrap().weight)).collect()
}

/// The same ship with its room voids' names taken off, and no record of its rooms.
fn unnamed(s: &State) -> State {
    use crate::format::{part_types::ROOM_VOID, parts::PartHeader};
    let bare: Vec<_> = s.design().parts.iter().filter(|p| p.ty == ROOM_VOID).map(|p| Arc::new(p.with_header(PartHeader { group: None, ..p.header.clone() }))).collect();
    assert!(!bare.is_empty());
    State::new(crate::model::commands::replace_parts(s.design(), &bare), crate::companion::empty_companion())
}

/// A room without a name breaks play where a station is in it, and only shows where none is; the repair names it, by the name its room has in
/// Drydock where that keeps track of it.
#[test]
fn a_room_without_a_name_breaks_play_where_a_station_is_in_it() {
    use crate::build::repairs::Repair;
    use crate::build::rooms::group_text;
    use crate::checks::problem::Weight::{Breaks, Shows};
    use crate::model::edit::{run, Cx, Edit};
    let with = |more: &[String]| {
        let mut l = vec![hull("[-10,-20,-10]", "[30,20,20]"), room("Bridge", &at(0.0, 0.0, 0.0), &[rect("p1", [0.0, -8.0, 16.0, 8.0], 0.0, 10.0)])];
        l.extend_from_slice(more);
        unnamed(&ship(&l))
    };
    let window = r#"{"op":"addPartOfType","args":["Window",{"faces":{"shapes":[{"shape":"box","args":[[4,7.9,3],[8,8.1,6]]}]}}]}"#.to_owned();
    let glazed = no_name(&with(&[window]));
    assert_eq!(glazed.iter().map(|x| x.1).collect::<Vec<_>>(), [Shows]);

    let s = with(&[station("Bridge", [8.0, 0.0, 1.0]).replace("StationNavigator", "StationHelm")]);
    let told = no_name(&s);
    assert_eq!(told.iter().map(|x| x.1).collect::<Vec<_>>(), [Breaks]);
    let (p, id) = (&told[0].0, told[0].0.parts[0]);
    assert!(p.points.as_ref().is_some_and(|l| l.len() == 1) && p.fix.contains("only the crew can"), "{}", p.fix);
    let (d, _) = Repair::of("name-room", p.clone()).unwrap().apply(s.design()).unwrap();
    assert_eq!(group_text(d.parts.held(id).unwrap()), format!("Room {id}"));

    // Kept as a room, which gives it a name in Drydock alone.
    let kept = sent(&s, &[format!(r#"{{"op":"adoptRoom","args":[[{id}]]}}"#)]).unwrap();
    if let [(p, _)] = &no_name(&kept)[..] {
        let done = run(&Edit::internal(Arc::new(Repair::of("name-room", p.clone()).unwrap())), &kept, &mut Cx::default()).unwrap().state;
        let name = format!("Room {id}");
        assert_eq!(group_text(done.design().parts.held(id).unwrap()), name);
        assert!(named(done.companion(), &name).1.light.iter().all(|l| l.group == *name.as_str()));
    } else {
        panic!("keeping a room names none of its parts");
    }
}

/// The Pelican's cockpit, by the check's name alone.
#[test]
#[ignore = "needs DRYDOCK_SAMPLES"]
fn the_pelicans_cockpit_has_no_name() {
    use crate::checks::problem::Weight::Breaks;
    assert!(no_name(&super::found_ships::ship("Pelican.SoH")).iter().any(|x| x.1 == Breaks));
}

/// Paths that lead to no place of anybody's, though they are the most of the network, make nobody's own way a way to nowhere; a berth among
/// them is cut off from the rest, and is told.
#[test]
fn a_place_is_astray_only_where_crew_get_to_no_other() {
    use crate::interior::paths::astray;
    let o = at(0.0, 0.0, 0.0);
    let mut l = vec![
        hull("[-10,-20,-10]", "[90,20,20]"),
        room("Pumps", &o, &[rect("p1", [0.0, -8.0, 16.0, 8.0], 0.0, 10.0)]),
        room("Lock", &o, &[rect("p1", [36.0, -8.0, 80.0, 8.0], 0.0, 10.0)]),
        berth("Pumps", [3.0, 5.0, 0.0]),
        berth("Pumps", [3.0, -5.0, 0.0]),
        path([4.0, -4.0, 1.64], [4.0, 4.0, 1.64]),
    ];
    l.extend((0..6).map(|i| 40.0 + 6.0 * f64::from(i)).map(|x| path([x, 0.0, 1.64], [x + 6.0, 0.0, 1.64])));
    let s = ship(&l);
    let keys: Vec<Text> = s.companion().rooms.as_ref().unwrap().rooms.iter().map(|(k, _)| k.clone()).collect();
    let net = path_network(s.design(), flight_state()).unwrap();
    let near = closest_path_node(s.design(), &[3.0, 5.0, 1.0], None).unwrap().unwrap();
    assert_ne!(f64::from(net.piece_of[near as usize]), net.main, "the case needs the berths off the main piece");
    assert_eq!(astray(s.design(), s.companion(), &keys).unwrap(), Vec::<String>::new());
    let s = sent(&s, &[berth("Lock", [60.0, 5.0, 0.0])]).unwrap();
    let told = astray(s.design(), s.companion(), &keys).unwrap();
    assert!(told.len() == 1 && told[0].starts_with("In Lock the berth crew at"), "{told:?}");
}
