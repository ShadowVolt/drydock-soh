// SPDX-License-Identifier: MIT
//! The record of a body and its net (companion/body.rs, build/body/net.rs): Task 1.

use super::super::net::{closes, mirrored, pair, placed, unplaced, way_by, Net, Pick, Picked};
use super::{area_of, box_of, line_of, made, middle, rings, smooth_hull, BOX_RINGS};
use crate::companion::body::{BodyArea, BodyDrawing, BodyLine, BodyPoint, BodyStep, MOST_AREAS};
use crate::companion::drawings::{drawing_of, read_drawing, with_drawing, write_drawing, Drawing, DRAWINGS_VERSION};
use crate::companion::index::ReadCompanionO;
use crate::companion::text::{read, write};
use crate::format::parts::PartId;
use crate::js::json::Map;
use crate::model::mat4::{apply_point, Mat4};
use crate::model::testing::tells;
use crate::vec3::{distance, newell, Vec3};
use crate::wire::Value;
use std::sync::Arc;

fn net(b: &BodyDrawing) -> Net<'_> {
    Net::of(b).unwrap_or_else(|e| panic!("{}", e.message))
}

/// A box with a line of each kind, a cut with its cutter, and a key that this version doesn't know.
fn full() -> BodyDrawing {
    let mut b = box_of([0.0; 3], [4.0, 6.0, 2.0]);
    b.points[0].corner = true;
    b.lines[0].straight = true;
    b.lines[1].hard = false;
    b.lines[2].handles = Some([[0.1, 0.25, -1.0 / 3.0], [0.0, -2.0, 0.0]]);
    b.lines[2].held = true;
    b.lines[3].steps = Some(7);
    b.areas[1].inner = Some([[0.0, 0.0, 0.5], [0.0; 3], [1.0, 0.0, 0.0], [0.0, 0.0, -0.5]]);
    b.areas[2].turned = true;
    b.plain_lines = true;
    let mut more = Map::new();
    more.insert("later".to_owned(), Value::Num(3.0));
    b.extra = Some(Arc::new(more));
    let (cut, plates) = (b.new_id(), b.new_id());
    b.steps = vec![
        BodyStep { id: cut, op: "cutPart".to_owned(), args: vec![Value::Null, Value::Null, Value::Obj(Map::new())], cutter: Some(Arc::new(box_of([1.0; 3], [2.0; 3]))), extra: None },
        BodyStep { id: plates, op: "addPlates".to_owned(), args: vec![Value::Null, Value::List(vec![])], cutter: None, extra: None },
    ];
    b
}

#[test]
fn a_body_reads_back_as_written() {
    let b = Drawing::Body(full());
    assert_eq!(read_drawing(&write_drawing(&b)), Ok(b.clone()));
    // Through the file too, in the version that forms have, beside which an older Drydock keeps it.
    let c = with_drawing(&Arc::default(), PartId(3), Some(b)).unwrap();
    let back = read(&write(&c, None), &ReadCompanionO::default());
    assert!(back.warnings.is_empty() && back.companion.drawings == c.drawings, "{:?}", back.warnings);
    assert_eq!(DRAWINGS_VERSION, 1);
}

/// A quarter turn about z, twice as large, and off to the side.
const MOVE: Mat4 = [0.0, -2.0, 0.0, 30.0, 2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 2.0, 5.0, 0.0, 0.0, 0.0, 1.0];
/// Longer, and on the other side of the ship.
const ACROSS: Mat4 = [-1.0, 0.0, 0.0, 7.0, 0.0, 3.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.1, 0.0, 0.0, 0.0, 1.0];

#[test]
fn a_body_moved_whole_changes_its_frame_alone() {
    let c = with_drawing(&Arc::default(), PartId(3), Some(Drawing::Body(full()))).unwrap();
    let c = crate::companion::drawings::follow_drawings(&c, &[PartId(3)], &MOVE);
    let now = drawing_of(&c, PartId(3)).and_then(|x| x.body()).unwrap();
    assert_eq!(now, BodyDrawing { frame: MOVE, ..full() });
}

