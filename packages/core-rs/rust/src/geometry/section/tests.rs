// SPDX-License-Identifier: MIT
//! Sections and distances of shapes with sizes known by hand.
use crate::build::hull::kernel::signed_volume;
use crate::format::build::box_faces;
use crate::format::parts::PartId;
use crate::geometry::joins::solid::Solid;
use crate::geometry::section::apart::apart;
use crate::geometry::section::relate::{relate, Relation, RelationKind};
use crate::geometry::section::slice::{slice, sliced, SectionPart, SectionPlane};
use crate::js::jsmath::{cos, sin};
use crate::mesh::{Mesh, MeshBuilder};
use crate::rev::Rev;
use crate::vec3::{area_twice, dot, Vec2, Vec3};
use std::sync::Arc;

fn mesh(tris: &[[Vec3; 3]]) -> Arc<Mesh> {
    let mut b = MeshBuilder::new(tris.len(), tris.len());
    for t in tris {
        t.iter().for_each(|p| b.corner(*p, [0.0, 0.0, 1.0], [0.0; 2], &[0]));
        b.face(1, &[0], &[], None);
    }
    b.finish(None)
}

fn tris(m: &Arc<Mesh>) -> Vec<[Vec3; 3]> {
    let pos = m.shape.pos.view();
    (0..m.faces()).flat_map(|f| pos.tris_of(m.tris(f)).map(|t| t.map(|p| *p)).collect::<Vec<_>>()).collect()
}

/// Meshes as one, those marked turned inside out.
pub(crate) fn joined(parts: &[(&Arc<Mesh>, bool)]) -> Arc<Mesh> {
    let turned = |t: [Vec3; 3], turn: bool| if turn { [t[0], t[2], t[1]] } else { t };
    mesh(&parts.iter().flat_map(|(m, turn)| tris(m).into_iter().map(|t| turned(t, *turn))).collect::<Vec<_>>())
}

pub(crate) fn solid_of(id: u16, mesh: Arc<Mesh>) -> Solid {
    Solid::of_mesh(PartId(id), Rev::mint(), mesh).unwrap()
}

pub(crate) fn solid(id: u16, min: Vec3, max: Vec3) -> Solid {
    solid_of(id, box_faces(&min, &max))
}

/// A box with walls so thick, hollow and closed.
pub(crate) fn shelled(min: Vec3, max: Vec3, wall: f64) -> Arc<Mesh> {
    joined(&[(&box_faces(&min, &max), false), (&box_faces(&min.map(|x| x + wall), &max.map(|x| x - wall)), true)])
}

/// A box without its top.
pub(crate) fn open(id: u16, min: Vec3, max: Vec3) -> Solid {
    let s = solid_of(id, mesh(&tris(&box_faces(&min, &max)).into_iter().filter(|t| t.iter().any(|p| p[2] < max[2])).collect::<Vec<_>>()));
    assert!(!s.closed);
    s
}

/// A solid of cells between some places on each axis: those that `is` names by their numbers.
fn cells(at: [&[f64]; 3], is: impl Fn([usize; 3]) -> bool) -> Arc<Mesh> {
    let n = at.map(|a| a.len() - 1);
    let mut out = vec![];
    for i in 0..n[0] {
        for j in 0..n[1] {
            for k in (0..n[2]).filter(|k| is([i, j, *k])) {
                let c = [i, j, k];
                let of = tris(&box_faces(&[0, 1, 2].map(|a| at[a][c[a]]), &[0, 1, 2].map(|a| at[a][c[a] + 1])));
                // Two triangles a side: x, y and z, the far side of each first.
                for (side, two) in of.chunks(2).enumerate() {
                    let (a, far) = (side / 2, side % 2 == 0);
                    let mut o = c;
                    o[a] = if far { o[a] + 1 } else { o[a].wrapping_sub(1) };
                    if !(o[a] < n[a] && is(o)) {
                        out.extend(two);
                    }
                }
            }
        }
    }
    mesh(&out)
}

