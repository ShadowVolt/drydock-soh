// SPDX-License-Identifier: MIT
//! The figures beside a drag (place.rs): how a room sits, what a preview says, and what a room snaps to.

use super::crew::{named, ship as sent};
use super::following::key;
use super::kit::{also, at, made, moves, room as record, two_rooms};
use super::rooms::{at as place, hull, rect, room};
use crate::companion::{GapReason, RoomBox, Text};
use crate::interior::place::{drag_figures, room_placed, snap_points, SnapKind};
use crate::interior::runs::run_length;
use crate::model::edit::State;
use crate::vec3::{distance, Vec3};

#[test]
fn a_room_that_pokes_out_says_where_and_one_in_another_says_which() {
    let o = place(0.0, 0.0, 0.0);
    let s = sent(&[
        hull("[-20,-20,-6]", "[40,20,20]"),
        // Its lower end is 7 ft high.
        room("Cabin", &o, &[rect("p1", [0.0, -8.0, 10.0, 8.0], 0.0, 10.0), rect("p2", [10.0, -8.0, 16.0, 8.0], 0.0, 7.0)]),
        room("Porch", &o, &[rect("p1", [30.0, -8.0, 46.0, 8.0], 0.0, 9.0)]),
        room("Nook", &o, &[rect("p1", [6.0, -4.0, 14.0, 4.0], 0.0, 6.5)]),
        room("Far", &o, &[rect("p1", [18.0, -8.0, 26.0, 8.0], 0.0, 9.0)]),
    ]);
    let of = |name: &str| room_placed(s.design(), s.companion(), named(s.companion(), name).0).unwrap();
    let names = |l: Vec<Text>| l.iter().map(ToString::to_string).collect::<Vec<_>>();
    let cabin = of("Cabin");
    assert_eq!((cabin.outside_hull.len(), cabin.lowest_ft), (0, Some(7.0)));
    assert_eq!(names(cabin.overlaps), ["Nook"]);
    assert_eq!((names(of("Nook").overlaps), names(of("Far").overlaps)), (vec!["Cabin".to_owned()], vec![]));
    let mut out = of("Porch").outside_hull;
    out.sort_by(|a, b| a[1].total_cmp(&b[1]).then(a[2].total_cmp(&b[2])));
    assert_eq!(out, [[46.0, -8.0, 0.0], [46.0, -8.0, 9.0], [46.0, 8.0, 0.0], [46.0, 8.0, 9.0]]);
}

#[test]
fn a_drag_shows_what_stretches_what_comes_apart_and_what_is_too_near() {
    // A loft with its floor 4 ft over East's seen ceiling.
    let s = also(&two_rooms(), &made("box", "Loft", [14.0, 16.0, 9.0], &at([37.0, 0.0, 14.0])));
    let shown = |by: Vec3| {
        let preview: State = also(&s, &moves("East", by));
        drag_figures(&s, &preview, &[key(&s, "East")]).unwrap()
    };
    let along = shown([12.0, 0.0, 0.0]);
    assert_eq!((along.placed.len(), along.placed[0].1.outside_hull.len()), (1, 0));
    assert_eq!(along.follow.stretches.iter().map(|m| (record(&s, "Hallway").name.to_string(), run_length(&m.run))).collect::<Vec<_>>(), [("Hallway".to_owned(), 42.0)]);
    assert!(along.follow.gaps.is_empty() && along.too_near.is_empty());
    // Under a foot of slab would be left, so East's walked top is kept lower: nothing is too near.
    assert!(shown([0.0, 0.0, 3.8]).too_near.is_empty());
    let up = shown([0.0, 0.0, 7.0]);
    assert_eq!(up.follow.gaps.iter().map(|g| g.gap.why).collect::<Vec<_>>(), [GapReason::Height]);
    assert_eq!(up.too_near.iter().map(ToString::to_string).collect::<Vec<_>>(), ["Loft"]);
    // Through the hull's side at x = 160: the four corners past it.
    assert_eq!(shown([120.0, 0.0, 0.0]).placed[0].1.outside_hull.len(), 4);
}

