// SPDX-License-Identifier: MIT
//! The solids, their crossing lines, what is wrong at a join, and the ways to look at one, on shapes with sizes known by hand.

use crate::companion::{Companion, OverlayMode, SurfaceEntry};
use crate::format::build::box_faces;
use crate::format::part_types::{HULL, MESH};
use crate::format::parts::{Part, PartBody, PartId, BIT_OMIT};
use crate::geometry::joins::cross::cross_lines;
use crate::geometry::joins::faults::{faults_between, seen_outside, JoinFault, JoinFaultKind};
use crate::geometry::joins::place::join_place;
use crate::geometry::joins::solid::{solids_named, solids_of, Solid, Solids};
use crate::geometry::walls::{skin_segment_hits, Skin};
use crate::js::jsmath::{cos, sin};
use crate::mesh::{Mesh, MeshBuilder};
use crate::model::edit::State;
use crate::model::testing::{design, plain};
use crate::vec3::{add_scaled, distance, dot, length, newell, sub, Vec3};
use std::f64::consts::PI;
use std::sync::Arc;

// ------------------------------------------------------------------ shapes

/// A closed shape by its flat faces, each turned to look away from `inside`; each may be cut into a fan from its first corner.
fn shape(faces: &[Vec<Vec3>], inside: Vec3) -> Vec<[Vec3; 3]> {
    let mut out = vec![];
    for f in faces {
        let outward = dot(&newell(f), &sub(&f[0], &inside)) > 0.0;
        for k in 1..f.len() - 1 {
            // The game winds a face clockwise seen from outside.
            out.push(if outward { [f[0], f[k + 1], f[k]] } else { [f[0], f[k], f[k + 1]] });
        }
    }
    out
}

/// What lies between two outlines with as many corners each.
fn between(a: &[Vec3], b: &[Vec3], inside: Vec3) -> Vec<[Vec3; 3]> {
    let n = a.len();
    let mut faces = vec![a.to_vec(), b.to_vec()];
    faces.extend((0..n).map(|i| vec![a[i], a[(i + 1) % n], b[(i + 1) % n], b[i]]));
    shape(&faces, inside)
}

/// An outline in x and z, from one y to another.
fn along_y<const N: usize>(outline: [[f64; 2]; N], from: f64, to: f64, inside: Vec3) -> Vec<[Vec3; 3]> {
    let at = |y: f64| outline.map(|[x, z]| [x, y, z]);
    between(&at(from), &at(to), inside)
}

fn mesh(tris: &[[Vec3; 3]]) -> Arc<Mesh> {
    let mut b = MeshBuilder::new(tris.len(), tris.len());
    for t in tris {
        t.iter().for_each(|p| b.corner(*p, [0.0, 0.0, 1.0], [0.0; 2], &[0]));
        b.face(1, &[0], &[], None);
    }
    b.finish(None)
}

fn part(id: u16, ty: u8, mesh: Arc<Mesh>) -> Part {
    plain(id, ty, 0, PartBody::List { mesh, suffix: Arc::default() })
}

fn hull(id: u16, tris: &[[Vec3; 3]]) -> Part {
    part(id, HULL, mesh(tris))
}

fn block(id: u16, min: Vec3, max: Vec3) -> Part {
    part(id, HULL, box_faces(&min, &max))
}

fn state(parts: Vec<Part>, companion: Companion) -> State {
    State::new(design(parts.into_iter().map(Arc::new).collect()), Arc::new(companion))
}

fn solids(parts: Vec<Part>) -> Vec<Solid> {
    solids_of(&state(parts, Companion::default()), Solids::Built).unwrap()
}

/// What hides a place among them.
fn skins(all: &[Solid]) -> Vec<Skin> {
    all.iter().map(|s| s.skin.clone()).collect()
}

/// A deck 4 ft thick with its top at z = 0.
fn deck(id: u16) -> Part {
    block(id, [-30.0, -30.0, -4.0], [30.0, 30.0, 0.0])
}

