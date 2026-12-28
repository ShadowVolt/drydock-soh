// SPDX-License-Identifier: MIT
//! Cases of a bevel beside cuts: the rims a cut leaves on a form of close sections, whose faces are strips far narrower than the
//! bevel, notches, holes near an edge, and needles beside it. Closed afterwards, and what is taken against the round's own section, 0.2146 of the width squared
//! for each foot at a right angle.

use crate::build::hull::bevel::common::{BevelOptions, BevelOptionsProfile, DEG};
use crate::build::hull::bevel::one_cases::{form, l_block, prism};
use crate::build::hull::bevel::{Bevelled, EdgeSelector, bevel_as, select_edges};
use crate::build::hull::boolean::{BooleanMode, BooleanOptions, boolean_faces};
use crate::build::hull::faces::tests::joined;
use crate::build::hull::kernel::{Corner, HullMesh, Poly, Tri, closest_on_tri, edge_uses, face_faults, faces_from_corners, signed_volume, to_mesh};
use crate::build::hull::select::EdgeRef;
use crate::format::build::box_faces;
use crate::format::errors::SohError;
use crate::js::jsmath::{cos, sin};
use crate::mesh::{Columns, Mesh};
use crate::vec3::{Vec3, cross, distance, dot, length, newell, sub, unit_recip};
use std::sync::Arc;

/// The faces with another look, 0 for the one they have.
fn of_paint(m: &Arc<Mesh>, paint: u8) -> Arc<Mesh> {
    if paint == 0 {
        return m.clone();
    }
    let (mut c, own) = (Columns::of(m), [paint]);
    c.set_attrs((0..m.faces()).map(|f| (f, &own[..])));
    c.finish(Some(m))
}

/// The form less a box: a wall at x = 2 from y = 8 on, and one at y = 8. The box is of its own paint.
fn cut(n: usize, paint: u8) -> Arc<Mesh> {
    let cutter = of_paint(&box_faces(&[-40.0, 8.0, -40.0], &[2.0, 40.0, 40.0]), paint);
    boolean_faces(&form(n), &cutter, BooleanMode::Difference, &BooleanOptions::default()).unwrap().faces
}

/// The rim of the two walls, with the upright between them.
fn rim() -> EdgeSelector {
    EdgeSelector::SharperThanDeg { sharper_than_deg: 50.0, within: Some([[-40.0, 8.0, -40.0], [2.0, 40.0, 40.0]]) }
}

/// The run along the form at the top of the wall at x = 2.
fn run() -> EdgeSelector {
    EdgeSelector::SharperThanDeg { sharper_than_deg: 50.0, within: Some([[1.99, 8.0, 0.5], [2.01, 30.0, 40.0]]) }
}

fn of(width: f64, segments: Option<f64>, profile: Option<BevelOptionsProfile>) -> BevelOptions {
    BevelOptions { width, segments, profile }
}

fn made(m: &Arc<Mesh>, sel: &EdgeSelector, o: &BevelOptions) -> Bevelled {
    bevel_as(m, sel, o, "test", None).map_err(SohError::from).unwrap_or_else(|e| panic!("{}", e.message))
}

fn check_closed(m: &Arc<Mesh>) {
    let f = face_faults(m);
    assert_eq!((f.open, f.t_junctions, f.degenerate), (0.0, 0.0, 0.0));
}

fn tris(m: &Arc<Mesh>) -> Vec<Tri> {
    m.shape.pos.view().tris().map(|t| t.map(|p| *p)).collect()
}

/// A triangle's height over its longest side.
fn height([a, b, c]: &Tri) -> f64 {
    let longest = distance(a, b).max(distance(b, c)).max(distance(c, a));
    length(&cross(&sub(b, a), &sub(c, a))) / longest
}

/// Triangles that aren't among those of `before`.
fn fresh(before: &Arc<Mesh>, after: &Arc<Mesh>) -> Vec<u32> {
    let had = tris(before);
    tris(after).iter().enumerate().filter(|(_, t)| !had.contains(t)).map(|(i, _)| i as u32).collect()
}