/// A round bar along y, its section with so many corners, one of them on top.
fn bar(id: u16, [x, z]: Vec2, r: f64, y: [f64; 2], corners: u32) -> Solid {
    let at = |i: u32, y: f64| {
        let a = std::f64::consts::TAU * f64::from(i % corners) / f64::from(corners);
        [x - r * sin(a), y, z + r * cos(a)]
    };
    let mut out = vec![];
    for i in 0..corners {
        let (a0, b0, a1, b1) = (at(i, y[0]), at(i + 1, y[0]), at(i, y[1]), at(i + 1, y[1]));
        out.extend([[a0, b0, b1], [b1, a1, a0], [[x, y[0], z], b0, a0], [[x, y[1], z], a1, b1]]);
    }
    let m = mesh(&out);
    assert!(signed_volume(&m) > 0.0);
    solid_of(id, m)
}

fn across(k: usize, at: f64) -> SectionPlane {
    let mut p = [[0.0; 3]; 2];
    (p[0][k], p[1][k]) = (at, 1.0);
    SectionPlane::new(p[0], p[1]).unwrap_or_else(|e| panic!("{}", e.message))
}

fn cut(s: &Solid, p: &SectionPlane) -> SectionPart {
    sliced(s, p).unwrap_or_else(|| panic!("part {} isn't cut", s.part))
}

fn relations(solids: &[Solid], p: &SectionPlane) -> Vec<Relation> {
    relate(&solids.iter().filter_map(|s| Some((s.clone(), sliced(s, p)?))).collect::<Vec<_>>(), p).0
}

/// Its corners from the least on, by u and then v.
fn corners(p: &SectionPart, k: usize) -> Vec<Vec2> {
    let mut c = p.loops[k].corners();
    let least = (0..c.len()).fold(0, |m, i| if c[i] < c[m] { i } else { m });
    c.rotate_left(least);
    c
}

fn close(a: f64, b: f64, by: f64) {
    assert!((a - b).abs() <= by, "{a} is not {b}");
}

#[test]
fn a_plane_across_an_axis_has_the_ships_own_numbers() {
    for (normal, on) in [([1.0, 0.0, 0.0], [2.0, 3.0]), ([0.0, -2.0, 0.0], [1.0, 3.0]), ([0.0, 0.0, 5.0], [1.0, 2.0])] {
        let p = SectionPlane::new([1.0, 2.0, 3.0], normal).unwrap();
        assert_eq!(p.on(&[1.0, 2.0, 3.0]), on);
        assert_eq!(p.in_ship(&on), [1.0, 2.0, 3.0]);
    }
    assert!(SectionPlane::new([0.0; 3], [0.0; 3]).is_err());
}

#[test]
fn a_box_across_each_axis_is_a_rectangle_in_the_ships_numbers() {
    let s = solid(1, [1.0, 2.0, 3.0], [11.0, 22.0, 33.0]);
    for (k, [u0, v0], [u1, v1]) in [(0, [2.0, 3.0], [22.0, 33.0]), (1, [1.0, 3.0], [11.0, 33.0]), (2, [1.0, 2.0], [11.0, 22.0])] {
        let c = cut(&s, &across(k, 5.3));
        assert_eq!(c.loops.len(), 1);
        assert!(c.loops[0].closed && !c.loops[0].hole);
        assert_eq!(corners(&c, 0), [[u0, v0], [u1, v0], [u1, v1], [u0, v1]]);
        close(c.area_ft2, (u1 - u0) * (v1 - v0), 1e-9);
    }
}

#[test]
fn a_slanted_section_lies_on_the_box_and_on_the_plane() {
    let s = solid(1, [0.0; 3], [10.0, 20.0, 30.0]);
    let p = SectionPlane::new([5.0, 10.0, 15.0], [1.0, 2.0, 3.0]).unwrap();
    let c = cut(&s, &p);
    assert!(c.loops[0].corners().len() >= 4 && c.area_ft2 > 0.0);
    for q in c.loops[0].corners() {
        let x = p.in_ship(&q);
        close(dot(&x, &p.normal), dot(&p.at, &p.normal), 1e-9);
        let off = |k: usize| f64::min(x[k].abs(), (x[k] - s.box_.max[k]).abs());
        assert!((0..3).all(|k| x[k] >= -1e-9 && x[k] <= s.box_.max[k] + 1e-9) && (0..3).any(|k| off(k) < 1e-9), "{x:?}");
    }
}