/// A blade 20 ft long from under the deck, with its edge 0.6 ft over it.
fn wedge(id: u16) -> Part {
    hull(id, &along_y([[-1.5, -6.0], [1.5, -6.0], [0.0, 0.6]], -10.0, 10.0, [0.0, 0.0, -3.0]))
}

/// What is wrong between the first two parts, in either order.
fn wrong(parts: Vec<Part>) -> Vec<JoinFault> {
    let s = solids(parts);
    let (one, two) = (faults_between(&s[0], &s[1]), faults_between(&s[1], &s[0]));
    assert_eq!(format!("{one:?}"), format!("{two:?}"), "the order of the two matters");
    one
}

fn sizes_near(f: &JoinFault, want: [f64; 3], within: f64) {
    assert!((0..3).all(|k| (f.size_ft[k] - want[k]).abs() <= within), "{:?} for {want:?}", f.size_ft);
}

// ------------------------------------------------------------------ solids

#[test]
fn inside_and_how_far_off() {
    let all = solids(vec![block(1, [0.0; 3], [10.0, 20.0, 30.0])]);
    let s = &all[0];
    assert!(s.closed);
    assert!(s.holds(&[5.0, 5.0, 5.0]) && s.holds(&[0.01, 0.01, 29.99]));
    assert!(!s.holds(&[-0.01, 5.0, 5.0]) && !s.holds(&[5.0, 5.0, 31.0]));
    for (p, up_to, off) in [([5.0, 10.0, 15.0], 100.0, -5.0), ([12.0, 10.0, 15.0], 100.0, 2.0), ([13.0, 24.0, 15.0], 100.0, 5.0), ([10.0, 10.0, 15.0], 100.0, 0.0), ([5.0, 10.0, 15.0], 1.0, -1.0), ([50.0, 0.0, 0.0], 3.0, 3.0)] {
        assert!((s.off(&p, up_to).abs() - f64::abs(off)).abs() < 1e-9 && (off == 0.0 || s.off(&p, up_to) * off > 0.0), "{p:?}: {}", s.off(&p, up_to));
    }
}

/// A box without its last faces.
fn open_box(id: u16) -> Part {
    let whole = along_y([[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]], 0.0, 10.0, [5.0; 3]);
    hull(id, &whole[..whole.len() - 2])
}

#[test]
fn an_open_part_has_no_inside() {
    let all = solids(vec![open_box(1)]);
    assert!(!all[0].closed && !all[0].holds(&[5.0; 3]));
    assert!(all[0].off(&[5.0; 3], 100.0) > 0.0);
}

#[test]
fn which_parts_are_asked_for() {
    let one = |id: u16, ty: u8| part(id, ty, box_faces(&[0.0; 3], &[1.0; 3]));
    let mut omitted = one(4, HULL);
    omitted.header.bits |= BIT_OMIT;
    let laid = SurfaceEntry { overlays: Some(Arc::new([(PartId(5), OverlayMode::Follow), (PartId(6), OverlayMode::Never)].into())), ..SurfaceEntry::default() };
    let c = Companion { surface: Some(Arc::new(laid)), ..Companion::default() };
    let empty = part(7, HULL, mesh(&[]));
    let on = state(vec![one(1, HULL), one(2, MESH), open_box(3), omitted, one(5, HULL), one(6, HULL), empty], c);
    let ids = |which| solids_of(&on, which).unwrap().iter().map(|s| s.part.0).collect::<Vec<_>>();
    assert_eq!(ids(Solids::Hulls), [1, 3, 6]);
    assert_eq!(ids(Solids::Built), [1, 2, 3, 5, 6]);
    let named = |ids: &[u16]| solids_named(&on, &ids.iter().map(|i| PartId(*i)).collect::<Vec<_>>()).map(|l| l.iter().map(|s| s.part.0).collect::<Vec<_>>()).map_err(|e| e.message);
    assert_eq!(named(&[6, 2, 6, 4]), Ok(vec![6, 2, 4]));
    assert_eq!(named(&[1, 12]), Err("there is no part 12 in this design".to_owned()));
    assert_eq!(named(&[7]), Err("part 7 has no faces".to_owned()));
}

