// SPDX-License-Identifier: MIT
//! Rooms over, under and round one another: a hall two floors high, a drum, a ball and a pipe whose rooms stand by their own frame and down, the slabs
//! between stacked rooms, and the heights the floors of a ship's rooms are at (interior/floors.rs). And what neither `sound` nor `there_and_back` can
//! see of them.

use super::joints::{list_of, stop_west, IDENTITY};
use super::rooms::{at, hull, list, rect, room};
use super::{after, build, bytes, edits_of, empty_ship, sound, there_and_back, Proof};
use crate::checks::geometry_checks::room_void_gravity_up;
use crate::companion::{Companion, OwnedJob, RoomLinkKind, RoomRecord, Text};
use crate::format::part_types::{DOOR, ROOM_VOID};
use crate::format::parts::PartId;
use crate::interior::floors::room_floors;
use crate::interior::keep::made_of;
use crate::model::edit::State;
use crate::model::mat4::{invert_affine, multiply, Mat4};
use crate::model::settings::{setting_of, SettingValue};
use crate::vec3::{dot, Vec3};
use crate::wire::Value;
use std::sync::Arc;

/// A frame turned about the ship's y, its +z leaning toward +x.
pub(super) fn leaning(deg: f64, x: f64, y: f64, z: f64) -> String {
    let (c, s) = (deg.to_radians().cos(), deg.to_radians().sin());
    format!("[{c},0,{s},{x},0,1,0,{y},{},0,{c},{z},0,0,0,1]", -s)
}

