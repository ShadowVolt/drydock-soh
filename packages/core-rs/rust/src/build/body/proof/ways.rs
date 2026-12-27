// SPDX-License-Identifier: MIT
//! What points, lines and areas are, the shapes of Add, and a net for an old part (ways.rs, shapes.rs, from_mesh.rs, view.rs): Task 4.

use super::super::curve::{at, curve, is_straight};
use super::super::draft::Draft;
use super::super::from_mesh::{found, net_of};
use super::super::net::{Net, Pick, Picked};
use super::super::patch::{kind_of, AreaKind};
use super::super::shapes::shape_body;
use super::super::skin::{skin, spot_on};
use super::super::surface::Surface;
use super::super::view::{body_view, reading, reading_of, Said};
use super::super::ways::{areas_set, lines_set, points_set, settle_new, AreaShape, AreaWay, LineWay, PointWay};
use super::super::went::Changed;
use super::{area_of, box_of, line_of, made, middle, smooth_hull, BOX_RINGS};
use crate::build::hull::elements::MeshElements;
use crate::build::hull::on_edges::tests::halved;
use crate::build::hull::kernel::{check_closed_solid, closest_on_tri};
use crate::build::hull::select::{EdgeRef, FaceSelector};
use crate::build::shapes::{box_, loft, mesh, wedge, LoftOpts, LoftSection, WedgeSlope};
use crate::companion::body::BodyDrawing;
use crate::companion::Axis;
use crate::format::part_types::HULL;
use crate::format::parts::{PartBody, PartId};
use crate::geometry::rasterise::mesh_tris;
use crate::js::jsmath::{cos, hypot2, sin};
use crate::mesh::{Columns, Mesh};
use crate::model::edit::State;
use crate::model::testing;
use crate::vec3::{distance, dot, length, lerp, sub, unit_recip_or_zero as unit, Vec3};
use crate::wire::Value;
use std::f64::consts::TAU;
use std::sync::Arc;

fn net(b: &BodyDrawing) -> Net<'_> {
    Net::of(b).unwrap_or_else(|e| panic!("{}", e.message))
}

fn lines(l: &[u32]) -> Pick {
    Pick { own: Picked { lines: l.to_vec(), ..Picked::default() }, ..Pick::default() }
}
fn areas(l: &[u32]) -> Pick {
    Pick { own: Picked { areas: l.to_vec(), ..Picked::default() }, ..Pick::default() }
}
const SMOOTH: AreaWay = AreaWay::Shape { shape: AreaShape::Smooth, across: None };
const FLAT: AreaWay = AreaWay::Shape { shape: AreaShape::Flat, across: None };
const fn one_way(across: Vec3) -> AreaWay {
    AreaWay::Shape { shape: AreaShape::OneWay, across: Some(across) }
}

fn done(x: Result<Changed, crate::format::errors::SohError>) -> Changed {
    x.unwrap_or_else(|e| panic!("{}", e.message))
}

/// A box of 10 by 10 by 10 with a ring round its middle, as a loop cut leaves it. Place `4 * level + k`; the rings of the four sides come first, the lower ones before
/// the upper ones, then the bottom and the top. The ring's own lines are settled as any new ones.
fn ringed(plain: bool) -> BodyDrawing {
    let places: Vec<Vec3> = [0.0, 5.0, 10.0].iter().flat_map(|z| [[0.0, 0.0, *z], [10.0, 0.0, *z], [10.0, 10.0, *z], [0.0, 10.0, *z]]).collect();
    let mut rings: Vec<Vec<u32>> = (0..2).flat_map(|i| (0..4).map(move |k| vec![4 * i + k, 4 * i + (k + 1) % 4, 4 * i + 4 + (k + 1) % 4, 4 * i + 4 + k])).collect();
    rings.extend([vec![3, 2, 1, 0], vec![8, 9, 10, 11]]);
    let mut b = made(&places, &rings.iter().map(|r| &r[..]).collect::<Vec<_>>(), |p, q| p / 4 != q / 4 || p / 4 != 1);
    b.plain_lines = plain;
    b.lines.iter_mut().for_each(|l| l.straight = plain);
    let ring: Vec<u32> = (0..4).map(|k| line_of(&b, 4 + k, 4 + (k + 1) % 4)).collect();
    settle_new(b, &ring).unwrap()
}

/// The same with the ring pulled out by 3 to every side.
fn pulled(plain: bool) -> BodyDrawing {
    let mut b = ringed(plain);
    for p in &mut b.points[4..8] {
        (0..2).for_each(|k| p.at[k] += if p.at[k] > 5.0 { 3.0 } else { -3.0 });
    }
    b
}

/// How far the places of a line as it is drawn are from the straight way between its ends.
fn bow(b: &BodyDrawing, line: u32) -> f64 {
    let s = skin(b).unwrap();
    let at = &s.lines.iter().find(|l| l.0 == line).unwrap().1;
    let (a, z) = (at[0], at[at.len() - 1]);
    at.iter().map(|p| crate::vec3::distance2_to_segment(p, &a, &z).sqrt()).fold(0.0, f64::max)
}

#[test]
fn a_ring_pulled_out_of_a_box_swells_and_its_edges_stay_hard() {
    let flat = ringed(false);
    // Cut and not pulled it is still the box: a ring in a side is soft, as the areas beside it lie in one plane.
    assert!(flat.areas.iter().all(|a| kind_of(&net(&flat), a.id) == AreaKind::Flat));
    let b = pulled(false);
    let n = net(&b);
    for k in 0..4 {
        assert!(!n.is_hard(line_of(&b, 4 + k, 4 + (k + 1) % 4)), "the ring is soft");
        for (p, q) in [(k, 4 + k), (4 + k, 8 + k)] {
            let up = line_of(&b, p, q);
            assert!(n.is_hard(up) && bow(&b, up) > 0.1, "the edge {p} {q} is off its chord by {}", bow(&b, up));
        }
    }
    check_closed_solid("test", &skin(&b).unwrap().faces, "the box").unwrap();
}

#[test]
fn with_plain_lines_it_stays_straight() {
    let b = pulled(true);
    assert!(b.lines.iter().all(|l| bow(&b, l.id) < 1e-12 && is_straight(&net(&b), l.id)));
    // And so does a line that a tool makes in such a body, in no other.
    for plain in [true, false] {
        let mut d = Draft::of(&ringed(plain));
        let l = d.line(1, 11);
        assert_eq!(d.to.lines.iter().find(|x| x.id == l).unwrap().straight, plain);
    }
}