#[test]
fn a_room_snaps_to_rooms_floors_and_the_hull_near_it() {
    let s = sent(&[hull("[-40,-30,-10]", "[60,30,40]"), room("Cabin", &place(0.0, 0.0, 0.0), &[rect("p1", [0.0, -8.0, 16.0, 8.0], 0.0, 10.0)]), room("Loft", &place(0.0, 0.0, 12.0), &[rect("p1", [0.0, -8.0, 16.0, 8.0], 0.0, 10.0)])]);
    let all = |near: &RoomBox| snap_points(s.design(), s.companion(), near).unwrap();
    let of = |l: &[crate::interior::place::SnapPoint], k: SnapKind| l.iter().filter(|p| p.kind == k).map(|p| p.at).collect::<Vec<Vec3>>();
    let has = |l: &[Vec3], p: Vec3| l.iter().any(|q| distance(q, &p) < 1e-6);

    let l = all(&RoomBox { min: [-41.0, -31.0, -11.0], max: [61.0, 31.0, 41.0] });
    let (corners, walls, hulls) = (of(&l, SnapKind::Corner), of(&l, SnapKind::Wall), of(&l, SnapKind::Hull));
    assert_eq!((corners.len(), walls.len(), hulls.len()), (8, 8, 8));
    assert!([[0.0, -8.0, 0.0], [16.0, 8.0, 12.0]].iter().all(|p| has(&corners, *p)) && has(&walls, [8.0, -8.0, 0.0]) && has(&walls, [16.0, 0.0, 0.0]));
    assert!(has(&hulls, [60.0, 30.0, 40.0]) && has(&of(&l, SnapKind::Center), [8.0, 0.0, 5.0]));
    // The heights of both floors, under the middle of the box.
    assert_eq!(of(&l, SnapKind::Floor), [[10.0, 0.0, 0.0], [10.0, 0.0, 12.0]]);

    // A small box by one corner has that corner alone, and nothing far away.
    let near = all(&RoomBox { min: [-1.0, -9.0, 0.5], max: [1.0, -7.0, 1.0] });
    assert!(near.is_empty(), "{}", near.len());
}

/// `at` of a hull's own inside is in the room's frame, as all of the record is: a room turned and moved lines the hull it stands in, not
/// the one that happens to be round the same numbers in the ship.
#[test]
fn a_turned_room_lines_the_hull_it_stands_in() {
    let hulls = [hull("[-15,-15,-10]", "[15,15,20]"), hull("[80,30,-10]", "[120,70,20]")];
    let (c, s) = (0.6, 0.8);
    // 0.6 and 0.8 are a turn of 53 degrees; (5, -5, 3) in it is (107, 51, 4) in the ship.
    let turned = [c, -s, 0.0, 100.0, s, c, 0.0, 50.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 0.0, 1.0];
    let line = |frame: &crate::model::mat4::Mat4, p: Vec3| format!(r#"{{"op":"makeRoom","args":[{{"seen":{{"kind":"hull","ids":[2],"at":{p:?}}},"walked":null,"frame":{frame:?}}},{{"name":"Hold","line":true}}]}}"#);
    let lined = |edit: String| {
        let s = sent(&[&hulls[..], &[edit]].concat());
        let r = record(&s, "Hold");
        let crate::companion::Space::Parts(ids) = &r.seen else { panic!("not lined") };
        let mut l: Vec<Vec3> = s.design().parts.held(ids[0]).unwrap().meshes().flat_map(|m| m.shape.pos.view().iter().copied().collect::<Vec<_>>()).collect();
        l.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])).then(a[2].total_cmp(&b[2])));
        l
    };
    let there = lined(line(&turned, [5.0, -5.0, 3.0]));
    let b = crate::vec3::box_of(&there).unwrap();
    // Set in by 0.05 ft from the second hull's walls.
    assert!(distance(&b.min, &[80.05, 30.05, -9.95]) < 1e-9 && distance(&b.max, &[119.95, 69.95, 19.95]) < 1e-9, "{b:?}");
    assert_eq!(there, lined(line(&at([0.0; 3]), [107.0, 51.0, 4.0])));
}
