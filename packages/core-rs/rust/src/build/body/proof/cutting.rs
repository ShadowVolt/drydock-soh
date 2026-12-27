// SPDX-License-Identifier: MIT
//! Moving and cutting on a net (tools_move.rs, tools_cut.rs, carve.rs, draft.rs): Task 5.

use super::{area_of, box_of, light_off, line_of, made, middle, smooth_hull, straight};
use crate::build::body::cubic::{apart, nearest};
use crate::build::body::curve::{at as spot, curve};
use crate::build::body::draft::Draft;
use crate::build::body::make::picked_on;
use crate::build::body::tools::{run, Tool};
use crate::build::body::ways::{lines_set, points_set, LineWay, PointWay};
use crate::build::body::net::{mirrored, Net, OnLine, Pick, Picked};
use crate::build::body::patch::{kind_of, AreaKind};
use crate::build::body::skin::skin;
use crate::build::body::surface::Surface;
use crate::build::body::tools_cut::{cut_by_knife, cut_by_loop, dissolved, point_on};
use crate::build::body::tools_move::{deleted, extruded, merged, merged_near, moved, slid};
use crate::build::body::went::Changed;
use crate::build::hull::elements::MeshElements;
use crate::build::hull::falloff::{Falloff, FalloffShape};
use crate::build::hull::kernel::check_closed_solid;
use crate::build::hull::knife::{KnifeLine, KnifeView};
use crate::build::hull::loop_cut::LoopCutOptions;
use crate::build::hull::merge::MergeAt;
use crate::build::hull::move_elements::{MoveElementsOptionsUv, MoveOptions};
use crate::build::hull::select::EdgeRef;
use crate::build::hull::slide::SlideOptions;
use crate::companion::body::BodyDrawing;
use crate::format::errors::SohError;
use crate::model::mat4::translation;
use crate::vec3::{add, distance, lerp, scale, sub, unit_recip, Vec2, Vec3};
use std::collections::HashSet;

fn ok<T>(r: Result<T, SohError>) -> T {
    r.unwrap_or_else(|e| panic!("{}", e.message))
}

fn why<T>(r: Result<T, SohError>) -> String {
    r.err().map_or_else(|| panic!("it wasn't refused"), |e| e.message)
}

fn net(b: &BodyDrawing) -> Net<'_> {
    ok(Net::of(b))
}

fn points(l: &[u32]) -> Picked {
    Picked { points: l.to_vec(), ..Picked::default() }
}

fn lines(l: &[u32]) -> Picked {
    Picked { lines: l.to_vec(), ..Picked::default() }
}

fn areas(l: &[u32]) -> Picked {
    Picked { areas: l.to_vec(), ..Picked::default() }
}

/// What is picked, without the mirror and with it.
fn plain(b: &BodyDrawing, p: Picked) -> Pick {
    Pick::of(&net(b), p, None)
}

fn alike(b: &BodyDrawing, p: Picked) -> Pick {
    Pick::of(&net(b), p, Some(&middle()))
}

fn at(share: f64) -> LoopCutOptions {
    LoopCutOptions { count: None, at: Some(share) }
}

fn go() -> MoveOptions {
    MoveOptions { clip: vec![], uv: MoveElementsOptionsUv::Keep, falloff: None }
}

fn slide(factor: f64, side: Vec3) -> SlideOptions {
    SlideOptions { factor, side: Some(side), even: false, flip: false, clamp: true, clip: vec![] }
}

fn ring(b: &BodyDrawing, line: u32, share: f64) -> Changed {
    let from = net(b).line_by(line).map_or(0, |l| l.ends[0]);
    ok(cut_by_loop(b, &plain(b, lines(&[line])), from, &at(share)))
}

/// The farthest that the skin of what a cut made lies off the old one, looked for on every area at 25 places. `exact`: at the very place that `Went` names, else beside it.
fn off(was: &BodyDrawing, x: &Changed, exact: bool) -> f64 {
    let (old, new) = (net(was), net(&x.to));
    let mut most: f64 = 0.0;
    for a in &was.areas {
        let there = ok(Surface::of(&old, a.id));
        let itself = vec![(a.id, vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]])];
        let pieces: Vec<(u32, Vec<Vec2>)> = x.went.areas.get(&a.id).map_or(itself, |l| l.iter().map(|p| (p.new, p.from.clone())).collect());
        for (id, from) in pieces {
            let here = ok(Surface::of(&new, id));
            if new.corners(id).len() != 4 || old.corners(a.id).len() != 4 {
                let mut places: Vec<Vec3> = new.area(id).unwrap().ring.iter().map(|p| new.at(*p)).collect();
                if !here.is_plane() {
                    places.extend((0..25).map(|k| here.at(here.place([f64::from(k % 5) / 4.0, f64::from(k / 5) / 4.0]))));
                }
                most = places.iter().map(|p| distance(&there.at(there.found(p)), p)).fold(most, f64::max);
                continue;
            }
            for i in 0..=4 {
                for j in 0..=4 {
                    let (u, v) = (f64::from(i) / 4.0, f64::from(j) / 4.0);
                    let uv: Vec2 = std::array::from_fn(|k| (1.0 - u) * (1.0 - v) * from[0][k] + u * (1.0 - v) * from[1][k] + u * v * from[2][k] + (1.0 - u) * v * from[3][k]);
                    let p = here.at([u, v]);
                    let uv = if exact { uv } else { there.nearest(&p, uv) };
                    most = most.max(distance(&p, &there.at(uv)));
                }
            }
        }
    }
    most
}

/// Every point of `was` that is there still has its very numbers, but those in `but`.
fn same_bits(was: &BodyDrawing, now: &BodyDrawing, but: &[u32]) {
    let here = net(now);
    for p in was.points.iter().filter(|p| !but.contains(&p.id)) {
        if let Some(q) = here.point(p.id) {
            assert_eq!(p.at.map(f64::to_bits), q.at.map(f64::to_bits), "point {}", p.id);
        }
    }
}