#[test]
fn smooth_flat_and_one_way_each_do_what_they_say() {
    // Smooth, a whole box: every line curved and soft, every area bent both ways, and nothing to say.
    let cube = box_of([0.0; 3], [10.0, 10.0, 10.0]);
    let all: Vec<u32> = cube.areas.iter().map(|a| a.id).collect();
    let x = done(areas_set(&cube, &areas(&all), SMOOTH));
    let round = x.to;
    assert!(x.notes.is_empty() && round.lines.iter().all(|l| !l.straight && !l.hard), "{:?}", x.notes);
    assert!(all.iter().all(|a| kind_of(&net(&round), *a) == AreaKind::Smooth));
    assert_eq!(round.points, cube.points);
    // Once more changes nothing.
    assert_eq!(done(areas_set(&round, &areas(&all), SMOOTH)).to, round);

    // Flat, its top: level to 1e-9 ft again, and no other area is.
    let top = area_of(&cube, 1);
    let capped = done(areas_set(&round, &areas(&[top]), FLAT)).to;
    let s = skin(&capped).unwrap();
    for (f, of) in s.of.iter().enumerate().filter(|(_, x)| x.area == top) {
        let off = s.faces.corners(f as u32).map(|c| (s.faces.shape.pos.view().at(c)[2] - 10.0).abs()).fold(0.0, f64::max);
        assert!(off < 1e-9, "{off} at {:?}", of.uv);
    }
    assert!(all.iter().all(|a| (kind_of(&net(&capped), *a) == AreaKind::Flat) == (*a == top)));

    // One way, up and down, round the sides whose upright edges are soft.
    let sides = &all[2..];
    let upright: Vec<u32> = (0..4).map(|k| line_of(&cube, k, k + 4)).collect();
    let soft = done(lines_set(&cube, &lines(&upright), LineWay { hard: Some(false), ..LineWay::default() })).to;
    let b = done(areas_set(&soft, &areas(sides), one_way([0.0, 0.0, -2.0]))).to;
    let n = net(&b);
    assert!(upright.iter().all(|l| n.line_by(*l).unwrap().straight));
    for a in sides {
        assert_eq!(kind_of(&n, *a), AreaKind::OneWay);
        // The first of its sides runs along the floor, so `v` goes up.
        for i in 0..=8 {
            let at = |v: f64| spot_on(&n, *a, [f64::from(i) / 8.0, v]).unwrap().at;
            let (lo, hi) = (at(0.0), at(1.0));
            for j in 1..8 {
                let v = f64::from(j) / 8.0;
                assert!(crate::vec3::distance2_to_segment(&at(v), &lo, &hi).sqrt() < 1e-6, "area {a} at {i} {j}");
            }
        }
    }
    // The other direction is refused where no line runs that way.
    let why = areas_set(&cube, &areas(&[all[1]]), one_way([0.0, 0.0, 1.0])).unwrap_err().message;
    assert!(testing::tells(&why, &[f64::from(all[1])]), "{why}");
    // A cone's side is one way already, and its floor has no four sides to choose from.
    let cone = shape_body("cone", &[place([0.0; 3]), num(5.0), num(12.0)]).unwrap();
    assert_eq!(done(areas_set(&cone, &areas(&[cone.areas[0].id]), one_way([0.0, 0.0, 1.0]))).to, cone);
    let why = areas_set(&cone, &areas(&[cone.areas[4].id]), one_way([0.0, 0.0, 1.0])).unwrap_err().message;
    assert!(testing::tells(&why, &[f64::from(cone.areas[4].id)]), "{why}");
}

#[test]
fn a_corner_pulled_up_comes_down_again_and_its_neighbors_stay_flat() {
    let mut b = box_of([0.0; 3], [10.0, 8.0, 6.0]);
    b.points[6].at[2] = 7.0;
    let top = area_of(&b, 1);
    let to = done(areas_set(&b, &areas(&[top]), FLAT)).to;
    assert!(to.areas.iter().all(|a| kind_of(&net(&to), a.id) == AreaKind::Flat));
    // Along the upright edges, so that no side leans.
    for (p, q) in b.points.iter().zip(&to.points) {
        assert!((p.at[0] - q.at[0]).abs() < 1e-9 && (p.at[1] - q.at[1]).abs() < 1e-9, "{:?} to {:?}", p.at, q.at);
        assert!(p.id > 4 || p == q, "the floor stays to the bit");
    }
    // The end of a cylinder keeps its round rim.
    let mut c = shape_body("cylinder", &[place([0.0; 3]), num(5.0), num(10.0)]).unwrap();
    let end = c.areas[5].id;
    c.points[4].at[2] += 1.0;
    let to = done(areas_set(&c, &areas(&[end]), FLAT)).to;
    assert_eq!(kind_of(&net(&to), end), AreaKind::Flat);
    assert!(net(&to).lines_of(end).iter().all(|l| bow(&to, *l) > 1.0));
}

