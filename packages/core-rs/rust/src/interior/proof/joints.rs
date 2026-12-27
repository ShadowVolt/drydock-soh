// SPDX-License-Identifier: MIT
//! Lane 4's proof rooms: joints, lifts, ladders, stairs and entrances. `sound` asks the record and the game's rules of each room;
//! `passes` asks the game's rules of the way through each link.

use super::rooms::{at, hull, rect, room};
use super::{after, edits_of, empty_ship, sound, there_and_back};
use crate::checks::diagnostics_pathing::{explain_route, RouteFailure};
use crate::companion::{GearIs, LinkEnd, OwnedJob, RoomLinkKind, Text};
use crate::format::errors::SohError;
use crate::geometry::movement::path_blocker;
use crate::geometry::paths::path_segment_ends;
use crate::geometry::state::landed_state;
use crate::geometry::voids::is_inside_void;
use crate::interior::bays::{bay_fit, BayTry, Craft, VehicleKind};
use crate::interior::checks_links::link_problems;
use crate::interior::checks_people::people_problems;
use crate::interior::entrances::INTO_HANGAR_FT;
use crate::interior::extent::part_bounds;
use crate::interior::lifts::CAR_FT;
use crate::interior::links::{rooms_of, walked_parts};
use crate::model::edit::State;
use crate::model::mat4::{multiply, Mat4};
use crate::model::settings::{setting_of, SettingValue};
use crate::vec3::Vec3;

/// What is wrong with the ways through the links: a gap; a crew path that is blocked with the doors open; one whose ends aren't in the
/// two rooms' own walked space.
pub(super) fn passes(s: &State) -> Result<Vec<String>, SohError> {
    let (d, e) = (s.design(), s.companion().rooms.clone().unwrap_or_default());
    let open = landed_state();
    let mut out = vec![];
    for (key, l) in e.links.iter().filter(|(_, l)| !l.planned) {
        if let Some(g) = &l.gap {
            out.push(format!("{key} is a gap: {:?} at {:.2?}", g.why, g.at));
            continue;
        }
        let paths = || l.parts.iter().filter(|p| p.job == OwnedJob::Path && p.key == "path").filter_map(|p| d.parts.held(p.part?));
        let hatch = matches!(l.kind, RoomLinkKind::Door | RoomLinkKind::Opening) && l.crew;
        if hatch && paths().count() != 1 {
            out.push(format!("{key} has {} crew paths", paths().count()));
        }
        for p in paths() {
            let Some(ends) = path_segment_ends(p)? else { continue };
            for [a, b] in [[ends[0], ends[1]], [ends[1], ends[0]]] {
                if let Some(x) = path_blocker(d, &a, &b, open)? {
                    out.push(format!("{key}: the way from {a:.2?} to {b:.2?} is blocked at {:.2?}", x.at));
                }
            }
            for (x, end) in l.ends.iter().zip(&ends) {
                let LinkEnd::Room { room, .. } = x else { continue };
                let Some(r) = e.rooms.get(room) else { continue };
                let mut held = false;
                for v in walked_parts(d, r) {
                    held = held || is_inside_void(d, &v, end, open)?;
                }
                if !held {
                    out.push(format!("{key}: its path ends at {end:.2?}, outside the walkable space of {}", r.name));
                }
            }
        }
    }
    Ok(out)
}

/// Edits one after another, each as it is sent. A room is named by "@" and its name, since keys are given out as they come.
pub(super) fn sent(s: &State, edits: &[String]) -> Result<State, SohError> {
    let mut s = s.clone();
    for e in edits {
        let mut e = e.clone();
        for (k, r) in s.companion().rooms.iter().flat_map(|e| e.rooms.iter()) {
            e = e.replace(&format!("\"@{}\"", r.name), &format!("\"{k}\""));
        }
        s = after(&s, edits_of(&format!("[{e}]")))?;
    }
    Ok(s)
}

fn proves(edits: &[String]) -> State {
    let ok = |r: Result<Vec<String>, SohError>| r.unwrap_or_else(|e| panic!("{}", e.message));
    let s = sent(&empty_ship().unwrap(), edits).unwrap_or_else(|e| panic!("{}", e.message));
    let mut faults = ok(sound(&s));
    faults.extend(ok(passes(&s)));
    faults.extend(ok(there_and_back(&s)));
    assert!(faults.is_empty(), "\n{}", faults.join("\n"));
    s
}

const LAY: &str = r#"[{"op":"layCrewPaths","args":[]}]"#;

