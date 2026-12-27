// SPDX-License-Identifier: MIT
//! Rooms that stand in rooms: a booth in a hall, upright, leaning, hanging free, moved and taken out again; a stage without walls, which one walks off and onto; and rooms that are all of the
//! inside of a hull part, which every room in it is cut out of.

use super::hands::key;
use super::kit::{also, at, bytes_but_next, holding, made, moves, room, rooms, says, ship, UPRIGHT};
use super::platforms::walk::{Walks, SHORT_STEPS_FT, STANDS_FT};
use super::rooms::hull;
use super::{bytes, empty_ship, sound};
use crate::companion::{Companion, OwnedJob, RoomRecord, RoomsEntry, Space, Walked};
use crate::format::part_types::MESH;
use crate::format::parts::PartId;
use crate::interior::checks::interior_problems;
use crate::interior::costs::HULL_INSET_FT;
use crate::interior::extent::part_bounds;
use crate::model::edit::State;
use crate::model::mat4::{apply_point, Mat4};
use crate::vec3::Vec3;
use std::sync::Arc;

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

// ------------------------------------------------------------------ a stage in a hall

/// The stage's middle on the hall's floor, and how far its sides are from there.
const STAGE_AT: Vec3 = [6.3, -4.4, 0.0];
const STAGE_FT: [f64; 2] = [12.0, 8.0];