// ------------------------------------------------------------------ lines

/// Each line's length, and whether it is closed.
fn lengths(a: &Solid, b: &Solid) -> Vec<(f64, bool)> {
    let long = |l: &crate::geometry::joins::cross::CrossLine| {
        let round = if l.closed { distance(&l.points[l.points.len() - 1], &l.points[0]) } else { 0.0 };
        l.points.windows(2).map(|w| distance(&w[0], &w[1])).sum::<f64>() + round
    };
    cross_lines(a, b).iter().map(|l| ((long(l) * 1e6).round() / 1e6, l.closed)).collect()
}

#[test]
fn where_two_boxes_cross() {
    let of = |a: Part, b: Part| {
        let s = solids(vec![a, b]);
        let (one, two) = (cross_lines(&s[0], &s[1]), cross_lines(&s[1], &s[0]));
        assert_eq!(format!("{one:?}"), format!("{two:?}"));
        lengths(&s[0], &s[1])
    };
    let ten = || block(1, [0.0; 3], [10.0; 3]);
    assert_eq!(of(ten(), block(2, [5.0; 3], [15.0; 3])), [(30.0, true)]);
    assert_eq!(of(ten(), block(2, [2.0, 2.0, -5.0], [8.0, 8.0, 15.0])), [(24.0, true), (24.0, true)]);
    assert_eq!(of(ten(), block(2, [12.0, 0.0, 0.0], [15.0; 3])), []);
    assert_eq!(of(ten(), block(2, [2.0; 3], [8.0; 3])), []);
    // One that stands on the other has the outline of its foot.
    assert_eq!(of(deck(1), block(2, [-5.0, -5.0, 0.0], [5.0, 5.0, 8.0])), [(40.0, true)]);
}

// ------------------------------------------------------------------ faults

#[test]
fn a_thin_edge_through_a_deck_is_a_tongue() {
    let found = wrong(vec![deck(1), wedge(2)]);
    let [f] = &found[..] else { panic!("{found:?}") };
    assert_eq!((f.kind, f.part, f.of, f.count), (JoinFaultKind::Tongue, PartId(2), PartId(1), 1));
    // At z = 0 the blade is 3 ft x 0.6 / 6.6 wide.
    sizes_near(f, [20.0, 0.273, 0.6], 0.01);
    assert!(f.at[0].abs() < 0.15 && f.at[1].abs() < 0.5 && f.at[2] > 0.0 && f.at[2] < 0.6, "{:?}", f.at);
}

#[test]
fn a_row_of_points_is_told_once() {
    let tooth = |x: f64| along_y([[x - 1.0, -2.0], [x + 1.0, -2.0], [x, 0.5]], -0.3, 0.3, [x, 0.0, -1.0]);
    let row = |n: u32| hull(2, &(0..n).flat_map(|i| tooth(f64::from(i) * 4.0)).collect::<Vec<_>>());
    let found = wrong(vec![deck(1), row(5)]);
    let [f] = &found[..] else { panic!("{found:?}") };
    assert_eq!((f.kind, f.part, f.of, f.count), (JoinFaultKind::Teeth, PartId(2), PartId(1), 5));
    // From the first to the last, each 0.6 by 0.4 ft at the deck.
    sizes_near(f, [16.6, 0.4, 0.5], 0.1);
    let found = wrong(vec![deck(1), row(1)]);
    assert_eq!(found.iter().map(|f| (f.kind, f.count)).collect::<Vec<_>>(), [(JoinFaultKind::Teeth, 1)]);
}

