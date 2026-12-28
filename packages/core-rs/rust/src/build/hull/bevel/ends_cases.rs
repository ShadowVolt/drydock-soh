// SPDX-License-Identifier: MIT
//! Cases of a bevel that ends where nothing else is beveled: at a pyramid's top, where its edge goes on, before an edge of three
//! faces and on an open rim. Closed afterwards, and what is taken against a formula.

use crate::build::hull::bevel::common::{BevelOptions, BevelOptionsProfile};
use crate::build::hull::bevel::{bevel_as, EdgeSelector};
use crate::build::hull::faces::faces_of;
use crate::build::hull::kernel::{edge_uses, faces_from_corners, signed_volume, Corner, Poly};
use crate::build::hull::select::EdgeRef;
use crate::build::hull::welded_view::welded_view;
use crate::format::errors::SohError;
use crate::mesh::Mesh;
use crate::vec3::{cross, distance, dot, length, newell, sub, unit_recip, Vec3};
use std::sync::Arc;

/// A solid of flat faces, each counter-clockwise seen from outside, with its paint.
fn solid(faces: &[(Vec<Vec3>, u8)]) -> Arc<Mesh> {
    let polys: Vec<Poly> = faces
        .iter()
        .map(|(ps, paint)| {
            let normal = unit_recip(&newell(ps));
            Poly { corners: ps.iter().map(|p| Corner { pos: *p, uv: [p[0] / 8.0, p[2] / 8.0], normal, extra: vec![0] }).collect(), attr: vec![*paint] }
        })
        .collect();
    faces_from_corners(&polys, "test").unwrap()
}

/// `outline` (counter-clockwise from above) stood up from z = 0 to 4, its walls in two paints, one above z = 2.
fn banded(outline: &[[f64; 2]]) -> Arc<Mesh> {
    let at = |p: &[f64; 2], z: f64| [p[0], p[1], z];
    let mut faces = vec![(outline.iter().rev().map(|p| at(p, 0.0)).collect(), 0), (outline.iter().map(|p| at(p, 4.0)).collect(), 0)];
    for (i, p) in outline.iter().enumerate() {
        let q = &outline[(i + 1) % outline.len()];
        for (lo, hi, paint) in [(0.0, 2.0, 1), (2.0, 4.0, 0)] {
            faces.push((vec![at(p, lo), at(q, lo), at(q, hi), at(p, hi)], paint));
        }
    }
    solid(&faces)
}

/// A pyramid over `base` (counter-clockwise from above, at z = 0).
fn pyramid(apex: Vec3, base: &[Vec3]) -> Arc<Mesh> {
    let mut faces = vec![(base.iter().rev().copied().collect(), 0)];
    faces.extend((0..base.len()).map(|i| (vec![base[i], base[(i + 1) % base.len()], apex], 0)));
    solid(&faces)
}

fn bevelled(m: &Arc<Mesh>, edges: &[[Vec3; 2]], width: f64, round: bool) -> Result<Arc<Mesh>, SohError> {
    let edges = EdgeSelector::Edges { edges: edges.iter().map(|[a, b]| EdgeRef::AB { a: *a, b: *b }).collect() };
    let profile = Some(if round { BevelOptionsProfile::Round } else { BevelOptionsProfile::Chamfer });
    bevel_as(m, &edges, &BevelOptions { width, segments: None, profile }, "test", None).map(|r| r.faces).map_err(SohError::from)
}

fn closed(m: &Arc<Mesh>) -> bool {
    edge_uses(&welded_view(m).m).values().all(|l| l.len() == 2)
}

/// How many corners each face has, in order of size.
fn sizes(m: &Arc<Mesh>) -> Vec<usize> {
    let mut out: Vec<usize> = faces_of(welded_view(m)).all.iter().map(|f| f.loops[0].len()).collect();
    out.sort_unstable();
    out
}

/// What a chamfer takes of the edge from `a` to `b`: the wedge's section times the mean of its three long sides. The
/// plain edges beside it go from `a` to `at_a` and from `b` to `at_b`, one in each of its two faces.
fn wedge(a: Vec3, b: Vec3, at_a: [Vec3; 2], at_b: [Vec3; 2], w: f64) -> f64 {
    let cot = |v: &Vec3, along: &Vec3, side: &Vec3| {
        let (u, d) = (sub(along, v), sub(side, v));
        dot(&u, &d) / length(&cross(&u, &d))
    };
    let u = sub(&b, &a);
    let [n1, n2] = at_a.map(|p| unit_recip(&cross(&u, &sub(&p, &a))));
    let long = distance(&a, &b);
    let sides: f64 = (0..2).map(|k| long - w * (cot(&a, &b, &at_a[k]) + cot(&b, &a, &at_b[k]))).sum();
    w * w / 2.0 * length(&cross(&n1, &n2)) * (long + sides) / 3.0
}

