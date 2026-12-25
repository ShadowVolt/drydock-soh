// SPDX-License-Identifier: MIT
//! pieces-cross, wall-gap and face-turned (interior/checks_furnished.rs), and the contact that is none of them.

use super::kit::{also, at, made, ship};
use crate::interior::checks_furnished::furnished_problems;
use crate::model::edit::State;
use crate::vec3::Vec3;

fn cabin() -> State {
    ship([-60.0, -60.0, -20.0], [60.0, 60.0, 40.0], &[made("box", "Cabin", [40.0, 30.0, 10.0], &at([0.0; 3]))])
}

fn block(min: Vec3, max: Vec3) -> String {
    format!(r#"{{"op":"addPartOfType","args":["Mesh",{{"faces":{{"shapes":[{{"shape":"box","args":[{min:?},{max:?}]}}]}}}}]}}"#)
}

/// A sheet with these corners, counterclockwise from the side it is seen from.
fn sheet(corners: [Vec3; 4]) -> String {
    format!(r#"{{"op":"addPartOfType","args":["Mesh",{{"faces":{{"shapes":[{{"shape":"mesh","args":[{corners:?},[[0,1,2,3]]]}}]}}}}]}}"#)
}

/// A wall panel along x at `y`, 8 ft high, seen from -y or from +y.
fn panel([from, to]: [f64; 2], y: f64, seen_from_south: bool) -> String {
    let c = [[from, y, 0.0], [to, y, 0.0], [to, y, 8.0], [from, y, 8.0]];
    sheet(if seen_from_south { c } else { [c[3], c[2], c[1], c[0]] })
}

fn found(edits: &[String]) -> Vec<String> {
    let s = edits.iter().fold(cabin(), |s, e| also(&s, e));
    furnished_problems(s.design(), s.companion()).unwrap().into_iter().map(|p| p.id).collect()
}

#[test]
fn two_pieces_in_each_other_are_told_and_contact_is_not() {
    let desk = block([0.0, 0.0, 0.0], [4.0, 2.0, 3.0]);
    // A locker half a foot into the desk.
    assert_eq!(found(&[desk.clone(), block([3.5, 0.0, 0.0], [6.0, 2.0, 6.0])]), ["pieces-cross"]);
    // Beside it, on it, on the floor, and a centimeter in.
    assert!(found(&[desk.clone(), block([4.0, 0.0, 0.0], [6.0, 2.0, 6.0]), block([1.0, 0.5, 3.0], [2.0, 1.5, 4.0]), block([1.0, 1.967, 0.0], [2.0, 4.0, 2.0])]).is_empty());
    // A peg through the top is as deep as it goes on past it, here 0.03 ft, which is less than 2 cm.
    assert!(found(&[desk.clone(), block([1.0, 0.5, 2.97], [1.2, 0.7, 5.0])]).is_empty());
    // What somebody made one thing of may go into itself.
    let s = [desk, block([3.5, 0.0, 0.0], [6.0, 2.0, 6.0])].iter().fold(cabin(), |s, e| also(&s, e));
    let mut ids: Vec<u16> = s.design().parts.iter().filter(|p| p.ty == crate::format::part_types::MESH).map(|p| p.id.0).collect();
    ids.sort_unstable();
    let ids = &ids[ids.len() - 2..];
    let one = also(&s, &format!(r#"{{"op":"groupParts","args":[{ids:?},"Corner"]}}"#));
    assert!(furnished_problems(one.design(), one.companion()).unwrap().is_empty());
}

#[test]
fn a_gap_between_two_panels_is_told_until_something_closes_it() {
    let first = panel([-6.0, 0.0], 10.0, true);
    // 3 cm apart; as good as closed; and too far apart to be meant as one wall.
    assert_eq!(found(&[first.clone(), panel([0.1, 6.0], 10.0, true)]), ["wall-gap"]);
    assert!(found(&[first.clone(), panel([0.005, 6.0], 10.0, true)]).is_empty());
    assert!(found(&[first.clone(), panel([1.0, 6.0], 10.0, true)]).is_empty());
    // A rib over the seam.
    assert!(found(&[first.clone(), panel([0.1, 6.0], 10.0, true), block([-0.2, 9.8, 0.0], [0.3, 10.05, 8.0])]).is_empty());
    // One hung before the other has its edges beside that one's, and no gap.
    assert!(found(&[first, panel([-6.0, 0.0], 9.9, true)]).is_empty());
}

#[test]
fn a_sheet_with_its_back_to_the_room_is_told() {
    // The room's wall is at y = 15, and people are to -y of it.
    assert_eq!(found(&[panel([-3.0, 3.0], 14.9, false)]), ["face-turned"]);
    assert!(found(&[panel([-3.0, 3.0], 14.9, true)]).is_empty());
    // In the very plane of the wall, both ways round.
    assert_eq!(found(&[panel([-3.0, 3.0], 15.0, false)]), ["face-turned"]);
    assert!(found(&[panel([-3.0, 3.0], 15.0, true)]).is_empty());
    // In the middle of the room it is seen from one side, and nobody can say which was meant. A closed piece has no back.
    assert!(found(&[panel([-3.0, 3.0], 0.0, false), block([5.0, 5.0, 0.0], [7.0, 7.0, 3.0])]).is_empty());
}