/// A hull 40 ft long, whose top is 2 ft higher to port of a slanted step. At the far end the step has gone to nothing, or it is as high as before.
fn stepped(id: u16, runs_out: bool) -> Part {
    let near: [Vec3; 6] = [[-20.0, -10.0], [20.0, -10.0], [20.0, 0.0], [2.0, 0.0], [0.0, 2.0], [-20.0, 2.0]].map(|[y, z]| [0.0, y, z]);
    let inside = [20.0, 0.0, -5.0];
    if !runs_out {
        return hull(id, &between(&near, &near.map(|p| [40.0, p[1], p[2]]), inside));
    }
    let far: [Vec3; 5] = [[-20.0, -10.0], [20.0, -10.0], [20.0, 1.0], [1.0, 1.0], [-20.0, 1.0]].map(|[y, z]| [40.0, y, z]);
    let faces = [
        near.to_vec(),
        far.to_vec(),
        vec![near[0], near[1], far[1], far[0]],
        vec![near[1], near[2], far[2], far[1]],
        vec![near[2], near[3], far[3], far[2]],
        vec![near[3], near[4], far[3]],
        vec![near[4], near[5], far[4], far[3]],
        vec![near[5], near[0], far[0], far[4]],
    ];
    hull(id, &shape(&faces, inside))
}

#[test]
fn a_step_that_runs_out_is_a_tongue_and_an_even_one_is_none() {
    let end = || block(2, [-20.0, -30.0, -30.0], [2.0, 30.0, 30.0]);
    let found = wrong(vec![stepped(1, true), end()]);
    let [f] = &found[..] else { panic!("{found:?}") };
    assert_eq!((f.kind, f.part, f.of, f.count), (JoinFaultKind::Tongue, PartId(1), PartId(2), 1));
    sizes_near(f, [38.02, 2.69, 1.9], 0.01);
    assert!(distance(&f.at, &[2.0, 1.0, 1.0]) < 0.01, "{:?}", f.at);
    assert!(f.box_.max[0] > 39.9);
    assert_eq!(wrong(vec![stepped(1, false), end()]).len(), 0);
}

/// A long body with beveled upper edges, from one y to another.
fn spine(id: u16, to: f64) -> Part {
    hull(id, &along_y([[-6.0, -5.0], [6.0, -5.0], [6.0, 4.0], [4.0, 6.0], [-4.0, 6.0], [-6.0, 4.0]], -60.0, to, [0.0, -40.0, 0.0]))
}

#[test]
fn an_ordinary_join_is_nothing() {
    let ring = |z: f64| -> Vec<Vec3> { (0..16).map(|i| f64::from(i) * PI / 8.0).map(|a| [20.0 * cos(a), 20.0 * sin(a), z]).collect() };
    let drum = hull(2, &between(&ring(0.0), &ring(10.0), [0.0, 0.0, 5.0]));
    let foot: [Vec3; 4] = [[-20.0, -50.0, -2.0], [20.0, -50.0, -2.0], [20.0, -50.0, 3.0], [-20.0, -50.0, 3.0]];
    let tail = hull(2, &between(&foot, &[[-8.0, -30.0, -2.0], [8.0, -30.0, -2.0], [8.0, -30.0, 4.0], [-8.0, -30.0, 4.0]], [0.0, -40.0, 0.0]));
    let fin = hull(2, &along_y([[-0.2, -1.0], [0.2, -1.0], [0.0, 12.0]], -10.0, 10.0, [0.0, 0.0, 3.0]));
    let cases = [
        ("a spine and a drum", spine(1, -3.0), drum),
        ("a spine and a tail", spine(1, 0.0), tail),
        ("a fin", deck(1), fin),
        ("a rib let in deep", deck(1), block(2, [-0.4, -10.0, -3.0], [0.4, 10.0, 0.4])),
        ("a box on the deck", deck(1), block(2, [-5.0, -5.0, 0.0], [5.0, 5.0, 8.0])),
        ("two side by side", block(1, [0.0; 3], [10.0; 3]), block(2, [10.0, 0.0, 0.0], [20.0, 10.0, 10.0])),
        ("one inside the other", block(1, [0.0; 3], [10.0; 3]), block(2, [2.0; 3], [8.0; 3])),
        ("two in one place", block(1, [0.0; 3], [10.0; 3]), block(2, [0.0; 3], [10.0; 3])),
        ("an open part", open_box(1), block(2, [5.0; 3], [15.0; 3])),
        ("two apart", block(1, [0.0; 3], [1.0; 3]), block(2, [5.0; 3], [6.0; 3])),
    ];
    for (what, a, b) in cases {
        let found = wrong(vec![a, b]);
        assert!(found.is_empty(), "{what}: {found:?}");
    }
}