/// The body is its own mirror image: its points, its lines with what they are and how they run, and its areas.
fn even(b: &BodyDrawing) {
    let n = net(b);
    let all = Picked { points: b.points.iter().map(|p| p.id).collect(), lines: b.lines.iter().map(|l| l.id).collect(), areas: b.areas.iter().map(|a| a.id).collect() };
    let there = mirrored(&n, &all, &middle());
    assert_eq!((there.points.len(), there.lines.len(), there.areas.len()), (all.points.len(), all.lines.len(), all.areas.len()));
    let flip = |p: &Vec3| [-p[0], p[1], p[2]];
    for (p, q) in all.points.iter().zip(&there.points) {
        assert!(distance(&flip(&n.at(*p)), &n.at(*q)) < 1e-6 && n.point(*p).unwrap().corner == n.point(*q).unwrap().corner);
    }
    for (l, m) in all.lines.iter().zip(&there.lines) {
        let (a, b) = (n.line_by(*l).unwrap(), n.line_by(*m).unwrap());
        assert_eq!((a.hard, a.straight), (b.hard, b.straight), "lines {l} and {m}");
        let c = curve(&n, *l, a.ends[0]).map(|p| flip(&p));
        let ends = if distance(&c[0], &n.at(b.ends[0])) < 1e-3 { b.ends[0] } else { b.ends[1] };
        assert!(apart(&c, &curve(&n, *m, ends)) < 1e-5, "lines {l} and {m}");
    }
}

/// A place on a drawn line of the skin, `share` of the way from one place's point to another's.
fn click(b: &BodyDrawing, p: u32, q: u32, share: f64) -> Vec3 {
    let id = line_of(b, p, q);
    let s = ok(skin(b));
    let (_, l) = s.lines.iter().find(|l| l.0 == id).unwrap();
    let share = if net(b).line_by(id).unwrap().ends[0] == p + 1 { share } else { 1.0 - share };
    let x = share * (l.len() - 1) as f64;
    let k = (x.floor() as usize).min(l.len() - 2);
    lerp(&l[k], &l[k + 1], x - k as f64)
}

/// A line over the area of these places, seen from straight above its middle.
fn drawn(b: &BodyDrawing, over: u32, clicks: &[Vec3]) -> KnifeLine {
    let s = ok(Surface::of(&net(b), over));
    KnifeLine { points: clicks.to_vec(), from: KnifeView::Along(scale(&s.normal([0.5; 2]), -1.0)), project: false }
}

// The areas of `smooth_hull` between its rings of eight points: number `8 i + k` has the places 8 i + k, 8 i + k + 1 and the two above them.
const RINGS: u32 = 8;

fn hull_area(b: &BodyDrawing, i: u32, k: u32) -> u32 {
    area_of(b, (RINGS * i + k) as usize)
}

// ------------------------------------------------------------------ rings

#[test]
fn a_ring_cut_into_a_curved_body_moves_nothing() {
    let b = smooth_hull();
    // Round the hull, which closes, and along it, which ends at both flat ends.
    let round = line_of(&b, 2 * RINGS, 3 * RINGS);
    let along = line_of(&b, 2 * RINGS, 2 * RINGS + 1);
    for share in [0.5, 0.2] {
        let x = ring(&b, round, share);
        assert_eq!((x.to.points.len(), x.to.areas.len()), (b.points.len() + 8, b.areas.len() + 8));
        assert!(x.notes[0].starts_with("cut a loop through 8 faces") && x.notes[0].contains("closed ring"), "{:?}", x.notes);
        assert!(off(&b, &x, true) < 1e-6, "{share}: {}", off(&b, &x, true));
        let x = ring(&b, along, share);
        assert_eq!((x.to.points.len(), x.to.areas.len()), (b.points.len() + 6, b.areas.len() + 5));
        assert!(off(&b, &x, true) < 1e-6, "{share}: {}", off(&b, &x, true));
        same_bits(&b, &x.to, &[]);
    }
    // Three at once, and one more across them.
    let x = ok(cut_by_loop(&b, &plain(&b, lines(&[round])), 2 * RINGS + 1, &LoopCutOptions { count: Some(3.0), at: None }));
    assert_eq!(x.to.areas.len(), b.areas.len() + 24);
    assert!(off(&b, &x, true) < 1e-6);
    let y = ring(&x.to, line_of(&b, RINGS, RINGS + 1), 0.3);
    assert!(off(&x.to, &y, true) < 1e-6);
}

#[test]
fn a_ring_in_a_box_has_no_handles_and_keeps_its_edges() {
    let b = box_of([0.0; 3], [4.0, 10.0, 3.0]);
    let x = ring(&b, line_of(&b, 1, 2), 0.25);
    assert_eq!((x.to.points.len(), x.to.areas.len()), (12, 10));
    assert!(x.to.lines.iter().all(|l| l.handles.is_none()) && x.to.areas.iter().all(|a| a.inner.is_none()));
    assert!(x.to.points[8..].iter().all(|p| (p.at[1] - 2.5).abs() < 1e-12), "{:?}", &x.to.points[8..]);
    // The halves of the box's edges are hard, the ring is soft.
    assert_eq!(x.to.lines.iter().filter(|l| l.hard).count(), 16);
}

#[test]
fn a_ring_passes_a_side_of_two_lines() {
    let b = box_of([0.0; 3], [4.0, 10.0, 3.0]);
    let (first, n) = (line_of(&b, 1, 2), net(&b));
    let mut draft = Draft::of(&b);
    let p = ok(point_on(&b, &mut draft, OnLine { line: first, at: 0.6 }));
    let two = ok(draft.held(&n, &[])).to;
    assert_eq!((net(&two).sides(area_of(&b, 3)).len(), net(&two).sides(area_of(&b, 0)).len()), (4, 4));
    // From across: it meets the longer of the two halves in its middle.
    let x = ring(&two, line_of(&b, 0, 3), 0.3);
    assert_eq!(x.to.areas.len(), 10);
    assert!(net(&x.to).point(p).is_some() && x.to.points.iter().any(|q| distance(&q.at, &[4.0, 3.0, 0.0]) < 1e-9), "{:?}", x.to.points);
    assert!(off(&two, &x, false) < 1e-9);
    // At the point's own place it goes through the point.
    let x = ring(&two, line_of(&b, 0, 3), 0.6);
    assert_eq!((x.to.areas.len(), x.to.points.len()), (10, two.points.len() + 3));
}

#[test]
fn a_ring_beside_an_area_without_four_sides_says_so() {
    let b = smooth_hull();
    let mut only = b.clone();
    // The end alone, with nothing round it.
    only.areas.retain(|a| a.id == area_of(&b, 40));
    let mut draft = Draft::of(&only);
    draft.swept();
    let said = why(cut_by_loop(&draft.to, &plain(&draft.to, lines(&[line_of(&b, 0, 1)])), 1, &at(0.5)));
    assert!(said.contains("a face without corners") && said.contains("four sides"), "{said}");
}