#[test]
fn what_a_tool_leaves_alone_comes_back_to_the_bit() {
    for frame in [MOVE, ACROSS] {
        let was = BodyDrawing { frame, ..full() };
        let here = placed(&was).unwrap();
        assert_eq!(unplaced(here.clone(), &was).unwrap(), was);
        // In the ship its rings go round counterclockwise from outside, on the mirrored side too.
        let n = net(&here);
        let centre = apply_point(&frame, &[2.0, 3.0, 1.0]);
        for a in &here.areas {
            let ring: Vec<Vec3> = a.ring.iter().map(|p| n.at(*p)).collect();
            assert!(crate::vec3::dot(&newell(&ring), &crate::vec3::sub(&ring[0], &centre)) > 0.0, "area {}", a.id);
        }
        // The curves are made where they always were.
        assert!(was.points.iter().all(|p| distance(&p.at, &n.made_at(p.id)) < 1e-12));
        // One point moved: that one alone has other numbers, and its new place is the one that was asked for.
        let mut to = here.clone();
        to.points[4].at[2] += 1.0;
        let now = unplaced(to.clone(), &was).unwrap();
        assert!(now.points.iter().zip(&was.points).all(|(a, b)| (a == b) == (a.id != was.points[4].id)));
        assert!(distance(&apply_point(&frame, &now.points[4].at), &to.points[4].at) < 1e-9);
        // The inner points stay beside their corners.
        let (inner, corners) = (here.areas[1].inner.unwrap(), n.corners(here.areas[1].id));
        let own = net(&was).corners(was.areas[1].id);
        for (k, p) in corners.iter().enumerate() {
            let at = own.iter().position(|q| q == p).unwrap();
            assert_eq!(inner[k], way_by(&frame, &was.areas[1].inner.unwrap()[at]));
        }
    }
}

#[test]
fn each_broken_record_is_refused_in_words() {
    // Its points are 1 to 8, its lines 9 to 20 and its areas 21 to 26.
    let whole = box_of([0.0; 3], [4.0, 6.0, 2.0]);
    let broken = |change: &dyn Fn(&mut BodyDrawing), names: &[u32]| {
        let mut b = whole.clone();
        change(&mut b);
        let said = Net::of(&b).err().unwrap_or_else(|| panic!("not refused: {names:?}")).message;
        assert!(tells(&said, &names.iter().map(|n| f64::from(*n)).collect::<Vec<_>>()), "\"{said}\" without {names:?}");
        // The file's reader says the same and keeps the record.
        assert!(read_drawing(&write_drawing(&Drawing::Body(b.clone()))).is_err(), "read: {said}");
        assert!(with_drawing(&Arc::default(), PartId(3), Some(Drawing::Body(b))).is_err(), "stored: {said}");
    };
    // An area of two points, one that has a point twice, one point too few, and a point that never was.
    broken(&|b| b.areas[0].ring.truncate(2), &[21, 2]);
    broken(&|b| b.areas[0].ring[2] = b.areas[0].ring[0], &[21, 1]);
    broken(&|b| b.points.truncate(7), &[15, 8]);
    broken(&|b| b.areas[0].ring[1] = 700, &[21, 700]);
    // Two points in one place, with the place, and numbers that are none.
    broken(&|b| b.points[1].at = b.points[0].at, &[1, 2, 0]);
    broken(&|b| b.points[1].at[2] = f64::NAN, &[2]);
    broken(&|b| b.lines[0].handles = Some([[f64::INFINITY; 3]; 2]), &[9]);
    // An id twice, and one that wasn't given yet.
    broken(&|b| b.points[1].id = 1, &[1]);
    broken(&|b| b.next = 9, &[9, 8]);
    // A line that ends where it begins, two lines between the same points, and none where an area goes along.
    broken(&|b| b.lines[0].ends[1] = b.lines[0].ends[0], &[9, 1]);
    broken(&|b| b.lines[0].ends = b.lines[1].ends, &[9, 10]);
    broken(&|b| b.lines.truncate(11), &[25, 4, 8]);
    // Two areas back to front, no area, and a line of three.
    broken(&|b| b.areas[0].ring.reverse(), &[21, 23, 12]);
    broken(&|b| b.areas.clear(), &[]);
    broken(
        &|b| {
            let (id, line, area) = (b.next, b.lines[0].ends, b.next + 1);
            b.points.push(BodyPoint { id, at: [9.0; 3], corner: false });
            b.lines.push(BodyLine { id: id + 2, ends: [line[1], id], straight: false, hard: false, handles: None, held: false, steps: None });
            b.lines.push(BodyLine { id: id + 3, ends: [id, line[0]], straight: false, hard: false, handles: None, held: false, steps: None });
            b.areas.push(BodyArea { id: area, ring: vec![line[0], line[1], id], inner: None, turned: false });
            b.next += 4;
        },
        &[9, 21, 26, 28],
    );
    broken(
        &|b| {
            let n = b.next;
            b.areas = (0..=MOST_AREAS as u32).map(|k| BodyArea { id: n + k, ring: vec![1, 2, 3], inner: None, turned: false }).collect();
            b.next += MOST_AREAS as u32 + 1;
        },
        &[MOST_AREAS as u32, MOST_AREAS as u32 + 1],
    );
}