#[test]
fn faces_in_one_plane() {
    let found = wrong(vec![block(2, [-5.0, -2.0, -3.0], [5.0, 2.0, 0.0]), deck(1)]);
    let [f] = &found[..] else { panic!("{found:?}") };
    assert_eq!((f.kind, f.part, f.of), (JoinFaultKind::SamePlane, PartId(1), PartId(2)));
    sizes_near(f, [10.0, 4.0, 0.0], 0.001);
    assert!(f.at[2].abs() < 1e-9 && f.at[0].abs() < 5.0 && f.at[1].abs() < 2.0, "{:?}", f.at);
}

#[test]
fn a_fault_under_a_third_part_is_not_seen() {
    let cover = block(3, [-20.0, -20.0, -1.0], [20.0, 20.0, 5.0]);
    let all = solids(vec![deck(1), wedge(2), cover]);
    let found = faults_between(&all[0], &all[1]);
    assert_eq!(found.len(), 1);
    assert!(seen_outside(&found[0], &skins(&all[..2])));
    assert!(!seen_outside(&found[0], &skins(&all)));
}

// ------------------------------------------------------------------ where to look from

/// Nothing of the solids on the way out.
fn clear(at: &Vec3, way: &Vec3, all: &[Solid]) -> bool {
    let mut met = false;
    all.iter().for_each(|s| skin_segment_hits(&s.skin, &add_scaled(at, way, 0.02), &add_scaled(at, way, 500.0), true, |_, _| met = true));
    !met
}

#[test]
fn two_ways_to_look_at_a_join() {
    // A tower on a deck, with a wall before it that hides one side.
    let all = solids(vec![deck(1), block(2, [-5.0, -5.0, -1.0], [5.0, 5.0, 20.0]), block(3, [8.0, -30.0, -1.0], [9.0, 0.0, 30.0])]);
    for near in [None, Some([5.0, -2.0, 0.0]), Some([-9.0, 1.0, 3.0])] {
        let p = join_place(&all[0], &all[1], near.as_ref(), &skins(&all)).unwrap();
        let on_wall = |k: usize| (p.at[k].abs() - 5.0).abs() < 1e-6;
        assert!(p.at[2].abs() < 1e-6 && (on_wall(0) || on_wall(1)), "{:?}", p.at);
        assert!((p.box_.min[0] + 5.0).abs() < 1e-6 && (p.box_.max[1] - 5.0).abs() < 1e-6, "{:?}", p.box_);
        for way in &p.from {
            assert!((length(way) - 1.0).abs() < 1e-9 && clear(&p.at, way, &all), "{near:?}: {way:?}");
        }
        assert!(p.from.len() == 2 && dot(&p.from[0], &p.from[1]) < 0.95, "{:?}", p.from);
    }
    let asked = join_place(&all[0], &all[1], Some(&[-9.0, 1.0, 3.0]), &skins(&all)).unwrap();
    assert!(distance(&asked.at, &[-5.0, 1.0, 0.0]) < 1e-6, "{:?}", asked.at);
}

#[test]
fn a_join_with_a_fault_is_looked_at_there() {
    let all = solids(vec![deck(1), wedge(2)]);
    let p = join_place(&all[0], &all[1], None, &skins(&all)).unwrap();
    assert!(p.at[2] > 0.0 && p.at[0].abs() < 0.2, "{:?}", p.at);
    assert!(p.show_ft >= 20.0);
}

