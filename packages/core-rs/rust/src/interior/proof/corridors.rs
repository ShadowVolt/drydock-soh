// SPDX-License-Identifier: MIT
//! Corridors made and changed: a helix with side rooms, one that rolls onto a wall, one that comes back upside down, a way round a
//! room. What follows and what comes apart is in following.rs.

use super::kit::{also, at, axes, door, ends, gaps, links, made, moves, room, ship, two_rooms, says};
use super::{sound, there_and_back};
use crate::build::path_frames::col;
use crate::companion::{Companion, GapReason, Run, Space};
use crate::interior::checks::interior_problems;
use crate::interior::runs::{check_run, outer_corners, run_faults, run_length, run_place, run_shells, stretch_run, RunEnd};
use crate::interior::shape::shell_fault;
use crate::model::edit::State;
use crate::model::mat4::apply_point;
use crate::vec3::{distance, dot, Vec3};
use std::f64::consts::PI;
use std::sync::Arc;

const UP: Vec3 = [0.0, 0.0, 1.0];
const QUARTER: f64 = std::f64::consts::SQRT_2 - 1.0;

fn run_of(s: &State, name: &str) -> Run {
    match &room(s, name).seen {
        Space::Run(run) => run.clone(),
        _ => panic!("{name} is no corridor"),
    }
}