#[test]
fn a_hollow_a_pocket_and_a_hole_show() {
    let c = cut(&solid_of(1, shelled([0.0; 3], [10.0; 3], 1.0)), &across(1, 5.0));
    assert_eq!(c.loops.iter().map(|l| l.hole).collect::<Vec<_>>(), [false, true]);
    assert!(area_twice(&c.loops[0].corners()) > 0.0 && area_twice(&c.loops[1].corners()) < 0.0);
    close(c.area_ft2, 36.0, 1e-9);

    let at: [&[f64]; 3] = [&[0.0, 4.0, 6.0, 10.0], &[0.0, 4.0, 6.0, 10.0], &[0.0, 0.5, 10.0]];
    // A pocket from above that leaves half a foot, and the same all the way through.
    let pocket = solid_of(1, cells(at, |c| !(c[0] == 1 && c[1] == 1 && c[2] == 1)));
    let hole = solid_of(1, cells(at, |c| !(c[0] == 1 && c[1] == 1)));
    let c = cut(&pocket, &across(1, 5.0));
    assert_eq!(corners(&c, 0), [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [6.0, 10.0], [6.0, 0.5], [4.0, 0.5], [4.0, 10.0], [0.0, 10.0]]);
    assert_eq!(cut(&hole, &across(1, 5.0)).loops.len(), 2);
    let c = cut(&hole, &across(2, 5.0));
    assert!(c.loops.len() == 2 && c.loops[1].hole);
    close(c.area_ft2, 96.0, 1e-9);
}

#[test]
fn an_open_part_is_lines() {
    let s = open(1, [0.0; 3], [10.0; 3]);
    let c = cut(&s, &across(1, 5.0));
    assert_eq!((c.loops.len(), c.loops[0].closed, c.area_ft2), (1, false, 0.0));
    let mut line = c.loops[0].corners();
    if line[0][0] > 5.0 {
        line.reverse();
    }
    assert_eq!(line, [[0.0, 10.0], [0.0, 0.0], [10.0, 0.0], [10.0, 10.0]]);
    // Level it runs round: its first point is there again.
    let c = cut(&s, &across(2, 5.0));
    let line = c.loops[0].corners();
    assert!(!c.loops[0].closed && line.first() == line.last());
}

#[test]
fn a_plane_in_a_face_is_a_hair_to_the_side_it_looks_to() {
    let s = solid(1, [0.0; 3], [10.0; 3]);
    let (c, lies) = slice(&s, &across(2, 0.0));
    close(c.unwrap().area_ft2, 100.0, 1e-9);
    assert!(lies);
    let (c, lies) = slice(&s, &across(2, 10.0));
    assert!(c.is_none() && lies);
    // A step in the plane: what is above it alone.
    let step = solid_of(2, cells([&[0.0, 4.0, 10.0], &[0.0, 10.0], &[0.0, 5.0, 10.0]], |c| c[2] == 0 || c[0] == 0));
    let (c, lies) = slice(&step, &across(2, 5.0));
    assert!(lies);
    assert_eq!(corners(&c.unwrap(), 0), [[0.0, 0.0], [4.0, 0.0], [4.0, 10.0], [0.0, 10.0]]);
    // An edge or a corner in it changes nothing.
    let round = bar(3, [0.0, 0.0], 5.0, [0.0, 10.0], 32);
    let (c, lies) = slice(&round, &across(2, 0.0));
    close(c.unwrap().area_ft2, 100.0, 1e-6);
    assert!(!lies);
    assert!(slice(&round, &across(2, 5.0)).0.is_none());
    assert!(slice(&s, &across(2, 11.0)).0.is_none());
}

