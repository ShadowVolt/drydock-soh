// SPDX-License-Identifier: MIT
//! Cases of a fillet that has no room for its radius at some places of the join: closed afterwards, with the whole radius
//! where there is room, and its volume against the one worked out by hand.
//!
//! What a fillet of radius r adds to a join at a right angle, for each foot: r² less five triangles of the ball's section,
//! 18 degrees each, r² (1 - 2.5 sin 18°) = 0.2275 r². Round a post's upright corner: 0.0752 r³, for the quarter turn.

use super::{Filleted, fillet_faces, narrowed};
use crate::build::hull::boolean::{BooleanMode, BooleanOptions, boolean_faces};
use crate::build::hull::fillet_trim::{FilletOptions, FilletRadius, Joined, Placement};
use crate::build::hull::kernel::{Corner, Poly, face_faults, faces_from_corners, signed_volume};
use crate::format::errors::SohError;
use crate::js::jsmath::{cos, sin};
use crate::mesh::Mesh;
use crate::vec3::{Vec2, Vec3, distance, newell, unit_recip};
use std::sync::Arc;

/// A solid of flat faces, each counter-clockwise seen from outside, all of one paint.
fn solid(faces: &[Vec<Vec3>], paint: u8) -> Arc<Mesh> {
    let polys: Vec<Poly> = faces
        .iter()
        .map(|ps| {
            let normal = unit_recip(&newell(ps));
            Poly { corners: ps.iter().map(|p| Corner { pos: *p, uv: [p[0] / 8.0, p[2] / 8.0], normal, extra: vec![0] }).collect(), attr: vec![paint] }
        })
        .collect();
    faces_from_corners(&polys, "test").unwrap_or_else(|e| panic!("{}", e.message))
}

/// An outline swept from `lo` to `hi`: `at` puts its point and that height in space, counter-clockwise seen from `hi`.
fn swept(outline: &[Vec2], [lo, hi]: [f64; 2], paint: u8, at: impl Fn(Vec2, f64) -> Vec3) -> Arc<Mesh> {
    let mut faces: Vec<Vec<Vec3>> = vec![outline.iter().rev().map(|p| at(*p, lo)).collect(), outline.iter().map(|p| at(*p, hi)).collect()];
    for (i, p) in outline.iter().enumerate() {
        let q = outline[(i + 1) % outline.len()];
        faces.push(vec![at(*p, lo), at(q, lo), at(q, hi), at(*p, hi)]);
    }
    solid(&faces, paint)
}

fn up(outline: &[Vec2], z: [f64; 2], paint: u8) -> Arc<Mesh> {
    swept(outline, z, paint, |[x, y], z| [x, y, z])
}

/// The points turned about the origin by `deg` degrees.
fn turned(outline: &[Vec2], deg: f64) -> Vec<Vec2> {
    let a = deg * std::f64::consts::PI / 180.0;
    outline.iter().map(|[x, y]| [x * cos(a) - y * sin(a), x * sin(a) + y * cos(a)]).collect()
}

/// A floor at z = 0 and, behind y = 0, a wall 6 high on it: one solid, its inside corner along x.
fn floor_and_wall(paint: u8) -> Arc<Mesh> {
    let outline = [[-4.0, -4.0], [8.0, -4.0], [8.0, 0.0], [0.0, 0.0], [0.0, 6.0], [-4.0, 6.0]];
    swept(&outline, [-6.0, 6.0], paint, |[y, z], x| [x, y, z])
}

/// A block 2 wide and 3 high over the floor that runs out of the wall as far as y = 4.
const BLOCK: [Vec2; 4] = [[-1.0, -2.0], [1.0, -2.0], [1.0, 4.0], [-1.0, 4.0]];

fn of(radius: FilletRadius) -> FilletOptions {
    FilletOptions { radius, segments: None, paint: None }
}