/// A flat open field of `w` by `h` areas, all soft, its four corners marked; the place of column x and row y is `(w + 1) * y + x`.
fn field(w: u32, h: u32) -> BodyDrawing {
    let at = |x: u32, y: u32| (w + 1) * y + x;
    let places: Vec<Vec3> = (0..=h).flat_map(|y| (0..=w).map(move |x| [f64::from(x), f64::from(y), 0.0])).collect();
    let all: Vec<[u32; 4]> = (0..h).flat_map(|y| (0..w).map(move |x| [at(x, y), at(x + 1, y), at(x + 1, y + 1), at(x, y + 1)])).collect();
    let mut b = made(&places, &all.iter().map(|r| &r[..]).collect::<Vec<_>>(), |_, _| false);
    // Two lines of the rim meet there and nothing else, so they would run on into each other.
    [at(0, 0), at(w, 0), at(0, h), at(w, h)].iter().for_each(|p| b.points[*p as usize].corner = true);
    b
}

#[test]
fn four_soft_lines_run_on_in_pairs() {
    let b = field(2, 2);
    let n = net(&b);
    let [left, right, down, up] = [(3, 4), (4, 5), (1, 4), (4, 7)].map(|(p, q)| line_of(&b, p, q));
    for (l, on) in [(left, right), (right, left), (down, up), (up, down)] {
        assert_eq!(n.runs_on(l, 5), Some(on));
    }
    // On the open rim the rim's two lines run on, and the line that comes in from the field ends.
    assert_eq!((n.runs_on(line_of(&b, 0, 1), 2), n.runs_on(down, 2)), (Some(line_of(&b, 1, 2)), None));
    // At a corner nothing does.
    let mut b = b.clone();
    b.points[4].corner = true;
    let n = net(&b);
    assert!([left, right, down, up].iter().all(|l| n.runs_on(*l, 5).is_none()));
}

#[test]
fn of_three_soft_lines_two_run_on_where_they_are_nearly_straight() {
    // Two areas under one: the line between the two ends at the line over them.
    let tee = |bend: f64| made(&[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 1.0 + bend, 0.0], [2.0, 1.0, 0.0], [0.0, 2.0, 0.0], [2.0, 2.0, 0.0]], &[&[0, 1, 4, 3], &[1, 2, 5, 4], &[3, 4, 5, 7, 6]], |_, _| false);
    let on = |b: &BodyDrawing| {
        let n = net(b);
        [(3, 4), (4, 5), (1, 4)].map(|(p, q)| n.runs_on(line_of(b, p, q), 5))
    };
    // Within 10 degrees each side of level, and past it.
    let b = tee(0.08);
    assert_eq!(on(&b), [Some(line_of(&b, 4, 5)), Some(line_of(&b, 3, 4)), None]);
    assert_eq!(on(&tee(0.12)), [None; 3]);
}