#[test]
fn pieces_that_lie_in_each_other_are_one_outline() {
    let two = joined(&[(&box_faces(&[0.0; 3], &[10.0; 3]), false), (&box_faces(&[5.0, 0.0, 5.0], &[15.0, 10.0, 15.0]), false)]);
    let c = cut(&solid_of(1, two), &across(1, 5.0));
    assert_eq!(c.loops.len(), 1);
    close(c.area_ft2, 175.0, 0.05);
    // Two apart are two, and one inside out is turned.
    let two = joined(&[(&box_faces(&[0.0; 3], &[10.0; 3]), true), (&box_faces(&[20.0, 0.0, 0.0], &[25.0, 10.0, 10.0]), true)]);
    let c = cut(&solid_of(1, two), &across(1, 5.0));
    assert_eq!(c.loops.iter().map(|l| l.hole).collect::<Vec<_>>(), [false, false]);
    close(c.area_ft2, 150.0, 1e-9);
}

/// Two boxes of 10 ft side by side, the second from `x` on.
fn side_by_side(x: f64) -> [Solid; 2] {
    [solid(4, [0.0; 3], [10.0; 3]), solid(9, [x, 0.0, 0.0], [x + 10.0, 10.0, 10.0])]
}

#[test]
fn two_boxes_apart_touching_and_in_each_other() {
    for (x, kind, ft) in [(10.3, RelationKind::Gap, 0.3), (10.0, RelationKind::Touch, 0.0), (9.0, RelationKind::Overlap, 1.0)] {
        let two = side_by_side(x);
        let all = relations(&two, &across(1, 5.0));
        assert_eq!(all.len(), 1, "{x}: {all:?}");
        let r = &all[0];
        assert_eq!((r.kind, r.a, r.b), (kind, PartId(4), PartId(9)));
        close(r.ft, ft, 0.01);
        close(r.from[0], 10.0, 1e-6);
        close(r.to[0], x, 1e-6);
        close(r.from[1], 5.0, 1e-9);
        // Level on top and below: neither stands out.
        assert!(r.stands_out.is_none() && r.out_ft == 0.0);
        close(r.area_ft2, if kind == RelationKind::Overlap { 10.0 } else { 0.0 }, 0.02);
        assert_eq!(r.loops.len(), usize::from(kind == RelationKind::Overlap));

        let sign = if kind == RelationKind::Overlap { -1.0 } else { 1.0 };
        let near = apart(&two[0], &two[1], &[]).unwrap();
        close(near[0].ft, sign * ft, 0.03);
        let at = apart(&two[0], &two[1], &[[(10.0 + x) / 2.0, 5.0, 5.0]]).unwrap();
        close(at[0].ft, sign * ft, 0.01);
        close(at[0].on_a[0], 10.0, 1e-9);
        close(at[0].on_b[0], x, 1e-9);
        assert!(at[0].stands_out.is_none());
    }
}

#[test]
fn a_plate_stands_out_by_what_is_seen_of_it() {
    // On the hull, and let into it.
    for low in [0.0, -0.7] {
        let two = [solid(1, [-20.0, -20.0, -10.0], [20.0, 20.0, 0.0]), solid(2, [-3.0, -3.0, low], [3.0, 3.0, 0.5])];
        let all = relations(&two, &across(1, 0.0));
        assert_eq!((all.len(), all[0].stands_out), (1, Some(PartId(2))));
        close(all[0].out_ft, 0.5, 0.01);
        close(all[0].ft, -low, 0.01);
        let at = apart(&two[0], &two[1], &[[0.0, 0.0, 0.5]]).unwrap();
        assert_eq!(at[0].stands_out, Some(PartId(2)));
        close(at[0].out_ft, 0.5, 1e-9);
    }
}

#[test]
fn a_step_between_two_side_by_side_is_the_higher_ones() {
    let two = [solid(1, [0.0; 3], [10.0; 3]), solid(2, [10.0, 0.0, 0.0], [20.0, 10.0, 10.4])];
    let r = &relations(&two, &across(1, 5.0))[0];
    assert_eq!((r.kind, r.stands_out), (RelationKind::Touch, Some(PartId(2))));
    close(r.out_ft, 0.4, 0.01);
}