/// How long the rim is.
fn long(m: &Arc<Mesh>, sel: &EdgeSelector) -> f64 {
    let h = to_mesh(m);
    let upright = |a: &Vec3, b: &Vec3| (a[0] - 2.0).abs() < 1e-6 && (a[1] - 8.0).abs() < 1e-6 && (b[0] - 2.0).abs() < 1e-6 && (b[1] - 8.0).abs() < 1e-6;
    let edges = select_edges(&h, sel, "test").unwrap();
    edges.iter().map(|e| e.map(|v| h.pos[v as usize])).filter(|[a, b]| !upright(a, b)).map(|[a, b]| distance(&a, &b)).sum()
}

/// An outline stood up, its corners counter-clockwise from above.
fn block(outline: &[[f64; 2]], high: f64) -> Arc<Mesh> {
    prism(outline, 0.0, high)
}

#[test]
fn a_rim_over_close_stations_is_rounded() {
    let (m, sel) = (cut(16, 0), rim());
    let long = long(&m, &sel);
    for width in [0.3, 1.0, 2.0] {
        // In twelve steps, so that their flats take next to nothing.
        let r = made(&m, &sel, &of(width, Some(12.0), None));
        assert!(r.crisp.is_empty(), "{:?}", r.crisp);
        check_closed(&r.faces);
        let taken = signed_volume(&m) - signed_volume(&r.faces);
        let round = 0.2146 * width * width * long;
        // Of the wider ones more is lost where the rim turns.
        let within = if width < 0.5 { 0.3 } else { 0.45 };
        assert!((taken / round - 1.0).abs() < within, "{width}: {taken} of {round}");
    }
}

#[test]
fn a_strip_runs_out_where_its_edge_ends() {
    let m = cut(16, 0);
    let ends = [tris(&m).iter().flatten().filter(|p| (p[0] - 2.0).abs() < 1e-6 && (p[1] - 8.0).abs() < 1e-6).copied().fold([0.0, 0.0, 0.0], |b: Vec3, p| if p[2] > b[2] { p } else { b })];
    for width in [0.3, 1.0] {
        let r = made(&m, &run(), &of(width, None, None));
        assert!(r.crisp.is_empty(), "{:?}", r.crisp);
        check_closed(&r.faces);
        let now = tris(&r.faces);
        let made_new = fresh(&m, &r.faces);
        // None a sliver but in the flat walls, where a thin triangle is no fault.
        let bent = |t: &Tri| { let n = unit_recip(&cross(&sub(&t[2], &t[0]), &sub(&t[1], &t[0]))); !(n[0].abs() > 0.9999 || n[1].abs() > 0.9999) };
        assert!(made_new.iter().map(|i| &now[*i as usize]).filter(|t| bent(t)).all(|t| height(t) >= 0.002));
        // The edge's own end is where it was.
        assert!(ends.iter().all(|e| now.iter().flatten().any(|p| distance(p, e) < 1e-9)));
        // The round is whole in the middle: the edge is gone there.
        let h = to_mesh(&r.faces);
        let sharp = select_edges(&h, &run(), "test").map_or(0.0, |l| l.iter().map(|e| distance(&h.pos[e[0] as usize], &h.pos[e[1] as usize])).sum());
        assert!(sharp < 2.5 * width, "{sharp} ft of the edge is still sharp");
    }
}

#[test]
fn a_straight_rim_gets_few_stations() {
    let (m, sel) = (cut(16, 0), rim());
    assert!((long(&m, &sel) - 92.0).abs() < 1.0);
    let r = made(&m, &sel, &of(1.0, Some(5.0), None));
    assert!(r.added <= 1300.0, "{} triangles more", r.added);
}

#[test]
fn an_l_block_is_beveled_at_every_edge_its_inner_upright_too() {
    let m = l_block();
    let r = made(&m, &EdgeSelector::SharperThanDeg { sharper_than_deg: 55.0, within: None }, &of(0.5, None, None));
    assert_eq!((r.edges, r.note()), (18, None));
    check_closed(&r.faces);
    // Halfway up, the upright's old line is filled in.
    let near = tris(&r.faces).iter().map(|t| distance(&closest_on_tri(&[6.0, 5.0, 2.0], t), &[6.0, 5.0, 2.0])).fold(f64::INFINITY, f64::min);
    assert!(near > 0.15, "{near}");
}

