// SPDX-License-Identifier: MIT
//! Hallways with cross-sections of their own (interior/runs/section.rs): along bends, slopes and twists, in a ring, open into what they meet, and closed to it.

use super::kit::{at, links, made, room};
use super::open_joints::{area_in, in_hull, open, walked_between};
use super::sound;
use crate::companion::{RunSection, RunShape, Space};
use crate::model::edit::State;
use crate::vec3::Vec3;

/// A hexagon with a flat floor and ceiling, a half: how wide its floor, its middle and its ceiling are, in widths from the middle.
fn six(id: &str, at: f64, [low, mid, high]: [f64; 3], radius: f64) -> String {
    format!(r#"{{"id":"{id}","at":{at:?},"places":[[{low:?},0],[{mid:?},0.45],[{high:?},1]],"radii":[0,{radius:?},{radius:?}]}}"#)
}
fn half(sections: &[String], smooth: bool) -> String {
    format!(r#""shape":{{"corners":["a","b","c"],"half":true,"smooth":{smooth},"sections":[{}]}}"#, sections.join(","))
}
/// Straight up on the right, and slanting inward on the left.
const LEAN: &str = r#""shape":{"corners":["a","b","c","d"],"half":false,"smooth":false,"sections":[{"id":"s","at":0,"places":[[-0.5,0],[0.5,0],[0.5,1],[-0.1,1]],"radii":[0,0,0,0]}]}"#;

fn hall(name: &str, start: Vec3, legs: &str, closed: bool, more: &str, shape: &str) -> String {
    format!(r#"{{"op":"addCorridor","args":[{{"run":{{"start":{start:?},"legs":[{legs}],"closed":{closed},"width":10,"height":9,{shape}}},"name":"{name}"{more}}}]}}"#)
}
const STRAIGHT: &str = r#"{"id":"l1","to":[30,0,0]}"#;

fn sounds(s: &State) {
    assert_eq!(sound(s).unwrap(), Vec::<String>::new());
}
fn hall_box() -> String {
    made("box", "Hall", [20.0, 20.0, 12.0], &at([-10.0, 0.0, 0.0]))
}

#[test]
fn one_shape_all_along_opens_as_it_is() {
    let s = in_hull(&[hall_box(), hall("Way", [0.0; 3], STRAIGHT, false, "", &half(&[six("s", 0.0, [0.3, 0.5, 0.25], 0.0)], false))]);
    assert_eq!(links(&s).len(), 1);
    open(&s);
    let x = [1.0, 0.0, 0.0];
    // 9 ft high: 6 ft wide below, 10 at 4.05 ft and 5 above.
    let area = (6.0 + 10.0) / 2.0 * 4.05 + (10.0 + 5.0) / 2.0 * 4.95;
    assert!((area_in(&s, "Way", [30.0, 0.0, 0.0], x) - area).abs() < 0.1);
    assert!((area_in(&s, "Hall", [0.0; 3], x) - (240.0 - area)).abs() < 0.1);
    walked_between(&s, &[[-15.0, 0.0, 1.7], [27.0, 0.0, 1.7]]);
}

#[test]
fn the_shape_changes_along_the_way() {
    let l = [six("a", 0.0, [0.5, 0.5, 0.5], 0.0), six("b", 0.5, [0.25, 0.4, 0.2], 0.1), six("c", 1.0, [0.35, 0.5, 0.35], 0.0)];
    for smooth in [false, true] {
        for legs in [
            STRAIGHT,
            r#"{"id":"l1","to":[30,0,0]},{"id":"l2","to":[30,40,0]}"#,
            r#"{"id":"l1","to":[30,0,0]},{"id":"l2","to":[50,20,0],"bulge":0.41421356},{"id":"l3","to":[50,40,6]}"#,
            r#"{"id":"l1","to":[50,0,0],"roll":1.2}"#,
        ] {
            let s = in_hull(&[hall_box(), hall("Way", [0.0; 3], legs, false, "", &half(&l, smooth))]);
            assert_eq!(links(&s).len(), 1, "{legs}");
            open(&s);
        }
    }
}

#[test]
fn a_ring_comes_back_to_its_first_section() {
    let l = [six("a", 0.0, [0.5, 0.5, 0.3], 0.0), six("b", 0.5, [0.3, 0.45, 0.25], 0.0)];
    let s = in_hull(&[hall("Ring", [40.0, 0.0, 0.0], r#"{"id":"l1","to":[-40,0,0],"bulge":1},{"id":"l2","to":[40,0,0],"bulge":1}"#, true, "", &half(&l, true))]);
    sounds(&s);
}

#[test]
fn right_is_right_for_who_walks_on() {
    let s = in_hull(&[hall_box(), hall("Way", [0.0; 3], STRAIGHT, false, "", LEAN)]);
    open(&s);
    // The way on is +x, so right is -y: its wall stands whole, and the other leans.
    let right = area_in(&s, "Way", [0.0, -5.0, 0.0], [0.0, 1.0, 0.0]);
    assert!((right - 270.0).abs() < 0.1, "{right}");
    assert!(area_in(&s, "Way", [0.0, 5.0, 0.0], [0.0, 1.0, 0.0]) < 0.1);
    // One that comes the other way opens at its end.
    let back = in_hull(&[hall_box(), hall("Way", [30.0, 0.0, 0.0], r#"{"id":"l1","to":[0,0,0]}"#, false, "", LEAN)]);
    open(&back);
    assert!((area_in(&back, "Way", [0.0, 5.0, 0.0], [0.0, 1.0, 0.0]) - 270.0).abs() < 0.1);
}

#[test]
fn walled_ends_leave_the_wall_whole() {
    let s = in_hull(&[hall_box(), hall("Way", [0.0; 3], STRAIGHT, false, r#","walled":true"#, LEAN)]);
    assert!(links(&s).is_empty());
    assert!((area_in(&s, "Hall", [0.0; 3], [1.0, 0.0, 0.0]) - 240.0).abs() < 0.1);
    sounds(&s);
}

#[test]
fn a_line_that_crosses_itself_is_refused() {
    let crossed = LEAN.replace("[0.5,1],[-0.1,1]", "[-0.4,1],[0.5,0.9]");
    let edits = super::edits_of(&format!("[{}]", hall("Way", [0.0; 3], STRAIGHT, false, "", &crossed)));
    let e = super::after(&in_hull(&[]), edits).err().expect("it was taken");
    assert!(e.message.contains("crosses itself"), "{}", e.message);
}

#[test]
fn a_part_of_it_keeps_its_shape() {
    let s = in_hull(&[hall("Way", [0.0; 3], STRAIGHT, false, "", LEAN)]);
    let r = room(&s, "Way");
    let Space::Run(run) = &r.seen else { panic!("no hallway") };
    let shape: &RunShape = run.shape.as_ref().unwrap();
    assert_eq!(shape.mirrored().mirrored(), *shape);
    assert_eq!(shape.backward().backward(), *shape);
    let two = RunShape { sections: vec![shape.sections[0].clone(), RunSection { id: "t".into(), at: 1.0, places: vec![[-0.5, 0.0], [0.5, 0.0], [0.3, 1.0], [-0.3, 1.0]], radii: vec![0.0; 4] }], ..shape.clone() };
    let part = two.part(0.5, 1.0);
    assert_eq!(part.sections.iter().map(|s| s.at).collect::<Vec<_>>(), [0.0, 1.0]);
    assert!((part.sections[0].places[2][0] - 0.4).abs() < 1e-9);
}
