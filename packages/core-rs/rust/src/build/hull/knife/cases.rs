// SPDX-License-Identifier: MIT
//! The knife's rules, each by what is known of the answer: the shape and what its corners carry stay (`same_outlines`), the solid
//! stays closed, and the faces are those the lines draw.

use super::{knife_faces, knife_ways, KnifeFaces, KnifeLine, KnifeOn, KnifeView};
use crate::build::hull::faces::{faces_of, FaceKind};
use crate::build::hull::kernel::{check_closed_solid, faces_from_corners, mesh_faces, signed_volume, to_mesh, Corner, Poly};
use crate::build::hull::proof::outlines::same_outlines;
use crate::build::hull::push_pull::tests::split_box;
use crate::build::hull::welded_view::welded_view;
use crate::build::shapes::box_;
use crate::mesh::{Mesh, MeshBuilder};
use crate::vec3::Vec3;
use std::sync::Arc;

const DOWN: KnifeView = KnifeView::Along([0.0, 0.0, -1.0]);

/// A line at height 2, the top of `split_box`: 4 by 4, two faces that meet at x = 2.
fn on_top(points: &[[f64; 2]], from: KnifeView) -> KnifeLine {
    KnifeLine { points: points.iter().map(|[x, y]| [*x, *y, 2.0]).collect(), from, project: false }
}

fn cut(lines: &[KnifeLine]) -> KnifeFaces {
    let m = split_box();
    let r = knife_faces(&m, lines, "test").unwrap();
    check_closed_solid("test", &r.faces, "the box").unwrap();
    assert!((signed_volume(&r.faces) - signed_volume(&m)).abs() < 1e-6);
    assert_eq!(same_outlines(&m, &r.faces), Ok(()));
    r
}

/// How many loops the outline of each face that lies in the top has, ascending.
fn top_loops(m: &Arc<Mesh>) -> Vec<usize> {
    let v = welded_view(m);
    let mut l: Vec<usize> = faces_of(v).all.iter().filter(|f| f.loops.iter().flatten().all(|g| v.m.pos[*g as usize][2] == 2.0)).map(|f| f.loops.len()).collect();
    l.sort_unstable();
    l
}

fn sheet(polys: &[&[Vec3]]) -> Arc<Mesh> {
    let corner = |p: &Vec3| Corner { pos: *p, uv: [p[0], p[1]], normal: [0.0, 0.0, 1.0], extra: vec![0] };
    faces_from_corners(&polys.iter().map(|l| Poly { corners: l.iter().map(corner).collect(), attr: vec![0] }).collect::<Vec<_>>(), "test").unwrap()
}

#[test]
fn a_line_parts_every_face_it_goes_over_and_those_beside_its_ends_get_the_point() {
    for from in [DOWN, KnifeView::Eye([1.0, -3.0, 9.0])] {
        let r = cut(&[on_top(&[[0.0, 1.0], [4.0, 2.5]], from)]);
        assert_eq!((r.parted, r.pieces, r.left_off), (2, 4, 0));
        assert_eq!(top_loops(&r.faces), [1; 4]);
        // The box had seven faces.
        assert_eq!(faces_of(welded_view(&r.faces)).all.len(), 9);
    }
}

#[test]
fn closed_lines_one_in_the_other_give_faces_with_a_hole() {
    let square = |a: f64, b: f64| on_top(&[[a, a], [b, a], [b, b], [a, b], [a, a]], DOWN);
    let r = cut(&[square(0.5, 1.75), square(0.75, 1.5)]);
    assert_eq!((r.parted, r.pieces), (1, 3));
    assert_eq!(top_loops(&r.faces), [1, 1, 2, 2]);
}

#[test]
fn lines_that_cross_share_a_place() {
    let lines = [on_top(&[[0.0, 1.0], [2.0, 3.0]], DOWN), on_top(&[[0.0, 3.0], [2.0, 1.0]], DOWN)];
    let ways = knife_ways(&split_box(), &lines, "test").unwrap().ways;
    let middle = ways[0].places[1];
    assert!(ways.iter().all(|w| w.places.len() == 3 && w.places[1] == middle) && (middle.at[0] - 1.0).abs() < 1e-9);
    // The left half in four; the right one gets two points on its side.
    let r = cut(&lines);
    assert_eq!((r.parted, r.pieces), (1, 4));
}

#[test]
fn an_end_inside_a_face_is_left_off_and_alone_is_refused() {
    let loose = on_top(&[[0.5, 0.5], [1.5, 0.5]], DOWN);
    let ways = knife_ways(&split_box(), std::slice::from_ref(&loose), "test").unwrap().ways;
    assert_eq!(ways[0].cuts, [false]);
    assert!(knife_faces(&split_box(), std::slice::from_ref(&loose), "test").err().unwrap().message.contains("part no face"));
    // Over the left half and on into the right one.
    let r = cut(&[loose, on_top(&[[0.0, 1.0], [3.0, 1.0]], DOWN)]);
    assert_eq!((r.parted, r.pieces, r.left_off), (1, 2, 2));
}