#[test]
fn a_rim_that_turns_over_an_inner_upright_is_beveled_with_it() {
    // The upright between the two walls, where the rim turns over it at the top and the bottom.
    let r = made(&cut(16, 0), &rim(), &of(0.5, None, None));
    check_closed(&r.faces);
    assert!(r.crisp.is_empty(), "{:?}", r.crisp);
    let near = tris(&r.faces).iter().map(|t| distance(&closest_on_tri(&[2.0, 8.0, 0.0], t), &[2.0, 8.0, 0.0])).fold(f64::INFINITY, f64::min);
    assert!(near > 0.15, "{near}");
}

#[test]
fn a_bevel_far_wider_than_the_whole_form_is_refused_with_one_that_fits() {
    let m = cut(16, 0);
    let e = bevel_as(&m, &rim(), &of(400.0, None, None), "test", None).map_err(SohError::from).err().unwrap();
    assert!(e.message.starts_with("test: ") && e.message.contains("the widest that fits is") && e.suggest.is_some(), "{}", e.message);
}

#[test]
fn a_chamfer_is_lit_flat() {
    let m = cut(16, 0);
    let r = made(&m, &run(), &of(1.0, None, Some(BevelOptionsProfile::Chamfer)));
    assert_eq!(r.segments, 1.0);
    check_closed(&r.faces);
    let (now, nrm) = (tris(&r.faces), r.faces.nrm.view());
    // The strip leans between the wall, square to x, and the top, square to z.
    let mut strip = 0;
    for i in fresh(&m, &r.faces) {
        let t = &now[i as usize];
        let n = unit_recip(&cross(&sub(&t[2], &t[0]), &sub(&t[1], &t[0])));
        if n[0] < -0.4 && n[2] > 0.4 {
            strip += 1;
            // One light all over it; a four-sided face that is bent has one for both of its halves.
            let lit = nrm.tri(i);
            assert!(lit.iter().all(|c| dot(c, lit[0]) > 0.9999 && dot(c, &n) > 0.98));
        }
    }
    assert!(strip > 4);
}

#[test]
fn the_strip_takes_the_look_beside_it() {
    // The form is of paint 0, the walls of paint 3: the strip is the form's, and nothing else changes its paint.
    let m = cut(16, 3);
    let r = made(&m, &rim(), &of(1.0, None, None));
    let looks = |m: &Arc<Mesh>| (0..m.faces()).map(|f| m.attr(f).to_vec()).collect::<std::collections::BTreeSet<_>>();
    assert_eq!(looks(&m), looks(&r.faces));
    let own = looks(&form(16));
    for f in 0..r.faces.faces() {
        // A wall's faces are square to x or y; whatever leans is the form's own or the strip.
        let n = r.faces.tris(f).map(|t| r.faces.shape.pos.view().tri(t).map(|p| *p)).map(|t| unit_recip(&cross(&sub(&t[2], &t[0]), &sub(&t[1], &t[0])))).next().unwrap();
        if n[0] < -0.1 && n[2].abs() > 0.1 {
            assert!(own.contains(r.faces.attr(f)));
        }
    }
}

/// A block 20 by 8 by 4 ft whose top is loose triangles: one a needle, its tip on the front edge's middle and 0.065 ft wide 7 ft
/// from it. Under 1.1 ft from the tip it is narrower than a hundredth of a foot.
fn with_a_needle() -> Arc<Mesh> {
    let up = |x: f64, y: f64| [x, y, 4.0];
    let (a, b, c, d) = ([0.0, 0.0, 0.0], [20.0, 0.0, 0.0], [20.0, 8.0, 0.0], [0.0, 8.0, 0.0]);
    let (tip, p, q) = (up(10.0, 0.0), up(9.06, 7.0), up(9.0, 8.0));
    // A hair out of one plane, so that the top isn't one flat face.
    let (e, f, g, h) = (up(0.0, 0.0), up(20.0, 0.0), [20.0, 8.0, 3.98], [0.0, 8.0, 3.98]);
    let faces = [
        vec![d, c, b, a],
        vec![a, b, f, tip, e],
        vec![b, c, g, f],
        vec![c, d, h, q, g],
        vec![d, a, e, h],
        vec![e, tip, h],
        vec![tip, p, h],
        vec![p, q, h],
        vec![tip, q, p],
        vec![tip, g, q],
        vec![tip, f, g],
    ];
    let poly = |ps: &Vec<Vec3>| {
        let normal = unit_recip(&newell(ps));
        Poly { corners: ps.iter().map(|p| Corner { pos: *p, uv: [p[0] / 8.0, p[1] / 8.0], normal, extra: vec![0] }).collect(), attr: vec![0] }
    };
    faces_from_corners(&faces.iter().map(poly).collect::<Vec<_>>(), "test").unwrap()
}