/// Which rooms' doors crew can't get to from the first one, once crew paths are laid.
fn walks(s: &State) -> Result<Vec<String>, SohError> {
    let s = after(s, edits_of(LAY))?;
    let (d, e) = (s.design(), s.companion().rooms.clone().unwrap_or_default());
    let mut out = sound(&s)?;
    let mut ends: Vec<(Vec<Text>, Vec3)> = vec![];
    for (l, p) in e.links.values().filter(|l| l.crew).flat_map(|l| l.parts.iter().map(move |p| (l, p))).filter(|x| x.1.job == OwnedJob::Path) {
        let Some(p) = p.part.and_then(|id| d.parts.held(id)) else { continue };
        ends.extend(path_segment_ends(p)?.into_iter().flatten().map(|at| (rooms_of(l), at)));
    }
    // Of each lot of rooms that links join, from its first door.
    let mut lots: Vec<(Vec<Text>, Vec3)> = vec![];
    for (rooms, to) in &ends {
        let Some((_, from)) = lots.iter().find(|l| l.0.iter().any(|r| rooms.contains(r))).cloned() else {
            let mut lot = rooms.clone();
            while let Some(more) = e.links.values().map(|l| rooms_of(l)).find(|l| l.iter().any(|r| lot.contains(r)) && !l.iter().all(|r| lot.contains(r))) {
                lot.extend(more);
            }
            lots.push((lot, *to));
            continue;
        };
        let r = explain_route(d, &from, to, None)?;
        if !r.ok {
            out.push(format!("no route from {:.1?} to {to:.1?}: {}", from, match r.failure {
                Some(RouteFailure::NoPathEndInSight { text, .. } | RouteFailure::NoHullExit { text } | RouteFailure::SeparatePieces { text, .. }) => text,
                None => String::new(),
            }));
        }
    }
    Ok(out)
}

/// A place whose +z is the level direction (x, y) and whose +y is up.
pub(super) fn facing([x, y]: [f64; 2], [a, b, c]: [f64; 3]) -> String {
    format!("[{},0,{x},{a},{x},0,{y},{b},0,1,0,{c},0,0,0,1]", -y)
}

