// SPDX-License-Identifier: MIT
//! One case for each reason a joint comes apart, and one for each rule of what belongs to a room.

use super::kit::{also, at, door, gaps, links, made, moves, room, rooms, says, ship, two_rooms};
use super::{bytes, moved_off, sound, there_and_back};
use crate::companion::{GapReason, OwnedJob, Run, Space, Text};
use crate::format::parts::PartId;
use crate::interior::contents::{owners, room_contents, Why};
use crate::interior::follow::plan_follow;
use crate::interior::openings::size_of;
use crate::interior::runs::run_length;
use crate::model::edit::State;
use crate::model::mat4::Mat4;
use crate::vec3::Vec3;

const UP: Vec3 = [0.0, 0.0, 1.0];

pub(super) fn key(s: &State, name: &str) -> Text {
    rooms(s).rooms.iter().find(|(_, r)| r.name == *name).unwrap().0.clone()
}

fn long(s: &State) -> f64 {
    if let Space::Run(run) = &room(s, "Hallway").seen { run_length(run) } else { 0.0 }
}

/// A room moved, what that makes of the link at its door, and the ship whole again when it goes back.
fn comes_apart(s: &State, name: &str, by: Vec3, link: usize) -> Option<GapReason> {
    let there = also(s, &moves(name, by));
    let frame = room(&there, name).frame;
    let was = room(s, name).frame;
    assert!((0..3).all(|k| (frame[4 * k + 3] - was[4 * k + 3] - by[k]).abs() < 1e-9), "the move always happens");
    let back = also(&there, &moves(name, by.map(|x| -x)));
    assert!(gaps(&back).iter().all(Option::is_none), "moved back, it is joined again: {:?}", gaps(&back));
    gaps(&there)[link]
}

