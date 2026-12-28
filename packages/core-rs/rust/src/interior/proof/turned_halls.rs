// SPDX-License-Identifier: MIT
//! Hallways between an upright room and one whose down goes another way, turning on the way there: both ends are open, nothing is wrong with them, and people walk them from floor to
//! floor and back (interior/corridors.rs, route.rs `crossed`, checks_curves.rs, gravity.rs `slices`).

use super::kit::{also, axes, gaps, links, made, room, says, ship};
use super::{after, edits_of, sound};
use crate::checks::delta::check_delta;
use crate::checks::diagnostics_pathing::pathing_diagnostics;
use crate::companion::{OwnedJob, Space};
use crate::format::parts::PartId;
use crate::geometry::state::flight_state;
use crate::interior::checks_curves::patch_problems;
use crate::interior::runs::{run_length, run_place};
use crate::interior::walker::{walk_toward, WalkEnd};
use crate::model::edit::State;
use crate::model::mat4::{apply_point, multiply};
use crate::vec3::{add_scaled, cross, lerp, Vec3};

const X: Vec3 = [1.0, 0.0, 0.0];
/// Half the height of the rooms, which stand and hang round one line.
const HALF: f64 = 7.0;

/// Up in a section turned by so many degrees, clockwise to who goes along x.
fn up_at(deg: f64) -> Vec3 {
    let whole = |x: f64| (x * 1e12).round() / 1e12 + 0.0;
    [0.0, whole(-deg.to_radians().sin()), whole(deg.to_radians().cos())]
}

/// The two rooms, 100 ft apart along x from 0, and round them a hull.
fn rooms(deg: f64) -> State {
    let up = up_at(deg);
    let floor = |at: f64, up: &Vec3| add_scaled(&[at, 0.0, 0.0], up, -HALF);
    let frame = |at: f64, up: Vec3| axes(X, cross(&up, &X), up, floor(at, &up));
    ship([-80.0, -80.0, -60.0], [180.0, 80.0, 60.0], &[made("box", "Upright", [40.0, 40.0, 14.0], &frame(-20.0, up_at(0.0))), made("box", "Turned", [40.0, 40.0, 14.0], &frame(120.0, up))])
}