#[test]
fn flat_beside_flat_is_refused_by_name() {
    // A box whose top is two areas in one plane. A corner of one of them is pulled up: to be level it would have to take the other's points along.
    let mut b = made(
        &[[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [10.0, 10.0, 0.0], [0.0, 10.0, 0.0], [0.0, 0.0, 5.0], [5.0, 0.0, 5.0], [10.0, 0.0, 5.0], [10.0, 10.0, 5.0], [5.0, 10.0, 5.0], [0.0, 10.0, 5.0]],
        &[&[3, 2, 1, 0], &[4, 5, 8, 9], &[5, 6, 7, 8], &[0, 1, 6, 5, 4], &[1, 2, 7, 6], &[2, 3, 9, 8, 7], &[3, 0, 4, 9]],
        |p, q| (p, q) != (5, 8),
    );
    // Else the edge that runs on past the seam would bend the other area too.
    b.lines.iter_mut().for_each(|l| l.straight = true);
    b.points[7].at[2] = 6.0;
    let (left, right) = (area_of(&b, 1), area_of(&b, 2));
    let why = areas_set(&b, &areas(&[right]), FLAT).unwrap_err().message;
    assert!(testing::tells(&why, &[f64::from(left)]) && !testing::tells(&why, &[f64::from(right)]), "{why}");
    // Picked together they come into one plane.
    let to = done(areas_set(&b, &areas(&[left, right]), FLAT)).to;
    assert!([left, right].iter().all(|a| kind_of(&net(&to), *a) == AreaKind::Flat));
    // A whole ball can't.
    let ball = done(areas_set(&box_of([0.0; 3], [10.0; 3]), &areas(&(21..=26).collect::<Vec<_>>()), SMOOTH)).to;
    assert!(areas_set(&ball, &areas(&(21..=26).collect::<Vec<_>>()), FLAT).is_err());
}

#[test]
fn one_side_of_a_box_made_smooth_says_what_to_pick() {
    let b = box_of([0.0; 3], [10.0, 10.0, 10.0]);
    let x = done(areas_set(&b, &areas(&[area_of(&b, 1)]), SMOOTH));
    assert_eq!(x.notes, ["nothing bends yet, as its edges are hard or end at hard corners. Select the 4 faces beside it as well"]);
    assert_eq!(skin(&x.to).unwrap().faces.faces(), 6);
    // The same for a line, and one marked corner says so.
    let x = done(lines_set(&b, &lines(&[line_of(&b, 4, 5)]), LineWay { straight: Some(false), ..LineWay::default() }));
    assert!(x.notes[0].contains("hard corners"), "{:?}", x.notes);
    let mut c = shape_body("cylinder", &[place([0.0; 3]), num(5.0), num(10.0)]).unwrap();
    c.points[4..].iter_mut().for_each(|p| p.corner = true);
    let rim = net(&c).lines_of(c.areas[5].id);
    let x = done(lines_set(&c, &lines(&rim), LineWay { straight: Some(false), ..LineWay::default() }));
    assert!(x.notes[0].contains("marked Corner"), "{:?}", x.notes);
    // Three hard lines end where they meet, whatever the point says.
    let all = Pick { own: Picked { points: vec![5], ..Picked::default() }, ..Pick::default() };
    assert!(done(points_set(&b, &all, PointWay { corner: false })).notes[0].contains("more than two hard edges"));
    // One side of a box with a ring cut round it: its edges run on through the ring, and bend when that is pulled.
    let r = ringed(false);
    let x = done(areas_set(&r, &areas(&[area_of(&r, 0), area_of(&r, 4)]), SMOOTH));
    assert_eq!(x.notes, ["nothing bends yet, as all of it lies in one plane. It will as soon as one of its points is moved"]);
}

#[test]
fn a_hard_line_holds_the_shape_beside_it() {
    // The uprights of a cylinder made hard: its rims run on into nothing then, and stay round.
    let b = shape_body("cylinder", &[place([0.0; 3]), num(5.0), num(10.0)]).unwrap();
    let up: Vec<u32> = b.lines.iter().filter(|l| !l.hard).map(|l| l.id).collect();
    assert_eq!(up.len(), 4);
    let to = done(lines_set(&b, &lines(&up), LineWay { hard: Some(true), ..LineWay::default() })).to;
    assert!(to.lines.iter().all(|l| l.hard));
    let (was, now) = (skin(&b).unwrap(), skin(&to).unwrap());
    for ((_, a), (_, z)) in was.lines.iter().zip(&now.lines) {
        assert!(a.len() == z.len() && a.iter().zip(z).all(|(p, q)| distance(p, q) < 1e-9));
    }
}

#[test]
fn handles_go_the_mirrored_way_on_the_other_side() {
    // A box about the middle of the ship: the line along its top on the left and on the right.
    let b = box_of([-4.0, 0.0, 0.0], [4.0, 10.0, 6.0]);
    let n = net(&b);
    let (right, left, front) = (line_of(&b, 5, 6), line_of(&b, 4, 7), line_of(&b, 4, 5));
    let set = |line: u32, h: [Vec3; 2]| {
        let pick = Pick::of(&n, Picked { lines: vec![line], ..Picked::default() }, Some(&middle()));
        done(lines_set(&b, &pick, LineWay { handles: Some(Some(h)), ..LineWay::default() })).to
    };
    let of = |b: &BodyDrawing, line: u32| net(b).line_by(line).unwrap().handles.unwrap();
    let h = [[1.0, 3.0, 0.5], [2.0, -3.0, 0.0]];
    let to = set(right, h);
    let (r, l) = (net(&to).line_by(right).unwrap().ends[0], net(&to).line_by(left).unwrap().ends[0]);
    // Each at the end that lies across from its own.
    let there = h.map(|v| [-v[0], v[1], v[2]]);
    let same_way = (net(&to).at(r)[1] - net(&to).at(l)[1]).abs() < 1e-9;
    assert_eq!((of(&to, right), of(&to, left)), (h, if same_way { there } else { [there[1], there[0]] }));
    // One across the middle keeps both halves alike when one of its ends is bent.
    let ends = net(&b).line_by(front).unwrap().ends.map(|p| n.at(p));
    let third = |k: usize| sub(&lerp(&ends[k], &ends[1 - k], 1.0 / 3.0), &ends[k]);
    let bent = [third(0)[0], -1.0, 1.0];
    assert_eq!(of(&set(front, [bent, third(1)]), front), [bent, [-bent[0], -1.0, 1.0]]);
    // More than one line at a time is refused.
    assert!(lines_set(&b, &lines(&[right, left]), LineWay { handles: Some(Some(h)), ..LineWay::default() }).is_err());
}

/// A box hull along y with sharp edges, its rings at `y` with half width and half height. The place of the `k`th corner of ring `i` is `4 * i + k`; the last five areas are the
/// end and the four round it, smooth already.
fn blunt(at: &[[f64; 3]]) -> (BodyDrawing, Vec<u32>) {
    let places: Vec<Vec3> = at.iter().flat_map(|[y, w, h]| [[-w, *y, -h], [*w, *y, -h], [*w, *y, *h], [-w, *y, *h]]).collect();
    let n = at.len() as u32;
    let mut all: Vec<Vec<u32>> = vec![vec![0, 1, 2, 3]];
    all.extend((0..n - 1).flat_map(|i| (0..4).map(move |k| vec![4 * i + (k + 1) % 4, 4 * i + k, 4 * i + 4 + k, 4 * i + 4 + (k + 1) % 4])));
    all.push((0..4).rev().map(|k| 4 * (n - 1) + k).collect());
    let b = made(&places, &all.iter().map(|r| &r[..]).collect::<Vec<_>>(), |p, q| p / 4 != q / 4 || q < 4 || p >= 4 * (n - 1));
    let end: Vec<u32> = b.areas[b.areas.len() - 5..].iter().map(|a| a.id).collect();
    let b = done(areas_set(&b, &areas(&end), SMOOTH)).to;
    (b, end)
}
fn square_end() -> (BodyDrawing, Vec<u32>) {
    blunt(&[[-15.0, 5.0, 5.0], [5.0, 5.0, 5.0], [15.0, 5.0, 5.0]])
}
/// A hull that comes in toward a smaller end, wider than it is high.
fn blunt_hull() -> (BodyDrawing, Vec<u32>) {
    blunt(&[[-46.0, 13.1, 6.56], [0.0, 19.7, 6.56], [31.0, 16.5, 6.56], [46.0, 5.9, 2.95]])
}
/// The greatest `y` of the skin over areas.
fn length_of(b: &BodyDrawing, on: &[u32]) -> f64 {
    let n = net(b);
    let share = |k: u32| f64::from(k) / 32.0;
    on.iter().map(|a| Surface::of(&n, *a).unwrap()).flat_map(|s| (0..=32 * 33 + 32).map(move |k| s.at([share(k / 33), share(k % 33)])[1])).fold(f64::MIN, f64::max)
}

#[test]
fn round_moves_what_is_inside_and_keeps_the_length() {
    for (b, end) in [square_end(), blunt_hull()] {
        let first_free = b.points.len() as u32 - 3;
        let was = length_of(&b, &end);
        for r in [0.05, 0.5, 1.0] {
            let x = done(areas_set(&b, &areas(&end), AreaWay::Round(r)));
            assert!(x.notes.is_empty(), "{:?}", x.notes);
            for (p, q) in b.points.iter().zip(&x.to.points) {
                assert!((p == q) == (p.id < first_free), "point {} at {r}", p.id);
            }
            assert!(x.to.lines.iter().zip(&b.lines).all(|(l, o)| l == o || (l.held && l.ends.iter().any(|p| *p >= first_free))));
            let now = length_of(&x.to, &end);
            assert!((now - was).abs() < 0.01 * 10.0, "{was} to {now} at {r}");
            check_closed_solid("test", &skin(&x.to).unwrap().faces, "the hull").unwrap();
        }
    }
}

#[test]
fn round_at_nothing_changes_nothing() {
    let (b, end) = square_end();
    assert_eq!(done(areas_set(&b, &areas(&end), AreaWay::Round(0.0))).to, b);
    // An end by itself has no points inside, and a note says what to pick.
    let x = done(areas_set(&b, &areas(&end[4..]), AreaWay::Round(1.0)));
    assert!(x.to == b && x.notes[0].contains("didn't get rounder"), "{:?}", x.notes);
}

#[test]
fn round_leaves_points_on_hard_lines() {
    let (mut b, _) = blunt(&[[-30.0, 9.0, 4.5], [0.0, 11.0, 5.5], [10.0, 10.0, 5.0], [20.0, 6.0, 3.0]]);
    let nose: Vec<u32> = b.areas[b.areas.len() - 9..].iter().map(|a| a.id).collect();
    b = done(areas_set(&b, &areas(&nose), SMOOTH)).to;
    // The upper line of the ring in the nose is made hard: its two points stay, the two below it move.
    let l = line_of(&b, 10, 11);
    b.lines.iter_mut().filter(|x| x.id == l).for_each(|x| x.hard = true);
    assert!(nose.iter().all(|a| kind_of(&net(&b), *a) == AreaKind::Smooth));
    let to = done(areas_set(&b, &areas(&nose), AreaWay::Round(1.0))).to;
    assert!(to.lines.iter().find(|x| x.id == l).unwrap().hard);
    for (p, q) in b.points.iter().zip(&to.points) {
        assert_eq!(p.at != q.at, p.id > 8 && p.id != 11 && p.id != 12, "point {}", p.id);
    }
}

#[test]
fn a_whole_box_made_round_is_a_ball() {
    let b = box_of([0.0; 3], [10.0, 10.0, 10.0]);
    let all: Vec<u32> = b.areas.iter().map(|a| a.id).collect();
    let b = done(areas_set(&b, &areas(&all), SMOOTH)).to;
    let was = length_of(&b, &all);
    let to = done(areas_set(&b, &areas(&all), AreaWay::Round(1.0))).to;
    assert!((length_of(&to, &all) - was).abs() < 0.1);
    let n = net(&to);
    let far: Vec<f64> = all.iter().map(|a| Surface::of(&n, *a).unwrap()).flat_map(|s| (0..81).map(move |k| distance(&s.at([f64::from(k / 9) / 8.0, f64::from(k % 9) / 8.0]), &[5.0; 3]))).collect();
    let (lo, hi) = (far.iter().copied().fold(f64::MAX, f64::min), far.iter().copied().fold(0.0, f64::max));
    assert!(hi / lo < 1.08, "{lo} to {hi}");
}

#[test]
fn round_keeps_both_halves_alike() {
    let (b, end) = blunt_hull();
    let n = net(&b);
    let pick = Pick::of(&n, Picked { areas: end.clone(), ..Picked::default() }, Some(&middle()));
    let to = done(areas_set(&b, &pick, AreaWay::Round(1.0))).to;
    for i in 0..4 {
        let [p, q] = [to.points[4 * i].at, to.points[4 * i + 1].at];
        assert!(distance(&[-p[0], p[1], p[2]], &q) < 1e-9, "{p:?} {q:?}");
    }
    let (n, side) = (net(&to), |x: usize| to.areas[b.areas.len() - 5 + x].id);
    // The area to the right and the one to the left, at the same places seen in the mirror.
    for (u, v) in [(0.2, 0.3), (0.5, 0.5), (0.8, 0.9)] {
        let [p, q] = [spot_on(&n, side(1), [u, v]).unwrap().at, spot_on(&n, side(3), [1.0 - u, v]).unwrap().at];
        assert!(distance(&[-p[0], p[1], p[2]], &q) < 1e-9, "{p:?} {q:?}");
    }
}

/// How far the outline of an end turns at each of `n` even steps along it, seen along `k`: 0 from the side, 2 from the top.
fn turns(b: &BodyDrawing, on: &[u32], k: usize, n: usize) -> Vec<f64> {
    let net = net(b);
    let i = 2 - k;
    // The skin's outermost places by the way they face: square to it, as far as any.
    let share = |k: u32| f64::from(k) / 96.0;
    let places: Vec<[f64; 2]> = on.iter().map(|a| Surface::of(&net, *a).unwrap()).flat_map(|s| (0..97 * 97).map(move |k| {
        let p = s.at([share(k / 97), share(k % 97)]);
        [p[i], p[1]]
    })).collect();
    let at: Vec<[f64; 2]> = (0..=720).map(|s| {
        let a = f64::from(s) / 720.0 * TAU / 2.0;
        *places.iter().max_by(|p, q| (p[0] * cos(a) + p[1] * sin(a)).total_cmp(&(q[0] * cos(a) + q[1] * sin(a)))).unwrap()
    }).collect();
    let mut far = vec![0.0];
    for w in at.windows(2) {
        far.push(far[far.len() - 1] + hypot2(w[1][0] - w[0][0], w[1][1] - w[0][1]));
    }
    let whole = far[far.len() - 1];
    let even: Vec<[f64; 2]> = (0..=n).map(|s| {
        let to = whole * s as f64 / n as f64;
        let j = far.iter().position(|f| *f >= to - 1e-12).unwrap().max(1);
        let t = if far[j] > far[j - 1] { (to - far[j - 1]) / (far[j] - far[j - 1]) } else { 0.0 };
        [0, 1].map(|c| at[j - 1][c] + t * (at[j][c] - at[j - 1][c]))
    }).collect();
    even.windows(3).map(|w| {
        let (a, z) = ([w[1][0] - w[0][0], w[1][1] - w[0][1]], [w[2][0] - w[1][0], w[2][1] - w[1][1]]);
        crate::js::jsmath::atan2(a[0] * z[1] - a[1] * z[0], a[0] * z[0] + a[1] * z[1])
    }).collect()
}

#[test]
fn a_square_end_made_round_has_no_corner_in_its_outline() {
    for (b, end) in [square_end(), blunt_hull()] {
        let to = done(areas_set(&b, &areas(&end), AreaWay::Round(1.0))).to;
        for k in [0, 2] {
            // In 12 steps an even round turns by 15 degrees at each. A corner would take most of the 180 at one.
            let t = turns(&to, &end, k, 12);
            for (i, x) in t.iter().enumerate() {
                let beside = [i.checked_sub(1), Some(i + 1)].iter().flatten().filter_map(|j| t.get(*j)).fold(0.0f64, |s, x| s.max(*x));
                assert!(*x < 2.0 * beside.max(TAU / 24.0), "seen along {k}, step {i}: {t:?}");
            }
        }
        // Lines that end in one another at a free point do so in one plane: the skin has no crease there.
        let n = net(&to);
        for p in &to.points[to.points.len() - 4..] {
            let ways: Vec<Vec3> = n.lines_at(p.id).iter().map(|l| unit(&sub(&at(&curve(&n, *l, p.id), 1e-6), &p.at))).collect();
            assert!(dot(&ways[0], &unit(&crate::vec3::cross(&ways[1], &ways[2]))).abs() < 1e-3, "{ways:?}");
        }
    }
}

#[test]
fn a_new_line_is_hard_over_forty_degrees() {
    // Two areas of a tent, with its ridge at `turn` degrees.
    let tent = |turn: f64| {
        let a = turn / 2.0 * TAU / 360.0;
        let (x, z) = (4.0 * cos(a), -4.0 * sin(a));
        let b = made(&[[0.0, 0.0, 0.0], [0.0, 9.0, 0.0], [x, 0.0, z], [x, 9.0, z], [-x, 0.0, z], [-x, 9.0, z]], &[&[0, 2, 3, 1], &[0, 1, 5, 4]], |_, _| false);
        let ridge = line_of(&b, 0, 1);
        settle_new(b, &[ridge]).unwrap().lines.iter().find(|l| l.id == ridge).unwrap().hard
    };
    assert_eq!([39.9, 40.1, 90.0].map(tent), [false, true, true]);
}

// ------------------------------------------------------------------ the shapes

fn num(x: f64) -> Value {
    Value::Num(x)
}
fn place(p: Vec3) -> Value {
    Value::List(p.iter().map(|x| num(*x)).collect())
}

/// How far a place is from the true surface of a shape, and the way out there.
type Off<'a> = &'a dyn Fn(&Vec3) -> (f64, Vec3);

/// The farthest that the skin's corners and the true surface of the areas are from a shape, over the areas for which `on` holds.
fn farthest(b: &BodyDrawing, on: impl Fn(usize) -> bool, off: Off<'_>) -> f64 {
    let (n, s) = (net(b), skin(b).unwrap());
    let mut most: f64 = 0.0;
    for (i, a) in b.areas.iter().enumerate().filter(|(i, _)| on(*i)) {
        for (f, _) in s.of.iter().enumerate().filter(|(_, x)| x.area == a.id) {
            for c in s.faces.corners(f as u32) {
                most = most.max(off(s.faces.shape.pos.view().at(c)).0.abs());
            }
        }
        if kind_of(&n, a.id) == AreaKind::Flat {
            continue;
        }
        for u in 0..=10 {
            for v in 0..=10 {
                let x = spot_on(&n, a.id, [f64::from(u) / 10.0, f64::from(v) / 10.0]).unwrap();
                let (far, out) = off(&x.at);
                most = most.max(far.abs());
                assert!(dot(&x.normal, &out) > 0.999, "area {i} at {u} {v} faces {:?}, not {out:?}", x.normal);
            }
        }
    }
    most
}

#[test]
fn every_shape_is_closed_and_round_enough() {
    let c = [3.0, -20.0, 7.0];
    let of = |kind: &str, args: &[Value]| {
        let b = shape_body(kind, args).unwrap_or_else(|e| panic!("{}", e.message));
        check_closed_solid("test", &skin(&b).unwrap().faces, kind).unwrap_or_else(|e| panic!("{}", e.message));
        assert!(b.lines.iter().all(|l| !l.straight) && !b.plain_lines, "{kind}: the lines of a new shape are curved");
        b
    };
    let count = |b: &BodyDrawing| [b.points.len(), b.lines.len(), b.areas.len()];
    let b = of("box", &[place([0.0; 3]), place([4.0, 6.0, 2.0])]);
    assert_eq!((count(&b), skin(&b).unwrap().faces.faces()), ([8, 12, 6], 6));
    for slope in ["x+", "x-", "y+", "y-"] {
        let b = of("wedge", &[place([0.0; 3]), place([4.0, 6.0, 2.0]), Value::Str(slope.into())]);
        assert_eq!(count(&b), [6, 9, 5]);
        // As tall as it is told on the side it is told, and there alone.
        let k = usize::from(slope.starts_with('y'));
        let far = if slope.ends_with('+') { [4.0, 6.0][k] } else { 0.0 };
        assert!(b.points.iter().filter(|p| p.at[2] > 1.0).all(|p| p.at[k] == far));
    }
    let r = 5.0;
    let from_axis = |p: &Vec3| {
        let out = [p[0] - c[0], p[1] - c[1], 0.0];
        (length(&out) - r, unit(&out))
    };
    let b = of("cylinder", &[place(c), num(r), num(12.0)]);
    assert_eq!(count(&b), [8, 12, 6]);
    assert!(farthest(&b, |i| i < 4, &from_axis) < 0.0005 * r);
    // The way out of a cone leans up by the slope of its side.
    let h = 12.0;
    let slant = hypot2(r, h);
    let from_cone = |p: &Vec3| {
        let (_, out) = from_axis(p);
        let (near, up) = (dot(&sub(p, &c), &out), p[2] - c[2]);
        ((near - r * (1.0 - up / h)) * h / slant, [out[0] * h / slant, out[1] * h / slant, r / slant])
    };
    let b = of("cone", &[place(c), num(r), num(h)]);
    assert_eq!(count(&b), [5, 8, 5]);
    let s = skin(&b).unwrap();
    for (f, _) in s.of.iter().enumerate().filter(|(_, x)| x.area != b.areas[4].id) {
        assert!(s.faces.corners(f as u32).all(|k| from_cone(s.faces.shape.pos.view().at(k)).0.abs() < 0.0005 * r));
    }
    // One step from the rim to the tip: a triangle for each 7.5 degrees, and the floor.
    assert_eq!(s.faces.corners_len() / 3, 48 + 46);
    let from_middle = |m: Vec3| move |p: &Vec3| (distance(p, &m) - r, unit(&sub(p, &m)));
    let b = of("sphere", &[place(c), num(r)]);
    assert_eq!(count(&b), [8, 12, 6]);
    assert!(farthest(&b, |_| true, &from_middle(c)) < 0.005 * r);
    for (h, n) in [(24.0, [16, 28, 14]), (10.0, [12, 20, 10])] {
        let b = of("capsule", &[place(c), num(r), num(h)]);
        assert_eq!(count(&b), n);
        let off = |p: &Vec3| from_middle([c[0], c[1], p[2].clamp(c[2] + r, c[2] + h - r)])(p);
        assert!(farthest(&b, |_| true, &off) < 0.005 * r, "{h}");
        // Straight between its ends, so in one step.
        assert_eq!(b.areas.iter().filter(|a| kind_of(&net(&b), a.id) == AreaKind::OneWay).count(), if h > 10.0 { 4 } else { 0 });
    }
    let ring = 15.0;
    let b = of("torus", &[place(c), num(ring), num(r)]);
    assert_eq!(count(&b), [16, 32, 16]);
    let off = |p: &Vec3| {
        let (_, out) = from_axis(p);
        from_middle(crate::vec3::add_scaled(&c, &out, ring))(p)
    };
    assert!(farthest(&b, |_| true, &off) < 0.005 * r);
}

#[test]
fn a_number_of_sides_makes_a_prism_and_a_pyramid() {
    let of = |kind: &str, sides: Value| shape_body(kind, &[place([1.0, 2.0, 3.0]), num(5.0), num(12.0), sides]);
    let closed = |b: &BodyDrawing| check_closed_solid("test", &skin(b).unwrap().faces, "it").unwrap_or_else(|e| panic!("{}", e.message));
    for n in [3u32, 5, 6, 8, 9, 64] {
        let b = of("cylinder", num(f64::from(n))).unwrap();
        let k = n as usize;
        assert_eq!([b.points.len(), b.lines.len(), b.areas.len()], [2 * k, 3 * k, k + 2]);
        assert!(b.plain_lines && b.lines.iter().all(|l| l.straight));
        // The rims are hard, and the uprights where the sides meet at over 40 degrees: at 45 they do, at 40 no more.
        let hard = b.lines.iter().filter(|l| l.hard).count();
        assert_eq!(hard, if n <= 8 { 3 * k } else { 2 * k }, "{n} sides");
        let s = skin(&b).unwrap();
        assert_eq!(s.faces.corners_len() / 3, 2 * k + 2 * (k - 2));
        closed(&b);
        let b = of("cone", num(f64::from(n))).unwrap();
        assert_eq!([b.points.len(), b.lines.len(), b.areas.len()], [k + 1, 2 * k, k + 1]);
        assert!(b.lines.iter().all(|l| l.straight));
        assert_eq!(skin(&b).unwrap().faces.corners_len() / 3, k + k - 2);
        closed(&b);
    }
    // The first corner lies toward +x, and corners on an axis lie on it to the bit.
    let b = of("cylinder", num(4.0)).unwrap();
    assert_eq!([0, 1, 2, 3].map(|k| b.points[k].at), [[6.0, 2.0, 3.0], [1.0, 7.0, 3.0], [-4.0, 2.0, 3.0], [1.0, -3.0, 3.0]]);
    // Without one, or with null, they are round.
    assert_eq!(of("cylinder", Value::Null).unwrap(), of("cylinder", Value::Undef).unwrap());
    assert!(of("cone", Value::Null).unwrap().lines.iter().all(|l| !l.straight));
    for wrong in [num(2.0), num(65.0), num(6.5), Value::Str("six".into())] {
        let why = of("cylinder", wrong).unwrap_err().message;
        assert!(why.starts_with("shapeBody (cylinder): can't make a cylinder: the number of sides must be a whole number from 3 to 64"), "{why}");
    }
    // Sphere, capsule and torus now accept optional sides (3..=64) for low-poly straight-edged nets.
    let ball = |more: &[Value]| shape_body("sphere", &[&[place([0.0; 3]), num(2.0)], more].concat()).unwrap();
    let ball5 = ball(&[num(5.0)]);
    assert!(ball5.plain_lines);
    assert!(ball5.lines.iter().all(|l| l.straight));
    closed(&ball5);
    assert_ne!(ball5, ball(&[]));
}

#[test]
fn a_shape_is_refused_in_the_words_of_its_builder() {
    let why = |kind: &str, args: &[Value]| shape_body(kind, args).unwrap_err().message;
    assert!(why("ball", &[]).starts_with("shapeBody: there is no shape named \"ball\""));
    assert!(why("box", &[place([0.0; 3]), place([1.0, 0.0, 1.0])]).starts_with("shapeBody (box): can't make a box: max must be above min"));
    assert!(why("sphere", &[place([0.0; 3]), num(-1.0)]).contains("the radius must be a number greater than 0"));
    assert!(why("capsule", &[place([0.0; 3]), num(3.0), num(4.0)]).contains("at least twice the radius"));
    assert!(why("torus", &[place([0.0; 3]), num(3.0), num(4.0)]).contains("less than the ring radius"));
}

// ------------------------------------------------------------------ a net from faces

/// How far the corners and the middles of one mesh's triangles are from the other's, at most.
fn apart(a: &Arc<Mesh>, b: &Arc<Mesh>) -> f64 {
    let other: Vec<[Vec3; 3]> = mesh_tris(b).collect();
    let mut most: f64 = 0.0;
    for t in mesh_tris(a) {
        let middle = std::array::from_fn(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0);
        for p in [t[0], t[1], t[2], middle] {
            most = most.max(other.iter().map(|o| distance(&p, &closest_on_tri(&p, o))).fold(f64::INFINITY, f64::min));
        }
    }
    most
}

/// A loft of 20 by 32 that turns a little from section to section, so that its sides bend.
fn turned_loft() -> Arc<Mesh> {
    let sections: Vec<LoftSection> = (0..20)
        .map(|i| {
            let (s, turn) = (f64::from(i), f64::from(i) * 0.03);
            let ring = (0..32).map(|k| {
                let a = f64::from(k) * TAU / 32.0;
                let (x, y) = ((6.0 + sin(s * 0.2) * 2.0) * cos(a), (4.0 + s * 0.05) * sin(a));
                [x * cos(turn) - y * sin(turn), x * sin(turn) + y * cos(turn)]
            });
            LoftSection { profile: ring.collect(), at: 2.0 * s }
        })
        .collect();
    loft(&sections, Some(&Axis::Y), &LoftOpts::default()).unwrap()
}

#[test]
fn an_old_part_becomes_a_body_without_moving() {
    let (lo, hi) = ([0.0; 3], [4.0, 6.0, 2.0]);
    for (what, m, areas) in [("box", box_(&lo, &hi).unwrap(), Some(6)), ("wedge", wedge(&lo, &hi, WedgeSlope::PosY).unwrap(), Some(5)), ("loft", turned_loft(), None)] {
        let b = net_of(&m).unwrap_or_else(|e| panic!("{what}: {}", e.message));
        assert!(b.plain_lines && b.lines.iter().all(|l| l.straight), "{what}");
        assert!(areas.is_none_or(|n| b.areas.len() == n), "{what}: {} areas", b.areas.len());
        let s = skin(&b).unwrap().faces;
        let far = apart(&s, &m).max(apart(&m, &s));
        assert!(far < 1e-9, "{what}: {far}");
        // It costs what it did.
        let pick = Picked { areas: vec![b.areas[0].id], ..Picked::default() };
        assert_eq!(reading(&net(&b), &pick).unwrap().triangles as usize, m.corners_len() / 3, "{what}");
        assert!(found(&m).unwrap().of.iter().all(|a| a.len() == 1), "{what}: every stored face is on one area");
    }
    // Hard where it was lit hard, soft where it was lit smooth.
    assert!(net_of(&box_(&lo, &hi).unwrap()).unwrap().lines.iter().all(|l| l.hard));
    let b = net_of(&turned_loft()).unwrap();
    assert_eq!(b.lines.iter().filter(|l| l.hard).count(), 64, "the rims of its two ends");
}

/// A ship with these faces as a hull part that has no net.
fn old_ship(m: &Arc<Mesh>) -> (State, PartId) {
    let p = testing::plain(1, HULL, 0, PartBody::List { mesh: m.clone(), suffix: [].into() });
    (State::new(testing::design(vec![Arc::new(p)]), Default::default()), PartId(1))
}

/// Says how long the first click on an older part takes beside its topology, which the page asks for first.
#[test]
#[ignore = "a measurement"]
fn the_first_click_on_4000_faces() {
    let ball = || crate::build::shapes::sphere(&[0.0; 3], 30.0, Some(128.0), Some(32.0), &Default::default()).unwrap();
    let e = MeshElements::FaceSelector(FaceSelector::Faces { faces: vec![2000] });
    for _ in 0..4 {
        let (a, b) = (ball(), ball());
        let (s, part) = old_ship(&b);
        let from = std::time::Instant::now();
        crate::build::hull::elements::topology(&a);
        let topology = from.elapsed();
        let from = std::time::Instant::now();
        crate::build::hull::faces::faces_of(crate::build::hull::welded_view::welded_view(&b));
        let shared = from.elapsed();
        let from = std::time::Instant::now();
        found(&b).unwrap();
        let net = from.elapsed();
        let from = std::time::Instant::now();
        reading_of(&s, part, &e, None).unwrap();
        println!("topology {topology:?}; reading {shared:?} taken apart, {net:?} the net, {:?} the click", from.elapsed());
    }
}

#[test]
fn a_click_on_an_old_part_reads_as_its_whole_net_does() {
    let m = turned_loft();
    let b = net_of(&m).unwrap();
    let whole = net(&b);
    let (s, part) = old_ship(&m);
    let (l, a) = (&b.lines[700], &b.areas[333]);
    let [p, q] = l.ends.map(|p| whole.at(p));
    let stored = found(&m).unwrap().of.iter().position(|x| x.contains(&a.id)).unwrap() as u32;
    for (e, pick) in [
        (MeshElements::Points { points: vec![p, q] }, Picked { points: l.ends.to_vec(), ..Picked::default() }),
        (MeshElements::Edges { edges: vec![EdgeRef::AB { a: p, b: q }] }, Picked { lines: vec![l.id], ..Picked::default() }),
        (MeshElements::FaceSelector(FaceSelector::Faces { faces: vec![stored] }), Picked { areas: vec![a.id], ..Picked::default() }),
    ] {
        assert_eq!(reading_of(&s, part, &e, None).unwrap(), reading(&whole, &pick).unwrap());
    }
}

/// A sheet of 3 by 3 squares, or of eight without the one in the middle. The upper side is out.
fn sheet(whole: bool) -> Arc<Mesh> {
    let places: Vec<Vec3> = (0..16).map(|i| [f64::from(i % 4), f64::from(i / 4), 0.0]).collect();
    let squares: Vec<Vec<u32>> = (0..9).filter(|k| whole || *k != 4).map(|k| k / 3 * 4 + k % 3).map(|p| vec![p, p + 1, p + 5, p + 4]).collect();
    mesh(&places, &squares).unwrap()
}
fn one_face(m: &Arc<Mesh>) -> Arc<Mesh> {
    let mut c = Columns::of(m);
    c.set_groups((0..m.faces()).map(|f| (f, 0)));
    c.finish(Some(m))
}

#[test]
fn three_faces_at_an_edge_are_refused_in_words() {
    let why = |m: &Arc<Mesh>| net_of(m).unwrap_err().message;
    // A fin on a box: its edge along the floor has three faces.
    let mut places: Vec<Vec3> = vec![[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [4.0, 6.0, 0.0], [0.0, 6.0, 0.0], [0.0, 0.0, 2.0], [4.0, 0.0, 2.0], [4.0, 6.0, 2.0], [0.0, 6.0, 2.0]];
    places.push([2.0, -3.0, -1.0]);
    let mut polys: Vec<Vec<u32>> = BOX_RINGS.iter().map(|r| r.to_vec()).collect();
    polys.push(vec![0, 1, 8]);
    let said = why(&mesh(&places, &polys).unwrap());
    assert!(said.contains("3 of its faces meet at the edge from (") && said.contains("(4.0, 0.0, 0.0)"), "{said}");
    // One face turned over.
    polys.truncate(6);
    polys[0].reverse();
    let said = why(&mesh(&places, &polys).unwrap());
    assert!(said.contains("back to front"), "{said}");
    let b = net_of(&one_face(&sheet(true))).unwrap();
    assert_eq!((b.areas.len(), b.points.len(), b.areas[0].ring.len()), (1, 12, 12));
    // Eight that stand alone are a sheet with an opening, and no fault.
    assert_eq!(net_of(&sheet(false)).unwrap().areas.len(), 8);
}

#[test]
fn a_face_with_a_hole_is_parted_and_stays_where_it_is() {
    // Eight squares round a hole that are one face: few areas, each with one outline, over the same surface.
    let m = one_face(&sheet(false));
    let b = net_of(&m).unwrap();
    assert!((2..=3).contains(&b.areas.len()), "{} areas", b.areas.len());
    let s = skin(&b).unwrap().faces;
    let size = |m: &Arc<Mesh>| mesh_tris(m).map(|t| length(&crate::vec3::cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0]))) / 2.0).sum::<f64>();
    assert!((size(&s) - 8.0).abs() < 1e-9, "{}", size(&s));
    assert!(apart(&s, &m).max(apart(&m, &s)) < 1e-9);
    // Each stored face is on an area, and the lines between them are soft.
    assert!(found(&m).unwrap().of.iter().all(|a| !a.is_empty()));
    let n = net(&b);
    assert!(b.lines.iter().all(|l| n.beside(l.id).len() == 1 || !l.hard));
}