/// The number of the face that has all of these corners.
fn face_of(m: &Arc<Mesh>, corners: &[Vec3]) -> u32 {
    let pos = m.shape.pos.view();
    let has = |f: u32, p: &Vec3| m.tris(f).any(|t| pos.tri(t).iter().any(|q| distance(p, q) < 1e-6));
    (0..m.faces()).find(|f| corners.iter().all(|p| has(*f, p))).unwrap()
}

/// The long top edge at the front of a block, 20 ft, beveled: closed, all of it round, and as wide as asked for.
fn top_edge_is_rounded(m: &Arc<Mesh>, widths: &[f64]) {
    let sel = EdgeSelector::SharperThanDeg { sharper_than_deg: 45.0, within: Some([[0.0, 0.0, 4.0], [20.0, 0.0, 4.0]]) };
    for &width in widths {
        let r = made(m, &sel, &of(width, None, None));
        check_closed(&r.faces);
        assert_eq!(r.note(), None, "{width}");
        // Round in the middle, where the needles are: the old edge is a good way off.
        let near = tris(&r.faces).iter().flatten().map(|p| distance(p, &[10.0, 0.0, 4.0])).fold(f64::INFINITY, f64::min);
        assert!(near > 0.3 * width, "{width}: {near}");
    }
}

#[test]
fn a_needle_with_its_tip_on_the_edge_is_no_obstacle() {
    // On both sides of 1.1 ft: the narrower ones have the needle at its narrowest.
    let m = with_a_needle();
    top_edge_is_rounded(&m, &[0.5, 1.0, 2.0]);
    // As half of a larger face it is none either.
    let up = |x: f64, y: f64| [x, y, 4.0];
    let (tip, p, q) = (up(10.0, 0.0), up(9.06, 7.0), up(9.0, 8.0));
    let two = [face_of(&m, &[tip, p, q]), face_of(&m, &[tip, q, [20.0, 8.0, 3.98]])];
    top_edge_is_rounded(&joined(&m, &two), &[0.5, 1.0, 2.0]);
}

/// The block with its top in two planes that both hold the front edge, 0.04 ft apart 6.5 ft from it, and between them four needles
/// side by side with their tips on the middle of that edge.
fn with_a_step_of_needles() -> Arc<Mesh> {
    let (a, b, c, d) = ([0.0, 0.0, 0.0], [20.0, 0.0, 0.0], [20.0, 8.0, 0.0], [0.0, 8.0, 0.0]);
    let (e, tip, f) = ([0.0, 0.0, 4.0], [10.0, 0.0, 4.0], [20.0, 0.0, 4.0]);
    let at = |i: usize, y: f64| -> Vec3 { [9.9 + 0.047 * i as f64, y, 4.0 - 0.0015 * i as f64 * y] };
    let (g, h) = ([20.0, 8.0, 4.0 - 0.0015 * 4.0 * 8.0], [0.0, 8.0, 4.0]);
    let mut faces = vec![vec![d, c, b, a], vec![a, b, f, tip, e], vec![b, c, g, f], vec![d, a, e, h]];
    let mut back = vec![c, d, h];
    back.extend((0..5).map(|i| at(i, 8.0)));
    back.push(g);
    faces.push(back);
    faces.push(vec![e, tip, at(0, 6.5), at(0, 8.0), h]);
    faces.push(vec![tip, f, g, at(4, 8.0), at(4, 6.5)]);
    for i in 0..4 {
        faces.push(vec![tip, at(i + 1, 6.5), at(i, 6.5)]);
        faces.push(vec![at(i, 6.5), at(i + 1, 6.5), at(i + 1, 8.0), at(i, 8.0)]);
    }
    let poly = |ps: &Vec<Vec3>| {
        let normal = unit_recip(&newell(ps));
        Poly { corners: ps.iter().map(|p| Corner { pos: *p, uv: [p[0] / 8.0, p[1] / 8.0], normal, extra: vec![0] }).collect(), attr: vec![0] }
    };
    faces_from_corners(&faces.iter().map(poly).collect::<Vec<_>>(), "test").unwrap()
}