// ------------------------------------------------------------------ the knife

#[test]
fn a_knife_line_across_a_bent_area_lies_on_it() {
    let b = smooth_hull();
    let over = hull_area(&b, 2, 1);
    let (p, q) = (2 * RINGS + 1, 3 * RINGS + 1);
    let line = drawn(&b, over, &[click(&b, p, p + 1, 0.3), click(&b, q, q + 1, 0.7)]);
    let x = ok(cut_by_knife(&b, &[line], None));
    let (old, new) = (net(&b), net(&x.to));
    let there = ok(Surface::of(&old, over));
    let lies: Vec<u32> = x.to.lines.iter().filter(|l| old.line_by(l.id).is_none() && new.beside(l.id).iter().all(|a| x.went.areas[&over].iter().any(|p| p.new == *a))).map(|l| l.id).collect();
    assert!(!lies.is_empty());
    for l in lies {
        let c = curve(&new, l, new.line_by(l).unwrap().ends[0]);
        for k in 0..=10 {
            let p = spot(&c, f64::from(k) / 10.0);
            assert!(distance(&there.at(there.found(&p)), &p) < 0.003);
        }
    }
    assert!(x.notes[0].starts_with("cut 1 face into 2"), "{:?}", x.notes);
    // What lies beside the cut stays where it was, and so do both pieces.
    assert!(off(&b, &x, false) < 0.003, "{}", off(&b, &x, false));
    same_bits(&b, &x.to, &[]);
}

#[test]
fn the_knife_leaves_no_triangles_on_a_bent_area() {
    let b = smooth_hull();
    let over = hull_area(&b, 2, 1);
    let (p, q) = (2 * RINGS + 1, 3 * RINGS + 1);
    // Over a corner of the area: a triangle and a face with five corners, if nothing were done.
    let line = drawn(&b, over, &[click(&b, p, p + 1, 0.5), click(&b, p, q, 0.5)]);
    let x = ok(cut_by_knife(&b, &[line], None));
    let new = net(&x.to);
    assert!(x.went.areas[&over].len() > 2);
    for a in x.to.areas.iter().filter(|a| new.area(a.id).is_some() && a.id != area_of(&b, 40) && a.id != area_of(&b, 41)) {
        assert_eq!(new.sides(a.id).len(), 4, "area {}", a.id);
    }
    assert!(off(&b, &x, false) < 0.003, "{}", off(&b, &x, false));
}

#[test]
fn a_hatch_with_square_corners_is_four_corners_and_what_lies_round_them() {
    let b = box_of([0.0; 3], [8.0, 6.0, 3.0]);
    let top = |x: f64, y: f64| [x, y, 3.0];
    let line = |l: &[Vec3]| KnifeLine { points: l.to_vec(), from: KnifeView::Along([0.0, 0.0, -1.0]), project: false };
    let x = ok(cut_by_knife(&b, &[line(&[top(3.0, 2.0), top(5.0, 2.0), top(5.0, 4.0), top(3.0, 4.0), top(3.0, 2.0)])], None));
    let pieces = &x.went.areas[&area_of(&b, 1)];
    assert_eq!((pieces.len(), x.to.areas.len(), x.to.points.len()), (5, 10, 12));
    let n = net(&x.to);
    assert!(pieces.iter().all(|p| n.sides(p.new).len() == 4));
    // Straight as drawn, and still so when a point of it goes.
    for l in x.to.lines.iter().filter(|l| net(&b).line_by(l.id).is_none()) {
        let c = curve(&n, l.id, l.ends[0]);
        assert!(distance(&spot(&c, 0.3), &lerp(&c[0], &c[3], 0.3)) < 1e-9);
    }
    // An end inside is left off and told; a line that parts nothing is refused with its place.
    let y = ok(cut_by_knife(&b, &[line(&[top(0.0, 3.0), top(8.0, 3.0)]), line(&[top(4.0, 0.0), top(4.0, 2.0)])], None));
    assert_eq!(y.to.areas.len(), 7);
    assert!(y.notes.iter().any(|n| n.starts_with("1 edge ended inside a face")), "{:?}", y.notes);
    assert!(why(cut_by_knife(&b, &[line(&[top(4.0, 0.0), top(4.0, 2.0)])], None)).contains("part no face"));
}

#[test]
fn a_cones_side_parts_into_four_sided_ones_and_cones_sides() {
    // Four points round and a tip that no line runs through. Lines to the tip are straight, the rim is one round line.
    let places = [[3.0, 0.0, 0.0], [0.0, 3.0, 0.0], [-3.0, 0.0, 0.0], [0.0, -3.0, 0.0], [0.0, 0.0, 6.0]];
    let mut b = made(&places, &[&[0, 1, 4], &[1, 2, 4], &[2, 3, 4], &[3, 0, 4], &[3, 2, 1, 0]], |p, q| p < 4 && q < 4);
    b.points[4].corner = true;
    for k in 0..4 {
        let l = line_of(&b, k, 4);
        b.lines.iter_mut().filter(|x| x.id == l).for_each(|x| x.straight = true);
    }
    let over = area_of(&b, 0);
    assert_eq!(kind_of(&net(&b), over), AreaKind::OneWay);
    // Across: what is left at the tip is a cone's side again, and the rest has four sides.
    let x = ok(cut_by_knife(&b, &[drawn(&b, over, &[click(&b, 0, 4, 0.5), click(&b, 1, 4, 0.5)])], None));
    let n = net(&x.to);
    let mut sides: Vec<usize> = x.went.areas[&over].iter().map(|p| n.corners(p.new).len()).collect();
    sides.sort_unstable();
    assert_eq!(sides, [3, 4]);
    assert!(off(&b, &x, false) < 0.003, "{}", off(&b, &x, false));
    // From the rim up to the tip: two of them.
    let x = ok(cut_by_knife(&b, &[drawn(&b, over, &[click(&b, 0, 1, 0.5), places[4]])], None));
    let n = net(&x.to);
    assert_eq!(x.went.areas[&over].len(), 2);
    assert!(x.went.areas[&over].iter().all(|p| n.corners(p.new).len() == 3 && kind_of(&n, p.new) == AreaKind::OneWay));
    assert!(off(&b, &x, false) < 0.003, "{}", off(&b, &x, false));
}

// ------------------------------------------------------------------ after every tool