fn made(a: &Arc<Mesh>, b: &Arc<Mesh>, radius: FilletRadius) -> Filleted {
    fillet_faces(a, b, &of(radius), "fillet").unwrap_or_else(|e| panic!("{}", SohError::from(e).message))
}

/// Closed, with no face folded over, twice there or lit from behind.
fn check_sound(faces: &Arc<Mesh>) {
    let f = face_faults(faces);
    assert_eq!((f.open, f.t_junctions, f.degenerate, f.lit_behind, f.odd_edges, f.repeated), (0.0, 0.0, 0.0, 0.0, 0.0, 0.0), "at {:?} and {:?}", f.points, f.odd_points);
}

/// How much more the fillet holds than the two parts joined.
fn added(a: &Arc<Mesh>, b: &Arc<Mesh>, faces: &Arc<Mesh>) -> f64 {
    let joined = boolean_faces(a, b, BooleanMode::Union, &BooleanOptions::default()).unwrap_or_else(|e| panic!("{}", e.message));
    signed_volume(faces) - signed_volume(&joined.faces)
}

fn points(faces: &Arc<Mesh>) -> Vec<Vec3> {
    faces.shape.pos.view().iter().copied().collect()
}

#[test]
fn a_join_with_room_all_round_is_as_it_was() {
    let slab = up(&[[-6.0, -6.0], [6.0, -6.0], [6.0, 6.0], [-6.0, 6.0]], [-2.0, 0.0], 0);
    let post = up(&[[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]], [-1.0, 3.0], 0);
    let r = made(&slab, &post, FilletRadius::Fixed(0.5));
    check_sound(&r.faces);
    assert_eq!((r.seams, r.joins.len(), r.joins[0].placement, r.note.clone()), (1.0, 1, Placement::Corners, None));
    let want = 8.0 * 0.2275 * 0.25 + 4.0 * 0.0752 * 0.125;
    assert!((added(&slab, &post, &r.faces) - want).abs() < 0.05 * want);
}

/// The block's join turns up the wall at (1, 0, 0) and (-1, 0, 0): on the block's sides the trim lines from the floor and
/// from the wall would cross, at any radius. Two places in one join.
#[test]
fn a_strip_comes_to_nothing_where_the_join_turns_up_a_wall_and_is_whole_elsewhere() {
    let (hull, block) = (floor_and_wall(7), up(&BLOCK, [-1.0, 3.0], 9));
    let r = made(&hull, &block, FilletRadius::Fixed(0.5));
    check_sound(&r.faces);
    assert_eq!((r.seams, r.joins.len()), (1.0, 2));
    let note = r.note.clone().unwrap_or_default();
    assert!(note.contains("(1.0, 0.0, 0.0)") && note.contains("(-1.0, 0.0, 0.0)") && note.contains("narrows to nothing"), "{note}");

    // Half as wide as it is far from the corner, so the whole 0.5 from 1 ft on: 14 of the join's 18 ft, and four corners.
    let each = 0.2275 * 0.25;
    let want = 14.0 * each + 4.0 * each / 3.0 + 4.0 * 0.0752 * 0.125;
    let got = added(&hull, &block, &r.faces);
    assert!((got - want).abs() < 0.08 * want, "{got} for {want}");
    let all = points(&r.faces);
    for p in all.iter().filter(|p| p[2].abs() < 1e-6 && p[0] > 1.0 + 1e-6 && p[0] < 3.0 && p[1] > 0.0 && p[1] < 0.9) {
        assert!(p[0] - 1.0 <= 0.5 * p[1] + 0.02, "{p:?}");
    }
    // The ball's own round, half a foot from the line its center runs on.
    let round = all.iter().filter(|p| p[1] > 1.5 && p[1] < 3.5 && p[0] > 1.01 && p[0] < 1.45 && p[2] > 0.01 && p[2] < 0.45).collect::<Vec<_>>();
    assert!(round.len() > 20);
    for p in round {
        assert!((distance(p, &[1.5, p[1], 0.5]) - 0.5).abs() < 1e-3, "{p:?}");
    }
}