#[test]
fn a_corner_on_a_neighbors_edge_is_a_point_of_both() {
    // A box whose lid is of two halves, which the front and the back know nothing of.
    let m = halved();
    let b = net_of(&m).unwrap();
    let n = net(&b);
    assert_eq!((b.points.len(), b.areas.len()), (10, 7));
    assert!(b.lines.iter().all(|l| n.beside(l.id).len() == 2 && l.straight));
    let s = skin(&b).unwrap().faces;
    check_closed_solid("test", &s, "it").unwrap();
    assert!(apart(&s, &m).max(apart(&m, &s)) < 1e-9);
}

#[test]
fn a_box_with_a_pocket_becomes_a_body() {
    // A pocket of 2 by 2 by 1 in the top of a box: the top is one face with a hole.
    let ring = |lo: f64, hi: f64, z: f64| [[lo, lo, z], [hi, lo, z], [hi, hi, z], [lo, hi, z]];
    let places = [ring(0.0, 6.0, 0.0), ring(0.0, 6.0, 4.0), ring(2.0, 4.0, 4.0), ring(2.0, 4.0, 3.0)].concat();
    let next = |k: u32| (k + 1) % 4;
    let mut polys = vec![vec![3, 2, 1, 0], vec![12, 13, 14, 15]];
    polys.extend((0..4).map(|k| vec![k, next(k), 4 + next(k), 4 + k]));
    polys.extend((0..4).map(|k| vec![8 + k, 8 + next(k), 12 + next(k), 12 + k]));
    let top = mesh(&places, &polys).unwrap().faces();
    polys.extend((0..4).map(|k| vec![4 + k, 4 + next(k), 8 + next(k), 8 + k]));
    let m = mesh(&places, &polys).unwrap();
    let mut c = Columns::of(&m);
    c.set_groups((0..m.faces()).map(|f| (f, f.min(top))));
    let m = c.finish(Some(&m));
    check_closed_solid("test", &m, "it").unwrap();
    let s = skin(&net_of(&m).unwrap_or_else(|e| panic!("{}", e.message))).unwrap().faces;
    check_closed_solid("test", &s, "it").unwrap();
    assert!(apart(&s, &m).max(apart(&m, &s)) < 1e-9);
}