fn leg(i: usize, to: Vec3, bulge: f64, roll: f64) -> String {
    let more = [("bulge", bulge), ("roll", roll)].iter().filter(|x| x.1 != 0.0).map(|(k, x)| format!(r#","{k}":{x:?}"#)).collect::<String>();
    format!(r#"{{"id":"l{i}","to":{to:?}{more}}}"#)
}

fn drawn(name: &str, start: Vec3, legs: &[String], closed: bool) -> String {
    format!(r#"{{"op":"addCorridor","args":[{{"run":{{"start":{start:?},"legs":[{}],"closed":{closed},"width":6.5,"height":10}},"name":"{name}"}}]}}"#, legs.join(","))
}

fn side_door(from: &str, to: &str, place: &crate::model::mat4::Mat4) -> String {
    format!(r#"{{"op":"addRoomLink","args":[{{"kind":"door","from":"${from}","to":"${to}","at":{place:?},"outline":[{{"at":[-2.2,0]}},{{"at":[2.2,0]}},{{"at":[2.2,7.4]}},{{"at":[-2.2,7.4]}}]}}]}}"#)
}

/// A corridor turning 450 degrees while it drops 24 ft, level where its two side rooms are, a hall at each end.
fn helix() -> State {
    let r = 20.0;
    let on = |k: usize, z: f64| -> Vec3 {
        let [x, y] = [[r, 0.0], [0.0, r], [-r, 0.0], [0.0, -r]][k % 4];
        [x, y, z]
    };
    let legs: Vec<String> = [-8.0, -8.0, -16.0, -16.0, -24.0].iter().enumerate().map(|(i, z)| leg(i + 1, on(i + 1, *z), QUARTER, 0.0)).collect();
    // The outer wall is flat round the middle of each of a leg's four stretches.
    let wall = (r + 3.25) * (PI / 16.0).cos();
    let side = |name: &str, deg: f64, z: f64| {
        let (c, s) = (deg.to_radians().cos(), deg.to_radians().sin());
        let (out, across) = ([c, s, 0.0], [-s, c, 0.0]);
        let place = |k: f64| [c * k, s * k, z];
        [made("box", name, [12.0, 12.0, 10.0], &axes(out, across, UP, place(wall + 0.3 + 6.0))), side_door(name, "Helix", &door(place(wall + 0.15), out, UP))]
    };
    let mut edits = vec![made("box", "Top", [16.0, 14.0, 10.0], &at([20.0, -7.0, 0.0])), made("box", "Bottom", [14.0, 16.0, 10.0], &at([-7.0, 20.0, -24.0])), drawn("Helix", [r, 0.0, 0.0], &legs, false)];
    edits.extend(side("Left", 123.75, -8.0));
    edits.extend(side("Right", 303.75, -16.0));
    ship([-60.0, -60.0, -40.0], [60.0, 60.0, 30.0], &edits)
}

#[test]
fn a_helix_falls_two_decks_past_two_side_rooms() {
    let s = helix();
    assert_eq!(gaps(&s), [None; 4], "a door at each end and one a side room");
    assert_eq!(sound(&s).unwrap(), Vec::<String>::new());
}

#[test]
fn a_helix_moved_there_and_back() {
    assert_eq!(there_and_back(&helix()).unwrap(), Vec::<String>::new());
}

/// A level hall, and a room on the wall of a ring of 40 ft radius, its down along x; the corridor between turns a quarter on the way.
fn twist() -> State {
    let down = [-1.0, 0.0, 0.0];
    ship(
        [-60.0, -60.0, -40.0],
        [60.0, 90.0, 50.0],
        &[
            made("box", "Hall", [16.0, 16.0, 10.0], &at([0.0, -8.0, 0.0])),
            made("box", "Rim", [12.0, 16.0, 10.0], &axes(UP, [0.0, 1.0, 0.0], down, [5.0, 48.0, 5.0])),
            format!(r#"{{"op":"addCorridor","args":[{{"join":[{:?},{:?}],"rooms":["$Hall","$Rim"],"width":6.5,"height":10,"name":"Twist"}}]}}"#, door([0.0; 3], [0.0, -1.0, 0.0], UP), door([5.0, 40.0, 5.0], [0.0, 1.0, 0.0], down)),
        ],
    )
}

#[test]
fn a_corridor_meets_a_level_hall_and_a_ring_wall_square() {
    let s = twist();
    assert_eq!(gaps(&s), [None; 2]);
    let (run, frame) = (run_of(&s, "Twist"), room(&s, "Twist").frame);
    let end = crate::model::mat4::multiply(&frame, &run_place(&run, run_length(&run)).unwrap().frame);
    assert!(distance(&col(&end, 3), &[5.0, 40.0, 5.0]) < 1e-9 && dot(&col(&end, 2), &[-1.0, 0.0, 0.0]) > 1.0 - 1e-12, "{end:?}");
    assert_eq!(sound(&s).unwrap(), Vec::<String>::new());
    // Stretched and back.
    let away = also(&s, &moves("Rim", [0.0, 9.0, 0.0]));
    assert_eq!(gaps(&away), [None; 2]);
    let back = run_of(&also(&away, &moves("Rim", [0.0, -9.0, 0.0])), "Twist");
    assert!(back.legs.iter().zip(&run.legs).all(|(a, b)| distance(&a.to, &b.to) < 1e-9 && a.roll == b.roll), "{back:?}");
}

#[test]
fn a_loop_that_rolls_half_a_turn_closes_and_one_room_hangs_upside_down() {
    let on = |k: usize| -> Vec3 { [40.0 * (PI / 3.0 * k as f64).cos(), 40.0 * (PI / 3.0 * k as f64).sin(), 0.0] };
    // Two of the six legs turn a quarter each; the first and the fifth are straight.
    let legs: Vec<String> = (0..6).map(|i| leg(i + 1, if i == 5 { on(0) } else { on(i + 1) }, 0.0, if i == 1 || i == 3 { PI / 2.0 } else { 0.0 })).collect();
    let wall = 40.0 * (PI / 6.0).cos() + 3.25;
    let (c, s) = ((PI / 6.0).cos(), 0.5);
    let (out, down) = ([c, s, 0.0], [0.0, 0.0, -1.0]);
    let s = ship(
        [-80.0, -80.0, -40.0],
        [80.0, 80.0, 50.0],
        &[
            drawn("Loop", on(0), &legs, true),
            made("box", "Upright", [12.0, 12.0, 10.0], &axes(out, [-s, c, 0.0], UP, [c * (wall + 6.3), s * (wall + 6.3), 0.0])),
            made("box", "Hanging", [12.0, 12.0, 10.0], &axes([-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], down, [0.0, -(wall + 6.3), 10.0])),
            side_door("Upright", "Loop", &door([c * (wall + 0.15), s * (wall + 0.15), 0.0], out, UP)),
            side_door("Hanging", "Loop", &door([0.0, -(wall + 0.15), 10.0], [0.0, -1.0, 0.0], down)),
        ],
    );
    assert_eq!(gaps(&s), [None; 2]);
    assert_eq!(sound(&s).unwrap(), Vec::<String>::new());
}

#[test]
fn a_joined_corridor_goes_round_a_room_and_refuses_when_it_cant() {
    let s = ship(
        [-40.0, -60.0, -20.0],
        [110.0, 60.0, 30.0],
        &[made("box", "West", [14.0, 16.0, 10.0], &at([-7.0, 0.0, 0.0])), made("box", "East", [14.0, 16.0, 10.0], &at([77.0, 0.0, 0.0])), made("box", "Store", [12.0, 20.0, 10.0], &at([35.0, 3.0, 0.0]))],
    );
    let join = format!(r#"{{"op":"addCorridor","args":[{{"join":[{:?},{:?}],"rooms":["$West","$East"]}}]}}"#, door([0.0; 3], [-1.0, 0.0, 0.0], UP), door([70.0, 0.0, 0.0], [1.0, 0.0, 0.0], UP));
    let round = also(&s, &join);
    assert_eq!(gaps(&round), [None; 2]);
    // Nobody asked for doors: both ends are open, as wide and high as the hallway.
    assert!(links(&round).iter().all(|l| l.kind == crate::companion::RoomLinkKind::Opening && l.part.is_none() && !l.outline.is_empty()));
    let run = run_of(&round, "Hallway");
    // The nearer way is past the Store's low end, at y -7: over there and back, four bends.
    assert_eq!(run.legs.len(), 5, "{run:?}");
    assert!(run.legs.iter().all(|l| l.to[1] <= 1e-9 && l.to[1] >= -12.0), "{run:?}");
    assert_eq!(sound(&round).unwrap(), Vec::<String>::new());

    // A wall of hull right across, from floor to ceiling and side to side.
    let wall = r#"{"op":"addPartOfType","args":["Hull",{"faces":{"shapes":[{"shape":"box","args":[[20,-60,-20],[21,60,30]]}]}}]}"#;
    let (shut, notes) = says(&also(&s, wall), &join).unwrap();
    assert!(notes.iter().any(|n| n.contains("runs through the hull")) && gaps(&shut).len() == 2, "the straight one is made, and says so: {notes:?}");
}

#[test]
fn another_way_is_found_when_asked() {
    // The far room moved past the Store: the corridor would run through it.
    let s = also(&also(&two_rooms(), &made("box", "Store", [12.0, 20.0, 10.0], &at([51.0, 3.0, 0.0]))), &moves("East", [45.0, 0.0, 0.0]));
    let apart = gaps(&s).iter().position(Option::is_some).expect("a gap");
    let round = also(&s, &format!(r##"{{"op":"findAnotherWay","args":["#{apart}"]}}"##));
    assert_eq!(gaps(&round), [None; 2]);
    assert_eq!(sound(&round).unwrap(), Vec::<String>::new());
    let l = &links(&round)[apart];
    let e = ends(&round, l);
    assert!(distance(&col(&e[0], 3), &col(&e[1], 3)) < 1e-9);
}

#[test]
fn a_rolled_and_a_curved_corridor_moved_there_and_back() {
    assert_eq!(there_and_back(&twist()).unwrap(), Vec::<String>::new());
    assert_eq!(there_and_back(&bent()).unwrap(), Vec::<String>::new());
}

/// The Hallway of two rooms with a hump of three curves in it.
fn bent() -> State {
    let s = two_rooms();
    let run = run_of(&s, "Hallway");
    let frame = room(&s, "Hallway").frame;
    let own = |p: Vec3| apply_point(&crate::model::mat4::invert_affine(&frame).unwrap(), &p);
    // Out, a hump of three curves, and on; its end where it was.
    let legs = [leg(1, own([3.0, 0.0, 0.0]), 0.0, 0.0), leg(2, own([10.0, 7.0, 0.0]), QUARTER, 0.0), leg(3, own([20.0, 7.0, 0.0]), -1.0, 0.0), leg(4, own([27.0, 0.0, 0.0]), QUARTER, 0.0), leg(5, own([30.0, 0.0, 0.0]), 0.0, 0.0)];
    also(&s, &format!(r#"{{"op":"editCorridor","args":["$Hallway",{{"start":{:?},"legs":[{}],"closed":false,"width":6,"height":9}}]}}"#, run.start, legs.join(",")))
}

#[test]
fn a_leg_bent_round_keeps_its_doors_and_its_roundness() {
    let bent = bent();
    assert_eq!(gaps(&bent), [None; 2], "both ends are where they were");
    let away = also(&bent, &moves("East", [7.0, 0.0, 0.0]));
    assert_eq!(gaps(&away), [None; 2]);
    let bulges = |s: &State| run_of(s, "Hallway").legs.iter().map(|l| l.bulge).collect::<Vec<_>>();
    assert_eq!(bulges(&away), bulges(&bent));
}

/// The triangles of every part, before and after a room went away and back three times: none has more than it had.
fn gains(s: &State, name: &str, by: Vec3) -> Vec<String> {
    let count = |s: &State| s.design().parts.iter().map(|p| (p.id, p.meshes().map(|m| m.corners_len() / 3).sum::<usize>())).collect::<std::collections::BTreeMap<_, _>>();
    let mut now = s.clone();
    let was = count(s);
    let mut out = vec![];
    for time in 1..=3 {
        now = also(&also(&now, &moves(name, by)), &moves(name, by.map(|x| -x)));
        out.extend(count(&now).into_iter().filter(|(id, n)| was.get(id).is_none_or(|w| n > w)).map(|(id, n)| format!("{name}, time {time}: part {id} has {n} triangles, not {:?}", was.get(&id))));
    }
    out
}

#[test]
fn a_bend_tighter_than_half_the_width_is_refused_in_words() {
    let s = ship([-60.0, -60.0, -40.0], [60.0, 60.0, 30.0], &[]);
    // 6.5 ft wide: a quarter round of 2 ft, and one of 3.25.
    let bend = |r: f64| drawn("Tight", [0.0; 3], &[leg(1, [10.0, 0.0, 0.0], 0.0, 0.0), leg(2, [10.0 + r, r, 0.0], QUARTER, 0.0), leg(3, [10.0 + r, 20.0, 0.0], 0.0, 0.0)], false);
    let why = says(&s, &bend(2.0)).err().expect("a bend of 2 ft is refused");
    assert_eq!(why, "Leg 2 bends too tightly for a hallway this wide. Its bend has a radius of 2.00 ft (0.61 m), and the least that works is 3.25 ft (0.99 m). Nothing was changed.");
    let least = also(&s, &bend(3.25));
    assert_eq!(sound(&least).unwrap(), Vec::<String>::new());
    let run = |r: f64| bend(r).replace(r#""addCorridor","args":[{"run":"#, r#""editCorridor","args":["$Tight","#).replace(r#","name":"Tight"}]"#, "]");
    assert_eq!(says(&least, &run(2.0)).err(), Some(why.clone()));
    let as_room = bend(2.0).replace("addCorridor", "makeRoom").replace(r#"{"run":{"#, r#"{"seen":{"kind":"run","run":{"#).replace(r#","name":"Tight"}"#, "}}");
    assert_eq!(says(&s, &as_room).err(), Some(why));
}

#[test]
fn a_bend_pushed_together_comes_apart_before_it_turns_over() {
    let half = |to: f64| crate::companion::Leg { id: "l1".into(), to: [0.0, to, 0.0], bulge: Some(1.0), jog: false, facing: None, roll: None };
    let run = |to: f64| Run { start: [0.0; 3], legs: vec![half(to)], closed: false, width: 6.5, height: 10.0, down: None, shape: None };
    let push = |r: &Run, by: f64| stretch_run(r, RunEnd::End, &at([0.0, by, 0.0]));
    assert!(push(&run(20.0), -13.0).is_ok(), "3.5 ft round");
    assert_eq!(push(&run(20.0), -14.0), Err(GapReason::TooNarrow), "3 ft round");
    // One that was too tight in the file isn't held to it while it widens.
    assert!(push(&run(5.0), 0.5).is_ok());
}

#[test]
fn walls_gain_no_triangles_when_a_room_goes_and_comes_back() {
    let mut all = gains(&two_rooms(), "East", [6.5, 0.0, 0.0]);
    all.extend(gains(&two_rooms(), "West", [0.0, 0.0, 6.5]));
    all.extend(gains(&twist(), "Rim", [0.0, 6.5, 0.0]));
    all.extend(gains(&helix(), "Left", [6.5, 0.0, 0.0]));
    all.extend(gains(&helix(), "Top", [0.0, 0.0, 6.5]));
    assert_eq!(all, Vec::<String>::new());
}

/// A run on the level through these places, 6.5 ft wide.
fn through(at: &[[f64; 2]], closed: bool) -> Run {
    let p = |q: &[f64; 2]| [q[0], q[1], 0.0];
    let legs = at[1..].iter().enumerate().map(|(i, q)| crate::companion::Leg { id: format!("l{}", i + 1).into(), to: p(q), bulge: None, jog: false, facing: None, roll: None }).collect();
    Run { start: p(&at[0]), legs, closed, width: 6.5, height: 10.0, down: None, shape: None }
}

/// 60 ft along x, then `then` feet after a turn of `deg` to the left.
fn turning(deg: f64, then: f64) -> Run {
    let (s, c) = deg.to_radians().sin_cos();
    through(&[[0.0, 0.0], [60.0, 0.0], [60.0 + then * c, then * s]], false)
}

fn faults(run: &Run) -> Vec<String> {
    run_faults(run).unwrap().into_iter().map(|f| f.words).collect()
}

#[test]
fn a_corner_never_runs_out_into_a_spike() {
    for deg in [30.0_f64, 90.0, 135.0, 150.0, 170.0] {
        let run = turning(deg, 60.0);
        assert_eq!(faults(&run), Vec::<String>::new(), "{deg}");
        // The outer side's middle: a miter's tip up to a square turn and a little past it, else half the width over the sine of half the turn.
        let half = (deg / 2.0).to_radians();
        let far = 3.25 / if deg > 95.0 { half.sin() } else { half.cos() };
        let out = [half.sin(), -half.cos(), 0.0];
        let tips = outer_corners(&run).unwrap();
        assert_eq!(tips.len(), if deg > 95.0 { 4 } else { 2 }, "{deg}");
        assert!(tips.iter().all(|p| ((p[0] - 60.0) * out[0] + p[1] * out[1] - far).abs() < 1e-9), "{deg}: {tips:?}");
        assert_eq!(shell_fault(&run_shells(&run, 1.64).unwrap().shells[0].faces), None, "{deg}");
    }
}

#[test]
fn a_loop_with_blunt_corners_closes_at_its_seam() {
    let run = through(&[[0.0, 0.0], [60.0, 0.0], [30.0, 52.0], [0.0, 0.0]], true);
    assert_eq!(faults(&run), Vec::<String>::new());
    assert_eq!(shell_fault(&run_shells(&run, 1.64).unwrap().shells[0].faces), None);
}

#[test]
fn people_walk_round_sharp_corners_level_and_rolled() {
    let tip = [20.0, 0.0, 0.0];
    let back = |deg: f64, l: f64| -> Vec3 { [20.0 + l * deg.to_radians().cos(), l * deg.to_radians().sin(), 0.0] };
    let room = |legs: &[String]| ship([-80.0, -80.0, -40.0], [80.0, 80.0, 50.0], &[drawn("Sharp", [-30.0, 0.0, 0.0], legs, false)]);
    assert_eq!(sound(&room(&[leg(1, tip, 0.0, 0.0), leg(2, back(135.0, 40.0), 0.0, 0.0)])).unwrap(), Vec::<String>::new());
    // The floor of the second leg turns onto a wall, so the walked space is patches, some of which end at the corner.
    assert_eq!(sound(&room(&[leg(1, tip, 0.0, 0.0), leg(2, back(120.0, 50.0), 0.0, PI / 2.0)])).unwrap(), Vec::<String>::new());
}

#[test]
fn a_corner_its_legs_are_too_short_for_is_refused_in_words() {
    let s = ship([-60.0, -60.0, -40.0], [80.0, 60.0, 30.0], &[]);
    let run = turning(170.0, 20.0);
    let edit = drawn("Sharp", run.start, &[leg(1, run.legs[0].to, 0.0, 0.0), leg(2, run.legs[1].to, 0.0, 0.0)], false);
    assert_eq!(
        says(&s, &edit).err().as_deref(),
        Some("The corner between legs 1 and 2 of the hallway turns by 170°, and leg 2 is too short for that: its inner side would run backward. Make the leg 37.15 ft (11.32 m) long or more, or turn by 161° at most. Nothing was changed.")
    );
    // Both figures work.
    assert!(faults(&turning(170.0, 37.15)).is_empty() && faults(&turning(161.0, 20.0)).is_empty());
    assert!(faults(&turning(179.0, 40.0))[0].contains("turns right back"));
}

#[test]
fn a_step_aside_nearer_than_the_width_is_judged_by_its_shape() {
    // Square corners: the two long legs end side by side, and the way between them is as wide as ever.
    assert_eq!(faults(&through(&[[0.0, 0.0], [20.0, 0.0], [20.0, 3.0], [40.0, 3.0]], false)), Vec::<String>::new());
    // Going back on itself, they lie on each other.
    assert!(!faults(&through(&[[0.0, 0.0], [20.0, 0.0], [12.0, 4.0], [40.0, 4.0]], false)).is_empty());
    // A turn back: wall to wall is the nearest.
    let back = |w: f64| faults(&through(&[[0.0, 0.0], [20.0, 0.0], [20.0, w], [0.0, w]], false));
    assert!(back(6.5).is_empty() && !back(6.0).is_empty());
}

#[test]
fn a_run_across_itself_is_refused_and_one_deck_over_another_is_not() {
    let mut run = through(&[[0.0, 0.0], [40.0, 0.0], [40.0, 30.0], [20.0, 30.0], [20.0, -20.0]], false);
    assert_eq!(faults(&run), ["Legs 1 and 4 of the hallway run through each other. Lead one of them round, or make two hallways with a room where they meet"]);
    // 12 ft higher where it comes back over, and 10 ft high.
    run.legs[1].to[2] = 12.0;
    run.legs[2].to[2] = 12.0;
    run.legs[3].to[2] = 12.0;
    assert_eq!(faults(&run), Vec::<String>::new());
    let round = through(&[[0.0, 0.0], [40.0, 0.0], [40.0, 30.0], [0.0, 30.0], [0.0, 0.0]], false);
    assert!(faults(&round)[0].contains("as a loop"));
    assert_eq!(faults(&Run { closed: true, ..round }), Vec::<String>::new());
}

#[test]
fn the_two_corridors_the_first_users_drew_are_refused() {
    // Straight, there and back with turns of about 118 and 162 degrees.
    assert!(!faults(&through(&[[0.0, 0.0], [-13.0, -13.0], [-17.0, 0.0], [-7.0, -14.0]], false)).is_empty());
    // Curved, a long way round, and back sharply into a door.
    let mut round = through(&[[0.0, 0.0], [-10.0, 0.0], [-10.0, -30.0], [-15.0, -26.0]], false);
    round.legs[1].bulge = Some(1.0);
    assert!(faults(&round)[0].starts_with("The corner between legs 2 and 3 of the hallway turns by 141°"), "{:?}", faults(&round));
}

#[test]
fn a_corridor_that_follows_comes_apart_before_it_crosses_itself() {
    let run = through(&[[0.0, 0.0], [40.0, 0.0], [40.0, 30.0], [20.0, 30.0], [20.0, 12.0]], false);
    assert!(stretch_run(&run, RunEnd::End, &at([0.0, -5.0, 0.0])).is_ok());
    assert_eq!(stretch_run(&run, RunEnd::End, &at([0.0, -20.0, 0.0])), Err(GapReason::TurnsBack));
}

#[test]
fn a_folded_corridor_from_before_is_named_and_can_be_mended_bit_by_bit() {
    let s = ship([-60.0, -60.0, -40.0], [80.0, 60.0, 30.0], &[drawn("Old", [0.0; 3], &[leg(1, [30.0, 0.0, 0.0], 0.0, 0.0), leg(2, [30.0, 30.0, 0.0], 0.0, 0.0)], false)]);
    let named = |s: &State| interior_problems(s.design(), s.companion()).unwrap().into_iter().filter(|p| p.id == "corridor-folds").count();
    assert_eq!(named(&s), 0);
    // As a file from before has it.
    let old = turning(170.0, 20.0);
    let mut e = (**s.companion().rooms.as_ref().unwrap()).clone();
    let (key, r) = e.rooms.iter().next().map(|(k, r)| (k.clone(), (**r).clone())).unwrap();
    e.rooms.insert(key, Arc::new(crate::companion::RoomRecord { seen: Space::Run(old.clone()), ..r }));
    let s = State::new(s.design().clone(), Arc::new(Companion { rooms: Some(Arc::new(e)), ..(**s.companion()).clone() }));
    assert_eq!(named(&s), 1);
    // Better but not yet right passes, worse doesn't.
    assert!(check_run(&turning(170.0, 25.0), Some(&old)).is_ok() && check_run(&turning(170.0, 25.0), None).is_err());
    assert!(check_run(&turning(170.0, 15.0), Some(&old)).is_err());
}

/// Drawn out of a hall, round two corners and back into it: a door at each end, both of the same two rooms.
#[test]
fn a_corridor_drawn_back_to_its_own_room_has_two_doors() {
    let legs = [leg(1, [22.0, -12.0, 0.0], 0.0, 0.0), leg(2, [22.0, 12.0, 0.0], 0.0, 0.0), leg(3, [0.0, 12.0, 0.0], 0.0, 0.0)];
    let s = ship([-40.0, -40.0, -20.0], [60.0, 40.0, 40.0], &[made("box", "Hall", [16.0, 40.0, 10.0], &at([-8.0, 0.0, 0.0])), drawn("Round", [0.0, -12.0, 0.0], &legs, false)]);
    assert_eq!(gaps(&s), [None; 2]);
    let mut sills: Vec<f64> = links(&s).iter().map(|l| ends(&s, l)[0][7]).collect();
    sills.sort_by(f64::total_cmp);
    assert!((sills[0] + 12.0).abs() < 0.01 && (sills[1] - 12.0).abs() < 0.01, "{sills:?}");
    assert_eq!(sound(&s).unwrap(), Vec::<String>::new());
}
