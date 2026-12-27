// SPDX-License-Identifier: MIT
//! Cases of edges that can't be beveled as one (apart.rs), and of corners where more edges meet than three (Joint::ring).

use crate::build::hull::bevel::apart::by_groups;
use crate::build::hull::bevel::common::{BevelOptions, BevelOptionsProfile, checked};
use crate::build::hull::bevel::{Bevelled, EdgeSelector, bevel_as, select_edges};
use crate::build::hull::kernel::{Corner, Poly, edge_uses, face_faults, faces_from_corners, signed_volume, to_mesh};
use crate::build::hull::select::EdgeRef;
use crate::build::hull::welded_view::welded_view;
use crate::format::errors::SohError;
use crate::mesh::Mesh;
use crate::vec3::{Vec3, add, newell, unit_recip};
use std::sync::Arc;

/// Flat faces, each counter-clockwise seen from outside.
fn solid(faces: &[Vec<Vec3>]) -> Arc<Mesh> {
    let poly = |ps: &Vec<Vec3>| {
        let normal = unit_recip(&newell(ps));
        Poly { corners: ps.iter().map(|p| Corner { pos: *p, uv: [p[0] / 8.0, p[2] / 8.0], normal, extra: vec![0] }).collect(), attr: vec![0] }
    };
    faces_from_corners(&faces.iter().map(poly).collect::<Vec<_>>(), "test").unwrap()
}

/// The six faces of a block.
fn block([x, y, z]: Vec3, [a, b, c]: Vec3) -> Vec<Vec<Vec3>> {
    let ring = [[x, y], [a, y], [a, b], [x, b]];
    let at = |p: &[f64; 2], z: f64| [p[0], p[1], z];
    let mut out: Vec<Vec<Vec3>> = vec![ring.iter().rev().map(|p| at(p, z)).collect(), ring.iter().map(|p| at(p, c)).collect()];
    out.extend((0..4).map(|k| (ring[k], ring[(k + 1) % 4])).map(|(p, q)| vec![at(&p, z), at(&q, z), at(&q, c), at(&p, c)]));
    out
}

/// A pyramid over `base` (counter-clockwise from above, at z = 0).
fn pyramid(apex: Vec3, base: &[Vec3]) -> Arc<Mesh> {
    let mut faces = vec![base.iter().rev().copied().collect::<Vec<_>>()];
    faces.extend((0..base.len()).map(|i| vec![base[i], base[(i + 1) % base.len()], apex]));
    solid(&faces)
}

fn sharp() -> EdgeSelector {
    EdgeSelector::SharperThanDeg { sharper_than_deg: 30.0, within: None }
}

fn of(width: f64, segments: Option<f64>, round: bool) -> BevelOptions {
    BevelOptions { width, segments, profile: Some(if round { BevelOptionsProfile::Round } else { BevelOptionsProfile::Chamfer }) }
}

fn made(m: &Arc<Mesh>, sel: &EdgeSelector, o: &BevelOptions) -> Bevelled {
    bevel_as(m, sel, o, "test", None).map_err(SohError::from).unwrap_or_else(|e| panic!("{}", e.message))
}

fn check_closed(m: &Arc<Mesh>) {
    let f = face_faults(m);
    assert_eq!((f.open, f.t_junctions, f.degenerate), (0.0, 0.0, 0.0));
}

#[test]
fn an_edge_that_cant_be_beveled_costs_none_elsewhere() {
    // Two blocks in one part, a fin on an edge of the second: that edge has three faces.
    let mut faces = block([0.0; 3], [4.0; 3]);
    let alone = signed_volume(&solid(&faces));
    let one = made(&solid(&faces), &sharp(), &of(0.5, Some(3.0), true));
    faces.extend(block([10.0, 0.0, 0.0], [14.0, 4.0, 4.0]));
    faces.push(vec![[14.0, 0.0, 4.0], [14.0, 4.0, 4.0], [14.0, 2.0, 6.0]]);
    let m = solid(&faces);
    let r = made(&m, &sharp(), &of(0.5, Some(3.0), true));
    // The first is as it would be by itself, and what isn't made of the second is told.
    let near = |m: &Arc<Mesh>| -> usize { m.shape.pos.view().tris().filter(|t| t.iter().all(|p| p[0] < 5.0)).count() };
    assert_eq!(near(&r.faces), near(&one.faces));
    assert!(signed_volume(&one.faces) < alone && r.edges >= 12);
    assert!(r.note().unwrap().contains("left crisp: the 11 edges at (1"), "{:?}", r.note());
    // No edge has more than two faces but that one.
    assert_eq!(edge_uses(&welded_view(&r.faces).m).values().filter(|l| l.len() > 2).count(), 1);
}

#[test]
fn a_thin_plate_is_beveled_as_wide_as_it_takes() {
    let m = solid(&block([0.0; 3], [4.0, 3.0, 0.6]));
    for (o, segments) in [(of(0.5, None, false), 1.0), (of(0.5, Some(4.0), true), 4.0)] {
        let r = made(&m, &sharp(), &o);
        check_closed(&r.faces);
        // From above and from below: under half of its thickness, and near it.
        assert_eq!((r.edges, r.segments), (12, segments));
        assert!(r.width < 0.3 && r.width > 0.28, "{}", r.width);
        assert!(r.crisp.is_empty() && r.note().unwrap().starts_with("the bevel is 8."), "{:?}", r.note());
    }
    // Far wider than the plate is thick, it is refused with the width that fits.
    let e = bevel_as(&m, &sharp(), &of(9.0, None, false), "test", None).map_err(SohError::from).err().unwrap();
    assert!(e.suggest.is_some() && e.message.contains("the widest that fits is"), "{}", e.message);
}