#[test]
fn a_line_that_ends_on_a_bent_one_leaves_the_area_beside_it_with_four_sides() {
    // An arch over the x axis from (0, 0, 0) to (8, 0, 0), and in its top, place 2, a line ends that comes from behind. In front of it lies one area.
    let places = [[0.0, 0.0, 0.0], [8.0, 0.0, 0.0], [4.0, 0.0, 2.0], [0.0, -4.0, 0.0], [8.0, -4.0, 0.0], [0.0, 4.0, 0.0], [8.0, 4.0, 0.0], [4.0, 4.0, 2.0]];
    let mut b = made(&places, &[&[3, 4, 1, 2, 0], &[0, 2, 7, 5], &[2, 1, 6, 7]], |_, _| false);
    let (front, halves, from) = (area_of(&b, 0), [line_of(&b, 0, 2), line_of(&b, 1, 2)], line_of(&b, 2, 7));
    // The sheet's own corners: only two lines of the rim meet there, which would run on.
    b.points[3..7].iter_mut().for_each(|p| p.corner = true);
    // By the straight ways the arch turns by 53 degrees there: a corner.
    assert_eq!((net(&b).runs_on(halves[0], 3), net(&b).sides(front).len()), (None, 5));
    // By the handles of its halves, which are level there, it is one line.
    for (l, out) in halves.into_iter().zip([-1.5, 1.5]) {
        b.lines.iter_mut().filter(|x| x.id == l).for_each(|x| x.handles = Some([[-0.8 * out, 0.0, 0.9], [out, 0.0, 0.0]]));
    }
    let n = net(&b);
    assert_eq!([n.runs_on(halves[0], 3), n.runs_on(halves[1], 3), n.runs_on(from, 3)], [Some(halves[1]), Some(halves[0]), None]);
    assert_eq!(n.sides(front).len(), 4);
}

#[test]
fn a_hard_line_that_ends_among_four_runs_on_into_the_one_across() {
    // Four areas round place 4: its lines go to 1 below, 3 left, 5 right and 7 above.
    let mut b = field(2, 2);
    let [low, left, right, up] = [1, 3, 5, 7].map(|p| line_of(&b, p.min(4), p.max(4)));
    let harden = |b: &mut BodyDrawing, l: u32| b.lines.iter_mut().filter(|x| x.id == l).for_each(|x| x.hard = true);
    let on = |b: &BodyDrawing| [low, left, right, up].map(|l| net(b).runs_on(l, 5));
    let all = [Some(up), Some(right), Some(left), Some(low)];
    assert_eq!(on(&b), all);
    // With one hard line it and the one across go on; the two beside it end there, so that the flat skin along the hard line stays flat.
    harden(&mut b, low);
    assert_eq!(on(&b), [Some(up), None, None, Some(low)]);
    // With a second one the two hard ones go on into each other, and the soft ones end there.
    harden(&mut b, right);
    assert_eq!(on(&b), [Some(right), None, Some(low), None]);
}

#[test]
fn two_hard_lines_run_on_and_three_do_not() {
    let b = smooth_hull();
    let n = net(&b);
    // Round the rim of an end, where a soft line comes in as well.
    let (a, z, soft) = (line_of(&b, 0, 1), line_of(&b, 1, 2), line_of(&b, 1, 9));
    assert_eq!((n.runs_on(a, 2), n.runs_on(z, 2), n.runs_on(soft, 2)), (Some(z), Some(a), None));
    assert_eq!(n.runs_on(soft, 10), Some(line_of(&b, 9, 17)));
    // At a corner of a box three are hard.
    let b = box_of([0.0; 3], [1.0; 3]);
    let n = net(&b);
    assert!(b.lines.iter().all(|l| l.ends.iter().all(|p| n.runs_on(l.id, *p).is_none())));
}