/// A hallway from the middle of one floor to the middle of the other, straight, rolled by these degrees leg by leg. Its path runs under the middle of the section.
fn hall(turns: &[f64], wide: f64, high: f64) -> String {
    let deg: f64 = turns.iter().sum();
    let start = [0.0, 0.0, -HALF];
    let middle = add_scaled(&[100.0, 0.0, 0.0], &up_at(deg), high / 2.0 - HALF);
    let end = [middle[0], middle[1], middle[2] - high / 2.0];
    let legs: Vec<String> = turns.iter().enumerate().map(|(i, t)| format!(r#"{{"id":"l{}","to":{:?},"roll":{:?}}}"#, i + 1, lerp(&start, &end, (i + 1) as f64 / turns.len() as f64), t.to_radians())).collect();
    format!(r#"{{"op":"addCorridor","args":[{{"run":{{"start":{start:?},"legs":[{}],"closed":false,"width":{wide:?},"height":{high:?}}},"name":"Hall"}}]}}"#, legs.join(","))
}

/// The turns in all, by legs, with widths and heights: in one leg and in several, over and on its side, either way round, narrow, low and high.
fn halls() -> Vec<(Vec<f64>, f64, f64)> {
    let turns: [&[f64]; 8] = [&[180.0], &[-180.0], &[90.0], &[-90.0], &[45.0; 4], &[-45.0; 4], &[0.0, 90.0, 90.0, 0.0], &[30.0; 3]];
    turns.iter().flat_map(|t| [(10.0, 11.0), (6.0, 8.0), (12.0, 14.0)].map(|(w, h)| (t.to_vec(), w, h))).collect()
}

/// A body's middle over the floor of the hall every so many feet along it, and before and past it in the rooms, in the ship. Off the round numbers, where the slices' own borders and corners
/// lie: the game takes a face whose plane passes through a place for one that is right there.
fn way(s: &State, deg: f64, every: f64) -> Vec<Vec3> {
    let r = room(s, "Hall");
    let Space::Run(run) = &r.seen else { panic!("a hallway") };
    const HIGH: f64 = 2.963;
    let over = |at: &Vec3, up: &Vec3| add_scaled(at, up, HIGH);
    let long = run_length(run);
    let mut out: Vec<Vec3> = [-15.0, -10.0, -5.0].map(|x| over(&[x, 0.0, -HALF], &up_at(0.0))).to_vec();
    out.extend((0..(long / every) as usize).map(|i| apply_point(&multiply(&r.frame, &run_place(run, (i as f64 + 0.074) * every).unwrap().frame), &[0.0, 0.13, HIGH])));
    out.extend([105.0, 110.0, 115.0].map(|x| over(&add_scaled(&[x, 0.0, 0.0], &up_at(deg), -HALF), &up_at(deg))));
    out
}

#[test]
fn both_ends_are_open_and_nothing_is_wrong() {
    let mut wrong = vec![];
    for (turns, wide, high) in halls() {
        let what = format!("{turns:?}, {wide} by {high}");
        let (s, notes) = says(&rooms(turns.iter().sum()), &hall(&turns, wide, high)).unwrap();
        wrong.extend(notes.iter().filter(|n| n.contains("runs through")).map(|n| format!("{what}: {n}")));
        if gaps(&s) != [None; 2] {
            wrong.push(format!("{what}: {} openings", links(&s).len()));
        }
        wrong.extend(patch_problems(s.design(), s.companion()).unwrap().iter().map(|p| format!("{what}: {} at {:?}", p.title, p.points)));
        wrong.extend(sound(&s).unwrap().iter().map(|x| format!("{what}: {x}")));
    }
    assert_eq!(wrong, Vec::<String>::new());
}

#[test]
fn people_walk_from_floor_to_floor_and_back() {
    let mut wrong = vec![];
    for (turns, wide, high) in halls() {
        let deg = turns.iter().sum();
        let s = also(&rooms(deg), &hall(&turns, wide, high));
        let there = way(&s, deg, 5.0);
        let back: Vec<Vec3> = there.iter().rev().copied().collect();
        for (which, l) in [("there", there), ("back", back)] {
            for p in l.windows(2) {
                let end = walk_toward(s.design(), &p[0], &p[1], flight_state()).unwrap();
                if end != WalkEnd::Arrives {
                    wrong.push(format!("{turns:?}, {wide} by {high}, {which}: {end:?} between {:.1?} and {:.1?}", p[0], p[1]));
                }
            }
        }
    }
    assert_eq!(wrong, Vec::<String>::new());
}

/// One that does go through the room it is rolled in is still told of.
#[test]
fn a_rolled_hallway_through_a_room_is_told_of() {
    let past = hall(&[90.0], 10.0, 11.0).replace("\"to\":[100.0,", "\"to\":[170.0,");
    let (_, notes) = says(&rooms(90.0), &past).unwrap();
    assert!(notes.iter().any(|n| n.contains("runs through Turned")), "{notes:?}");
}

/// Two slices pulled apart leave a gap, which is told of where the hall goes on and not only at its walls.
#[test]
fn slices_pulled_apart_are_told_of() {
    let s = also(&rooms(180.0), &hall(&[180.0], 10.0, 11.0));
    let walked: Vec<PartId> = room(&s, "Hall").parts.iter().filter(|p| p.job == OwnedJob::Walked).filter_map(|p| p.part).collect();
    let moved = |ft: f64| after(&s, edits_of(&format!(r#"[{{"op":"transformParts","args":[[{}],[1,0,0,{ft:?},0,1,0,0,0,0,1,0,0,0,0,1]]}}]"#, walked[5].0))).unwrap();
    let found = |s: &State| patch_problems(s.design(), s.companion()).unwrap().len();
    assert_eq!([0.0, 0.1, -0.1].map(|ft| found(&moved(ft))), [0, 1, 1]);
}

/// The rooms whose down is turned aren't sampled for coverage: one finding for the ship, the same one when such a room is made again.
#[test]
fn turned_rooms_are_one_note_that_stays() {
    let unchecked = |s: &State| -> Vec<_> { pathing_diagnostics(s.design()).unwrap().into_iter().filter(|p| p.id == "room-coverage-unchecked").collect() };
    let s = also(&rooms(180.0), &hall(&[180.0], 10.0, 11.0));
    let was = unchecked(&s);
    assert_eq!(was.iter().map(|p| p.title.as_str()).collect::<Vec<_>>(), ["Coverage not checked: Turned and Hall have turned gravity."]);
    assert!(was[0].detail.contains("Hall") && was[0].detail.contains("Turned") && !was[0].detail.contains("Upright"), "{}", was[0].detail);
    let r = room(&s, "Hall");
    let Space::Run(run) = &r.seen else { panic!("a hallway") };
    let to = run.legs[0].to;
    let again = also(&s, &format!(r#"{{"op":"editCorridor","args":["$Hall",{{"start":[0,0,0],"legs":[{{"id":"l1","to":{to:?},"roll":{:?}}}],"closed":false,"width":9,"height":11}}]}}"#, std::f64::consts::PI));
    let d = check_delta(&was, &unchecked(&again));
    assert_eq!((d.added.len(), d.resolved.len(), d.unchanged), (0, 0, 1.0));
}