#[test]
fn a_corner_of_more_beveled_edges_than_three_is_closed() {
    let square = vec![[-2.0, -2.0, 0.0], [2.0, -2.0, 0.0], [2.0, 2.0, 0.0], [-2.0, 2.0, 0.0]];
    // Five corners, none at the same distance.
    let five = vec![[3.0, 0.0, 0.0], [1.0, 3.0, 0.0], [-2.0, 2.0, 0.0], [-2.5, -1.5, 0.0], [1.0, -2.5, 0.0]];
    for base in [square, five] {
        let (top, n) = ([0.0, 0.0, 4.0], base.len());
        let m = pyramid(top, &base);
        let volume = signed_volume(&m);
        let up: Vec<EdgeRef> = base.iter().map(|b| EdgeRef::AB { a: top, b: *b }).collect();
        for o in [of(0.3, None, false), of(0.3, Some(4.0), true), of(0.3, Some(1.0), true)] {
            // All of them, and those at the top alone.
            for (sel, edges) in [(sharp(), 2 * n), (EdgeSelector::Edges { edges: up.clone() }, n)] {
                // This way itself, not an older one that may build it first.
                let h = Arc::new(to_mesh(&m));
                let r = by_groups(&m, &h, &select_edges(&h, &sel, "test").unwrap(), &checked(&o, "test").unwrap(), "test").map_err(SohError::from).unwrap().unwrap();
                check_closed(&r.faces);
                assert_eq!((r.edges as usize, r.over, r.crisp.len()), (edges, 0, 0));
                let now = signed_volume(&r.faces);
                assert!(now < volume && now > 0.9 * volume, "{now} of {volume}");
                // The top is gone, and what took its place lies under it.
                let high = r.faces.shape.pos.view().tris().flatten().fold(0.0, |h: f64, p| h.max(p[2]));
                assert!(high < 3.9 && high > 3.0, "{high}");
            }
        }
    }
}

#[test]
fn a_round_corner_of_four_edges_is_a_dome() {
    let square = [[-2.0, -2.0, 0.0], [2.0, -2.0, 0.0], [2.0, 2.0, 0.0], [-2.0, 2.0, 0.0]];
    let m = pyramid([0.0, 0.0, 2.0], &square);
    let sel = EdgeSelector::Edges { edges: square.iter().map(|b| EdgeRef::AB { a: [0.0, 0.0, 2.0], b: *b }).collect() };
    let r = made(&m, &sel, &of(0.5, Some(8.0), true));
    // Its top is over the ends of the strips round it, on the pyramid's axis, and lit straight up.
    let (pos, nrm) = (r.faces.shape.pos.view(), r.faces.nrm.view());
    let top = (0..r.faces.corners_len() as u32).max_by(|a, b| pos.at(*a)[2].total_cmp(&pos.at(*b)[2])).unwrap();
    let p = *pos.at(top);
    assert!(p[0].abs() < 1e-5 && p[1].abs() < 1e-5 && nrm.at(top)[2] > 0.999, "{p:?}");
    // Four steps down it is lower on every side alike.
    let below = pos.tris().flatten().filter(|q| q[2] > p[2] - 0.05).map(|q| add(q, &[0.0; 3])).collect::<Vec<Vec3>>();
    assert!(below.iter().all(|q| q[2] <= p[2]) && below.len() > 8);
}

#[test]
fn a_bevel_ends_across_a_crease_that_goes_on() {
    // A block whose upright at the origin is in two: a cut beside it, joined again, left a corner halfway up.
    let mut faces = block([0.0; 3], [4.0; 3]);
    faces.retain(|f| !(f.contains(&[0.0; 3]) && f.contains(&[0.0, 0.0, 4.0])));
    faces.push(vec![[0.0; 3], [4.0, 0.0, 0.0], [4.0, 0.0, 4.0], [0.0, 0.0, 4.0], [0.0, 0.0, 2.0]]);
    faces.push(vec![[0.0, 4.0, 0.0], [0.0; 3], [0.0, 0.0, 2.0], [0.0, 0.0, 4.0], [0.0, 4.0, 4.0]]);
    let m = solid(&faces);
    let upper = EdgeSelector::Edges { edges: vec![EdgeRef::AB { a: [0.0, 0.0, 2.0], b: [0.0, 0.0, 4.0] }] };
    let r = made(&m, &upper, &of(0.5, None, false));
    check_closed(&r.faces);
    // Two feet of a wedge of an eighth of a square foot, with a level face under it.
    assert!((signed_volume(&m) - signed_volume(&r.faces) - 0.25).abs() < 1e-6);
    let (pos, nrm) = (r.faces.shape.pos.view(), r.faces.nrm.view());
    let ledge: Vec<u32> = (0..r.faces.corners_len() as u32 / 3).filter(|t| pos.tri(*t).iter().all(|p| p[2] == 2.0)).collect();
    assert_eq!(ledge.len(), 1);
    assert!(nrm.tri(ledge[0]).iter().all(|n| n[2] > 0.999));
}