#[test]
fn needles_side_by_side_at_one_corner_are_no_obstacle() {
    top_edge_is_rounded(&with_a_step_of_needles(), &[1.0, 2.0]);
}

#[test]
fn a_wide_bevel_on_a_narrow_end_leaves_no_spike() {
    // The end beside the wall is 1 ft wide, and rounded off towards the rim's two corners there.
    let (m, sel) = (cut(16, 0), rim());
    let h = to_mesh(&m);
    let line: Vec<Vec3> = select_edges(&h, &sel, "test").unwrap().iter().flatten().map(|v| h.pos[*v as usize]).collect();
    let r = made(&m, &sel, &of(2.0, None, None));
    check_closed(&r.faces);
    assert!(r.crisp.is_empty(), "{:?}", r.crisp);
    let now = tris(&r.faces);
    for p in &line {
        let near = now.iter().flatten().map(|q| distance(p, q)).fold(f64::INFINITY, f64::min);
        assert!(near > 0.05, "the old edge still stands {near} ft from {p:?}");
    }
}

#[test]
fn a_strip_beside_a_round_edge_changes_evenly() {
    // Along the narrowing run the wide strip goes round the form's own round edge. How high the solid stands there, each foot.
    let m = cut(16, 0);
    let ridge = |m: &Arc<Mesh>, way: f64| -> Vec<f64> {
        let all = tris(m);
        let edges = || all.iter().flat_map(|t| (0..3).map(|k| (t[k], t[(k + 1) % 3])));
        let high = |y: f64| edges().filter(|(a, b)| (a[1] - y) * (b[1] - y) < 0.0).map(|(a, b)| way * (a[2] + (b[2] - a[2]) * (y - a[1]) / (b[1] - a[1]))).fold(f64::MIN, f64::max);
        (0..20).map(|i| high(9.05 + f64::from(i))).collect()
    };
    for width in [1.0, 2.43, 3.28] {
        let r = made(&m, &rim(), &of(width, None, None));
        check_closed(&r.faces);
        for way in [1.0, -1.0] {
            let (was, now) = (ridge(&m, way), ridge(&r.faces, way));
            assert!(now.windows(3).all(|h| (h[0] - 2.0 * h[1] + h[2]).abs() < 0.25), "{width}: {now:?}");
            // And nowhere over the form.
            assert!(now.iter().zip(&was).all(|(n, w)| *n < w + 0.01), "{width}: {now:?} on {was:?}");
        }
    }
}

/// 30 by 40 by 10 ft with a corner 10 by 13 ft cut down to half the height.
fn stepped_block() -> Arc<Mesh> {
    let whole = box_faces(&[-15.0, -20.0, -5.0], &[15.0, 20.0, 5.0]);
    boolean_faces(&whole, &box_faces(&[5.0, 7.0, 0.0], &[25.0, 30.0, 15.0]), BooleanMode::Difference, &BooleanOptions::default()).unwrap().faces
}

#[test]
fn a_corner_of_three_beveled_edges_is_never_drawn_to_a_point() {
    // The step is 5 ft thick: too little for 3.3 ft from above and from below.
    let (m, sel) = (stepped_block(), EdgeSelector::SharperThanDeg { sharper_than_deg: 30.0, within: None });
    // So there it is as wide as there is room for, and turns every such corner.
    let r = made(&m, &sel, &of(3.3, None, None));
    check_closed(&r.faces);
    assert!(r.crisp.is_empty(), "{:?}", r.crisp);
    let least = r.narrowed.iter().map(|n| n.ft).chain(r.least.map(|l| l.0)).fold(f64::INFINITY, f64::min);
    assert!(least > 2.0 && least < 2.5, "{least}: {:?}", r.note());
}