#[test]
fn a_square_cut_from_corner_to_corner_is_two_faces() {
    let m = sheet(&[&[[0.0, 0.0, 2.0], [4.0, 0.0, 2.0], [4.0, 4.0, 2.0], [0.0, 4.0, 2.0]]]);
    let r = knife_faces(&m, &[on_top(&[[0.0, 0.0], [4.0, 4.0]], DOWN)], "test").unwrap();
    assert_eq!(same_outlines(&m, &r.faces), Ok(()));
    assert_eq!(top_loops(&r.faces), [1, 1]);
}

#[test]
fn a_bent_face_is_cut_by_its_triangles() {
    let m = sheet(&[&[[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [4.0, 4.0, 1.0]], &[[0.0, 0.0, 0.0], [4.0, 4.0, 1.0], [0.0, 4.0, 0.0]]]);
    assert_eq!(faces_of(welded_view(&m)).all.iter().map(|f| f.kind).collect::<Vec<_>>(), [FaceKind::Bent]);
    let line = KnifeLine { points: vec![[0.0, 1.0, 0.0], [4.0, 1.0, 0.25]], from: DOWN, project: false };
    assert_eq!(knife_ways(&m, std::slice::from_ref(&line), "test").unwrap().ways[0].places.len(), 3);
    let r = knife_faces(&m, &[line], "test").unwrap();
    assert_eq!((r.parted, r.pieces), (1, 4));
    assert_eq!(faces_of(welded_view(&r.faces)).all.len(), 4);
}

#[test]
fn a_joined_face_a_hair_off_flat_is_cut_whole() {
    // Five corners, one of them 0.004 ft up: too far off for a face made now, but not for one that was scaled up.
    let ring = [[0.0, 0.0], [6.0, 0.0], [9.0, 4.0], [6.0, 8.0], [0.0, 8.0]];
    let m = sheet(&[&ring.map(|[x, y]| [x, y, 0.0])]);
    let up = |p: Vec3| if p == [9.0, 4.0, 0.0] { [9.0, 4.0, 0.004] } else { p };
    let mut h = to_mesh(&m);
    h.pos.iter_mut().for_each(|p| *p = up(*p));
    let m = mesh_faces(&h, Some(&m), Some("test")).unwrap();
    let all = &faces_of(welded_view(&m)).all;
    assert_eq!((all.len(), all[0].kind), (1, FaceKind::Bent));
    let hatch = KnifeLine { points: [[1.0, 2.0], [5.0, 2.0], [5.0, 6.0], [1.0, 6.0], [1.0, 2.0]].map(|[x, y]| [x, y, 0.0]).to_vec(), from: DOWN, project: false };
    let r = knife_faces(&m, &[hatch], "test").unwrap();
    assert_eq!((r.parted, r.pieces, faces_of(welded_view(&r.faces)).all.len()), (1, 2, 2));
}

#[test]
fn a_crossing_beside_a_corner_is_that_corner() {
    let square = |x: f64, y: f64| [[x, y, 2.0], [x + 2.0, y, 2.0], [x + 2.0, y + 2.0, 2.0], [x, y + 2.0, 2.0]];
    let m = sheet(&[&square(0.0, 0.0), &square(2.0, 0.0), &square(0.0, 2.0), &square(2.0, 2.0)]);
    let ways = knife_ways(&m, &[on_top(&[[0.0, 1.005], [4.0, 3.005]], DOWN)], "test").unwrap().ways;
    let places = &ways[0].places;
    assert_eq!((places.len(), places[1].at), (3, [2.0, 2.0, 2.0]));
    assert!(matches!(places[1].on, KnifeOn::Point(_)));
}

#[test]
fn a_line_stops_where_it_can_no_longer_be_seen() {
    // Round the edge of the box, to its side.
    let side = KnifeLine { points: vec![[1.0, 1.0, 2.0], [1.0, 0.0, 1.0]], from: KnifeView::Along([0.0, -0.1, -1.0]), project: false };
    let r = knife_ways(&split_box(), std::slice::from_ref(&side), "test").unwrap();
    assert!(r.stop.is_some());
    assert!(knife_faces(&split_box(), &[side], "test").is_err());
    // Over a floor, under a box that hangs above its middle.
    let (floor, above) = (box_(&[0.0, 0.0, 0.0], &[9.0, 9.0, 1.0]).unwrap(), box_(&[3.0, 3.0, 4.0], &[6.0, 6.0, 5.0]).unwrap());
    let mut b = MeshBuilder::new(0, 0);
    b.copy_faces(&floor, 0..floor.faces());
    b.copy_faces(&above, 0..above.faces());
    let line = KnifeLine { points: vec![[0.0, 4.0, 1.0], [9.0, 4.0, 1.0]], from: DOWN, project: false };
    let stop = knife_ways(&b.finish(None), &[line], "test").unwrap().stop.unwrap();
    assert_eq!((stop.line, stop.after), (0, 0));
    assert!((stop.at[0] - 3.0).abs() < 1e-9, "{:?}", stop.at);
}