/// Every tool of this task on the smooth hull, with the points that it was to move.
fn each_tool(b: &BodyDrawing, pick: &dyn Fn(&BodyDrawing, Picked) -> Pick) -> Vec<(&'static str, Changed, Vec<u32>)> {
    // A point of the third ring off the middle, its line along the hull, and an area across the middle.
    let id = |i: u32, k: u32| RINGS * i + k + 1;
    let (p, q) = (id(2, 0), id(2, 3));
    let along = line_of(b, 2 * RINGS, 3 * RINGS);
    let round: Vec<u32> = (0..RINGS).map(|k| line_of(b, 2 * RINGS + k, 2 * RINGS + (k + 1) % RINGS)).collect();
    let across = hull_area(b, 2, 1);
    let ring_points: Vec<u32> = (0..RINGS).map(|k| id(2, k)).collect();
    let up = translation(&[0.3, 0.2, 0.5]);
    let falloff = MoveOptions { falloff: Some(Falloff { reach: 9.0, shape: FalloffShape::Smooth, connected: false }), ..go() };
    let ahead = slide(0.4, [0.0, 1.0, 0.0]);
    let open = ok(deleted(b, &pick(b, areas(&[area_of(b, 40)]))));
    let rim: Vec<u32> = (0..RINGS).map(|k| line_of(b, k, (k + 1) % RINGS)).collect();
    let near: Vec<u32> = b.points.iter().map(|p| p.id).collect();
    vec![
        ("move", ok(moved(b, &pick(b, points(&[p])), &up, &go())), vec![p, q]),
        ("move by share", ok(moved(b, &pick(b, points(&[p])), &up, &falloff)), near.clone()),
        ("slide a point", ok(slid(b, &pick(b, points(&[p])), &ahead)), vec![p, q]),
        ("slide a ring", ok(slid(b, &pick(b, lines(&round)), &ahead)), ring_points),
        ("merge", ok(merged(b, &pick(b, points(&[p, id(3, 0)])), MergeAt::Centre)), vec![p, q, id(3, 0), id(3, 3)]),
        ("merge near", ok(merged_near(b, Some(&pick(b, points(&near))), 1.2)), vec![]),
        ("loop cut", ok(cut_by_loop(b, &pick(b, lines(&[along])), p, &at(0.3))), vec![]),
        ("dissolve", ok(dissolved(b, &pick(b, lines(&[line_of(b, 2 * RINGS + 1, 2 * RINGS + 2)])))), vec![]),
        ("delete", ok(deleted(b, &pick(b, areas(&[across])))), vec![]),
        ("extrude", ok(extruded(&open.to, &pick(&open.to, lines(&rim)), &[0.0, -2.0, 0.0])), vec![]),
    ]
}

#[test]
fn points_that_nobody_moved_are_the_same_bits() {
    let b = smooth_hull();
    for (tool, x, but) in each_tool(&b, &plain) {
        same_bits(&b, &x.to, &but);
        assert!(!x.notes.is_empty() && Net::of(&x.to).is_ok(), "{tool}");
    }
    let over = hull_area(&b, 2, 1);
    let (p, q) = (2 * RINGS + 1, 3 * RINGS + 1);
    let x = ok(cut_by_knife(&b, &[drawn(&b, over, &[click(&b, p, p + 1, 0.4), click(&b, q, q + 1, 0.4)])], None));
    same_bits(&b, &x.to, &[]);
}

#[test]
fn both_halves_stay_alike() {
    let b = smooth_hull();
    even(&b);
    for (tool, x, _) in each_tool(&b, &alike) {
        println!("{tool}");
        even(&x.to);
    }
    // A ring along the hull off the middle comes twice, and one through the middle once.
    let top = line_of(&b, 2 * RINGS + 1, 2 * RINGS + 2);
    let cut = |share: f64| ok(cut_by_loop(&b, &alike(&b, lines(&[top])), 2 * RINGS + 2, &at(share)));
    let (twice, once) = (cut(0.25), cut(0.5));
    even(&twice.to);
    even(&once.to);
    assert_eq!((twice.to.areas.len(), once.to.areas.len()), (b.areas.len() + 10, b.areas.len() + 5));
    // A knife line over the area across the middle, slanted: with its image it makes a cross there.
    let over = hull_area(&b, 2, 1);
    let (p, q) = (2 * RINGS + 1, 3 * RINGS + 1);
    let m = crate::build::body::net::mirror_of(&middle());
    let x = ok(cut_by_knife(&b, &[drawn(&b, over, &[click(&b, p, p + 1, 0.3), click(&b, q, q + 1, 0.7)])], Some(&m)));
    let n = net(&x.to);
    assert!(x.to.points.iter().any(|p| p.at[0].abs() < 0.01 && n.lines_at(p.id).len() > 3));
    let there = mirrored(&n, &points(&x.to.points.iter().map(|p| p.id).collect::<Vec<_>>()), &middle());
    assert_eq!(there.points.len(), x.to.points.len());
}

// ------------------------------------------------------------------ curves that a tool held

#[test]
fn a_ring_that_was_cut_forgets_the_old_curve_when_it_is_pulled() {
    let b = smooth_hull();
    let cut = ring(&b, line_of(&b, 2 * RINGS, 3 * RINGS), 0.5).to;
    assert!(cut.lines.iter().any(|l| l.held) && cut.lines.iter().all(|l| l.held == l.handles.is_some()));
    let new: Vec<u32> = cut.points.iter().map(|p| p.id).filter(|p| net(&b).point(*p).is_none()).collect();
    let x = ok(moved(&cut, &plain(&cut, points(&new)), &translation(&[0.0, 0.0, 1.5]), &go())).to;
    let n = net(&x);
    for l in &x.lines {
        match l.ends.iter().filter(|p| new.contains(p)).count() {
            // Along the hull, at the ring: the rules. Round the ring, which went as one, and elsewhere: as it was.
            1 => assert!(l.handles.is_none()),
            _ => assert_eq!((l.handles, l.held), net(&cut).line_by(l.id).map(|o| (o.handles, o.held)).unwrap()),
        }
    }
    assert!(x.areas.iter().filter(|a| n.lines_of(a.id).iter().any(|l| n.line_by(*l).unwrap().ends.iter().filter(|p| new.contains(p)).count() == 1)).all(|a| a.inner.is_none()));
}