#[test]
fn the_strip_takes_the_first_parts_paint_to_its_ends() {
    let (hull, block) = (floor_and_wall(7), up(&BLOCK, [-1.0, 3.0], 9));
    let r = made(&hull, &block, FilletRadius::Fixed(0.5));
    let pos = r.faces.shape.pos.view();
    let on_block = |p: &Vec3| (p[0].abs() - 1.0).abs() < 1e-4 || (p[1] - 4.0).abs() < 1e-4 || (p[1] + 2.0).abs() < 1e-4 || (p[2] - 3.0).abs() < 1e-4 || (p[2] + 1.0).abs() < 1e-4;
    let mut kinds = [0, 0];
    for f in 0..r.faces.faces() {
        let paint = r.faces.attr(f)[0];
        assert!(paint == 7 || paint == 9);
        kinds[usize::from(paint == 9)] += 1;
        assert!(paint == 7 || pos.iter_of(r.faces.corners(f)).all(on_block));
    }
    assert!(kinds[0] > 50 && kinds[1] > 5, "{kinds:?}");
}

/// The same block turned 35 degrees: on its one side the way back from the join runs over the floor onto the wall too.
#[test]
fn a_join_that_meets_a_wall_at_a_slant_is_rounded_as_far_as_the_wall() {
    let hull = floor_and_wall(0);
    let block = up(&turned(&BLOCK, 35.0), [-1.0, 3.0], 0);
    let r = made(&hull, &block, FilletRadius::Fixed(0.4));
    check_sound(&r.faces);
    // It comes to nothing where the block's two sides leave the wall at the floor, and may at a corner of its top, which stands at the wall too.
    assert_eq!(r.seams, 1.0);
    assert!((2..=4).contains(&r.joins.len()), "{}", r.joins.len());
    assert!(added(&hull, &block, &r.faces) > 0.0);
    let note = r.note.unwrap_or_default();
    assert!(note.contains("(-1.2, 0.0, 0.0)") && note.contains("(1.2, 0.0, 0.0)"), "{note}");
}

/// A post whose corner of 160 degrees stands on the slab's own edge: no fan is made where both parts have an edge, and
/// beside it the way back from the join runs over the slab's edge.
#[test]
fn a_box_over_the_edge_of_a_slab_with_a_corner_on_it_narrows_there_and_no_further() {
    let slab = swept(&[[-6.0, 0.0], [6.0, 0.0], [6.0, 8.0], [-6.0, 8.0]], [-4.0, 0.0], 0, |[x, y], z| [x, y, z]);
    let post = up(&[[-2.0, 0.0], [-1.0, -1.732], [2.0, -1.732], [2.0, 2.954], [-2.521, 2.954]], [-2.0, 3.0], 0);
    let u = Joined::union(&slab, &post, &of(FilletRadius::Fixed(0.5)), "fillet").unwrap_or_else(|e| panic!("{}", e.message));
    let (blended, _, told) = narrowed(&u, 0.5, &of(FilletRadius::Fixed(0.5)), "fillet", &|_| None).expect("it narrows");
    check_sound(&blended.faces);
    assert!(added(&slab, &post, &blended.faces) > 0.0);
    // At most the corner on the edge stays as it was.
    assert!(told.gaps.iter().all(|g| distance(&g.0, &[-2.0, 0.0, 0.0]) < 1.0), "{:?}", told.gaps);
    assert!(told.rounded > 0.9 * told.length && told.full > 0.6 * told.length, "{told:?}");
    // By itself, whichever way it is built, it is closed as well.
    check_sound(&made(&slab, &post, FilletRadius::Fixed(0.5)).faces);
}