/// A hall 60 ft square and 20 high, and in it a stage of 24 by 16 on the same floor, 10 ft high. Without walls it is a floor alone.
fn hall_and_stage(walls: bool) -> State {
    let surfaces = if walls { "" } else { r#","surfaces":{"floor":"plain","walls":"none","ceiling":"none"}"# };
    let stage = made("box", "Stage", [2.0 * STAGE_FT[0], 2.0 * STAGE_FT[1], 10.0], &at(STAGE_AT)).replace(r#""name":"Stage""#, &format!(r#""name":"Stage"{surfaces}"#));
    ship([-50.0, -50.0, -20.0], [50.0, 50.0, 40.0], &[made("box", "Hall", [60.0, 60.0, 20.0], &at([0.0; 3])), stage])
}

const IN_THE_HALL: &str = r#"{"op":"keepInside","args":["$Stage","$Hall"]}"#;

/// Places on both sides of each side of the stage, `in_ft` in from it and `out_ft` off it, for somebody who stands there.
fn over_its_sides(middle: Vec3, in_ft: f64, out_ft: f64) -> Vec<[Vec3; 2]> {
    let mut out = vec![];
    for k in 0..2 {
        for way in [-1.0, 1.0] {
            for along in [-0.6, 0.03, 0.7] {
                out.push([-in_ft, out_ft].map(|ft| {
                    let mut p = [middle[0], middle[1], middle[2] + STANDS_FT];
                    p[k] += way * (STAGE_FT[k] + ft);
                    p[1 - k] += along * STAGE_FT[1 - k];
                    p
                }));
            }
        }
    }
    out
}

#[track_caller]
fn walks_off_and_onto(s: &State, middle: Vec3) {
    let w = Walks::of(s);
    for [on, off] in over_its_sides(middle, 1.6137, 1.4071) {
        w.goes(&on, &off);
        w.stands("Hall", &off);
        w.goes(&off, &on);
        w.stands("Stage", &on);
    }
}

/// Nobody gets over any side of it, either way, in steps shorter than the 0.1 ft it is kept off the hall by. A longer step can land beyond that, and isn't asked about here.
#[track_caller]
fn is_stopped_at_its_sides(s: &State, middle: Vec3) {
    let w = Walks::of(s);
    for [on, off] in over_its_sides(middle, 3.1137, 1.9071) {
        w.stopped_in(&on, &off, &SHORT_STEPS_FT);
        w.stopped_in(&off, &on, &SHORT_STEPS_FT);
    }
}

fn found(s: &State, id: &str) -> usize {
    interior_problems(s.design(), s.companion()).unwrap().iter().filter(|p| p.id == id).count()
}

#[test]
fn a_stage_without_walls_is_free() {
    let s = also(&hall_and_stage(false), IN_THE_HALL);
    walks_off_and_onto(&s, STAGE_AT);
    // Up out of it, and down onto its floor again.
    let w = Walks::of(&s);
    let (on, up) = ([7.1, -3.2, STANDS_FT], [7.7, -2.9, 14.6]);
    w.goes(&on, &up);
    assert_eq!(w.at(&up).room, "Hall");
    w.goes(&up, &on);
    // The two stand on one floor, and none of the hall is left under the stage or in it.
    for x in [-11.7, -5.2, 0.4, 6.1, 11.7] {
        for y in [-7.7, -2.8, 3.3, 7.7] {
            for h in [0.02, 0.3, 3.0, 9.8] {
                assert_eq!(holding(&s, &[STAGE_AT[0] + x, STAGE_AT[1] + y, h]), ["Stage"], "at {x}, {y}, {h} ft up");
            }
        }
    }
    assert_eq!((found(&s, "rooms-overlap"), found(&s, "rooms-apart")), (0, 0));
    assert_eq!(sound(&s).unwrap(), Vec::<String>::new());
    // Moved, it is as free there, and its old place is the hall's.
    let by = [-9.0, 6.0, 0.0];
    let moved = also(&s, &moves("Stage", by));
    walks_off_and_onto(&moved, [STAGE_AT[0] + by[0], STAGE_AT[1] + by[1], 0.0]);
    assert_eq!(holding(&moved, &[STAGE_AT[0] + 10.0, STAGE_AT[1] - 6.0, 3.0]), ["Hall"]);
    // Taken away, the hall is as it was before the stage.
    let bare = ship([-50.0, -50.0, -20.0], [50.0, 50.0, 40.0], &[made("box", "Hall", [60.0, 60.0, 20.0], &at([0.0; 3]))]);
    assert!(bytes_but_next(&also(&s, r#"{"op":"removeRoom","args":["$Stage"]}"#)) == bytes_but_next(&bare));
}

#[test]
fn the_same_with_walls_holds() {
    let s = also(&hall_and_stage(true), IN_THE_HALL);
    is_stopped_at_its_sides(&s, STAGE_AT);
    assert_eq!((found(&s, "rooms-overlap"), found(&s, "rooms-apart")), (0, 0));
    assert_eq!(sound(&s).unwrap(), Vec::<String>::new());
}

/// A ship whose stage was cut out before there were rooms one walks off: its record says that the stage stands in the hall and no more.
#[test]
fn a_ship_from_before_keeps_its_gap() {
    let apart = hall_and_stage(false);
    let e = rooms(&apart);
    let mut before: RoomsEntry = (*e).clone();
    let (hall, stage) = (key(&apart, "Hall"), key(&apart, "Stage"));
    before.rooms.insert(hall.clone(), Arc::new(RoomRecord { inside: vec![stage], ..(**e.rooms.get(&hall).unwrap()).clone() }));
    let s = State::new(apart.design().clone(), Arc::new(Companion { rooms: Some(Arc::new(before)), ..(**apart.companion()).clone() }));
    // The hall made again for another reason, and the stage as well: the gap stays.
    let s = also(&s, r#"{"op":"resizeRoom","args":["$Hall","p1.1",2]}"#);
    is_stopped_at_its_sides(&s, STAGE_AT);
    let moved = also(&s, &moves("Stage", [-2.0, 1.0, 0.0]));
    is_stopped_at_its_sides(&moved, [STAGE_AT[0] - 2.0, STAGE_AT[1] + 1.0, 0.0]);
    // Until somebody has the hall's walkable space fitted again.
    assert!(found(&s, "rooms-apart") > 0, "the checks name it");
    let mended = also(&s, r#"{"op":"refitWalked","args":["$Hall"]}"#);
    walks_off_and_onto(&mended, STAGE_AT);
    assert_eq!(found(&mended, "rooms-apart"), 0);
}

// ------------------------------------------------------------------ all of the inside of a hull part

/// All of the inside of a hull part by its number, as one click makes it.
fn inside_of(part: u16, name: &str) -> String {
    format!(r#"{{"op":"makeRoom","args":[{{"inside":{part}}},{{"name":"{name}"}}]}}"#)
}

/// Hull boxes, the first of them part 1.
fn hulls(all: &[[&str; 2]]) -> State {
    all.iter().fold(empty_ship().unwrap(), |s, [min, max]| also(&s, &hull(min, max)))
}

const HULL: [&str; 2] = ["[-40,-30,-20]", "[40,30,25]"];

#[test]
fn a_room_in_a_hull_part_is_gone_round() {
    let booth = made("box", "Booth", [14.0, 12.0, 9.0], &at([5.0, 3.0, -6.0]));
    let cupola = inside_of(1, "Cupola");
    // Whichever is made first, and nobody says that one stands in the other.
    for order in [[&booth, &cupola], [&cupola, &booth]] {
        let s = order.iter().fold(hulls(&[HULL]), |s, e| also(&s, e));
        let there = |s: &State, p: Vec3| holding(s, &p);
        assert_eq!((there(&s, [5.0, 3.0, -3.0]), there(&s, [5.0, 3.0, 8.0]), there(&s, [25.0, 3.0, -3.0])), (vec!["Booth".to_owned()], vec!["Cupola".to_owned()], vec!["Cupola".to_owned()]));
        let moved = also(&s, &moves("Booth", [-25.0, 0.0, 0.0]));
        assert_eq!((there(&moved, [5.0, 3.0, -3.0]), there(&moved, [-20.0, 3.0, -3.0])), (vec!["Cupola".to_owned()], vec!["Booth".to_owned()]));
    }
    let bare = also(&hulls(&[HULL]), &cupola);
    let gone = also(&also(&bare, &booth), r#"{"op":"removeRoom","args":["$Booth"]}"#);
    assert!(bytes_but_next(&gone) == bytes_but_next(&bare), "the booth gone, the room is as it was");
}

#[test]
fn two_hull_parts_that_meet_keep_hull_between_them() {
    // They run into each other by 10 ft.
    let ship = hulls(&[["[-40,-20,-15]", "[5,20,15]"], ["[-5,-20,-15]", "[40,20,15]"]]);
    let s = also(&also(&ship, &inside_of(1, "First")), &inside_of(2, "Second"));
    // The first has all of its own; the second begins as far from it as it stays from its hull.
    let ends = 5.0 - HULL_INSET_FT;
    let begins = ends + HULL_INSET_FT;
    let there = |x: f64| holding(&s, &[x, 1.3, 0.7]);
    assert_eq!((there(ends - 0.3), there((ends + begins) / 2.0), there(begins + 0.3)), (vec!["First".to_owned()], vec![], vec!["Second".to_owned()]));
    let w = Walks::of(&s);
    let (a, b) = ([-10.0, 1.3, 0.7], [20.0, 1.3, 0.7]);
    // And nobody walks through what they see: from each side they come up to the skin of the other part, which stands in their room.
    let (to_second, to_first) = (w.stopped(&a, &b), w.stopped(&b, &a));
    assert!(to_second.iter().all(|x| (x - 10.0 + 5.0).abs() < 0.2) && to_first.iter().all(|x| (20.0 - x - 5.0).abs() < 0.2), "{to_second:?} {to_first:?}");
}

#[test]
fn inner_walls_on_and_off_is_as_before() {
    let set = |s: &State, on: bool| also(s, &format!(r#"{{"op":"setRoom","args":["$Cupola",{{"innerWalls":{on}}}]}}"#));
    let bare = also(&hulls(&[HULL]), &inside_of(1, "Cupola"));
    assert!(matches!(room(&bare, "Cupola").seen, Space::Hull { .. }), "one looks through the hull from inside");
    let lined = set(&bare, true);
    let Space::Parts(ids) = &room(&lined, "Cupola").seen else { panic!("it has no walls of its own") };
    let walls = lined.design().parts.held(ids[0]).unwrap();
    let b = part_bounds(walls).unwrap();
    assert!(ids.len() == 1 && walls.ty == MESH && (0..3).all(|k| (b.min[k] - [-40.0, -30.0, -20.0][k]).abs() < 0.1 && (b.max[k] - [40.0, 30.0, 25.0][k]).abs() < 0.1), "{b:?}");
    // People get as far as before.
    let far = |s: &State| Walks::of(s).stopped(&[20.3, 1.2, 0.7], &[50.0, 1.2, 0.7]);
    assert_eq!(far(&lined), far(&bare));
    assert!(bytes(&set(&lined, true)).unwrap() == bytes(&lined).unwrap() && bytes(&set(&bare, false)).unwrap() == bytes(&bare).unwrap(), "nothing to do is nothing done");
    assert!(bytes(&set(&lined, false)).unwrap() == bytes(&bare).unwrap());
}

/// A room made from a hull part before it could have all of the inside: people were kept near its floors.
#[test]
fn an_old_room_is_refitted_on_request_only() {
    let old = r#"{"op":"makeRoom","args":[{"seen":{"kind":"parts","ids":[1]},"walked":{"kind":"fit","of":[1],"options":{"headroomFt":6.2336,"maxSlopeDeg":45,"insetFt":0.6562,"floorFt":0.2461,"sideFt":0.6562,"maxFaces":64},"pieces":[]}},{"name":"Cabin","surfaces":{"floor":"none","walls":"none","ceiling":"none"}}]}"#;
    let s = also(&hulls(&[HULL]), old);
    let (low, high) = ([3.3, 2.2, -17.0], [3.3, 2.2, 15.0]);
    let is_old = |s: &State| {
        assert!(matches!(&room(s, "Cabin").walked, Walked::Space(x) if matches!(**x, Space::Fit { .. })));
        assert_eq!((holding(s, &low), holding(s, &high)), (vec!["Cabin".to_owned()], vec![]));
    };
    is_old(&s);
    let walked = |s: &State| room(s, "Cabin").parts.iter().filter(|p| p.job == OwnedJob::Walked).filter_map(|p| s.design().parts.held(p.part?).cloned()).collect::<Vec<_>>();
    // Other edits, of it and beside it, leave it so.
    for edit in [r#"{"op":"setRoom","args":["$Cabin",{"access":1}]}"#.to_owned(), r#"{"op":"setRoom","args":["$Cabin",{"name":"Cabin"}]}"#.to_owned(), hull("[60,0,0]", "[70,10,10]")] {
        let now = also(&s, &edit);
        is_old(&now);
        assert_eq!(walked(&now).iter().map(|p| part_bounds(p).unwrap()).collect::<Vec<_>>(), walked(&s).iter().map(|p| part_bounds(p).unwrap()).collect::<Vec<_>>(), "{edit}");
    }
    let now = also(&s, r#"{"op":"refitWalked","args":["$Cabin"]}"#);
    let r = room(&now, "Cabin");
    assert!(matches!(&r.walked, Walked::Space(x) if matches!(&**x, Space::Filled { of, .. } if of[..] == [PartId(1)])) && matches!(r.seen, Space::Hull { .. }), "{:?}", r.walked);
    // Its gravity stays, and goes up to the hull.
    let w = Walks::of(&now);
    w.goes(&low, &high);
    w.weighs_from(&low, &high);
}