#[test]
fn two_that_dont_meet_have_no_place() {
    let all = solids(vec![block(12, [0.0; 3], [1.0; 3]), block(14, [3.0, 0.0, 0.0], [4.0, 1.0, 1.0]), block(15, [0.4; 3], [0.6; 3])]);
    let said = |a: usize, b: usize| join_place(&all[a], &all[b], None, &skins(&all)).map(|_| ()).unwrap_err().message;
    assert!(said(0, 1).starts_with("parts 12 and 14 don't meet; they are 2.0 ft apart at the nearest, at ("), "{}", said(0, 1));
    assert_eq!(said(0, 2), "part 15 lies wholly inside part 12, so there is no join to see");
}

#[test]
fn a_fault_is_shown_where_it_was_asked_for_and_as_large_as_it_is() {
    // A bar whose top is in the deck's plane and that comes out of its side, where the two cross too.
    let all = solids(vec![deck(1), block(2, [10.0, -0.5, -3.0], [40.0, 0.5, 0.0])]);
    let p = join_place(&all[0], &all[1], Some(&[20.0, 0.0, 0.0]), &skins(&all)).unwrap();
    assert!(distance(&p.at, &[20.0, 0.0, 0.0]) < 1e-6, "{:?}", p.at);
    // 20 ft long, 1 ft wide, and marked there.
    assert!(p.show_ft > 30.0 && !p.marks.is_empty(), "{}", p.show_ft);
    assert!(p.marks.iter().flatten().all(|q| q[2].abs() < 0.2 && q[1].abs() < 0.51 && q[0] > 9.9 && q[0] < 30.1));
    let far = join_place(&all[0], &all[1], Some(&[12.0, 0.0, 0.0]), &skins(&all)).unwrap();
    assert!(distance(&far.at, &[12.0, 0.0, 0.0]) < 1e-6, "{:?}", far.at);
}

#[test]
fn a_narrow_seam_is_looked_at_where_it_opens() {
    let all = solids(vec![block(1, [0.0; 3], [10.0; 3]), block(2, [10.3, 0.0, 0.0], [20.0, 10.0, 10.0])]);
    for near in [None, Some([10.0, 5.0, 12.0])] {
        let p = join_place(&all[0], &all[1], near.as_ref(), &skins(&all)).unwrap();
        assert!((p.gap_ft - 0.3).abs() < 0.01 && (p.at[0] - 10.15).abs() < 0.01, "{p:?}");
        assert!(p.from.iter().all(|w| clear(&p.at, w, &all)), "{p:?}");
    }
}

#[test]
fn an_open_part_is_not_said_to_lie_inside() {
    let whole = along_y([[5.0, 0.0], [15.0, 0.0], [15.0, 10.0], [5.0, 10.0]], 0.0, 10.0, [10.0, 5.0, 5.0]);
    let all = solids(vec![block(1, [0.0; 3], [10.0; 3]), hull(2, &whole[..whole.len() - 2])]);
    assert!(!all[1].closed);
    let p = join_place(&all[0], &all[1], None, &skins(&all)).unwrap();
    assert!(p.at[0] >= 5.0 && p.at[0] <= 10.0, "{:?}", p.at);
}

#[test]
fn with_one_side_open_there_is_one_picture() {
    // The deck's join with a post at the bottom of a shaft.
    let wall = |id: u16, x: [f64; 2], y: [f64; 2]| block(id, [x[0], y[0], -1.0], [x[1], y[1], 30.0]);
    let all = solids(vec![deck(1), block(2, [-1.0, -1.0, -1.0], [1.0, 1.0, 2.0]), wall(3, [-9.0, -3.0], [-9.0, 9.0]), wall(4, [3.0, 9.0], [-9.0, 9.0]), wall(5, [-9.0, 9.0], [-9.0, -3.0]), wall(6, [-9.0, 9.0], [3.0, 9.0])]);
    let p = join_place(&all[0], &all[1], None, &skins(&all)).unwrap();
    assert_eq!(p.from.len(), 1, "{:?}", p.from);
}