#[test]
fn a_round_top_against_a_deck() {
    // Its top is 8 ft above the deck, its underside just clear of nothing: the deck is thick.
    let two = [solid(1, [-50.0, 0.0, -30.0], [50.0, 100.0, 0.0]), bar(2, [0.0, -2.0], 10.0, [10.0, 90.0], 64)];
    let r = &relations(&two, &across(1, 50.0))[0];
    assert_eq!((r.kind, r.stands_out), (RelationKind::Overlap, Some(PartId(2))));
    close(r.out_ft, 8.0, 0.02);
    close(r.ft, 12.0, 0.05);
    for y in [20.0, 50.0, 80.0] {
        let at = &apart(&two[0], &two[1], &[[0.0, y, 0.0]]).unwrap()[0];
        assert_eq!(at.stands_out, Some(PartId(2)));
        close(at.out_ft, 8.0, 0.02);
    }
    // 3 ft under the top of a deck 1 ft thick: 2 ft clear of it, and the deck stands out by 3.
    let two = [solid(1, [-50.0, 0.0, -1.0], [50.0, 100.0, 0.0]), bar(2, [0.0, -13.0], 10.0, [10.0, 90.0], 64)];
    let at = &apart(&two[0], &two[1], &[[0.0, 50.0, 0.0]]).unwrap()[0];
    close(at.ft, 2.0, 0.02);
    assert_eq!(at.stands_out, Some(PartId(1)));
    close(at.out_ft, 3.0, 0.02);
}

#[test]
fn a_peg_in_a_socket_tells_the_floor_below_it() {
    // The socket is 6 ft wide and 5 deep; the peg has 0.3 ft on either side and ends 2 ft above the floor.
    let socket = solid_of(1, cells([&[0.0, 7.0, 13.0, 20.0], &[0.0, 7.0, 13.0, 20.0], &[0.0, 5.0, 10.0]], |c| !(c[0] == 1 && c[1] == 1 && c[2] == 1)));
    let all = relations(&[socket, solid(2, [7.3, 7.3, 7.0], [12.7, 12.7, 20.0])], &across(1, 10.0));
    assert_eq!(all.iter().map(|r| r.kind).collect::<Vec<_>>(), [RelationKind::Gap; 2]);
    close(all[0].ft, 0.3, 1e-6);
    close(all[1].ft, 2.0, 1e-6);
    close(all[1].from[2], 5.0, 1e-6);
    close(all[1].to[2], 7.0, 1e-6);
}

#[test]
fn a_plate_that_leans_off_a_hull_tells_its_widest_gap() {
    let hull = solid(1, [-20.0, -20.0, -10.0], [20.0, 20.0, 0.0]);
    // It touches with its edge at x 0 and is 0.5 ft up at x 10.
    let m = mesh(&tris(&box_faces(&[0.0, -5.0, 0.0], &[10.0, 5.0, 1.0])).iter().map(|t| t.map(|p| [p[0], p[1], p[2] + 0.05 * p[0]])).collect::<Vec<_>>());
    let all = relations(&[hull, solid_of(2, m)], &across(1, 0.0));
    assert_eq!(all.iter().map(|r| r.kind).collect::<Vec<_>>(), [RelationKind::Touch, RelationKind::Gap]);
    close(all[1].ft, 0.5, 0.01);
    close(all[1].to[0], 10.0, 0.05);
}