#[test]
fn handles_that_somebody_set_stay_through_cuts_and_moves() {
    let mut b = box_of([0.0; 3], [4.0, 4.0, 4.0]);
    let l = line_of(&b, 4, 5);
    b.lines.iter_mut().filter(|x| x.id == l).for_each(|x| x.handles = Some([[1.0, -0.5, 0.0], [-1.0, -0.5, 0.0]]));
    let cut = ring(&b, l, 0.5).to;
    let halves: Vec<_> = cut.lines.iter().filter(|x| x.handles.is_some() && x.hard).collect();
    assert!(halves.len() == 2 && halves.iter().all(|x| x.has_own()), "{halves:?}");
    let x = ok(moved(&cut, &plain(&cut, points(&[5])), &translation(&[0.0, 0.0, 1.0]), &go())).to;
    assert!(halves.iter().all(|h| net(&x).line_by(h.id).unwrap() == *h));
}

#[test]
fn corner_soft_and_hard_are_heard_beside_a_cut() {
    let b = smooth_hull();
    let line = line_of(&b, 2 * RINGS, 3 * RINGS);
    let cut = ring(&b, line, 0.5).to;
    let p = cut.points.iter().find(|p| net(&b).point(p.id).is_none()).unwrap().id;
    let x = ok(points_set(&cut, &plain(&cut, points(&[p])), PointWay { corner: true })).to;
    assert!(net(&x).lines_at(p).iter().all(|l| net(&x).line_by(*l).unwrap().handles.is_none()));
    // An edge of a swollen box made soft and hard again is as it was.
    let b = ring(&box_of([0.0; 3], [4.0, 10.0, 3.0]), line_of(&box_of([0.0; 3], [4.0, 10.0, 3.0]), 1, 2), 0.5).to;
    let new: Vec<u32> = b.points[8..].iter().map(|p| p.id).collect();
    let b = ok(moved(&b, &plain(&b, points(&new)), &translation(&[0.0, 0.0, 1.0]), &go())).to;
    let set = |b: &BodyDrawing, edge: u32, hard: bool| ok(lines_set(b, &plain(b, lines(&[edge])), LineWay { hard: Some(hard), ..LineWay::default() })).to;
    for edge in b.lines.iter().filter(|l| l.hard) {
        let back = set(&set(&b, edge.id, false), edge.id, true);
        for l in &b.lines {
            let (was, now) = (curve(&net(&b), l.id, l.ends[0]), curve(&net(&back), l.id, l.ends[0]));
            assert!(apart(&was, &now) < 1e-9, "edge {}, line {}: {}", edge.id, l.id, apart(&was, &now));
        }
    }
}

#[test]
fn a_face_pulled_by_its_arrow_and_by_its_points_is_one_shape() {
    // The top of a box up by a foot; its uprights have handles, set by a tool or by somebody.
    for held in [true, false] {
        let mut b = box_of([0.0; 3], [4.0, 6.0, 3.0]);
        for k in 0..4 {
            let l = line_of(&b, k, k + 4);
            b.lines.iter_mut().filter(|x| x.id == l).for_each(|x| (x.handles, x.held) = (Some([[0.0, 0.0, 0.5], [0.0, 0.0, -1.5]]), held));
        }
        let top = areas(&[area_of(&b, 1)]);
        let o = crate::build::hull::push_pull::PushPullOptions { distance: 1.0, direction: None, walls: None, segment: false };
        let region = crate::build::hull::select::FaceSelector::Areas { areas: top.areas.clone() };
        let pulled = ok(run(&b, &Tool::PushPull { region: &region, o: &o }, &crate::build::body::make::picked_on, None)).to;
        let by_points = ok(moved(&b, &plain(&b, top), &translation(&[0.0, 0.0, 1.0]), &go())).to;
        assert_eq!(pulled.lines, by_points.lines, "{held}");
        assert_eq!(pulled.lines.iter().filter(|l| l.handles.is_some()).count(), if held { 0 } else { 4 });
    }
}

// ------------------------------------------------------------------ bodies of straight lines

/// A box 10 by 20 by 8 of straight lines, the corner of its lid at (10, 20) so much higher.
fn twisted(by: f64) -> BodyDrawing {
    let mut b = straight(box_of([0.0; 3], [10.0, 20.0, 8.0]));
    b.points[6].at[2] += by;
    b
}

/// A knife line slanted over its lid, from (2, 0) to (8, 20), and how it goes when the point at (2, 0) is pulled.
fn slanted(b: &BodyDrawing) -> BodyDrawing {
    ok(cut_by_knife(b, &[drawn(b, area_of(b, 1), &[click(b, 4, 5, 0.2), click(b, 6, 7, 0.2)])], None)).to
}

fn pulled(b: &BodyDrawing, p: u32, by: Vec3) -> BodyDrawing {
    all_pulled(b, &[p], by).to
}

fn all_pulled(b: &BodyDrawing, ids: &[u32], by: Vec3) -> Changed {
    let points = ids.iter().map(|p| net(b).at(*p)).collect();
    ok(run(b, &Tool::Move { elements: &MeshElements::Points { points }, by: &translation(&by), o: &go() }, &picked_on, None))
}

fn triangles(b: &BodyDrawing) -> usize {
    ok(skin(b)).faces.corners_len() / 3
}

#[test]
fn a_line_over_a_twisted_face_of_a_straight_body_is_straight() {
    let b = twisted(6.0);
    let cut = slanted(&b);
    assert_eq!((cut.points.len(), cut.areas.len()), (10, 7));
    assert!(cut.lines.iter().all(|l| l.straight && l.handles.is_none()), "{:?}", cut.lines);
    assert!(cut.areas.iter().all(|a| a.inner.is_none()));
    // Two rings beside it: a grid of straight lines stays one, whichever point is pulled how far.
    let cut = ring(&cut, line_of(&b, 0, 1), 0.5).to;
    let before = triangles(&cut);
    for p in cut.points.iter().map(|p| p.id) {
        let x = pulled(&cut, p, [3.0, -4.0, 5.0]);
        assert!(x.lines.iter().all(|l| l.straight) && triangles(&x) <= 3 * before, "point {p}: {} triangles, {before} before", triangles(&x));
    }
}