/// Edges that aren't run once each way, the solid's corners welded.
fn ill_run(m: &Arc<Mesh>) -> usize {
    let h = to_mesh(m);
    let mut runs = std::collections::BTreeMap::new();
    for t in &h.tris {
        (0..3).for_each(|k| *runs.entry((t.v[k], t.v[(k + 1) % 3])).or_insert(0) += 1);
    }
    runs.iter().filter(|((a, b), n)| **n != 1 || !runs.contains_key(&(*b, *a))).count()
}

/// A block 20 by 20 by 8 ft with a corner cut out down to 4 ft by a box turned so many degrees.
fn slant_notched(deg: f64) -> Arc<Mesh> {
    let (s, c) = (sin(deg * DEG), cos(deg * DEG));
    let at = |x: f64, y: f64| [4.0 + x * c - y * s, 2.0 + x * s + y * c];
    let cutter = prism(&[at(0.0, 0.0), at(30.0, 0.0), at(30.0, 40.0), at(0.0, 40.0)], 4.0, 20.0);
    boolean_faces(&box_faces(&[-10.0, -10.0, 0.0], &[10.0, 10.0, 8.0]), &cutter, BooleanMode::Difference, &BooleanOptions::default()).unwrap().faces
}

#[test]
fn a_notch_at_a_slant_is_beveled_without_a_fold() {
    let sel = EdgeSelector::SharperThanDeg { sharper_than_deg: 30.0, within: None };
    for deg in [5.0, 17.0, 30.0, 45.0] {
        let m = slant_notched(deg);
        assert_eq!(ill_run(&m), 0);
        for o in [of(0.3, None, None), of(1.0, None, None), of(0.3, None, Some(BevelOptionsProfile::Chamfer)), of(1.0, None, Some(BevelOptionsProfile::Chamfer))] {
            let r = made(&m, &sel, &o);
            assert_eq!((ill_run(&r.faces), r.crisp.len()), (0, 0), "{deg} degrees, {} ft: {:?}", o.width, r.note());
            check_closed(&r.faces);
            // And it can be cut elsewhere.
            boolean_faces(&r.faces, &box_faces(&[-6.0, -6.0, 6.0], &[-3.0, -3.0, 20.0]), BooleanMode::Difference, &BooleanOptions::default()).unwrap();
        }
    }
    // A wall that leaves the block's side at (10, 0) at 29 and at 34 degrees, the solid between them sharp.
    for (low, high) in [(-5.4, 7.2), (-4.45, 5.93)] {
        let cutter = prism(&[[6.0, -6.0], [13.0, -6.0], [13.0, low], [6.0, high]], 4.0, 20.0);
        let m = boolean_faces(&box_faces(&[-10.0, -10.0, 0.0], &[10.0, 10.0, 8.0]), &cutter, BooleanMode::Difference, &BooleanOptions::default()).unwrap().faces;
        let r = made(&m, &sel, &of(0.2, Some(2.0), None));
        assert_eq!(ill_run(&r.faces), 0);
        assert!(r.crisp.is_empty(), "{:?}", r.note());
    }
}

#[test]
fn outer_edges_picked_by_hand_are_never_folded_either() {
    let m = slant_notched(30.0);
    let h = to_mesh(&m);
    let mut rest = select_edges(&h, &EdgeSelector::SharperThanDeg { sharper_than_deg: 30.0, within: None }, "test").unwrap();
    let all = rest.len();
    rest.retain(|e| stands_out(&h, e));
    assert_eq!(all - rest.len(), 3);
    let edges = rest.iter().map(|e| e.map(|v| h.pos[v as usize])).map(|[a, b]| EdgeRef::AB { a, b }).collect();
    let r = made(&m, &EdgeSelector::Edges { edges }, &of(0.5, None, None));
    assert_eq!(ill_run(&r.faces), 0);
}