#[test]
fn no_gap_is_told_across_a_part_between() {
    let three = [solid(1, [0.0; 3], [10.0; 3]), solid(2, [11.0, 0.0, 0.0], [12.0, 10.0, 10.0]), solid(3, [13.0, 0.0, 0.0], [23.0, 10.0, 10.0])];
    let pairs = |all: &[Relation]| all.iter().map(|r| (r.a.0, r.b.0)).collect::<Vec<_>>();
    assert_eq!(pairs(&relations(&three, &across(1, 5.0))), [(1, 2), (2, 3)]);
    // On one deck, with nothing between them, they are told, and so is what each stands on.
    let deck = [three[0].clone(), solid(2, [-5.0, 0.0, -1.0], [30.0, 10.0, 0.0]), three[2].clone()];
    let all = relations(&deck, &across(1, 5.0));
    assert_eq!(pairs(&all), [(1, 2), (2, 3), (1, 3)]);
    close(all[2].ft, 3.0, 1e-6);
    // Too far to be neighbors.
    assert!(relations(&[solid(1, [0.0; 3], [1.0; 3]), solid(2, [20.0, 0.0, 0.0], [21.0, 1.0, 1.0])], &across(1, 0.5)).is_empty());
}

#[test]
fn two_of_one_shape_in_one_place_lie_in_each_other() {
    let two = [solid(1, [0.0; 3], [10.0, 20.0, 4.0]), solid(2, [0.0; 3], [10.0, 20.0, 4.0])];
    let all = relations(&two, &across(1, 5.0));
    assert_eq!((all.len(), all[0].kind), (1, RelationKind::Overlap));
    close(all[0].ft, 4.0, 0.01);
    close(all[0].area_ft2, 40.0, 0.05);
    close(apart(&two[0], &two[1], &[]).unwrap()[0].ft, -4.0, 1e-9);
}

#[test]
fn a_part_inside_another_and_one_in_its_hollow() {
    let inner = solid(2, [4.0; 3], [6.0; 3]);
    let full = [solid(1, [0.0; 3], [10.0; 3]), inner.clone()];
    let r = &relations(&full, &across(1, 5.0))[0];
    assert_eq!((r.kind, r.stands_out), (RelationKind::Overlap, None));
    close(r.area_ft2, 4.0, 0.01);
    // The middle of each of its sides is 4 ft from the outside.
    close(r.ft, 4.0, 0.01);
    close(apart(&full[0], &full[1], &[]).unwrap()[0].ft, -4.0, 0.03);
    let hollow = [solid_of(1, shelled([0.0; 3], [10.0; 3], 1.0)), inner];
    let r = &relations(&hollow, &across(1, 5.0))[0];
    assert_eq!(r.kind, RelationKind::Gap);
    close(r.ft, 3.0, 1e-6);
    close(apart(&hollow[0], &hollow[1], &[]).unwrap()[0].ft, 3.0, 1e-6);
}

#[test]
fn open_parts_have_gaps_and_depths_too() {
    let (hull, skin) = (solid(1, [0.0; 3], [10.0; 3]), open(2, [10.3, 0.0, 0.0], [20.0, 10.0, 10.0]));
    let r = &relations(&[hull.clone(), skin.clone()], &across(1, 5.0))[0];
    assert_eq!((r.kind, r.stands_out), (RelationKind::Gap, None));
    close(r.ft, 0.3, 1e-6);
    close(apart(&hull, &skin, &[]).unwrap()[0].ft, 0.3, 1e-6);
    let inside = open(2, [8.0, 0.0, 0.0], [20.0, 10.0, 10.0]);
    let r = &relations(&[hull.clone(), inside.clone()], &across(1, 5.0))[0];
    assert_eq!((r.kind, r.loops.len()), (RelationKind::Overlap, 0));
    close(r.ft, 2.0, 0.01);
    close(apart(&hull, &inside, &[]).unwrap()[0].ft, -2.0, 0.03);
    // Two open ones have no inside: where they cross they touch.
    let r = &relations(&[inside.clone(), open(3, [5.0, 0.0, 5.0], [15.0, 10.0, 15.0])], &across(1, 5.0))[0];
    assert_eq!(r.kind, RelationKind::Touch);
}

#[test]
fn a_distance_needs_two_parts_and_real_points() {
    let [a, b] = side_by_side(10.3);
    assert!(apart(&a, &a, &[]).is_err());
    assert!(apart(&a, &b, &[[f64::NAN, 0.0, 0.0]]).is_err());
    assert_eq!(apart(&a, &b, &[[0.0; 3], [50.0, 0.0, 0.0]]).unwrap().len(), 2);
}