/// An open way 4 ft wide and 7 high in a wall whose way into the first room is along `into` (a level direction), its sill's middle at `p`.
fn way(from: &str, to: &str, p: Vec3, into: [f64; 2]) -> String {
    let [a, b] = into;
    let frame = format!("[{},0,{a},{},{},0,{b},{},0,1,0,{},0,0,0,1]", -b + 0.0, p[0], a, p[1], p[2]);
    format!(r#"{{"op":"addRoomLink","args":[{{"kind":"opening","from":"{from}","to":"{to}","at":{frame},"outline":[{{"at":[-2,0]}},{{"at":[2,0]}},{{"at":[2,7]}},{{"at":[-2,7]}}]}}]}}"#)
}

/// A hall two floors high with a gallery, a room beside it on each floor, and two rooms pitched 5 degrees.
fn tiers() -> Vec<Value> {
    let gallery = rect("p2", [22.0, 0.0, 30.0, 20.0], 12.0, 23.0);
    list(&[
        hull("[-120,-40,-30]", "[80,60,60]"),
        room("Hall", &at(0.0, 0.0, 0.0), &[rect("p1", [0.0, 0.0, 22.0, 20.0], 0.0, 23.0), gallery]),
        room("Office", &at(30.0, 0.0, 12.0), &[rect("p1", [0.0, 0.0, 14.0, 20.0], 0.0, 9.0)]),
        room("Store", &at(22.0, 0.0, 0.0), &[rect("p1", [0.0, 0.0, 22.0, 20.0], 0.0, 9.5)]),
        way("room-1", "room-2", [30.0, 10.0, 12.0], [-1.0, 0.0]),
        way("room-1", "room-3", [22.0, 10.0, 0.0], [-1.0, 0.0]),
        room("Shop", &leaning(5.0, -60.0, 0.0, 0.0), &[rect("p1", [0.0, 0.0, 16.0, 14.0], 0.0, 9.0)]),
        room("Berths", &leaning(5.0, -60.0, 0.0, 0.0), &[rect("p1", [0.0, 14.0, 16.0, 26.0], 0.0, 9.0)]),
    ])
}

/// Two pairs of rooms, joined by a corridor.
fn modules() -> Vec<Value> {
    let run = r#"{"op":"makeRoom","args":[{"seen":{"kind":"run","run":{"start":[0,0,0],"legs":[{"id":"l1","to":[40,0,0]}],"closed":false,"width":8,"height":9}},"frame":FRAME},{"name":"Tunnel","corridor":true}]}"#;
    let mut e = list(&[
        hull("[-60,-30,-10]", "[180,50,30]"),
        room("Bridge", &at(0.0, 0.0, 0.0), &[rect("p1", [0.0, 0.0, 20.0, 16.0], 0.0, 9.0)]),
        room("Cabin", &at(0.0, 0.0, 0.0), &[rect("p1", [0.0, 16.0, 20.0, 30.0], 0.0, 9.0)]),
    ]);
    e.extend(list(&[
        format!(r#"{{"op":"makeRoom","args":[{{"seen":{{"kind":"pieces","pieces":[{}]}},"frame":{}}},{{"name":"Engines"}}]}}"#, rect("p1", [0.0, 0.0, 20.0, 16.0], 0.0, 9.0), at(60.0, 0.0, 0.0)),
        format!(r#"{{"op":"makeRoom","args":[{{"seen":{{"kind":"pieces","pieces":[{}]}},"frame":{}}},{{"name":"Stores"}}]}}"#, rect("p1", [0.0, 16.0, 20.0, 30.0], 0.0, 9.0), at(60.0, 0.0, 0.0)),
        run.replace("FRAME", &at(20.0, 8.0, 0.0)),
        way("room-1", "room-5", [20.0, 8.0, 0.0], [-1.0, 0.0]),
        way("room-3", "room-5", [60.0, 8.0, 0.0], [1.0, 0.0]),
    ]));
    e
}

const RIM: &str = r#""gravity":[{"mode":"on","down":{"kind":"line","at":[0,0,0],"along":[0,0,1],"to":"out"},"middle":"nobody","pieces":null}]"#;

/// A corridor closed on itself round an axis, and a cabin beside it.
fn drum() -> Vec<Value> {
    // The cabin's floor is at the rim at +x: its up points to the axis.
    let cabin = "[0,0,-1,40,0,1,0,0,1,0,0,6,0,0,0,1]";
    list(&[
        hull("[-60,-60,-40]", "[60,60,60]"),
        format!(
            r#"{{"op":"makeRoom","args":[{{"seen":{{"kind":"run","run":{{"start":[40,0,0],"legs":[{{"id":"l1","to":[-40,0,0],"bulge":1}},{{"id":"l2","to":[40,0,0],"bulge":1}}],"closed":true,"width":12,"height":10,"down":{{"kind":"line","at":[0,0,0],"along":[0,0,1],"to":"out"}}}}}}}},{{"name":"Rim","corridor":true,{RIM}}}]}}"#
        ),
        format!(r#"{{"op":"makeRoom","args":[{{"seen":{{"kind":"pieces","pieces":[{}]}},"frame":{cabin}}},{{"name":"Cabin","gravity":[{{"mode":"on","down":{{"kind":"flat","dir":[0,0,-1]}},"middle":"nobody","pieces":null}}]}}]}}"#, rect("p1", [0.0, -6.0, 14.0, 6.0], 0.0, 9.0)),
    ])
}

fn made(key: &'static str, edits: fn() -> Vec<Value>) -> State {
    build(&Proof { key, edits }).unwrap_or_else(|e| panic!("{key}: {}", e.message))
}

/// Sound, and the same after every room has been moved there and back.
fn proves(key: &'static str, edits: fn() -> Vec<Value>) {
    let s = made(key, edits);
    let mut faults = sound(&s).unwrap_or_else(|e| panic!("{key}: {}", e.message));
    faults.extend(there_and_back(&s).unwrap_or_else(|e| panic!("{key}: {}", e.message)));
    assert!(faults.is_empty(), "{key}:\n{}", faults.join("\n"));
}

#[test]
fn tiers_are_sound_there_and_back() {
    proves("tiers", tiers);
}

#[test]
fn modules_are_sound_there_and_back() {
    proves("modules", modules);
}

#[test]
fn a_drum_is_sound_there_and_back() {
    proves("drum", drum);
}

/// A frame at a place, its +z along `up` and its +x along `x`, which is square to it.
fn standing(o: Vec3, up: Vec3, x: Vec3) -> Mat4 {
    super::kit::axes(x, crate::vec3::cross(&up, &x), up, o)
}

/// Rooms that stand round a ball's middle and round a bent pipe: each takes its place by its frame, and its down by itself.
#[test]
fn rooms_in_a_ball_and_on_a_pipe_stand_by_their_own_down() {
    let with_down = |r: String, down: String| r.replacen(r#"{"name":"#, &format!(r#"{{"gravity":[{{"mode":"on","down":{down},"middle":"nobody","pieces":null}}],"name":"#), 1);
    let small = |a: f64| [rect("p1", [-a, -a, a, a], 0.0, 9.0)];
    let (c, s) = (0.8, 0.6);
    // Walked inside: up is to the middle. One room at the bottom, one up the side.
    let ball = |name: &str, f: &Mat4| with_down(room(name, &list_of(f), &small(6.0)), r#"{"kind":"point","at":[0,0,40],"to":"out"}"#.to_owned());
    let h = 0.5f64.sqrt();
    // Walked outside: 60 ft straight, then a quarter turn of 40 ft about (60, 40).
    let pipe = |name: &str, f: &Mat4| {
        let frame = list_of(&multiply(&invert_affine(f).unwrap(), &IDENTITY));
        let path = format!(r#"[{{"at":[0,0]}},{{"at":[60,0],"bulge":{}}},{{"at":[100,40]}}]"#, (std::f64::consts::PI / 8.0).tan());
        with_down(room(name, &list_of(f), &small(4.0)), format!(r#"{{"kind":"curve","frame":{frame},"path":{path},"closed":false,"to":"in"}}"#))
    };
    for edits in [
        vec![hull("[-70,-70,-70]", "[70,70,70]"), ball("Bottom", &standing([0.0, 0.0, -40.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0])), ball("Side", &standing([40.0 * c, 0.0, -40.0 * s], [-c, 0.0, s], [0.0, 1.0, 0.0]))],
        vec![
            hull("[-60,-70,-40]", "[150,100,50]"),
            pipe("Slant", &standing([30.0, 12.0 * h, 12.0 * h], [0.0, h, h], [1.0, 0.0, 0.0])),
            pipe("Bend", &standing([60.0 + 52.0 * h, 40.0 - 52.0 * h, 0.0], [h, -h, 0.0], [h, h, 0.0])),
        ],
    ] {
        let s = after(&empty_ship().unwrap(), list(&edits)).unwrap_or_else(|e| panic!("{}", e.message));
        assert_eq!(sound(&s).unwrap(), Vec::<String>::new());
        assert_eq!(there_and_back(&s).unwrap(), Vec::<String>::new());
    }
}

// ------------------------------------------------------------------ what those can't see

pub(super) fn run(s: &State, json: &str) -> State {
    after(s, edits_of(json)).unwrap_or_else(|e| panic!("{json}: {}", e.message))
}

pub(super) fn record(s: &State, name: &str) -> (Text, Arc<RoomRecord>) {
    s.companion().rooms.as_ref().unwrap().rooms.iter().find(|(_, r)| r.name == name).map(|(k, r)| (k.clone(), r.clone())).unwrap()
}

fn walked(s: &State, name: &str) -> PartId {
    record(s, name).1.parts.iter().find(|p| p.job == OwnedJob::Walked).and_then(|p| p.part).unwrap()
}

/// The heights of the floors, each with its rooms by name.
fn floors(s: &State) -> Vec<(f64, Vec<String>)> {
    room_floors(s.design(), s.companion()).unwrap().into_iter().map(|f| ((f.z * 1e3).round() / 1e3, f.names.iter().map(ToString::to_string).collect())).collect()
}

/// The lowest floor of each room says which height it is on; one that leans much, or is weightless, is on none.
#[test]
fn floors_are_told_by_their_rooms_heights() {
    let s = made("tiers", tiers);
    let names = |l: &[&str]| l.iter().map(ToString::to_string).collect::<Vec<_>>();
    // The pitched rooms' lowest corner is 16 ft along the slope.
    let low = -((16.0 * 5f64.to_radians().sin()) * 1e3).round() / 1e3;
    assert_eq!(floors(&s), [(low, names(&["Shop", "Berths"])), (0.0, names(&["Hall", "Store"])), (12.0, names(&["Office"]))]);
    assert!(floors(&made("drum", drum)).iter().all(|f| !f.1.contains(&"Cabin".to_owned())));
}

/// A ship made elsewhere has the same floors before any of its rooms is kept track of, and after.
#[test]
fn a_ship_made_elsewhere_has_the_floors_of_its_rooms() {
    let one = |x: f64| [rect("p1", [x, 0.0, x + 14.0, 12.0], 0.0, 9.0)];
    let s = after(&empty_ship().unwrap(), list(&[hull("[-40,-40,-10]", "[60,40,40]"), room("Low", &at(0.0, 0.0, 0.0), &one(0.0)), room("High", &at(0.0, 0.0, 12.0), &one(0.0)), room("Side", &at(0.0, 0.0, 0.0), &one(24.0))])).unwrap();
    let ids = ["Low", "High", "Side"].map(|n| walked(&s, n));
    let bare = State::new(s.design().clone(), Arc::new(Companion::default()));
    let heights = |s: &State| floors(s).into_iter().map(|f| (f.0, f.1.len())).collect::<Vec<_>>();
    assert_eq!(heights(&bare), [(0.0, 2), (12.0, 1)]);
    for id in ids {
        let now = run(&bare, &format!(r#"[{{"op":"adoptRoom","args":[[{}]]}}]"#, id.0));
        assert_eq!(heights(&now), heights(&bare), "part {id} kept");
        assert_eq!(bytes(&now).unwrap().0, bytes(&bare).unwrap().0);
    }
}

/// A stop nobody named goes by its room, and takes that one's new name; one with a name of its own keeps it.
#[test]
fn a_lifts_stops_are_called_after_their_rooms() {
    let one = [rect("p1", [0.0, 0.0, 14.0, 12.0], 0.0, 9.0)];
    let mut top = IDENTITY;
    top[11] = 12.0;
    let s = after(&empty_ship().unwrap(), list(&[hull("[-40,-40,-10]", "[60,40,40]"), room("Low", &at(0.0, 0.0, 0.0), &one), room("High", &at(0.0, 0.0, 12.0), &one)])).unwrap();
    let stop = |of: &str, m: &Mat4| stop_west("X", m, 0.0, 6.0, 0.0).replace("@X", &record(&s, of).0.to_string());
    let s = run(&s, &format!(r#"[{{"op":"addLiftLink","args":[{{"stops":[{},{}]}}]}}]"#, stop("Low", &IDENTITY).replacen('{', r#"{"name":"Hold","#, 1), stop("High", &top)));
    let stops = |s: &State| -> (Vec<String>, Vec<String>) {
        let e = s.companion().rooms.clone().unwrap();
        let made = made_of(e.links.values().find(|l| l.kind == RoomLinkKind::Lift).unwrap()).stops.iter().map(|x| x.name.to_string()).collect();
        let mut doors: Vec<String> = s.design().parts.iter().filter(|p| p.ty == DOOR).filter_map(|p| if let Some(SettingValue::Text(t)) = setting_of(p, "door_stop") { Some(t.to_string()) } else { None }).collect();
        doors.sort();
        (made, doors)
    };
    let both = |a: &str, b: &str| {
        let mut l = vec![a.to_owned(), b.to_owned()];
        l.sort();
        (vec![a.to_owned(), b.to_owned()], l)
    };
    assert_eq!(stops(&s), both("Hold", "High"));
    let named = |s: &State, of: &str, to: &str| run(s, &format!(r#"[{{"op":"setRoom","args":["{}",{{"name":"{to}"}}]}}]"#, record(s, of).0));
    let s = named(&named(&s, "High", "Bridge"), "Low", "Cellar");
    assert_eq!(stops(&s), both("Hold", "Bridge"));
}

#[test]
fn a_ring_corridors_turn_is_its_own() {
    let s = made("drum", drum);
    let count = |s: &State| record(s, "Rim").1.parts.iter().filter(|p| p.job == OwnedJob::Walked && p.part.is_some()).count();
    assert_eq!(count(&s), 24, "15 degrees each");
    let wide = run(&s, &format!(r#"[{{"op":"setRoom","args":["{}",{{{}}}]}}]"#, record(&s, "Rim").0, RIM.replace(r#""pieces":null"#, r#""pieces":null,"turnDeg":30"#)));
    assert_eq!(count(&wide), 12, "30 degrees each");
    assert_eq!(sound(&wide).unwrap(), Vec::<String>::new());
}

/// Two rooms pitched 5 degrees, 12 ft apart along their own up, both Natural; and one that hangs on its side.
#[test]
fn a_natural_room_is_on_its_floor_by_its_stored_down_and_one_on_its_side_is_on_none() {
    let (c, s) = (5f64.to_radians().cos(), 5f64.to_radians().sin());
    let one = [rect("p1", [0.0, 0.0, 14.0, 12.0], 0.0, 9.0)];
    let made = after(&empty_ship().unwrap(), list(&[hull("[-80,-40,-40]", "[80,60,60]"), room("Low", &leaning(5.0, 0.0, 0.0, 0.0), &one), room("High", &leaning(5.0, 12.0 * s, 0.0, 12.0 * c), &one), room("Wall", &list_of(&standing([40.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0])), &one)])).unwrap();
    let [low, high] = ["Low", "High"].map(|n| walked(&made, n));
    let natural: Vec<String> = made.design().parts.iter().filter(|p| p.ty == ROOM_VOID).map(|p| format!(r#"{{"op":"setPartSettings","args":[{},{{"gravity":0}}]}}"#, p.id.0)).collect();
    let made = run(&State::new(made.design().clone(), Arc::new(Companion::default())), &format!("[{}]", natural.join(",")));
    // The game's own answer (void's up while the ship has gravity, OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.cpp:3664-3677).
    assert!([low, high].iter().all(|id| dot(&room_void_gravity_up(made.design(), *id).unwrap(), &[s, 0.0, c]) > 1.0 - 1e-9));
    let keys: Vec<Vec<String>> = room_floors(made.design(), made.companion()).unwrap().iter().map(|f| f.rooms.iter().map(ToString::to_string).collect()).collect();
    assert_eq!(keys, [vec![format!("read:{low}")], vec![format!("read:{high}")]]);
}

/// Two rooms of a ship made elsewhere, one over the other, with this much between the lower one's walked top and the upper's floor.
fn stacked(slab: f64) -> State {
    let s = after(&empty_ship().unwrap(), list(&[hull("[-40,-40,-10]", "[40,40,60]"), room("Low", &at(0.0, 0.0, 0.0), &[rect("p1", [0.0, 0.0, 14.0, 12.0], 0.0, 9.0)])])).unwrap();
    let walked = |s: &State, name: &str| -> PartId { record(s, name).1.parts.iter().find(|p| p.job == crate::companion::OwnedJob::Walked).and_then(|p| p.part).unwrap() };
    let top = crate::interior::extent::part_bounds(s.design().parts.held(walked(&s, "Low")).unwrap()).unwrap().max[2];
    let s = after(&s, list(&[room("High", &at(0.0, 0.0, 30.0), &[rect("p1", [0.0, 0.0, 14.0, 12.0], 0.0, 9.0)])])).unwrap();
    let id = walked(&s, "High");
    let s = State::new(s.design().clone(), Arc::new(Companion::default()));
    let by = top + slab - 30.0;
    run(&s, &format!(r#"[{{"op":"transformParts","args":[[{id}],[1,0,0,0,0,1,0,0,0,0,1,{by},0,0,0,1]]}}]"#))
}

#[test]
fn slabs_that_let_people_or_sight_through_are_named() {
    let ids = |s: &State| -> Vec<String> { crate::interior::checks::place_problems(s.design(), s.companion()).unwrap().into_iter().map(|p| p.id).collect() };
    assert_eq!(ids(&stacked(0.0)), ["floor-on-room-below"]);
    assert_eq!(ids(&stacked(-1.0)), ["rooms-overlap"]);
    // The two walked spaces alone, over a floor. Where they share a hair the game's fall goes on into the lower one (where they only touch it ends between them).
    // What stands in one corner below holds nobody up a step away.
    use crate::checks::problem::Weight;
    let s = stacked(-0.03);
    let bare: Vec<_> = s.design().parts.iter().filter(|p| p.ty == crate::format::part_types::ROOM_VOID).cloned().collect();
    let low = crate::interior::extent::part_bounds(&bare[0]).unwrap();
    let s = State::new(s.design().with_parts(s.design().parts.after(bare.into())), s.companion().clone());
    let barrier = |s: &State, lo: Vec3, hi: Vec3| run(s, &format!(r#"[{{"op":"addPartOfType","args":["Barrier",{{"faces":{{"shapes":[{{"shape":"box","args":[{lo:?},{hi:?}]}}]}}}}]}}]"#));
    let s = barrier(&s, [low.min[0] - 5.0, low.min[1] - 5.0, low.min[2] - 1.0], [low.max[0] + 5.0, low.max[1] + 5.0, low.min[2]]);
    let cabinet = |by: f64| barrier(&s, [low.min[0] - 0.5, low.min[1] - 0.5, low.min[2]], [low.min[0] + by, low.min[1] + by, low.max[2] - 2.0]);
    let told = |s: &State| crate::interior::checks::place_problems(s.design(), s.companion()).unwrap().into_iter().map(|p| (p.id, p.weight, p.far.map(|x| x.round()))).collect::<Vec<_>>();
    let is = |weight: Weight, far: f64| vec![("floor-on-room-below".to_owned(), Some(weight), Some(far))];
    assert_eq!([told(&s), told(&cabinet(2.0)), told(&cabinet(40.0))], [is(Weight::Breaks, 9.0), is(Weight::Breaks, 9.0), is(Weight::Detail, 2.0)]);
    assert!(ids(&stacked(1.0)).is_empty());
    let thin = stacked(0.79);
    assert_eq!(ids(&thin), ["floor-thin"]);
    let voids: Vec<PartId> = thin.design().parts.iter().filter(|p| p.ty == crate::format::part_types::ROOM_VOID).map(|p| p.id).collect();
    let kept = run(&thin, &format!(r#"[{{"op":"adoptRoom","args":[[{}]]}},{{"op":"layBarrierFloor","args":[{},{}]}}]"#, voids[1], voids[0], voids[1]));
    assert!(ids(&kept).is_empty(), "a barrier floor stops the sight: {:?}", ids(&kept));
    // It stays when an object of the room is made solid.
    let b = crate::interior::extent::part_bounds(kept.design().parts.held(voids[1]).unwrap()).unwrap();
    let mid = crate::vec3::mid(&b.min, &b.max);
    let s = run(&kept, &format!("[{}]", super::following::crate_at(mid, "")));
    let id = s.design().parts.iter().last().unwrap().id;
    let solid = run(&s, &format!(r#"[{{"op":"setSolid","args":[[{id}],"block"]}}]"#));
    assert!(ids(&solid).is_empty(), "the barrier floor went: {:?}", ids(&solid));
}

/// A corridor whose square end leans into a room has one corner in it, a piece too small for the lines a foot apart. Flush with the wall, it has none.
#[test]
fn a_corner_that_leans_into_a_room_is_a_place_they_share() {
    use crate::build::shapes::extrude;
    use crate::interior::slabs::{slab_between, Walk};
    let up = [0.0, 0.0, 1.0];
    let hall = Walk::new(vec![extrude(&[[-20.0, -15.0], [20.0, -15.0], [20.0, 15.0], [-20.0, 15.0]], 0.0, 9.0, None).unwrap()], up).unwrap();
    // 6 ft wide, its end's middle `out` feet off the hall's wall at x = 20.
    let shared = |degrees: f64, out: f64| {
        let (s, c) = degrees.to_radians().sin_cos();
        let plan = [[0.0, -3.0], [20.0, -3.0], [20.0, 3.0], [0.0, 3.0]].map(|[x, y]| [20.0 + out + c * x - s * y, s * x + c * y]);
        slab_between(&hall, &Walk::new(vec![extrude(&plan, 0.0, 9.0, None).unwrap()], up).unwrap(), 0.0).unwrap().map(|x| x.ft)
    };
    for lean in [20.0, -20.0] {
        assert!(shared(lean, 0.8).is_some_and(|ft| ft < -8.9), "a corner 0.2 ft in, at {lean}: {:?}", shared(lean, 0.8));
        assert!(shared(lean, 1.1).is_none(), "clear of the wall, at {lean}");
    }
    assert!(shared(0.0, 0.0).is_none(), "square against the wall");
}

/// Opening and listing sample ships changes no byte of them: every one in the folder `DRYDOCK_SAMPLES` names. The Linux machine shows
/// a cargo job none, so this is run on a PC that has them; without the folder, or with a named ship missing, it fails.
#[test]
#[ignore = "needs DRYDOCK_SAMPLES"]
fn listing_a_ship_changes_no_byte() {
    let folder = std::env::var("DRYDOCK_SAMPLES").expect("DRYDOCK_SAMPLES names the folder of sample ships; without it nothing was compared");
    let mut compared: Vec<String> = vec![];
    let files = std::fs::read_dir(&folder).unwrap_or_else(|e| panic!("no {folder}: {e}")).filter_map(|f| f.ok().map(|f| f.path()));
    for f in files.filter(|f| f.extension().is_some_and(|x| x.eq_ignore_ascii_case("soh"))) {
        let name = f.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let (data, _) = crate::format::container::unpack_file(&std::fs::read(&f).unwrap()).unwrap_or_else(|e| panic!("{name}: {}", e.message));
        let d = crate::format::design::decode_design(&data).unwrap_or_else(|e| panic!("{name}: {}", e.message));
        let s = State::new(d, Arc::new(Companion::default()));
        let before = bytes(&s).unwrap();
        let t = std::time::Instant::now();
        let rooms = crate::interior::read::room_list(s.design(), s.companion()).unwrap();
        let (listed, list) = (t.elapsed(), room_floors(s.design(), s.companion()).unwrap());
        eprintln!("{name}: {} rooms in {listed:?}, {} floors in {:?}", rooms.len(), list.len(), t.elapsed() - listed);
        assert!(bytes(&s).unwrap() == before, "{name}");
        compared.push(name);
    }
    for name in ["Normandy.SoH", "Lancer.SoH", "Regalia.SoH"] {
        assert!(compared.iter().any(|x| x == name), "no {name} in {folder}, so it wasn't compared");
    }
}
