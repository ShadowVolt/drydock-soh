// SPDX-License-Identifier: MIT
//! Rooms that stand in rooms: a booth in a hall, upright, leaning, hanging free, moved and taken out again.

use super::kit::{also, at, holding, made, moves, says, ship, UPRIGHT};
use super::sound;
use crate::model::edit::State;
use crate::model::mat4::{apply_point, Mat4};
use crate::vec3::Vec3;

/// A frame leaning by some degrees about the y axis.
fn lean(deg: f64, at: Vec3) -> Mat4 {
    let (c, s) = (deg.to_radians().cos(), deg.to_radians().sin());
    [c, 0.0, s, at[0], 0.0, 1.0, 0.0, at[1], -s, 0.0, c, at[2], 0.0, 0.0, 0.0, 1.0]
}

/// A round hall, 40 ft across and 16 high, with a booth kept inside it.
fn booth(kind: &str, size: Vec3, hall: &Mat4, booth: &Mat4) -> State {
    ship([-60.0, -60.0, -40.0], [60.0, 60.0, 50.0], &[made("round", "Hall", [40.0, 40.0, 16.0], hall), made(kind, "Booth", size, booth), r#"{"op":"keepInside","args":["$Booth","$Hall"]}"#.to_owned()])
}

#[test]
fn in_the_booth_is_the_booth_and_over_it_the_hall_at_any_tilt() {
    for frame in [UPRIGHT, lean(20.0, [0.0; 3])] {
        let o = apply_point(&frame, &[4.0, 2.0, 0.0]);
        let stand: Mat4 = std::array::from_fn(|i| if i % 4 == 3 && i < 12 { o[i / 4] } else { frame[i] });
        let s = booth("round", [14.0, 14.0, 9.0], &frame, &stand);
        assert_eq!(sound(&s).unwrap(), Vec::<String>::new());
        let there = |p: Vec3| holding(&s, &apply_point(&frame, &p));
        assert_eq!((there([4.0, 2.0, 3.0]), there([4.0, 2.0, 12.0]), there([-8.0, 2.0, 3.0])), (vec!["Booth".to_owned()], vec!["Hall".to_owned()], vec!["Hall".to_owned()]));
    }
    // One that leans in an upright hall: its lower rim is under the hall's floor.
    let s = booth("box", [12.0, 12.0, 9.0], &UPRIGHT, &lean(10.0, [2.0, 0.0, 0.0]));
    let there = |p: Vec3| holding(&s, &p);
    assert_eq!((there([3.0, 0.0, 4.0]), there([3.0, 0.0, 13.0]), there([-10.0, 0.0, 3.0])), (vec!["Booth".to_owned()], vec!["Hall".to_owned()], vec!["Hall".to_owned()]));
}

#[test]
fn the_booth_moved_leaves_the_hall_whole_and_the_hall_takes_it_along() {
    let s = booth("round", [12.0, 12.0, 9.0], &UPRIGHT, &at([-7.0, 0.0, 0.0]));
    let moved = also(&s, &moves("Booth", [14.0, 0.0, 0.0]));
    assert_eq!((holding(&moved, &[-7.0, 0.0, 3.0]), holding(&moved, &[7.0, 0.0, 3.0])), (vec!["Hall".to_owned()], vec!["Booth".to_owned()]));
    assert_eq!(sound(&moved).unwrap(), Vec::<String>::new());

    let (went, notes) = says(&s, &moves("Hall", [5.0, 0.0, 0.0])).unwrap();
    assert_eq!((holding(&went, &[-2.0, 0.0, 3.0]), holding(&went, &[-2.0, 0.0, 12.0])), (vec!["Booth".to_owned()], vec!["Hall".to_owned()]));
    assert!(notes.iter().any(|n| n.starts_with("Booth went along")), "{notes:?}");

    // Taken out, the hole closes: both rooms hold the place then, as two rooms drawn over each other do.
    let out = also(&s, r#"{"op":"keepInside","args":["$Booth",null]}"#);
    assert_eq!(holding(&out, &[-7.0, 0.0, 3.0]).len(), 2);
}

#[test]
fn a_booth_hanging_free_is_a_hollow() {
    let s = booth("box", [10.0, 10.0, 7.0], &UPRIGHT, &at([0.0, 0.0, 4.0]));
    let there = |z: f64| holding(&s, &[1.0, 0.5, z]);
    assert_eq!((there(1.5), there(7.0), there(13.0)), (vec!["Hall".to_owned()], vec!["Booth".to_owned()], vec!["Hall".to_owned()]));
}

/// A room fitted to a model has a booth in it cut out like any other, under one down and patch by patch under a turning one; so has a
/// model with a walked space drawn in it.
#[test]
fn a_booth_in_a_fitted_or_modeled_room_is_cut_out_of_it() {
    const FIT: &str = r#"{"kind":"fit","of":[2],"options":{"headroomFt":6.2336,"maxSlopeDeg":45,"insetFt":0.6562,"floorFt":0.2461,"sideFt":0.6562,"maxFaces":64},"pieces":[]}"#;
    let drawn = r#"{"kind":"pieces","pieces":[{"id":"p1","outline":[{"at":[-19,-14]},{"at":[19,-14]},{"at":[19,14]},{"at":[-19,14]}],"floor":{"z":0,"x":0,"y":0},"ceiling":{"z":13,"x":0,"y":0}}]}"#;
    let hall = |model: &str, walked: &str, more: &str, booth: String| {
        let edits = [
            format!(r#"{{"op":"addPartOfType","args":["Mesh",{{"faces":{{"shapes":[{model}]}}}}]}}"#),
            format!(r#"{{"op":"makeRoom","args":[{{"seen":{{"kind":"parts","ids":[2]}},"walked":{walked}}},{{"name":"Hall","surfaces":{{"floor":"none","walls":"none","ceiling":"none"}}{more}}}]}}"#),
            booth,
            r#"{"op":"keepInside","args":["$Booth","$Hall"]}"#.to_owned(),
        ];
        ship([-40.0, -40.0, -30.0], [40.0, 40.0, 30.0], &edits)
    };
    let in_which = |s: &State, l: &[Vec3]| l.iter().map(|p| holding(s, p).join(" and ")).collect::<Vec<_>>();
    let flat = r#"{"shape":"box","args":[[-20,-15,0],[20,15,14]]}"#;
    for walked in [FIT, drawn] {
        let s = hall(flat, walked, "", made("box", "Booth", [10.0, 10.0, 8.0], &at([4.0, 2.0, 0.3])));
        assert_eq!(in_which(&s, &[[4.0, 2.0, 3.0], [4.0, 2.0, 9.4], [-8.0, 2.0, 3.0]]), ["Booth", "Hall", "Hall"]);
        assert_eq!(sound(&s).unwrap(), Vec::<String>::new());
    }
    // Round the inside of a drum of 20 ft, its axis along z; the booth stands on its side at +x, 6.5 ft high.
    let round = r#","gravity":[{"mode":"on","down":{"kind":"line","at":[0,0,0],"along":[0,0,1],"to":"out"},"middle":"nobody","pieces":null}]"#;
    let stand = super::kit::axes([0.0, 1.0, 0.0], [0.0, 0.0, -1.0], [-1.0, 0.0, 0.0], [19.5, 0.0, 0.0]);
    let s = hall(r#"{"shape":"cylinder","args":[[0,0,-15],20,30,48]}"#, FIT, round, made("box", "Booth", [8.0, 8.0, 6.5], &stand));
    assert_eq!(in_which(&s, &[[16.0, 0.3, 0.2], [11.0, 0.3, 0.2], [16.0, 8.0, 0.2], [-16.0, 0.3, 0.2]]), ["Booth", "Hall", "Hall", "Hall"]);
    assert_eq!(sound(&s).unwrap(), Vec::<String>::new());
}

/// A corridor that rolls is made slice by slice from its path, and what stands in it is cut out of the slices.
#[test]
fn a_booth_in_a_rolling_corridor_is_cut_out_of_it() {
    let run = r#"{"start":[0,0,0],"legs":[{"id":"l1","to":[30,0,0]},{"id":"l2","to":[90,0,0],"roll":1.5707963267948966},{"id":"l3","to":[105,0,0]}],"closed":false,"width":18,"height":16}"#;
    let s = ship(
        [-20.0, -40.0, -40.0],
        [130.0, 40.0, 50.0],
        &[format!(r#"{{"op":"addCorridor","args":[{{"run":{run},"name":"Twist"}}]}}"#), made("box", "Booth", [6.0, 6.0, 8.0], &at([12.0, 0.0, 0.0])), r#"{"op":"keepInside","args":["$Booth","$Twist"]}"#.to_owned()],
    );
    assert_eq!((holding(&s, &[12.0, 0.0, 3.0]), holding(&s, &[12.0, 6.0, 3.0])), (vec!["Booth".to_owned()], vec!["Twist".to_owned()]));
}

#[test]
fn a_booth_split_in_two_is_cut_out_of_its_hall_whole() {
    let s = booth("box", [14.0, 12.0, 9.0], &UPRIGHT, &at([0.0; 3]));
    let two = also(&s, r#"{"op":"splitRoom","args":["$Booth",[[0,-8],[0,8]]]}"#);
    assert_eq!(sound(&two).unwrap(), Vec::<String>::new());
    let [a, b] = [-4.0, 4.0].map(|x| holding(&two, &[x, 0.0, 3.0]));
    assert!(a.len() == 1 && b.len() == 1 && a != b, "{a:?} {b:?}");
    assert_eq!(super::kit::room(&two, "Hall").inside.len(), 2);
}