#[test]
fn lines_that_an_older_cut_held_a_little_bent_become_straight_when_one_is_pulled() {
    // As a cut left them before: held on the twisted lid by handles.
    let bends = |by: f64| {
        let cut = slanted(&BodyDrawing { plain_lines: false, ..twisted(by) });
        BodyDrawing { plain_lines: true, ..cut }
    };
    let b = bends(1.5);
    let held: Vec<_> = b.lines.iter().filter(|l| l.held && !l.straight).collect();
    assert_eq!(held.len(), 1);
    assert!(pulled(&b, held[0].ends[0], [0.0, 0.0, 3.0]).lines.iter().all(|l| l.straight && l.handles.is_none()));
    // So they do when a corner of the lid beside it is pulled, on which it doesn't end: the face between would swell.
    let x = pulled(&b, 5, [3.0, -4.0, 5.0]);
    assert!(x.lines.iter().all(|l| l.straight) && x.areas.iter().all(|a| a.inner.is_none()));
    // One pulled farther off, below a ring round the walls, leaves it alone, and so does a line that somebody curved, or one that bends more than nearly nothing.
    let belt = ring(&b, line_of(&b, 0, 4), 0.5).to;
    assert!(pulled(&belt, 1, [0.0, 0.0, -3.0]).lines.iter().any(|l| l.held));
    let mut curved = b.clone();
    let l = line_of(&b, 0, 1);
    curved.lines.iter_mut().filter(|x| x.id == l).for_each(|x| x.straight = false);
    for b in [curved, bends(9.0)] {
        let p = b.lines.iter().find(|l| l.held && !l.straight).unwrap().ends[0];
        assert!(pulled(&b, p, [0.0, 0.0, 3.0]).lines.iter().any(|l| !l.straight));
    }
}

/// A prism 4 feet high of straight lines over an outline, its floor's points first.
fn prism(outline: &[[f64; 2]]) -> BodyDrawing {
    let n = outline.len() as u32;
    let places: Vec<Vec3> = [0.0, 4.0].iter().flat_map(|z| outline.iter().map(|[x, y]| [*x, *y, *z])).collect();
    let mut all: Vec<Vec<u32>> = (0..n).map(|k| vec![k, (k + 1) % n, (k + 1) % n + n, k + n]).collect();
    all.extend([(0..n).rev().collect(), (n..2 * n).collect()]);
    straight(made(&places, &all.iter().map(|r| &r[..]).collect::<Vec<_>>(), |_, _| true))
}

#[test]
fn a_face_with_straight_sides_folds_between_its_points() {
    // Three points on the slanted side of a triangle, a side as it is where the wall beside it was cut in strips; and an outline that goes inward.
    let wedge = [[0.0, 0.0], [10.0, 0.0], [7.5, 2.5], [5.0, 5.0], [2.5, 7.5], [0.0, 10.0]];
    let ell = [[0.0, 0.0], [10.0, 0.0], [10.0, 4.0], [4.0, 4.0], [4.0, 10.0], [0.0, 10.0]];
    // A side that turns was taken for a curve, which made up to 2,164 triangles of these 20, and refused two of these moves.
    let cases: [(&[[f64; 2]], &[u32], Vec3); 7] = [
        (&wedge, &[10], [0.0, 0.0, 2.0]),
        (&wedge, &[2, 6], [-2.4, 5.8, -2.3]),
        (&wedge, &[1, 3, 5, 10], [5.5, -1.6, 5.0]),
        (&wedge, &[3, 4, 6, 11], [4.5, -4.4, -0.6]),
        (&wedge, &[1, 2, 3, 8, 10], [0.5, 5.3, 5.7]),
        (&ell, &[4, 6, 10], [3.7, -3.3, 1.2]),
        (&ell, &[1, 4, 8], [-0.7, 3.7, 4.5]),
    ];
    for (outline, points, by) in cases {
        let x = all_pulled(&prism(outline), points, by).to;
        assert_eq!((x.points.len(), triangles(&x)), (12, 20), "{points:?} by {by:?}");
        assert!(x.lines.iter().all(|l| l.straight));
        check_closed_solid("the prism", &ok(skin(&x)).faces, "it").unwrap();
    }
}

#[test]
fn a_flat_face_folds_beside_the_points_that_were_pulled() {
    let b = prism(&std::array::from_fn::<_, 6, _>(|k| [6.0 * (k as f64 * std::f64::consts::FRAC_PI_3).cos(), 6.0 * (k as f64 * std::f64::consts::FRAC_PI_3).sin()]));
    let top = area_of(&b, 7);
    // One corner: the corner's triangle, and the rest is one face still. A side: a strip and the rest. Three corners: theirs, a strip and what stays.
    for (points, sizes) in [(&[7][..], &[3, 5][..]), (&[7, 8], &[4, 4]), (&[7, 8, 9], &[3, 3, 4]), (&[7, 9], &[3, 3, 4])] {
        let x = all_pulled(&b, points, [0.0, 0.0, 2.0]);
        let mut now: Vec<usize> = x.went.areas[&top].iter().map(|p| x.to.areas.iter().find(|a| a.id == p.new).unwrap().ring.len()).collect();
        now.sort_unstable();
        assert_eq!((&now[..], x.to.points.len(), x.went.areas.len()), (sizes, 12, 1), "{points:?}");
        // The pieces are all of it, so its paint and texture find their places.
        let size: f64 = x.went.areas[&top].iter().map(|p| crate::vec3::area_twice(&p.from) / 2.0).sum();
        assert!((size - 54.0 * 3f64.sqrt()).abs() < 1e-6, "{size}");
    }
}

#[test]
fn a_face_across_the_middle_folds_alike_on_both_sides() {
    // A floor like a T, whose corners lie four by four on circles: which way it parts there is nobody's choice.
    let b = prism(&[[-2.0, 0.0], [2.0, 0.0], [2.0, 6.0], [6.0, 6.0], [6.0, 10.0], [-6.0, 10.0], [-6.0, 6.0], [-2.0, 6.0]]);
    for (p, by) in [(8, [2.96, 2.16, -1.77]), (8, [0.5, 0.5, -1.0]), (1, [-1.0, 0.0, 2.0]), (6, [0.0, 0.0, 3.0])] {
        let picked = MeshElements::Points { points: vec![net(&b).at(p)] };
        let x = ok(run(&b, &Tool::Move { elements: &picked, by: &translation(&by), o: &go() }, &picked_on, Some(&middle()))).to;
        let all: Vec<u32> = x.areas.iter().map(|a| a.id).collect();
        assert_eq!(mirrored(&net(&x), &areas(&all), &middle()).areas.len(), all.len(), "point {p} by {by:?}");
        assert_eq!((x.points.len(), triangles(&x)), (16, 28));
    }
}