pub(super) fn standing(w: f64, h: f64) -> String {
    let x = w / 2.0;
    format!(r#"[{{"at":[-{x},0]}},{{"at":[{x},0]}},{{"at":[{x},{h}]}},{{"at":[-{x},{h}]}}]"#)
}

/// A door, opening or window between two rooms.
pub(super) fn joint(kind: &str, from: &str, to: &str, place: &str, outline: &str) -> String {
    format!(r#"{{"op":"addRoomLink","args":[{{"kind":"{kind}","from":"@{from}","to":"@{to}","at":{place},"outline":{outline}}}]}}"#)
}

/// A straight corridor along x with its floor's middle line from `from` over `long`.
fn corridor(name: &str, from: [f64; 3], long: f64, width: f64) -> String {
    let [x, y, z] = from;
    format!(
        r#"{{"op":"makeRoom","args":[{{"seen":{{"kind":"run","run":{{"start":[0,0,0],"legs":[{{"id":"l1","to":[{long},0,0]}}],"closed":false,"width":{width},"height":9.84}}}},"frame":{}}},{{"name":"{name}","corridor":true}}]}}"#,
        at(x, y, z)
    )
}

/// A cabin beside a corridor, half a foot of wall between, and a door through it.
pub(super) fn cabin_door() -> Vec<String> {
    vec![
        hull("[-50,-40,-8]", "[50,40,30]"),
        corridor("Corridor", [-30.0, 0.0, 0.0], 60.0, 7.0),
        room("Cabin", &at(-20.0, 4.0, 0.0), &[rect("p1", [-6.5, 0.0, 6.5, 16.0], 0.0, 10.0)]),
        joint("door", "Cabin", "Corridor", &facing([0.0, 1.0], [-20.0, 4.0, 0.0]), &standing(4.0, 7.5)),
    ]
}

#[test]
fn a_cabin_opens_onto_a_corridor() {
    proves(&cabin_door());
}

/// The plan's `plain` but for its dome (rooms.rs has that): a corridor with six side doors, an L-shaped mess, a hold of two floors with a
/// ladder, and a bay with a wide door whose floor is a lift car.
fn plain() -> Vec<String> {
    let ladder = r#"{"op":"addSteps","args":[{"kind":"ladder","from":{"room":"@Upper hold","at":[-32,-21,11.5]},"to":{"room":"@Lower hold","at":[-32,-21,0]}}]}"#;
    let bay = [
        rect("p1", [0.0, -12.0, 30.0, -4.0], 0.0, 16.0),
        rect("p2", [8.0, -28.0, 22.0, -12.0], 0.0, 16.0),
        rect("p3", [0.0, -28.0, 8.0, -12.0], 0.0, 16.0),
        rect("p4", [22.0, -28.0, 30.0, -12.0], 0.0, 16.0),
        rect("p5", [0.0, -34.0, 30.0, -28.0], 2.5, 16.0),
    ];
    let stop = |z: f64| format!(r#"{{"room":"@Bay","at":{}}}"#, at(15.0, -20.0, z));
    let one = |r: [f64; 4], z: f64, top: f64| [rect("p1", r, z, top)];
    let origin = at(0.0, 0.0, 0.0);
    let door = |of: &str, x: f64, side: f64, w: f64, h: f64| joint("door", of, "Corridor", &facing([0.0, side], [x, 4.0 * side, 0.0]), &standing(w, h));
    vec![
        hull("[-60,-50,-8]", "[60,50,40]"),
        corridor("Corridor", [-45.0, 0.0, 0.0], 90.0, 7.0),
        room("Cabin", &origin, &one([-42.0, 4.0, -29.0, 20.0], 0.0, 10.0)),
        room("Mess", &origin, &[rect("p1", [-26.0, 4.0, 0.0, 16.0], 0.0, 10.0), rect("p2", [-26.0, 16.0, -15.0, 31.0], 0.0, 10.0)]),
        room("Store", &origin, &one([4.0, 4.0, 18.0, 18.0], 0.0, 10.0)),
        room("Lower hold", &origin, &one([-42.0, -24.0, -22.0, -4.0], 0.0, 10.0)),
        room("Upper hold", &at(0.0, 0.0, 11.5), &one([-42.0, -24.0, -22.0, -4.0], 0.0, 9.0)),
        room("Bunks", &origin, &one([-18.0, -18.0, -4.0, -4.0], 0.0, 10.0)),
        room("Bay", &origin, &bay),
        door("Cabin", -36.0, 1.0, 4.0, 7.5),
        door("Mess", -14.0, 1.0, 5.0, 7.5),
        door("Store", 11.0, 1.0, 4.0, 7.5),
        door("Lower hold", -28.0, -1.0, 6.0, 8.0),
        door("Bunks", -11.0, -1.0, 4.0, 7.5),
        door("Bay", 15.0, -1.0, 14.0, 9.0),
        ladder.to_owned(),
        format!(r#"{{"op":"addLiftLink","args":[{{"stops":[{},{}],"car":{{"room":"@Bay","piece":"p2"}}}}]}}"#, stop(0.0), stop(2.5)),
    ]
}

#[test]
fn six_side_doors_a_ladder_and_a_floor_that_rises() {
    let s = proves(&plain());
    let faults = walks(&s).unwrap_or_else(|e| panic!("{}", e.message));
    assert!(faults.is_empty(), "with crew paths:\n{}", faults.join("\n"));
}

pub(super) fn list_of(m: &Mat4) -> String {
    format!("[{}]", m.map(|x| x.to_string()).join(","))
}

/// A place from its three axes and where it is.
fn frame(x: Vec3, y: Vec3, z: Vec3, at: Vec3) -> Mat4 {
    [x[0], y[0], z[0], at[0], x[1], y[1], z[1], at[1], x[2], y[2], z[2], at[2], 0.0, 0.0, 0.0, 1.0]
}

/// A lift's stop at the west wall of a piece that begins at `x`, in a room's frame: the car stands before it, its front at the wall.
pub(super) fn stop_west(of: &str, room: &Mat4, x: f64, y: f64, z: f64) -> String {
    let car = frame([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [x - 0.3 - CAR_FT[1] / 2.0, y, z]);
    format!(r#"{{"room":"@{of}","at":{}}}"#, list_of(&multiply(room, &car)))
}

/// The plan's `shaft`: a shaft 24 ft wide and 40 high with three catwalks crossing in it, a ladder to the first, and a lift beside it from a
/// lobby to a room that leans 20 degrees.
fn shaft() -> Vec<String> {
    // Each cell of the shaft's plan, with the open heights a catwalk half a foot thick leaves over it.
    let (cuts, walks) = ([0.0, 9.0, 15.0, 24.0], [12.0, 22.0, 32.0]);
    let mut pieces = vec![];
    for i in 0..3 {
        for j in 0..3 {
            let over: Vec<f64> = walks.iter().enumerate().filter(|(k, _)| if k % 2 == 0 { j == 1 } else { i == 1 }).map(|(_, z)| *z).collect();
            for k in 0..=over.len() {
                let (z, top) = (if k == 0 { 0.0 } else { over[k - 1] }, over.get(k).map_or(40.0, |z| z - 0.5));
                pieces.push(rect(&format!("p{}", pieces.len() + 1), [cuts[i], cuts[j], cuts[i + 1], cuts[j + 1]], z, top));
            }
        }
    }
    let (c, s) = (20f64.to_radians().cos(), 20f64.to_radians().sin());
    let lobby = frame([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [40.0, 0.0, 0.0]);
    let leaning = frame([1.0, 0.0, 0.0], [0.0, c, s], [0.0, -s, c], [40.0, 0.0, 28.0]);
    vec![
        hull("[-10,-30,-10]", "[70,50,60]"),
        room("Shaft", &at(0.0, 0.0, 0.0), &pieces),
        room("Lobby", &list_of(&lobby), &[rect("p1", [0.0, -7.0, 14.0, 7.0], 0.0, 10.0)]),
        room("Lookout", &list_of(&leaning), &[rect("p1", [0.0, -7.0, 14.0, 7.0], 0.0, 10.0)]),
        r#"{"op":"addSteps","args":[{"kind":"ladder","from":{"room":"@Shaft","at":[4,8,0]},"to":{"room":"@Shaft","at":[4,11,12]}}]}"#.to_owned(),
        format!(r#"{{"op":"addLiftLink","args":[{{"stops":[{},{}]}}]}}"#, stop_west("Lobby", &lobby, 0.0, 0.0, 0.0), stop_west("Lookout", &leaning, 0.0, 0.0, 0.0)),
    ]
}

#[test]
fn a_shaft_with_catwalks_a_ladder_and_a_lift_that_tilts() {
    proves(&shaft());
}

/// The plan's `wheel`: a closed ring whose floor faces the rim, three rooms beside it, a weightless hub, and a lift from hub to rim.
fn wheel() -> Vec<String> {
    const R: f64 = 60.0;
    let out = r#"{"kind":"line","at":[0,0,0],"along":[0,0,1],"to":"out"}"#;
    let ring = format!(
        r#"{{"op":"makeRoom","args":[{{"seen":{{"kind":"run","run":{{"start":[{R},0,0],"legs":[{{"id":"l1","to":[-{R},0,0],"bulge":1}},{{"id":"l2","to":[{R},0,0],"bulge":1}}],"closed":true,"width":8,"height":10,"down":{out}}}}}}},{{"name":"Ring","corridor":true,"gravity":[{{"mode":"on","down":{out},"middle":"nobody","pieces":null}}]}}]}}"#
    );
    let mut all = vec![hull("[-80,-80,-30]", "[80,80,40]"), ring];
    let mut doors = vec![];
    let mut rim = String::new();
    for (i, turn) in [0.0f64, 120.0, 240.0].into_iter().enumerate() {
        // +z in to the hub, +y along the wheel's own axis.
        let (c, s) = (turn.to_radians().cos(), turn.to_radians().sin());
        let (up, axis) = ([-c, -s, 0.0], [0.0, 0.0, 1.0]);
        let x = [-s, c, 0.0].map(|v: f64| -v);
        let f = frame(x, axis, up, [R * c, R * s, 0.0]);
        all.push(format!(
            r#"{{"op":"makeRoom","args":[{{"seen":{{"kind":"pieces","pieces":[{}]}},"frame":{}}},{{"name":"Rim {}","gravity":[{{"mode":"on","down":{{"kind":"flat","dir":[0,0,-1]}},"middle":"nobody","pieces":null}}]}}]}}"#,
            rect("p1", [-6.0, 4.5, 6.0, 18.0], 0.0, 10.0),
            list_of(&f),
            i + 1
        ));
        // Its +z into the room, its +y up in it.
        let place = multiply(&f, &frame([-1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0], [0.0, 4.5, 0.0]));
        doors.push(joint("door", &format!("Rim {}", i + 1), "Ring", &list_of(&place), &standing(4.0, 7.5)));
        if i == 0 {
            // At the room's far wall, facing back into it.
            let car = frame([0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 18.3 + CAR_FT[1] / 2.0, 0.0]);
            rim = format!(r#"{{"room":"@Rim 1","at":{}}}"#, list_of(&multiply(&f, &car)));
        }
    }
    all.push(format!(r#"{{"op":"makeRoom","args":[{{"starter":"round","size":[24,24,16],"frame":{}}},{{"name":"Hub","gravity":[{{"mode":"none","down":{{"kind":"floor"}},"middle":"nobody","pieces":null}}]}}]}}"#, at(0.0, 0.0, 0.0)));
    all.extend(doors);
    let hub = stop_west("Hub", &frame([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [0.0; 3]), -12.0, 0.0, 0.0);
    all.push(format!(r#"{{"op":"addLiftLink","args":[{{"stops":[{hub},{rim}]}}]}}"#));
    all
}

#[test]
fn a_wheel_with_three_rooms_a_hub_and_a_lift() {
    proves(&wheel());
}

pub(super) const IDENTITY: Mat4 = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];

/// A place in a wall square to x, at y 0 on the floor, its +z along x.
pub(super) fn across(x: f64) -> Mat4 {
    frame([0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [x, 0.0, 0.0])
}

/// Turned over about x: its up is the ship's down.
fn head_down(x: f64, y: f64, z: f64) -> Mat4 {
    frame([1.0, 0.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, -1.0], [x, y, z])
}

/// The plan's `flip`: two cabins head to head across a slab of 1 ft with a ladder through it, and a pair of rooms whose up is the ship's down,
/// joined to the first cabin by a lift whose stop there is turned over.
fn flip() -> Vec<String> {
    let under = head_down(40.0, 0.0, 30.0);
    vec![
        hull("[-30,-30,-10]", "[80,30,45]"),
        room("Cabin", &list_of(&IDENTITY), &[rect("p1", [0.0, -6.0, 14.0, 6.0], 0.0, 9.0)]),
        room("Attic", &list_of(&head_down(0.0, 0.0, 19.0)), &[rect("p1", [0.0, -6.0, 14.0, 6.0], 0.0, 9.0)]),
        room("Under one", &list_of(&under), &[rect("p1", [0.0, -6.0, 12.0, 6.0], 0.0, 9.0)]),
        room("Under two", &list_of(&under), &[rect("p1", [12.5, -6.0, 26.0, 6.0], 0.0, 9.0)]),
        joint("door", "Under two", "Under one", &list_of(&multiply(&under, &across(12.5))), &standing(4.0, 7.5)),
        r#"{"op":"addSteps","args":[{"kind":"ladder","from":{"room":"@Attic","at":[10,3.5,19]},"to":{"room":"@Cabin","at":[10,3.5,0]}}]}"#.to_owned(),
        format!(r#"{{"op":"addLiftLink","args":[{{"stops":[{},{}],"crew":true}}]}}"#, stop_west("Cabin", &IDENTITY, 0.0, 0.0, 0.0), stop_west("Under one", &under, 0.0, 0.0, 0.0)),
    ]
}

#[test]
fn cabins_head_to_head_and_two_rooms_upside_down() {
    proves(&flip());
}

/// A deck over a room that hangs head down from the same slab: down turns over between the two floors, so nothing climbs from one to the other.
#[test]
fn floors_back_to_back_get_a_lift_and_no_steps() {
    let under = head_down(0.0, 0.0, 0.0);
    let two = [
        hull("[-60,-60,-60]", "[60,60,60]"),
        room("Deck", &at(0.0, 0.0, 8.0), &[rect("p1", [-20.0, -20.0, 20.0, 20.0], 0.0, 10.0)]),
        room("Dome", &list_of(&under), &[rect("p1", [-20.0, -20.0, 20.0, 20.0], 0.0, 30.0)]),
    ];
    let s = sent(&empty_ship().unwrap(), &two).unwrap_or_else(|e| panic!("{}", e.message));
    for kind in ["stairs", "slope", "ladder"] {
        let x = if kind == "ladder" { 0.0 } else { 12.0 };
        let (deck, dome) = (format!(r#"{{"room":"@Deck","at":[{x},0,8]}}"#), r#"{"room":"@Dome","at":[0,0,0]}"#.to_owned());
        for (from, to, names) in [(&deck, &dome, "Deck and Dome"), (&dome, &deck, "Dome and Deck")] {
            let Err(why) = sent(&s, &[format!(r#"{{"op":"addSteps","args":[{{"kind":"{kind}","from":{from},"to":{to}}}]}}"#)]) else { panic!("{kind}, {names}: made") };
            assert!(why.message.contains(names) && why.message.contains("back to back"), "{kind}: {}", why.message);
        }
    }
    let stop = |of: &str, m: &Mat4| format!(r#"{{"room":"@{of}","at":{}}}"#, list_of(m));
    let lift = format!(r#"{{"op":"addLiftLink","args":[{{"stops":[{},{}]}}]}}"#, stop("Deck", &frame([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [0.0, 0.0, 8.0])), stop("Dome", &under));
    let s = sent(&s, &[lift]).unwrap_or_else(|e| panic!("{}", e.message));
    let l = s.companion().rooms.as_ref().unwrap().links.values().next().unwrap().clone();
    assert!(l.kind == RoomLinkKind::Lift && l.gap.is_none() && l.part.is_some());
}

/// The plan's `wing`: a room pitched down 30 degrees, a corridor from a level hall to it, and between two floors a room of four tiers, with stairs from its foot to the upper hall.
fn wing() -> Vec<String> {
    let (c, s) = (30f64.to_radians().cos(), 30f64.to_radians().sin());
    let pitched = frame([c, 0.0, -s], [0.0, 1.0, 0.0], [s, 0.0, c], [30.0 + 20.0 * c, 0.0, -20.0 * s]);
    let run = format!(
        r#"{{"op":"makeRoom","args":[{{"seen":{{"kind":"run","run":{{"start":[0,0,0],"legs":[{{"id":"l1","to":[10,0,0]}},{{"id":"l2","to":[{},0,{}]}}],"closed":false,"width":7,"height":9.84}}}},"frame":{}}},{{"name":"Neck","corridor":true}}]}}"#,
        10.0 + 20.0 * c,
        -20.0 * s,
        at(20.0, 0.0, 0.0)
    );
    // The tiers climb along -x, 1.64 ft at each 5 ft.
    let tiers: Vec<String> = (0..4).map(|k| (f64::from(k), format!("p{}", k + 1))).map(|(k, id)| rect(&id, [-40.0 - 5.0 * (k + 1.0), 12.0, -40.0 - 5.0 * k, 32.0], 1.64 * k, 16.0)).collect();
    vec![
        hull("[-90,-40,-60]", "[100,60,50]"),
        room("Hall", &at(0.0, 0.0, 0.0), &[rect("p1", [-20.0, -10.0, 19.5, 10.0], 0.0, 12.0)]),
        run,
        room("Wing room", &list_of(&pitched), &[rect("p1", [0.5, -8.0, 18.0, 8.0], 0.0, 9.0)]),
        room("Theater", &at(0.0, 0.0, 0.0), &tiers),
        room("Upper hall", &at(0.0, 0.0, 6.56), &[rect("p1", [-80.0, 12.0, -60.5, 32.0], 0.0, 10.0)]),
        joint("door", "Hall", "Neck", &facing([-1.0, 0.0], [19.5, 0.0, 0.0]), &standing(4.0, 7.5)),
        joint("opening", "Wing room", "Neck", &list_of(&multiply(&pitched, &frame([0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.5, 0.0, 0.0]))), &standing(5.0, 7.0)),
        // Its sill at the upper hall's floor, a riser over the top tier.
        joint("opening", "Upper hall", "Theater", &facing([-1.0, 0.0], [-60.5, 22.0, 6.56]), &standing(5.0, 7.5)),
        r#"{"op":"addSteps","args":[{"kind":"stairs","from":{"room":"@Theater","at":[-41,14,0]},"to":{"room":"@Theater","at":[-55.5,14,4.92]}}]}"#.to_owned(),
    ]
}

#[test]
fn a_wing_pitched_down_and_tiers_between_two_floors() {
    let s = proves(&wing());
    // Seats on three of the tiers, looking down to the foot: crew paths reach each, and the doors.
    let seat = |k: f64| format!(r#"{{"op":"addUse","args":["@Theater",{{"kind":"seat","type":"StationNavigator","place":{{"at":[{},26,{}],"facing":[1,0,0],"posture":"Sit"}}}}]}}"#, -42.5 - 5.0 * k, 1.64 * k);
    let s = sent(&s, &[1.0, 2.0, 3.0].map(seat)).unwrap_or_else(|e| panic!("{}", e.message));
    let faults = walks(&s).unwrap_or_else(|e| panic!("{}", e.message));
    assert!(faults.is_empty(), "with crew paths:\n{}", faults.join("\n"));
    let laid = after(&s, edits_of(LAY)).unwrap_or_else(|e| panic!("{}", e.message));
    assert_eq!(people_problems(laid.design(), laid.companion()).unwrap().iter().map(|p| format!("{} {}", p.id, p.detail)).collect::<Vec<_>>(), Vec::<String>::new());
}

/// The plan's `colony`: a ring of 795 m radius and 1,600 m long in hull tiles of 15 degrees by 100 m, three rooms by the rim, a lift from the rim
/// to the hub, and on the far side ten rooms to look at, at a tenth of their size.
fn colony() -> Vec<String> {
    const M: f64 = crate::format::units::FEET_PER_METER;
    let r = 795.0 * M;
    let near = (r + 1.0) / 7.5f64.to_radians().cos();
    let point = |deg: f64, radius: f64, z: f64| {
        let t = deg.to_radians();
        format!("[{},{},{z}]", radius * t.cos(), radius * t.sin())
    };
    let mut all: Vec<String> = vec![];
    for i in 0..24 {
        for k in 0..16 {
            let (a, b) = (15.0 * f64::from(i) - 7.5, 15.0 * f64::from(i) + 7.5);
            let (z0, z1) = ((f64::from(k) * 100.0 - 800.0) * M, (f64::from(k + 1) * 100.0 - 800.0) * M);
            // The middle of a tile is its nearest to the axis: there the rooms stand.
            let v: Vec<String> = [z0, z1].iter().flat_map(|z| [point(a, near, *z), point(a, near + 10.0, *z), point(b, near + 10.0, *z), point(b, near, *z)]).collect();
            all.push(format!(r#"{{"op":"addPartOfType","args":["Hull",{{"faces":{{"shapes":[{{"shape":"mesh","args":[[{}],[[0,3,2,1],[4,5,6,7],[0,1,5,4],[1,2,6,5],[2,3,7,6],[3,0,4,7]]]}}]}}}}]}}"#, v.join(",")));
        }
    }
    let rim = |deg: f64, z: f64, radius: f64| {
        let (c, s) = (deg.to_radians().cos(), deg.to_radians().sin());
        frame([s, -c, 0.0], [0.0, 0.0, 1.0], [-c, -s, 0.0], [radius * c, radius * s, z])
    };
    for (i, z) in [0.0, 200.0, 400.0].into_iter().enumerate() {
        all.push(room(&format!("Rim {}", i + 1), &list_of(&rim(0.0, z, r)), &[rect("p1", [-20.0, -20.0, 20.0, 20.0], 0.0, 12.0)]).replace(r#"{"name":"#, &format!(r#"{{"gravity":[{{"mode":"on","down":{{"kind":"line","at":[0,0,{r}],"along":[0,1,0],"to":"out"}},"middle":"nobody","pieces":null}}],"name":"#)));
    }
    all.push(room("Hub", &at(0.0, 0.0, 0.0), &[rect("p1", [0.0, -12.0, 24.0, 12.0], 0.0, 12.0)]));
    for i in 0..10 {
        let f = list_of(&rim(180.0, f64::from(i) * 8.0, r - 1.0));
        all.push(format!(r#"{{"op":"makeRoom","args":[{{"seen":{{"kind":"pieces","pieces":[{}]}},"walked":null,"frame":{f}}},{{"name":"Far {}"}}]}}"#, rect("p1", [0.0, -2.0, 4.0, 2.0], 0.0, 1.2), i + 1));
    }
    all.push(format!(r#"{{"op":"addLiftLink","args":[{{"stops":[{},{}]}}]}}"#, stop_west("Rim 1", &rim(0.0, 0.0, r), -20.0, 0.0, 0.0), stop_west("Hub", &IDENTITY, 0.0, 0.0, 0.0)));
    all
}

#[test]
fn a_colony_of_795_m_with_a_lift_to_its_hub() {
    proves(&colony());
}

/// The plan's `hangar` as far as its ships' door: a carrier with a wide door at the bottom of a recess in its side.
pub(super) fn hangar() -> Vec<String> {
    vec![
        // The recess is a pocket in one hull part: a part is solid where all three of its own outlines hold a place (OpenShoresMain@063e763
        // src/lib/data/designs/auscparts.cpp:5355-5365), so a recess open above, or one that another part roofs, is open space already.
        hull("[-60,-60,-10]", "[60,60,54]"),
        r#"{"op":"cutPart","args":[1,{"faces":{"shapes":[{"shape":"box","args":[[-20,-61,-6],[20,-45,40]]}]}},{"mode":"pocket"}]}"#.to_owned(),
        room("Hangar", &at(0.0, 0.0, 0.0), &[rect("p1", [-25.0, -44.0, 25.0, 20.0], 0.0, 24.0)]),
        format!(r#"{{"op":"addEntrance","args":[{{"room":"@Hangar","at":{},"outline":{}}},{{"by":"none","hangar":{{}}}}]}}"#, facing([0.0, 1.0], [0.0, -44.5, 0.0]), standing(30.0, 18.0)),
    ]
}

#[test]
fn a_recessed_hangar_door_opens_from_inside() {
    let s = proves(&hangar());
    let e = s.companion().rooms.clone().unwrap();
    let l = e.links.values().next().unwrap();
    let d = s.design();
    let door = d.parts.held(l.part.unwrap()).unwrap();
    assert_eq!(setting_of(door, "door_remote_ship"), Some(&SettingValue::Bool(true)));
    let part = |job: OwnedJob, key: &str| d.parts.held(l.parts.iter().find(|p| p.job == job && *p.key.to_string() == *key).unwrap().part.unwrap()).unwrap();
    let ends = path_segment_ends(part(OwnedJob::Path, "path")).unwrap().unwrap();
    assert!(ends.iter().any(|p| (-44.0 + INTO_HANGAR_FT - 0.1..-44.0 + INTO_HANGAR_FT + 2.0).contains(&p[1])), "2 m into the walked hangar: {ends:?}");
    let lane = part_bounds(part(OwnedJob::Doorway, "outside")).unwrap();
    assert!(lane.min[1] < -60.0, "out of the recess: {lane:?}");
    assert_eq!(link_problems(d, s.companion()).unwrap().iter().map(|p| &*p.id).collect::<Vec<_>>(), Vec::<&str>::new());
}

/// Beside it a vehicle bay: two launchers, each before a door of its own, a runway, two space spots and a ground spot.
fn vehicle_bay() -> Vec<String> {
    let put = |kind: &str, ty: &str, at: Vec3| format!(r#"{{"op":"addUse","args":["@Vehicles",{{"kind":"{kind}","type":"{ty}","place":{{"at":{at:?},"facing":[0,1,0],"posture":"Stand"}}}}]}}"#);
    let door = |x: f64| format!(r#"{{"op":"addEntrance","args":[{{"room":"@Vehicles","at":{},"outline":{}}},{{"by":"none"}}]}}"#, facing([0.0, -1.0], [x, 58.5, 0.0]), standing(16.0, 12.0));
    vec![
        room("Vehicles", &at(0.0, 0.0, 0.0), &[rect("p1", [-50.0, 24.0, 50.0, 58.0], 0.0, 16.0)]),
        put("launcher", "SpaceVehicleLauncher", [-12.0, 40.0, 4.0]),
        put("launcher", "SpaceVehicleLauncher", [12.0, 40.0, 4.0]),
        door(-12.0),
        door(12.0),
        put("runway", "SpaceVehicleLandingSystem", [0.0, 40.0, 4.0]),
        put("parking", "SpaceVehicleParkingSpot", [-32.0, 40.0, 0.1]),
        put("parking", "SpaceVehicleParkingSpot", [32.0, 40.0, 0.1]),
        put("parking", "GroundVehicleParkingSpot", [0.0, 30.0, 0.1]),
    ]
}

/// A small ship on four legs that fold: a hull as wide as said, 30 ft long and 10 high.
fn lander(wide: f64) -> State {
    let x = wide / 2.0;
    let leg = |x: f64, y: f64| format!(r#"{{"op":"addLandingGear","args":[{{"shapes":[{{"shape":"box","args":[[{},{},-8],[{},{},-5]]}}]}}]}}"#, x - 0.5, y - 0.5, x + 0.5, y + 0.5);
    let all = [hull(&format!("[-{x},-15,-5]"), &format!("[{x},15,5]")), leg(-6.0, -10.0), leg(6.0, -10.0), leg(-6.0, 10.0), leg(6.0, 10.0)];
    sent(&empty_ship().unwrap(), &all).unwrap_or_else(|e| panic!("{}", e.message))
}

/// A low bay found in a ship, its longer side along x and no door known: a craft faces along it, and a vehicle's unknown height isn't held
/// against it.
#[test]
fn a_craft_faces_along_a_bay_without_a_door() {
    let s = proves(&[hull("[-60,-40,-8]", "[60,40,30]"), room("Bay", &at(0.0, 0.0, 0.0), &[rect("p1", [-45.0, -25.0, 45.0, 25.0], 0.0, 22.0)])]);
    let key = s.companion().rooms.as_ref().unwrap().rooms.iter().next().unwrap().0.clone();
    for craft in [Craft::Vehicle(VehicleKind::Space), Craft::Box([20.0, 60.0, 10.0])] {
        let f = bay_fit(s.design(), s.companion(), &key, &craft, &BayTry::default()).unwrap();
        let m = f.rest.unwrap();
        assert!((m[1].abs() - 1.0).abs() < 1e-9 && m[5].abs() < 1e-9, "its +y lies along the ship's x: {m:?}");
        assert!(f.game.joins && f.game.rests && f.hull.clear, "{:?}, {:?}", f.game.why.iter().map(|w| w.name()).collect::<Vec<_>>(), f.hull.hits);
    }
}

#[test]
fn a_carrier_takes_a_small_ship_and_vehicles_and_not_a_wide_one() {
    let s = proves(&[hangar(), vehicle_bay()].concat());
    let (d, c) = (s.design(), s.companion());
    let key = |name: &str| c.rooms.as_ref().unwrap().rooms.iter().find(|(_, r)| *r.name.to_string() == *name).unwrap().0.clone();
    let tries = |wide: f64, gear: GearIs| bay_fit(d, c, &key("Hangar"), &Craft::Ship { design: lander(wide).design().clone(), gear }, &BayTry::default()).unwrap_or_else(|e| panic!("{}", e.message));
    // Its pivot stands on the legs when they are down, and on the hull's own belly when they aren't.
    for (gear, over) in [(GearIs::Extended, 8.0), (GearIs::Retracted, 5.0)] {
        let f = tries(20.0, gear);
        assert!(f.game.joins && f.game.rests && f.game.moors == Some(true) && f.hull.clear, "{gear:?}: {:?}, tightest {} at {:?} by {:?}", f.game.why.iter().map(|w| w.name()).collect::<Vec<_>>(), f.hull.tightest_ft, f.hull.at, f.hull.hits);
        assert!((f.game.pivot_ft.unwrap() - over).abs() < 0.3, "{gear:?}: {:?}", f.game.pivot_ft);
        let f = tries(36.0, gear);
        assert!(f.game.joins && f.game.rests && !f.hull.clear, "{gear:?}: wider than the door, only its middle gets in: joins {}, rests {}, clear {}, {:?}, pivot {:?}, way {:?}", f.game.joins, f.game.rests, f.hull.clear, f.game.why.iter().map(|w| w.name()).collect::<Vec<_>>(), f.game.pivot_ft, f.way);
    }
    let f = bay_fit(d, c, &key("Vehicles"), &Craft::Vehicle(VehicleKind::Ground), &BayTry::default()).unwrap();
    let m = crate::format::units::FEET_PER_METER;
    assert!(f.size.iter().zip([6.0 * m, 12.0 * m, 2.0 * m]).all(|(a, b)| (a - b).abs() < 1e-9), "as wide, long and high as it is tried: {:?}", f.size);
    assert!(f.game.joins && f.game.rests && f.game.pivot_ft.is_none() && f.game.why.iter().map(|w| w.name()).collect::<Vec<_>>() == ["height-not-known"]);
    assert!(f.launch_clear.len() == 2 && f.launch_clear.iter().all(|l| l.1), "{:?}", f.launch_clear);
    assert_eq!(people_problems(d, c).unwrap().iter().map(|p| format!("{} {}", p.id, p.detail)).collect::<Vec<_>>(), Vec::<String>::new());
}