/// A swept wing out of a hull with a hard chine: its front and its back both cross the chine at a slant.
#[test]
fn a_wing_through_a_hard_chine_is_rounded_on_both_sides_of_it() {
    let hull = swept(&[[0.0, 5.0], [-3.0, 0.0], [0.0, -5.0], [3.0, 0.0]], [-12.0, 12.0], 0, |[z, x], y| [x, y, z]);
    let wing = up(&turned(&[[1.0, -2.0], [10.0, -2.0], [10.0, 2.0], [1.0, 2.0]], 30.0), [-0.75, 0.75], 0);
    let r = made(&hull, &wing, FilletRadius::Fixed(0.3));
    check_sound(&r.faces);
    assert_eq!(r.seams, 1.0);
    assert!(added(&hull, &wing, &r.faces) > 0.0);
}

#[test]
fn the_largest_radius_of_a_join_that_narrows_has_room_along_half_of_it() {
    let (hull, block) = (floor_and_wall(0), up(&BLOCK, [-1.0, 3.0], 0));
    let r = made(&hull, &block, FilletRadius::Max);
    check_sound(&r.faces);
    let note = r.note.unwrap_or_default();
    assert!(r.radius > 0.4 && note.contains("narrows to nothing"), "{} ft: {note}", r.radius);
}

/// Sides that rise from the slab at 5 degrees leave nothing to round: the refusal says why, as before.
#[test]
fn a_join_too_flat_all_round_is_still_refused() {
    let slab = up(&[[-20.0, -20.0], [20.0, -20.0], [20.0, 20.0], [-20.0, 20.0]], [-4.0, 0.0], 0);
    let ring = |h: f64, z: f64| [[-h, -h, z], [h, -h, z], [h, h, z], [-h, h, z]];
    let (low, high) = (ring(10.0, -0.4), ring(0.856, 0.4));
    let mut faces = vec![low.iter().rev().copied().collect::<Vec<Vec3>>(), high.to_vec()];
    faces.extend((0..4).map(|k| vec![low[k], low[(k + 1) % 4], high[(k + 1) % 4], high[k]]));
    let mound = solid(&faces, 0);
    let said = fillet_faces(&slab, &mound, &of(FilletRadius::Fixed(0.5)), "fillet").map(|_| ()).map_err(|e| SohError::from(e).message);
    assert!(said.as_ref().is_err_and(|m| m.contains("almost flat")), "{said:?}");
}

/// Shapes that cross simply: the largest radius is found, whichever they are, and is no smaller than one known to build.
#[test]
fn the_largest_radius_of_simple_crossings_is_found() {
    let round = |r: f64| -> Vec<Vec2> { (0..32).map(|i| f64::from(i) * std::f64::consts::PI / 16.0).map(|a| [r * cos(a), r * sin(a)]).collect() };
    let slab = up(&[[-20.0, 0.0], [20.0, 0.0], [20.0, 60.0], [-20.0, 60.0]], [-5.0, 5.0], 0);
    let tower = up(&[[7.0, 20.0], [19.0, 20.0], [19.0, 40.0], [7.0, 40.0]], [0.0, 20.0], 0);
    let post = up(&round(8.0).iter().map(|[x, y]| [x + 20.0, y + 30.0]).collect::<Vec<_>>(), [-12.0, 25.0], 0);
    let bar = up(&[[-10.0, -10.0], [10.0, -10.0], [10.0, 10.0], [-10.0, 10.0]], [-30.0, 30.0], 0);
    let across = swept(&round(5.0).iter().map(|[y, z]| [y + 6.0, *z]).collect::<Vec<_>>(), [-20.0, 20.0], 0, |[y, z], x| [x, y, z]);
    let along = swept(&round(8.0), [-30.0, 30.0], 0, |[z, x], y| [x, y, z]);
    let out = swept(&round(8.0), [0.0, 30.0], 0, |[y, z], x| [x, y, z]);
    for (a, b, least) in [(&slab, &tower, 0.5), (&slab, &post, 4.0), (&bar, &across, 0.3), (&along, &out, 2.0)] {
        let r = made(a, b, FilletRadius::Max);
        check_sound(&r.faces);
        assert!(r.radius >= least, "{} ft: {:?}", r.radius, r.note);
    }
}