#[test]
fn a_loose_panel_pulled_by_a_corner_stays_one_face_lit_as_it_lies() {
    let b = straight(made(&[[0.0; 3], [4.0, 0.0, 0.0], [4.0, 4.0, 0.0], [0.0, 4.0, 0.0]], &[&[0, 1, 2, 3]], |_, _| true));
    for by in [[0.0, 0.0, 6.0], [0.0, -9.0, 5.0]] {
        let x = pulled(&b, 3, by);
        assert_eq!((x.points.len(), x.areas.len(), triangles(&x)), (4, 1, 2));
        assert!(light_off(&ok(skin(&x)).faces) < 1e-3, "{}", light_off(&ok(skin(&x)).faces));
    }
    // Where it hardly bends the light still runs over its diagonal.
    let x = ok(skin(&pulled(&b, 3, [0.0, 0.0, 0.4])));
    assert!((1.0..10.0).contains(&light_off(&x.faces)), "{}", light_off(&x.faces));
}

#[test]
fn a_flat_panel_that_is_folded_at_a_soft_line_gets_an_edge_there() {
    // A lid cut in four, its middle pulled up: a low tent is smooth over its ridges, a steep one isn't. The walls stay level and soft.
    let b = straight(box_of([0.0; 3], [8.0, 8.0, 3.0]));
    let cut = ring(&ring(&b, line_of(&b, 1, 2), 0.5).to, line_of(&b, 0, 1), 0.5).to;
    let hard = |b: &BodyDrawing| b.lines.iter().filter(|l| l.hard).count();
    let top = cut.points.iter().find(|p| distance(&p.at, &[4.0, 4.0, 3.0]) < 1e-9).unwrap().id;
    assert_eq!((hard(&cut), cut.lines.len()), (20, 32));
    let (low, steep) = (pulled(&cut, top, [0.0, 0.0, 1.0]), pulled(&cut, top, [0.0, 0.0, 5.0]));
    assert_eq!((hard(&low), hard(&steep)), (20, 24));
    assert!(light_off(&ok(skin(&low)).faces) > 5.0 && light_off(&ok(skin(&steep)).faces) < 1e-3, "{}", light_off(&ok(skin(&steep)).faces));
}

// ------------------------------------------------------------------ dissolve

#[test]
fn a_ridge_between_two_faces_of_a_straight_body_goes_and_they_are_one() {
    let b = straight(box_of([0.0; 3], [10.0, 20.0, 8.0]));
    let cut = ring(&b, line_of(&b, 1, 2), 0.5).to;
    let top: Vec<u32> = cut.points.iter().filter(|p| p.at[1] == 10.0 && p.at[2] == 8.0).map(|p| p.id).collect();
    let up = all_pulled(&cut, &top, [0.0, 0.0, 2.0]).to;
    let ridge = MeshElements::Edges { edges: vec![EdgeRef::AB { a: net(&up).at(top[0]), b: net(&up).at(top[1]) }] };
    let x = ok(run(&up, &Tool::Dissolve { elements: &ridge }, &picked_on, None)).to;
    // It isn't folded there again.
    assert_eq!((up.areas.len(), x.areas.len(), triangles(&x)), (10, 9, 20));
}

#[test]
fn dissolving_a_ring_just_cut_gives_the_body_back() {
    let b = smooth_hull();
    let old: HashSet<u32> = b.points.iter().map(|p| p.id).collect();
    for (line, share) in [(line_of(&b, 2 * RINGS, 3 * RINGS), 0.5), (line_of(&b, 2 * RINGS, 3 * RINGS), 0.2), (line_of(&b, 2 * RINGS, 2 * RINGS + 1), 0.35)] {
        let cut = ring(&b, line, share).to;
        let between: Vec<u32> = cut.lines.iter().filter(|l| l.ends.iter().all(|p| !old.contains(p))).map(|l| l.id).collect();
        let x = ok(dissolved(&cut, &plain(&cut, lines(&between))));
        assert_eq!((x.to.points.len(), x.to.lines.len(), x.to.areas.len()), (b.points.len(), b.lines.len(), b.areas.len()));
        same_bits(&b, &x.to, &[]);
        assert!(off(&cut, &x, false) < 1e-6);
        let (was, now) = (net(&b), net(&x.to));
        for l in &b.lines {
            let m = now.line(l.ends[0], l.ends[1]).unwrap();
            assert!(apart(&curve(&was, l.id, l.ends[0]), &curve(&now, m.id, l.ends[0])) < 1e-6 && m.hard == l.hard && m.handles.is_none(), "line {}", l.id);
        }
        for a in &b.areas {
            let ring: HashSet<u32> = a.ring.iter().copied().collect();
            let c = x.to.areas.iter().find(|c| c.ring.iter().copied().collect::<HashSet<_>>() == ring).unwrap();
            let (s, t) = (ok(Surface::of(&was, a.id)), ok(Surface::of(&now, c.id)));
            let p = s.at([0.3, 0.6]);
            assert!(distance(&t.at(t.found(&p)), &p) < 1e-6, "area {}", a.id);
        }
    }
}

#[test]
fn dissolve_refuses_an_open_rim_and_a_hole() {
    let b = box_of([0.0; 3], [4.0, 4.0, 4.0]);
    let open = ok(deleted(&b, &plain(&b, areas(&[area_of(&b, 1)])))).to;
    assert!(why(dissolved(&open, &plain(&open, lines(&[line_of(&b, 4, 5)])))).contains("open rim"));
    let sides: Vec<u32> = (2..6).map(|k| area_of(&b, k)).collect();
    assert!(why(dissolved(&b, &plain(&b, areas(&sides)))).contains("round a hole"));
    let all: Vec<u32> = b.areas.iter().map(|a| a.id).collect();
    assert!(why(dissolved(&b, &plain(&b, areas(&all)))).contains("whole closed surface"));
}

// ------------------------------------------------------------------ move, slide, merge, extrude

#[test]
fn a_point_pulled_onto_another_is_merged_and_told() {
    let b = box_of([0.0; 3], [4.0, 6.0, 3.0]);
    // The top's first corner onto its second.
    let x = ok(moved(&b, &plain(&b, points(&[5])), &translation(&[4.0, 0.0, 0.0]), &go()));
    assert!(x.notes.contains(&"1 point landed on another and was merged".to_owned()), "{:?}", x.notes);
    assert_eq!((x.to.points.len(), x.to.areas.len()), (7, 6));
    let n = net(&x.to);
    assert!(n.point(5).is_none() && n.at(6) == [4.0, 0.0, 3.0]);
    // The top and the front have three points now.
    assert_eq!([1, 2].map(|k| n.area(area_of(&b, k)).unwrap().ring.len()), [3, 3]);
    // The whole top onto the bottom leaves nothing.
    let flat = moved(&b, &plain(&b, areas(&[area_of(&b, 1)])), &translation(&[0.0, 0.0, -3.0]), &go());
    assert!(why(flat).contains("no faces"));
}