// ------------------------------------------------------------------ what the page asks

#[test]
fn the_view_is_the_skin_packed() {
    let b = smooth_hull();
    let (v, s, n) = (body_view(&b).unwrap(), skin(&b).unwrap(), net(&b));
    let corners = s.faces.corners_len();
    assert_eq!((v.positions.len(), v.normals.len(), v.area.len()), (3 * corners, 3 * corners, corners / 3));
    assert!(s.faces.shape.pos.view().iter().flatten().zip(v.positions.iter()).all(|(a, b)| *a as f32 == *b));
    for (f, x) in s.of.iter().enumerate() {
        assert!(s.faces.tris(f as u32).all(|t| v.area_ids[v.area[t as usize] as usize] == x.area));
    }
    assert_eq!((v.curve_from.len(), v.ring_from.len()), (b.lines.len() + 1, b.areas.len() + 1));
    for (i, l) in b.lines.iter().enumerate() {
        assert_eq!([v.point_ids[v.ends[2 * i] as usize], v.point_ids[v.ends[2 * i + 1] as usize]], l.ends);
        let at = 3 * v.curve_from[i] as usize;
        assert_eq!(v.curves[at..at + 3], n.at(l.ends[0]));
        assert_eq!(v.hard[i] == 1, n.is_hard(l.id));
    }
    for (i, a) in b.areas.iter().enumerate() {
        let ring: Vec<u32> = v.rings[v.ring_from[i] as usize..v.ring_from[i + 1] as usize].iter().map(|p| v.point_ids[*p as usize]).collect();
        assert_eq!(ring, a.ring);
    }
}