/// A box whose top's front edge has one more point, `off` before the middle of it, with the front parted there. The top has five points.
fn parted_box(off: f64) -> BodyDrawing {
    let places = [[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [4.0, 4.0, 0.0], [0.0, 4.0, 0.0], [0.0, 0.0, 4.0], [4.0, 0.0, 4.0], [4.0, 4.0, 4.0], [0.0, 4.0, 4.0], [2.0, 0.0, 0.0], [2.0, -off, 4.0]];
    let all: [&[u32]; 7] = [&[0, 3, 2, 1, 8], &[4, 9, 5, 6, 7], &[0, 8, 9, 4], &[8, 1, 5, 9], BOX_RINGS[3], BOX_RINGS[4], BOX_RINGS[5]];
    made(&places, &all, |p, q| pair(p, q) != [8, 9])
}

#[test]
fn four_points_are_four_corners_at_any_angle() {
    // A flat quad with one point on the way between its neighbors, and pushed in past it.
    for in_by in [0.0, 0.05, 1.0] {
        let b = made(&[[0.0, 0.0, 0.0], [2.0, in_by, 0.0], [4.0, 0.0, 0.0], [2.0, 4.0, 0.0], [2.0, 1.0, -4.0]], &[&[0, 1, 2, 3], &[1, 0, 4], &[2, 1, 4], &[3, 2, 4], &[0, 3, 4]], |_, _| true);
        assert_eq!(net(&b).sides(area_of(&b, 0)).len(), 4, "{in_by}");
    }
}

#[test]
fn a_side_of_two_lines_is_one_side() {
    let b = parted_box(0.0);
    let n = net(&b);
    let top = area_of(&b, 1);
    assert_eq!(n.sides(top), [vec![line_of(&b, 4, 9), line_of(&b, 5, 9)], vec![line_of(&b, 5, 6)], vec![line_of(&b, 6, 7)], vec![line_of(&b, 4, 7)]]);
    assert_eq!((n.corners(top), n.shares(&n.sides(top)[0])), (vec![5, 6, 7, 8], vec![0.0, 0.5, 1.0]));
    // The two hard lines of the edge run on into each other however far the point is pulled. Marked corner, it is one from 10 degrees on.
    assert_eq!(net(&parted_box(1.0)).sides(top).len(), 4);
    let corner = |off: f64| {
        let mut b = parted_box(off);
        b.points[9].corner = true;
        net(&b).sides(top).len()
    };
    assert_eq!((corner(0.0), corner(0.1), corner(1.0)), (4, 4, 5));
    // A point pulled into the area opens its corner past 180 degrees.
    assert_eq!(corner(-1.0), 4);
    // All lines round the end of a cylinder run on: it has one side.
    let b = rings(4, &[[0.0, 2.0, 2.0], [6.0, 2.0, 2.0]]);
    let n = net(&b);
    assert_eq!((n.sides(area_of(&b, 4)).len(), n.sides(area_of(&b, 0)).len()), (1, 4));
}

#[test]
fn a_ring_goes_through_an_area_with_two_lines_on_one_side() {
    let b = parted_box(0.0);
    let n = net(&b);
    // From the edge at the back of the top, a quarter of the way from the left: over the top, down the left half of the front, and round.
    let (back, areas) = (line_of(&b, 6, 7), |l: &[usize]| l.iter().map(|k| area_of(&b, *k)).collect::<Vec<_>>());
    let from = n.line_by(back).unwrap().ends[0];
    assert_eq!(from, 7);
    let ring = n.ring_from(back, 0.75);
    assert!(closes(&ring));
    let mut crossed: Vec<u32> = ring.iter().map(|c| c.area).collect();
    crossed.sort_unstable();
    assert_eq!(crossed, areas(&[0, 1, 2, 5]));
    // It crosses the front's left edge halfway, as that is half as long as the side.
    let front = ring.iter().flat_map(|c| [c.enter, c.leave]).find(|x| x.line == line_of(&b, 4, 9)).unwrap();
    assert!((front.at - 0.5).abs() < 1e-9);
    // Through the middle it comes to the point that is there, and ends.
    let ring = n.ring_from(back, 0.5);
    assert!(!closes(&ring));
    assert_eq!(ring.iter().map(|c| c.area).collect::<Vec<_>>(), [area_of(&b, 0), area_of(&b, 5), area_of(&b, 1)]);
    let ends = [ring[0].enter, ring[2].leave];
    assert!(ends.iter().all(|x| x.at == 0.0 || x.at == 1.0), "{ends:?}");
}

#[test]
fn a_ring_ends_at_an_open_rim_and_at_an_area_without_four_sides() {
    let b = field(3, 1);
    let n = net(&b);
    let ring = n.ring_from(line_of(&b, 1, 5), 0.25);
    assert!(!closes(&ring));
    // All three, from one rim to the other, at the same height.
    assert_eq!(ring.iter().map(|c| c.area).collect::<Vec<_>>(), b.areas.iter().rev().map(|a| a.id).collect::<Vec<_>>());
    assert!(ring.iter().all(|c| (c.enter.at - 0.25).abs() < 1e-9 && (c.leave.at - 0.25).abs() < 1e-9));
    assert!(ring.windows(2).all(|w| w[0].leave == w[1].enter));
    // Along the hull it runs from end to end, whose areas have one side each.
    let b = smooth_hull();
    let n = net(&b);
    let ring = n.ring_from(line_of(&b, 16, 17), 0.5);
    assert_eq!((ring.len(), closes(&ring)), (5, false));
    // And round it, it closes.
    let ring = n.ring_from(line_of(&b, 16, 24), 0.5);
    assert_eq!((ring.len(), closes(&ring)), (8, true));
}

#[test]
fn a_loop_of_lines_goes_as_far_as_they_run_on() {
    let b = smooth_hull();
    let n = net(&b);
    let run = |p: u32, q: u32| n.run_of(line_of(&b, p, q));
    // Round the hull, from the line given on; round the hard rim of an end; and along it, from end to end.
    let round: Vec<u32> = (0..8).map(|k| line_of(&b, 16 + k, 16 + (k + 1) % 8)).collect();
    assert_eq!((run(16, 17), run(0, 1).len()), (round, 8));
    assert_eq!(run(17, 25), (0..5).map(|i| line_of(&b, 8 * i + 1, 8 * i + 9)).collect::<Vec<_>>());
    // On a box each ends at its corners.
    let b = box_of([0.0; 3], [1.0; 3]);
    assert!(b.lines.iter().all(|l| net(&b).run_of(l.id) == [l.id]));
}

#[test]
fn a_pick_has_its_mirror_image() {
    let (b, s) = (smooth_hull(), middle());
    let n = net(&b);
    let picked = |points: &[u32], lines: &[(u32, u32)], areas: &[usize]| Picked { points: points.iter().map(|p| p + 1).collect(), lines: lines.iter().map(|(p, q)| line_of(&b, *p, *q)).collect(), areas: areas.iter().map(|k| area_of(&b, *k)).collect() };
    // Point k of a ring of eight is across from 3 - k, area k from 2 - k.
    assert_eq!(mirrored(&n, &picked(&[8, 9], &[(8, 16)], &[0]), &s), picked(&[11, 10], &[(11, 19)], &[2]));
    let x = Pick::of(&n, picked(&[8], &[(9, 10)], &[1, 0]), Some(&s));
    assert_eq!((x.own, x.image, x.middle), (picked(&[8], &[], &[0]), picked(&[11], &[], &[2]), picked(&[], &[(9, 10)], &[1])));
    assert_eq!(x.across.map(|m| apply_point(&m, &[2.0, 1.0, 1.0])), Some([-2.0, 1.0, 1.0]));
    // Picked on both sides, the side that is kept goes first.
    let x = Pick::of(&n, picked(&[11, 8], &[], &[]), Some(&s));
    assert_eq!((x.own.points.clone(), x.image.points.clone(), x.all().points), (vec![9], vec![12], vec![9, 12]));
    // Without symmetry it is as it was picked.
    let x = Pick::of(&n, picked(&[11, 8], &[], &[]), None);
    assert_eq!((x.own.points, x.image.points.len(), x.across), (vec![12, 9], 0, None));
}