#[test]
fn each_reason_to_come_apart_has_its_case() {
    let s = two_rooms();
    assert_eq!(gaps(&s), [None; 2]);
    // Along the corridor it only grows.
    assert_eq!(comes_apart(&s, "East", [12.0, 0.0, 0.0], 1), None);
    assert!((long(&also(&s, &moves("East", [12.0, 0.0, 0.0]))) - 42.0).abs() < 1e-9);
    // What 32 bits make of a straight move is no move aside: no bend for it, and nothing too narrow.
    let straight = also(&s, &moves("East", [-20.0, 7e-6, 0.0]));
    assert_eq!(gaps(&straight)[1], None);
    assert!(matches!(&room(&straight, "Hallway").seen, Space::Run(r) if r.legs.len() == 1));
    assert_eq!(comes_apart(&s, "East", [0.0, 0.0, 3.0], 1), Some(GapReason::Height));
    assert_eq!(comes_apart(&s, "East", [-29.5, 0.0, 0.0], 1), Some(GapReason::TooShort));
    // What is too short, and by how much, is said: half a foot is left of a corridor of 30.
    let short = also(&s, &moves("East", [-29.5, 0.0, 0.0]));
    let said = crate::interior::checks::interior_problems(short.design(), short.companion()).unwrap().into_iter().find(|p| p.id == "rooms-gap").unwrap().detail;
    assert!(said.contains("leg 1 of Hallway") && !said.contains("inside the opening"), "{said}");
    assert_eq!(comes_apart(&s, "East", [-31.0, 0.0, 0.0], 1), Some(GapReason::TurnsBack));
    // Aside, it takes a jog; where that would leave its bends nearer each other than it is wide, it leans, until it is narrower than a door.
    // 10 ft long and 6.56 wide, it is 38 in wide 18.15 ft aside.
    assert_eq!(comes_apart(&s, "East", [0.0, 4.0, 0.0], 1), None);
    assert_eq!(comes_apart(&s, "East", [-20.0, 4.0, 0.0], 1), None);
    assert_eq!(comes_apart(&s, "East", [-20.0, 18.1, 0.0], 1), None);
    assert_eq!(comes_apart(&s, "East", [-20.0, 18.2, 0.0], 1), Some(GapReason::TooNarrow));
    assert_eq!(comes_apart(&s, "East", [140.0, 0.0, 0.0], 1), Some(GapReason::ThroughHull));
    let store = also(&s, &made("box", "Store", [12.0, 20.0, 10.0], &at([51.0, 3.0, 0.0])));
    assert_eq!(comes_apart(&store, "East", [45.0, 0.0, 0.0], 1), Some(GapReason::ThroughRoom));

    // A height is offered what takes it.
    let m = at([0.0, 0.0, 3.0]);
    let plan = plan_follow(s.design(), s.companion(), &[(key(&s, "East"), m)]).unwrap();
    assert_eq!(plan.gaps[0].offers.iter().map(|o| o.name()).collect::<Vec<_>>(), ["slope", "stairs", "ladder", "lift"]);

    // Two rooms wall to wall, with no corridor to stretch.
    let den = also(&also(&s, &made("box", "Den", [12.0, 16.0, 10.0], &at([-20.3, 0.0, 0.0]))), &joint("opening", "Den", "West", &door([-14.15, 0.0, 0.0], [-1.0, 0.0, 0.0], UP)));
    assert_eq!(comes_apart(&den, "Den", [0.0, 30.0, 0.0], 2), Some(GapReason::NotACorridor));

    let gone = also(&s, r#"{"op":"removeRoom","args":["$East"]}"#);
    assert_eq!(gaps(&gone), [None, Some(GapReason::FarEndGone)]);
    let no_wall = also(&s, &joint("opening", "West", "East", &door([15.0, 0.0, 0.0], [-1.0, 0.0, 0.0], UP)));
    assert_eq!(gaps(&no_wall)[2], Some(GapReason::NoWall));

    // The corridor's walls pushed aside by hand: they are the user's now, so it stays as it is.
    let walls = room(&s, "Hallway").parts.iter().find(|p| p.job == OwnedJob::Surfaces).and_then(|p| p.part).unwrap();
    let pushed = also(&s, &format!(r#"{{"op":"transformParts","args":[[{walls}],{:?}]}}"#, at([0.0, 0.0, 0.5])));
    assert_eq!(gaps(&also(&pushed, &moves("East", [12.0, 0.0, 0.0])))[1], Some(GapReason::Edited));
}

#[test]
fn two_rooms_and_a_corridor_moved_there_and_back() {
    assert_eq!(there_and_back(&two_rooms()).unwrap(), Vec::<String>::new());
}

/// A corridor 10 ft long whose far room went aside: one leg from door to door, flush with both, that people and crew get through. Farther
/// on it is what a move straight there makes, and back it is the run it was, to the bit.
#[test]
fn a_short_corridor_leans() {
    let short = also(&two_rooms(), &moves("East", [-20.0, 0.0, 0.0]));
    let run = |s: &State| if let Space::Run(run) = &room(s, "Hallway").seen { run.clone() } else { panic!("no corridor") };
    let gone = |by: Vec3| also(&short, &moves("East", by));
    for aside in [4.0, -10.0, 18.0] {
        let s = gone([0.0, aside, 0.0]);
        let r = run(&s);
        assert_eq!((gaps(&s), r.legs.len(), r.legs[0].facing), (vec![None; 2], 1, Some([1.0, 0.0])), "{aside} ft aside");
        assert_eq!(r.legs[0].id, run(&short).legs[0].id);
        assert_eq!(sound(&s).unwrap(), Vec::<String>::new(), "{aside} ft aside");
        assert!(room(&s, "Hallway").parts.iter().any(|p| p.job == OwnedJob::Walked) && links(&s).iter().all(|l| l.parts.iter().any(|p| p.job == OwnedJob::Path)), "a crew path through each door");
        let back = also(&s, &moves("East", [0.0, -aside, 0.0]));
        assert_eq!(run(&back), run(&short), "{aside} ft aside and back");
        assert_eq!(moved_off(&short, &back), None, "{aside} ft aside and back");
    }
    let (straight, by_steps) = (gone([0.0, 7.0, 0.0]), also(&gone([25.0, 5.0, 0.0]), &moves("East", [-25.0, 2.0, 0.0])));
    assert_eq!(run(&straight), run(&by_steps));
    // Kept as a file keeps it.
    let text = bytes(&straight).unwrap().1;
    let reread = |text: &str| crate::companion::index::read_companion(text, &Default::default()).companion;
    let read = reread(&text);
    let kept = read.rooms.as_ref().unwrap().rooms.values().find(|r| r.name == *"Hallway").unwrap().seen.clone();
    assert_eq!(kept, room(&straight, "Hallway").seen);
    assert_eq!(crate::companion::index::write_companion(&read, None), text);
    // One that doesn't lean says nothing of it, and is written as it was read.
    let plain = bytes(&short).unwrap().1;
    assert!(text.contains("facing") && !plain.contains("facing"));
    assert_eq!(crate::companion::index::write_companion(&reread(&plain), None), plain);
    // Made narrower by hand it still leans, and isn't said to run into the rooms at its doors.
    let narrow = run_text(&Run { width: 6.0, ..run(&straight) });
    let (edited, notes) = says(&straight, &format!(r#"{{"op":"editCorridor","args":["$Hallway",{narrow}]}}"#)).unwrap();
    assert_eq!((gaps(&edited), notes), (vec![None; 2], vec![]));
    assert_eq!(sound(&edited).unwrap(), Vec::<String>::new());
    assert_eq!(there_and_back(&straight).unwrap(), Vec::<String>::new());
}

/// A run of straight legs as an edit gives it.
fn run_text(r: &Run) -> String {
    let legs: Vec<String> = r.legs.iter().map(|l| format!(r#"{{"id":"{}","to":{:?}{}}}"#, l.id, l.to, l.facing.map_or(String::new(), |d| format!(r#","facing":{d:?}"#)))).collect();
    format!(r#"{{"start":{:?},"legs":[{}],"closed":false,"width":{:?},"height":{:?}}}"#, r.start, legs.join(","), r.width, r.height)
}

fn joint(kind: &str, from: &str, to: &str, place: &Mat4) -> String {
    format!(r#"{{"op":"addRoomLink","args":[{{"kind":"{kind}","from":"${from}","to":"${to}","at":{place:?},"outline":[{{"at":[-2,0]}},{{"at":[2,0]}},{{"at":[2,7]}},{{"at":[-2,7]}}]}}]}}"#)
}

/// A part added by an edit: the ship with it, and its number.
pub(super) fn with(s: &State, edit: &str) -> (State, PartId) {
    let now = also(s, edit);
    let new = now.design().parts.iter().map(|p| p.id).filter(|id| s.design().parts.held(*id).is_none()).max().expect("a new part");
    (now, new)
}

pub(super) fn crate_at(p: Vec3, group: &str) -> String {
    let (lo, hi) = (p.map(|x| x - 0.5), p.map(|x| x + 0.5));
    let opts = if group.is_empty() { String::new() } else { format!(r#",{{}},{{"group":"{group}"}}"#) };
    format!(r#"{{"op":"addPartOfType","args":["Mesh",{{"faces":{{"shapes":[{{"shape":"box","args":[{lo:?},{hi:?}]}}]}}}}{opts}]}}"#)
}

#[test]
fn each_rule_of_what_belongs_to_a_room_has_its_case() {
    let whose = |s: &State, id: PartId| owners(s.design(), s.companion()).unwrap().get(&id).map(|(k, why)| (rooms(s).rooms.get(k).unwrap().name.to_string(), *why));
    let is = |name: &str, why: Why| Some((name.to_owned(), why));
    let s = two_rooms();
    let walked = room(&s, "West").parts.iter().find(|p| p.job == OwnedJob::Walked).and_then(|p| p.part).unwrap();
    assert_eq!(whose(&s, walked), is("West", Why::Own));
    assert_eq!(whose(&s, links(&s)[0].part.unwrap()), is("West", Why::Wall), "a door goes with the first room of its joint");

    // In East by where they are; then given to West, and taken out of East.
    let (s, a) = with(&s, &crate_at([33.0, 5.0, 0.5], ""));
    let (s, b) = with(&s, &crate_at([33.0, -5.0, 0.5], ""));
    let (s, c) = with(&s, &crate_at([40.0, 5.0, 0.5], ""));
    assert_eq!([a, b, c].map(|id| whose(&s, id)), [is("East", Why::Inside), is("East", Why::Inside), is("East", Why::Inside)]);
    let s = also(&s, &format!(r#"{{"op":"setRoom","args":["$West",{{"belongs":{{"add":[{a}],"remove":[]}}}}]}}"#));
    let s = also(&s, &format!(r#"{{"op":"setRoom","args":["$East",{{"belongs":{{"add":[],"remove":[{b}]}}}}]}}"#));
    assert_eq!([a, b].map(|id| whose(&s, id)), [is("West", Why::Added), None]);

    // By its group, wherever it stands; and in a room within a room, the smaller one's.
    let (s, d) = with(&s, &crate_at([10.0, 40.0, 0.5], "West"));
    assert_eq!(whose(&s, d), is("West", Why::Group));
    let s = also(&s, &made("box", "Nook", [5.0, 5.0, 8.0], &at([40.0, 5.0, 0.0])));
    assert_eq!(whose(&s, c), is("Nook", Why::Inside));

    // A station with its set, and what is attached to a part of the room though it stands in none.
    let (s, e) = with(&s, r#"{"op":"addPartOfType","args":["StationHelm",{"at":[-9,3,4],"facing":[1,0,0]}]}"#);
    assert_eq!(whose(&s, e), is("West", Why::Set));
    let (s, f) = with(&s, r#"{"op":"addPartOfType","args":["StatusAlert",{"at":[-3,4,4],"facing":[0,-1,0]}]}"#);
    let s = also(&s, &format!(r#"{{"op":"attachUse","args":[{f},{a}]}}"#));
    let s = also(&s, &format!(r#"{{"op":"transformParts","args":[[{f}],{:?}]}}"#, at([0.0, 40.0, 0.0])));
    assert_eq!(whose(&s, f), is("West", Why::Attached));

    // All of it goes along, each thing once, and nothing else.
    let mine = room_contents(s.design(), s.companion(), &key(&s, "West")).unwrap();
    let (went, _) = says(&s, &moves("West", [0.0, -3.0, 0.0])).unwrap();
    let middle = |s: &State, id: PartId| crate::interior::extent::part_bounds(s.design().parts.held(id).unwrap()).map(|b| crate::interior::extent::middle_of(&b));
    for id in [a, d, e, f] {
        assert!(mine.iter().any(|x| x.part == id));
        let (p, q) = (middle(&s, id).unwrap(), middle(&went, id).unwrap());
        assert!((q[1] - p[1] + 3.0).abs() < 1e-9 && (q[0] - p[0]).abs() < 1e-9, "part {id} went {p:?} to {q:?}");
    }
    assert_eq!([b, c].map(|id| middle(&s, id)), [b, c].map(|id| middle(&went, id)));
}

/// A room 20 ft square and 10 high, its middle at an x, with a hallway out of its wall at y 10 that is `wide` and `high`.
fn hall_with_a_way(x: f64, wide: f64, high: f64) -> State {
    let way = format!(r#"{{"op":"addCorridor","args":[{{"run":{{"start":[0,10,0],"legs":[{{"id":"l1","to":[0,30,0]}}],"closed":false,"width":{wide:?},"height":{high:?}}},"name":"Way"}}]}}"#);
    ship([-60.0, -60.0, -20.0], [60.0, 60.0, 60.0], &[made("box", "Hall", [20.0, 20.0, 10.0], &at([x, 0.0, 0.0])), way])
}

/// Whether a room's joints say they came apart.
fn told_apart(notes: &[String]) -> bool {
    notes.iter().any(|n| n.starts_with("The connection between") && n.contains("came apart"))
}

/// How wide and how high the only joint is.
fn open_size(s: &State) -> [f64; 2] {
    size_of(&links(s)[0].outline)
}

/// A wall that goes a little past the hallway's end takes that much of the opening, as one that goes far does.
#[test]
fn a_hallway_stays_joined_however_little_a_wall_goes() {
    const LITTLE: [f64; 9] = [0.02, 0.04, 0.045, 0.05, 0.08, 0.1, 0.15, 0.2, 0.5];
    for wide in [4.0, 8.0, 16.0] {
        let s = hall_with_a_way(0.0, wide, 10.0);
        for by in LITTLE {
            for side in ["ceiling", "floor"] {
                let resize = |by: f64| format!(r#"{{"op":"resizeRoom","args":["$Hall","{side}",{by:?}]}}"#);
                let (less, notes) = says(&s, &resize(-by)).unwrap();
                let what = format!("a hallway {wide} ft wide, the {side} in by {by}");
                assert_eq!((gaps(&less), told_apart(&notes)), (vec![None], false), "{what}");
                assert!((open_size(&less)[1] - (10.0 - by)).abs() <= 0.051, "{what}: {:?}", open_size(&less));
                let back = also(&less, &resize(by));
                assert!(gaps(&back) == [None] && (open_size(&back)[1] - 10.0).abs() < 0.01, "{what}, and back: {:?}", open_size(&back));
            }
        }
    }
    // The wall beside it: the room's side is where the hallway's is.
    let s = hall_with_a_way(6.0, 8.0, 10.0);
    for by in LITTLE {
        let less = also(&s, &format!(r#"{{"op":"resizeRoom","args":["$Hall","p1.3",{:?}]}}"#, -by));
        assert!(gaps(&less) == [None] && (open_size(&less)[0] - (8.0 - by)).abs() <= 0.051, "the wall beside it in by {by}: {:?}", open_size(&less));
    }
    // Drawn a little higher than the room.
    for high in [10.04, 10.06, 10.1, 10.2, 10.5] {
        assert_eq!(gaps(&hall_with_a_way(0.0, 8.0, high)), [None], "drawn {high} ft high");
    }
}

/// The same for one that opens onto a platform at the room's wall, whose opening is in that wall.
#[test]
fn a_hallway_onto_a_platform_stays_joined() {
    let deck = made("box", "Deck", [20.0, 10.0, 5.0], &at([0.0, 5.0, 3.0])).replace(r#"{"name":"Deck"}"#, r#"{"name":"Deck","platform":{"in":"$Hall"}}"#);
    let way = r#"{"op":"addCorridor","args":[{"run":{"start":[0,10,3],"legs":[{"id":"l1","to":[0,30,3]}],"closed":false,"width":8,"height":10},"name":"Way"}]}"#.to_owned();
    let s = ship([-60.0, -60.0, -20.0], [60.0, 60.0, 60.0], &[made("box", "Hall", [20.0, 20.0, 13.0], &at([0.0; 3])), deck, way]);
    assert_eq!(gaps(&s), [None]);
    for by in [0.05, 0.1, 0.15, 0.5, 2.0] {
        assert_eq!(gaps(&also(&s, &format!(r#"{{"op":"resizeRoom","args":["$Hall","ceiling",{:?}]}}"#, -by))), [None], "the ceiling down by {by}");
    }
}

/// A door doesn't go along with the wall's top. Where that comes under it the two rooms are apart, and the step says so.
#[test]
fn a_door_too_high_for_its_wall_comes_apart_and_says_so() {
    let next = [made("box", "Hall", [20.0, 20.0, 10.0], &at([0.0; 3])), made("box", "Next", [20.0, 20.0, 10.0], &at([0.0, 20.0, 0.0]))];
    let s = ship([-60.0, -60.0, -20.0], [60.0, 60.0, 60.0], &[&next[..], &[joint("door", "Hall", "Next", &door([0.0, 10.0, 0.0], [0.0, -1.0, 0.0], UP))]].concat());
    assert_eq!(gaps(&s), [None]);
    // It is 7 ft high.
    let lower = |by: f64| format!(r#"{{"op":"resizeRoom","args":["$Hall","ceiling",{:?}]}}"#, -by);
    let shape = |high: f64| format!(r#"{{"op":"reshapeRoom","args":["$Hall",{{"starter":"box","size":[20,20,{high:?}],"frame":{:?}}}]}}"#, at([0.0; 3]));
    for (edit, stays) in [(lower(0.1), true), (lower(2.5), true), (lower(3.1), false), (lower(4.0), false), (shape(7.5), true), (shape(6.0), false)] {
        let (now, notes) = says(&s, &edit).unwrap();
        assert_eq!((gaps(&now), told_apart(&notes)), (vec![(!stays).then_some(GapReason::TooShort)], !stays), "{edit}: {notes:?}");
        assert_eq!(notes.iter().filter(|n| n.contains("came apart")).count(), usize::from(!stays), "said once: {notes:?}");
    }
}