#[test]
fn an_edge_runs_out_where_the_paint_changes_across_it() {
    // One edge, then two at once, as live symmetry gives them.
    let m = banded(&[[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0]]);
    let edges = [[[0.0, 0.0, 2.0], [0.0, 0.0, 4.0]], [[4.0, 0.0, 2.0], [4.0, 0.0, 4.0]]];
    for n in 1..=2 {
        let made = bevelled(&m, &edges[..n], 0.5, false).unwrap();
        assert!(closed(&made));
        // A foot of the edge at its full width, and a foot in which the strip runs out to a point.
        let taken = 64.0 - signed_volume(&made);
        assert!((taken - RUN_OUT * n as f64).abs() < 1e-3, "{taken}");
    }
    // The walls under it are as they were: a square each, lit straight out.
    let made = bevelled(&m, &edges[..1], 0.5, false).unwrap();
    let f = faces_of(welded_view(&made));
    let below: Vec<_> = f.all.iter().filter(|f| made.attr(f.stored[0])[0] == 1).collect();
    assert!(below.len() == 4 && below.iter().all(|f| f.loops[0].len() == 4), "{:?}", sizes(&made));
    for c in below.iter().flat_map(|f| &f.stored).flat_map(|f| made.corners(*f)) {
        assert!(made.nrm.view().at(c)[2].abs() < 1e-6);
    }
}

/// What a chamfer of 0.5 ft takes of 2 ft of a square edge that goes on: a wedge of an eighth of a square foot over a foot, and one that runs
/// out to a point over the other.
const RUN_OUT: f64 = 0.125 * (1.0 + 1.0 / 3.0);

#[test]
fn a_round_runs_out_to_a_point_where_its_edge_goes_on() {
    let m = banded(&[[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0]]);
    let made = bevelled(&m, &[[[0.0, 0.0, 2.0], [0.0, 0.0, 4.0]]], 0.5, true).unwrap();
    assert!(closed(&made));
    // Five segments of 18 degrees: the square less five triangles about the arc's middle, over a foot, and a foot that runs out.
    let (now, taken) = (64.0 - signed_volume(&made), 0.25 * (1.0 - 2.5 * (std::f64::consts::PI / 10.0).sin()) * (1.0 + 1.0 / 3.0));
    assert!((now - taken).abs() < 0.01, "{now} for {taken}");
}

#[test]
fn an_inner_edge_is_filled_and_runs_out_too() {
    let m = banded(&[[0.0, 0.0], [4.0, 0.0], [4.0, 2.0], [2.0, 2.0], [2.0, 4.0], [0.0, 4.0]]);
    let made = bevelled(&m, &[[[2.0, 2.0, 2.0], [2.0, 2.0, 4.0]]], 0.5, false).unwrap();
    assert!(closed(&made));
    let filled = signed_volume(&made) - 48.0;
    assert!((filled - RUN_OUT).abs() < 1e-3, "{filled}");
}

#[test]
fn an_edge_of_a_pyramid_ends_at_its_top() {
    let square = vec![[-2.0, -2.0, 0.0], [2.0, -2.0, 0.0], [2.0, 2.0, 0.0], [-2.0, 2.0, 0.0]];
    // Five corners, none at the same distance.
    let five = vec![[3.0, 0.0, 0.0], [1.0, 3.0, 0.0], [-2.0, 2.0, 0.0], [-2.5, -1.5, 0.0], [1.0, -2.5, 0.0]];
    for base in [square, five] {
        let (top, n) = ([0.0, 0.0, 4.0], base.len());
        let m = pyramid(top, &base);
        for i in 0..n {
            let (b, sides) = (base[i], [base[(i + n - 1) % n], base[(i + 1) % n]]);
            let made = bevelled(&m, &[[top, b]], 0.3, false).unwrap();
            assert!(closed(&made));
            let taken = wedge(top, b, sides, sides, 0.3);
            let took = signed_volume(&m) - signed_volume(&made);
            assert!((took / taken - 1.0).abs() < 0.3, "corner {i} of {n}: {took} of {taken}");
        }
    }
}