#[test]
fn a_pick_reads_as_what_holds_for_all_of_it() {
    let mut b = box_of([0.0; 3], [10.0, 10.0, 10.0]);
    b.lines[0].straight = true;
    b.points[0].corner = true;
    let (p, l, a) = (b.points[0].id, b.lines[0].id, area_of(&b, 1));
    let r = reading(&net(&b), &Picked { points: vec![p, p + 1], ..Picked::default() }).unwrap();
    assert_eq!((r.corner, r.straight, r.shape), (Some(Said::Mixed), None, None));
    let r = reading(&net(&b), &Picked { lines: vec![l], ..Picked::default() }).unwrap();
    assert_eq!((r.straight, r.hard, r.steps, r.handles.is_some()), (Some(Said::All(true)), Some(Said::All(true)), None, true));
    let r = reading(&net(&b), &Picked { areas: vec![a], ..Picked::default() }).unwrap();
    assert_eq!((r.shape, r.turns, r.turned, r.triangles), (Some(Said::All("flat")), false, None, 12));
    // A corner pulled up between straight lines: two triangles, which can part the other way.
    b.lines.iter_mut().for_each(|l| l.straight = true);
    b.points[6].at[2] = 12.0;
    let turned = done(areas_set(&b, &areas(&[a]), AreaWay::Turned(true))).to;
    for (b, on) in [(&b, false), (&turned, true)] {
        let r = reading(&net(b), &Picked { areas: vec![a], ..Picked::default() }).unwrap();
        assert_eq!((r.turns, r.turned), (true, Some(Said::All(on))));
    }
    assert!(apart(&skin(&b).unwrap().faces, &skin(&turned).unwrap().faces) > 0.1);
    assert!(areas_set(&b, &areas(&[area_of(&b, 0)]), AreaWay::Turned(true)).is_err());
}