#[test]
fn handles_turn_with_their_points() {
    let mut b = box_of([0.0; 3], [4.0, 4.0, 4.0]);
    let l = line_of(&b, 4, 5);
    b.lines.iter_mut().filter(|x| x.id == l).for_each(|x| x.handles = Some([[1.0, -0.5, 0.0], [-1.0, -0.5, 0.0]]));
    // A quarter turn about the middle of the top.
    let turn = [0.0, -1.0, 0.0, 4.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];
    let x = ok(moved(&b, &plain(&b, areas(&[area_of(&b, 1)])), &turn, &go()));
    let h = net(&x.to).line_by(l).unwrap().handles.unwrap();
    assert!(distance(&h[0], &[0.5, 1.0, 0.0]) < 1e-12 && distance(&h[1], &[0.5, -1.0, 0.0]) < 1e-12, "{h:?}");
    // Moved along, they keep their bits.
    let x = ok(moved(&b, &plain(&b, points(&[5, 6])), &translation(&[0.0, 0.0, 1.0]), &go()));
    assert_eq!(net(&x.to).line_by(l).unwrap().handles, b.lines.iter().find(|x| x.id == l).unwrap().handles);
}

#[test]
fn a_point_slides_on_the_curve_of_its_line() {
    let b = smooth_hull();
    let p = 2 * RINGS + 1;
    let on = curve(&net(&b), line_of(&b, 2 * RINGS, 3 * RINGS), p);
    let x = ok(slid(&b, &plain(&b, points(&[p])), &slide(0.5, [0.0, 1.0, 0.0])));
    let to = net(&x.to).at(p);
    assert!(distance(&spot(&on, nearest(&on, &to)), &to) < 1e-9 && distance(&to, &on[0]) > 1.0 && distance(&to, &on[3]) > 1.0);
    // To the end it goes into the point there.
    let x = ok(slid(&b, &plain(&b, points(&[p])), &slide(1.0, [0.0, 1.0, 0.0])));
    assert!(x.to.points.len() == b.points.len() - 1 && x.notes.iter().any(|n| n.contains("merged")));
    assert!(why(slid(&b, &plain(&b, areas(&[area_of(&b, 0)])), &slide(0.5, [0.0, 1.0, 0.0]))).contains("points and edges"));
}

#[test]
fn a_rim_drawn_out_keeps_its_curve_and_a_line_between_two_areas_is_refused() {
    let b = smooth_hull();
    let open = ok(deleted(&b, &plain(&b, areas(&[area_of(&b, 40)]))));
    assert!(open.notes.iter().any(|n| n.contains("open at")), "{:?}", open.notes);
    let rim: Vec<u32> = (0..RINGS).map(|k| line_of(&b, k, (k + 1) % RINGS)).collect();
    let x = ok(extruded(&open.to, &plain(&open.to, lines(&rim)), &[0.0, -2.0, 0.0]));
    assert_eq!((x.to.areas.len(), x.to.points.len(), x.went.built.len()), (open.to.areas.len() + 8, b.points.len() + 8, 8));
    let (was, now) = (net(&open.to), net(&x.to));
    for l in &rim {
        let old = was.line_by(*l).unwrap();
        let c = curve(&was, *l, old.ends[0]).map(|p| add(&p, &[0.0, -2.0, 0.0]));
        let far = x.to.lines.iter().find(|m| m.ends.iter().all(|p| was.point(*p).is_none()) && (distance(&now.at(m.ends[0]), &c[0]) + distance(&now.at(m.ends[1]), &c[3]) < 1e-9 || distance(&now.at(m.ends[1]), &c[0]) + distance(&now.at(m.ends[0]), &c[3]) < 1e-9)).unwrap();
        let from = if distance(&now.at(far.ends[0]), &c[0]) < 1e-9 { far.ends[0] } else { far.ends[1] };
        assert!(apart(&curve(&now, far.id, from), &c) < 1e-6);
    }
    let said = why(extruded(&b, &plain(&b, lines(&[line_of(&b, RINGS, 2 * RINGS)])), &[0.0, 0.0, 2.0]));
    assert!(said.contains("both sides"), "{said}");
    assert!(why(extruded(&b, &plain(&b, areas(&[area_of(&b, 0)])), &[0.0, 0.0, 2.0])).contains("Push-pull"));
}

#[test]
fn points_merge_at_the_first_at_the_last_and_by_distance() {
    let b = box_of([0.0; 3], [4.0, 6.0, 0.5]);
    let first = |at: MergeAt| net(&ok(merged(&b, &plain(&b, points(&[6, 5])), at)).to).body.points.iter().map(|p| p.at).collect::<Vec<_>>();
    assert!(!first(MergeAt::First).contains(&[0.0, 0.0, 0.5]) && !first(MergeAt::Last).contains(&[4.0, 0.0, 0.5]));
    assert!(first(MergeAt::Centre).contains(&[2.0, 0.0, 0.5]));
    assert!(why(merged(&b, &plain(&b, points(&[5])), MergeAt::Centre)).contains("at least two points"));
    // Nothing near: the body as it was, and a note.
    let x = ok(merged_near(&b, None, 0.25));
    assert!(x.to == b && x.notes[0].contains("no points were closer"));
    // The top's front edge onto the bottom's.
    let x = ok(merged_near(&b, Some(&plain(&b, points(&[1, 2, 5, 6]))), 0.75));
    assert_eq!((x.to.points.len(), x.to.areas.len()), (6, 5));
}

#[test]
fn what_is_held_beside_a_cut_doesnt_move() {
    // An area gone: the lines of its rim ran on through the points there, and end otherwise now.
    let b = smooth_hull();
    let gone = hull_area(&b, 2, 1);
    let x = ok(deleted(&b, &plain(&b, areas(&[gone]))));
    let (was, now) = (net(&b), net(&x.to));
    for l in &x.to.lines {
        let old = was.line_by(l.id).unwrap();
        assert!(apart(&curve(&was, l.id, old.ends[0]), &curve(&now, l.id, old.ends[0])) < 1e-6, "line {}", l.id);
    }
    assert!(off(&b, &x, true) < 1e-6);
    let way = unit_recip(&sub(&now.at(1), &now.at(2)));
    assert!(way.iter().all(|x| x.is_finite()));
}