/// A block 6 ft wide let into the top of a hull, whose own top rises from the hull's to 8 ft above it at the far end, which is in one plane with the hull's.
fn ramp() -> [Solid; 2] {
    let up = |t: [Vec3; 3]| t.map(|p| if p[2] > 9.0 { [p[0], p[1], 10.0 + 0.2 * p[1]] } else { p });
    let m = mesh(&tris(&box_faces(&[-3.0, 0.0, 5.0], &[3.0, 40.0, 10.0])).into_iter().map(up).collect::<Vec<_>>());
    [solid(1, [-10.0, 0.0, 0.0], [10.0, 40.0, 10.0]), solid_of(2, m)]
}

#[test]
fn a_part_that_rises_over_another_is_told_by_its_height() {
    let two = ramp();
    let along = &relations(&two, &across(0, 0.0))[0];
    assert_eq!((along.kind, along.stands_out), (RelationKind::Overlap, Some(PartId(2))));
    close(along.out_ft, 8.0, 0.02);
    // The ledge beside it is 7 ft wide.
    let over = &relations(&two, &across(1, 39.0))[0];
    assert_eq!(over.stands_out, Some(PartId(2)));
    close(over.out_ft, 7.8, 0.02);
    close(over.other_out_ft, 7.0, 0.02);
    let end = &apart(&two[0], &two[1], &[[0.0, 40.0, 18.0]]).unwrap()[0];
    assert_eq!(end.stands_out, Some(PartId(2)));
    close(end.out_ft, 8.0, 0.05);
    let all = &apart(&two[0], &two[1], &[]).unwrap()[0];
    assert_eq!(all.stands_out, Some(PartId(2)));
    close(all.out_ft, 8.0, 0.02);
    close(all.ft, -5.0, 0.05);
    // To one side of the hull, with a narrow ledge.
    let two = [solid(1, [0.0; 3], [10.0; 3]), solid(2, [1.0, 0.0, 2.0], [14.0, 10.0, 18.0])];
    let r = &relations(&two, &across(1, 5.0))[0];
    assert_eq!(r.stands_out, Some(PartId(2)));
    close(r.out_ft, 8.0, 0.02);
}

#[test]
fn a_plate_is_told_by_its_thickness_without_a_point_too() {
    let two = [solid(1, [-20.0, -20.0, -10.0], [20.0, 20.0, 0.0]), solid(2, [-3.0, -3.0, -0.7], [3.0, 3.0, 0.5])];
    let x = &apart(&two[0], &two[1], &[]).unwrap()[0];
    assert_eq!(x.stands_out, Some(PartId(2)));
    close(x.out_ft, 0.5, 0.01);
}

#[test]
fn two_far_in_each_other_are_told_by_the_way_out() {
    let two = side_by_side(3.0);
    close(apart(&two[0], &two[1], &[]).unwrap()[0].ft, -7.0, 0.03);
    close(relations(&two, &across(1, 5.0))[0].ft, 7.0, 0.01);
    let inner = [solid(1, [0.0; 3], [10.0; 3]), solid(2, [4.0; 3], [6.0; 3])];
    assert_eq!(apart(&inner[0], &inner[1], &[]).unwrap()[0].inside, Some(PartId(2)));
}

#[test]
fn many_parts_in_a_plane_are_quick() {
    let at = |i: u16| [f64::from(i % 25) * 3.0, f64::from(i / 25) * 3.0];
    let all: Vec<Solid> = (0..600).map(|i| solid(i + 1, [at(i)[0], at(i)[1], 0.0], [at(i)[0] + 2.5, at(i)[1] + 2.5, 2.5])).collect();
    let t = std::time::Instant::now();
    assert!(relations(&all, &across(2, 1.0)).len() > 1000);
    assert!(t.elapsed().as_secs_f64() < 1.0, "{:?}", t.elapsed());
}