/// Whether the solid stands out at an edge: the far corner of the one triangle lies behind the other.
fn stands_out(h: &HullMesh, e: &[u32; 2]) -> bool {
    let of = |t: u32| h.tris[t as usize].v.map(|v| h.pos[v as usize]);
    let l = edge_uses(h).get(&(e[0].min(e[1]), e[0].max(e[1]))).cloned().unwrap();
    let ([a, b, c], far) = (of(l[0]), h.tris[l[1] as usize].v.iter().find(|v| !e.contains(v)).map(|v| h.pos[*v as usize]).unwrap());
    // A mesh stores its triangles clockwise.
    dot(&cross(&sub(&c, &a), &sub(&b, &a)), &sub(&far, &a)) < 0.0
}

#[test]
fn a_strip_that_narrows_says_how_far_and_where() {
    // A round hole 5 ft in radius through a deck, 0.3 ft from its edge at (10, 20).
    let ring: Vec<[f64; 2]> = (0..32).map(|k| f64::from(k) * 11.25 * DEG).map(|a| [4.7 + 5.0 * cos(a), 20.0 + 5.0 * sin(a)]).collect();
    let deck = box_faces(&[-10.0, 0.0, -3.0], &[10.0, 40.0, 3.0]);
    let m = boolean_faces(&deck, &prism(&ring, -10.0, 10.0), BooleanMode::Difference, &BooleanOptions::default()).unwrap().faces;
    let sel = EdgeSelector::SharperThanDeg { sharper_than_deg: 50.0, within: Some([[-9.0, 12.0, 1.0], [9.9, 28.0, 9.0]]) };
    for width in [1.0, 2.0] {
        let r = made(&m, &sel, &of(width, None, None));
        check_closed(&r.faces);
        let (least, at) = r.least.unwrap();
        assert!(least < 0.3 && least > 0.1 && distance(&at, &[9.7, 20.0, 3.0]) < 1.0, "{width}: {least} at {at:?}");
        let note = r.note().unwrap();
        assert!(note.contains("it narrows to "), "{note}");
        // A bevel of that width is as wide all round.
        let whole = made(&m, &sel, &of(0.95 * least, None, None));
        assert!(whole.least.is_none() && whole.crisp.is_empty(), "{:?}", whole.note());
    }
}

#[test]
fn what_is_far_from_the_rim_stays_as_it_was() {
    let m = cut(16, 0);
    let r = made(&m, &run(), &of(0.3, None, None));
    let now = tris(&r.faces);
    let far: Vec<Tri> = tris(&m).into_iter().filter(|t| t.iter().all(|p| p[1] < 6.0)).collect();
    assert!(far.len() > 50 && far.iter().all(|t| now.contains(t)));
}

#[test]
fn plain_shapes_are_beveled_all_round_as_asked() {
    let square = block(&[[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0]], 4.0);
    let top = |high: f64| EdgeSelector::SharperThanDeg { sharper_than_deg: 45.0, within: Some([[-40.0, -40.0, high], [40.0, 40.0, high]]) };
    let all = EdgeSelector::SharperThanDeg { sharper_than_deg: 45.0, within: None };
    for (m, sel) in [(square.clone(), top(4.0)), (square, all), (l_block(), top(4.0)), (form(2), top(12.0))] {
        for o in [of(0.25, None, None), of(0.25, Some(3.0), None), of(0.25, None, Some(BevelOptionsProfile::Chamfer))] {
            let r = made(&m, &sel, &o);
            check_closed(&r.faces);
            assert_eq!((r.edges as usize, r.note()), (select_edges(&to_mesh(&m), &sel, "test").unwrap().len(), None));
        }
    }
}

#[test]
fn one_edge_of_a_plain_block_is_rounded_from_end_to_end() {
    let m = block(&[[0.0, 0.0], [8.0, 0.0], [8.0, 6.0], [0.0, 6.0]], 5.0);
    let edge = EdgeSelector::SharperThanDeg { sharper_than_deg: 45.0, within: Some([[0.0, 0.0, 5.0], [8.0, 0.0, 5.0]]) };
    let r = made(&m, &edge, &of(0.5, Some(12.0), None));
    check_closed(&r.faces);
    assert!(edge_uses(&to_mesh(&r.faces)).values().all(|l| l.len() == 2));
    let taken = signed_volume(&m) - signed_volume(&r.faces);
    // 0.2146 w² over all of its 8 ft.
    assert!((taken - 0.2146 * 0.25 * 8.0).abs() < 0.01, "{taken}");
}