#[test]
fn a_bevel_runs_out_before_an_edge_of_three_faces() {
    // A bar in five lengths of one unit, a fin standing on its far end's edge.
    let at = |i: usize| i as f64;
    let mut faces = vec![(vec![[0.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 1.0], [0.0, 1.0, 0.0]], 0), (vec![[5.0, 0.0, 0.0], [5.0, 1.0, 0.0], [5.0, 1.0, 1.0], [5.0, 0.0, 1.0]], 0)];
    for i in 0..5 {
        let (x, y) = (at(i), at(i + 1));
        let ring = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        for k in 0..4 {
            let (p, q) = (ring[k], ring[(k + 1) % 4]);
            // Each length in its own paint, so it is a face of its own.
            faces.push((vec![[x, p[0], p[1]], [x, q[0], q[1]], [y, q[0], q[1]], [y, p[0], p[1]]], i as u8));
        }
    }
    faces.push((vec![[5.0, 0.0, 1.0], [5.0, 1.0, 1.0], [5.0, 0.5, 2.0]], 0));
    let m = solid(&faces);
    let bad = |m: &Arc<Mesh>| edge_uses(&welded_view(m).m).values().filter(|l| l.len() > 2).count();
    // Far from it, and at it: the corner under the fin stays where it is, and the edge with it.
    for x in [0.0, 4.0] {
        let made = bevelled(&m, &[[[x, 0.0, 1.0], [x + 1.0, 0.0, 1.0]]], 0.2, false).unwrap();
        assert_eq!((bad(&m), bad(&made)), (1, 1));
        assert!(signed_volume(&made) < signed_volume(&m) && made.shape.pos.view().tris().flatten().any(|p| *p == [5.0, 0.0, 1.0]));
    }
}

#[test]
fn an_edge_ends_on_an_open_rim_as_on_a_floor() {
    // A box without its floor, its foot level and at a slant: beveled as the box with one, but for that floor.
    for lean in [0.0, 0.3] {
        let (foot, up) = (|[x, y]: [f64; 2]| [x, y, lean * x], |[x, y]: [f64; 2]| [x, y, 3.0]);
        let ring = [[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0]];
        let next = |k: usize| ring[(k + 1) % 4];
        let mut faces: Vec<(Vec<Vec3>, u8)> = (0..4).map(|k| (vec![foot(ring[k]), foot(next(k)), up(next(k)), up(ring[k])], 0)).collect();
        faces.push((ring.map(up).to_vec(), 0));
        let open = solid(&faces);
        faces.push((ring.iter().rev().map(|p| foot(*p)).collect(), 0));
        let whole = solid(&faces);
        let edges: Vec<[Vec3; 2]> = (0..4).map(|k| [foot(ring[k]), up(ring[k])]).chain((0..4).map(|k| [up(ring[k]), up(next(k))])).collect();
        let below = |p: &Vec3| (p[2] - lean * p[0]).abs() < 1e-5;
        let middles = |m: &Arc<Mesh>| -> Vec<Vec3> {
            let tris = m.shape.pos.view().tris().map(|t| t.map(|p| *p)).filter(|t| !t.iter().all(below));
            tris.map(|t| [0, 1, 2].map(|k: usize| (t[0][k] + t[1][k] + t[2][k]) / 3.0)).collect()
        };
        for (list, round) in [(&edges[..], false), (&edges[..], true), (&edges[..1], true)] {
            let (a, b) = (bevelled(&open, list, 0.5, round).unwrap(), bevelled(&whole, list, 0.5, round).unwrap());
            assert!(closed(&b));
            let (a_at, b_at) = (middles(&a), middles(&b));
            assert_eq!(a_at.len(), b_at.len());
            assert!(a_at.iter().all(|p| b_at.iter().any(|q| distance(p, q) < 1e-4)));
            // Open along the foot alone.
            let v = welded_view(&a);
            assert!(edge_uses(&v.m).iter().filter(|x| x.1.len() == 1).all(|((p, q), _)| [p, q].iter().all(|i| below(&v.m.pos[**i as usize]))));
        }
    }
}

#[test]
fn an_end_face_split_from_the_corner_costs_nothing() {
    // A box whose top is two triangles in two paints, split from the bevelled edge's end.
    let up = |x: f64, y: f64| [x, y, 4.0];
    let (o, a, b, c) = ([0.0; 3], [4.0, 0.0, 0.0], [4.0, 4.0, 0.0], [0.0, 4.0, 0.0]);
    let (p, q, r, s) = (up(0.0, 0.0), up(4.0, 0.0), up(4.0, 4.0), up(0.0, 4.0));
    let m = solid(&[(vec![c, b, a, o], 0), (vec![o, a, q, p], 0), (vec![a, b, r, q], 0), (vec![b, c, s, r], 0), (vec![c, o, p, s], 0), (vec![p, q, r], 0), (vec![p, r, s], 1)]);
    let made = bevelled(&m, &[[o, p]], 0.5, false).unwrap();
    assert!(closed(&made));
    let taken = 64.0 - signed_volume(&made);
    assert!((taken - 0.5).abs() < 1e-6, "{taken}");
}
