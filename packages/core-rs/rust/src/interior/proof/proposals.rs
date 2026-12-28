// SPDX-License-Identifier: MIT
//! A room proposed for a closed space: its walls stop the fill wherever they lie on the grid the fill goes by, and whichever way
//! their faces show.

use super::room_edits::made;
use crate::format::units::FEET_PER_METER;
use crate::interior::read::{propose_room, Proposal};
use crate::vec3::{distance, length, Vec3};
use crate::wire::SohError;

/// A Mesh box; `inward`: its faces show to the inside.
fn mesh(min: Vec3, max: Vec3, inward: bool) -> String {
    // A box given from its far corner to its near one along one axis is turned inside out.
    let (a, b) = if inward { ([max[0], min[1], min[2]], [min[0], max[1], max[2]]) } else { (min, max) };
    let v = |x: usize, y: usize, z: usize| [[a, b][x][0], [a, b][y][1], [a, b][z][2]];
    let corners: Vec<Vec3> = (0..8).map(|i| v(i & 1, i >> 1 & 1, i >> 2)).collect();
    let sides = [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]];
    format!(r#"{{"op":"addPartOfType","args":["Mesh",{{"faces":{{"shapes":[{{"shape":"mesh","args":[{corners:?},{sides:?}]}}]}}}}]}}"#)
}
fn slab(min: Vec3, max: Vec3) -> String {
    mesh(min, max, false)
}
fn asked(parts: &[String], at: Vec3) -> Result<Proposal, SohError> {
    let s = made(parts);
    propose_room(s.design(), s.companion(), &at)
}
/// The proposal's box in the ship, in plan, and its height.
fn plan_and_top(p: &Proposal) -> [f64; 5] {
    assert!(p.leaks.is_empty() && p.pieces.len() == 1 && p.pieces[0].outline.len() == 4, "{} corners, {} leaks", p.pieces[0].outline.len(), p.leaks.len());
    let f = p.frame.unwrap();
    let on = |k: usize| p.pieces[0].outline.iter().map(move |c| c.at[k] + f[4 * k + 3]);
    let top = if let crate::companion::Ceiling::Slope(s) = p.pieces[0].ceiling { s.z } else { f64::NAN };
    [on(0).fold(f64::INFINITY, f64::min), on(1).fold(f64::INFINITY, f64::min), on(0).fold(f64::NEG_INFINITY, f64::max), on(1).fold(f64::NEG_INFINITY, f64::max), top]
}
fn is(p: Result<Proposal, SohError>, want: [f64; 5]) {
    let got = plan_and_top(&p.unwrap_or_else(|e| panic!("{}", e.message)));
    assert!(got.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-6), "{got:?}, not {want:?}");
}

#[test]
fn a_closed_box_is_found_from_round_numbers() {
    for inward in [false, true] {
        let b = [mesh([0.0, 40.0, 0.0], [10.0, 50.0, 9.0], inward)];
        // Walls a whole number of cells away, on two sides, on none.
        for at in [[5.0, 45.0, 3.0], [2.5, 45.2, 3.0], [5.1, 45.2, 3.0]] {
            is(asked(&b, at), [0.0, 40.0, 10.0, 50.0, 9.0]);
        }
    }
}

#[test]
fn a_box_in_metric_sizes_is_found() {
    let m = |v: Vec3| v.map(|x| x * FEET_PER_METER);
    for (min, max, at) in [([0.0, 0.0, 0.0], [4.0, 5.0, 2.8], [2.0, 2.5, 1.0]), ([-1.524, -3.048, 0.0], [1.524, 3.048, 3.0], [0.0, 0.0, 1.0])] {
        let (a, b) = (m(min), m(max));
        is(asked(&[mesh(a, b, true)], m(at)), [a[0], a[1], b[0], b[1], b[2]]);
    }
}

#[test]
fn a_box_with_a_hole_is_open() {
    // Four walls, a floor and a ceiling round 20 by 20 ft; the last wall is left out, or has a gap of 3 ft.
    let shut = [slab([-1.0, -1.0, -1.0], [21.0, 21.0, 0.0]), slab([-1.0, -1.0, 9.0], [21.0, 21.0, 10.0]), slab([-1.0, 0.0, 0.0], [0.0, 20.0, 9.0]), slab([20.0, 0.0, 0.0], [21.0, 20.0, 9.0]), slab([-1.0, 20.0, 0.0], [21.0, 21.0, 9.0])];
    let e = asked(&shut, [10.0, 10.0, 3.0]).err().unwrap();
    assert!(e.message.contains("isn't closed"), "{}", e.message);
    let gap = [&shut[..], &[slab([-1.0, -1.0, 0.0], [8.0, 0.0, 9.0]), slab([11.0, -1.0, 0.0], [21.0, 0.0, 9.0])]].concat();
    let p = asked(&gap, [10.0, 10.0, 3.0]).unwrap_or_else(|e| panic!("{}", e.message));
    assert!(p.leaks.len() == 1 && (p.leaks[0].width_ft - 3.0).abs() <= 1.0, "{:?}", p.leaks.iter().map(|l| (l.at, l.width_ft)).collect::<Vec<_>>());
}

/// The point asked about says nothing of how far the walls are.
#[test]
fn a_large_box_is_found_from_anywhere_in_it() {
    let boxes: [([f64; 3], Vec3); 6] = [([40.0, 40.0, 121.0], [0.1, 0.1, 60.5]), ([40.0, 40.0, 70.0], [0.1, 0.1, 1.0]), ([121.0, 40.0, 20.0], [0.1, 0.1, 5.0]), ([100.0, 40.0, 20.0], [25.0, 0.1, 5.0]), ([200.0, 40.0, 20.0], [-90.0, 12.0, 5.0]), ([900.0, 300.0, 60.0], [0.1, 0.1, 5.0])];
    for ([x, y, z], at) in boxes {
        is(asked(&[slab([-x / 2.0, -y / 2.0, 0.0], [x / 2.0, y / 2.0, z])], at), [-x / 2.0, -y / 2.0, x / 2.0, y / 2.0, z]);
    }
    // A small room far from the ends of a long ship keeps its small cells: a niche 2 ft deep is in it.
    let ship = [slab([-500.0, -2.0, -1.0], [500.0, 40.0, 0.0]), slab([-500.0, -2.0, 9.0], [500.0, 40.0, 10.0]), slab([-1.0, 0.0, 0.0], [0.0, 20.0, 9.0]), slab([20.0, 0.0, 0.0], [21.0, 20.0, 9.0]), slab([-1.0, 20.0, 0.0], [21.0, 21.0, 9.0]), slab([-1.0, -3.0, 0.0], [8.0, 0.0, 9.0]), slab([11.0, -3.0, 0.0], [21.0, 0.0, 9.0]), slab([8.0, -3.0, 0.0], [11.0, -2.0, 9.0])];
    let p = asked(&ship, [10.0, 10.0, 3.0]).unwrap_or_else(|e| panic!("{}", e.message));
    assert_eq!((p.leaks.len(), p.pieces[0].outline.len()), (0, 8));
}

fn refused(parts: &[String], at: Vec3) -> String {
    asked(parts, at).err().unwrap_or_else(|| panic!("{at:?} has a room")).message
}

#[test]
fn outside_is_refused_as_outside() {
    let b = [slab([-20.0, -20.0, 0.0], [20.0, 20.0, 20.0])];
    for at in [[30.0, 0.0, 5.0], [0.0, 0.0, 60.0], [0.0, 0.0, -5.0]] {
        assert!(refused(&b, at).contains("is outside the ship"), "{at:?}: {}", refused(&b, at));
    }
    // Between two legs under a hull, and on its roof beside a tower: in the ship's own box all the same.
    let legs = [slab([-20.0, -20.0, 10.0], [20.0, 20.0, 20.0]), slab([-20.0, -2.0, 0.0], [-18.0, 2.0, 10.0]), slab([18.0, -2.0, 0.0], [20.0, 2.0, 10.0]), slab([-20.0, -20.0, 20.0], [-10.0, 20.0, 40.0])];
    for at in [[0.0, 0.0, 5.0], [5.0, 0.0, 25.0]] {
        assert!(refused(&legs, at).contains("is outside the ship"), "{at:?}: {}", refused(&legs, at));
    }
    assert!(refused(&[], [0.0; 3]).contains("is outside the ship"));
}

/// A hull part of one shape.
fn hull(shape: &str, args: &str) -> String {
    format!(r#"{{"op":"addPartOfType","args":["Hull",{{"faces":{{"shapes":[{{"shape":"{shape}","args":{args}}}]}}}}]}}"#)
}

/// Places all over a proposed room, in the ship, from its floor to its ceiling.
fn all_over(p: &Proposal) -> Vec<Vec3> {
    let f = p.frame.unwrap();
    let share = |i: u32| (f64::from(i) + 0.47) / 24.0;
    p.pieces
        .iter()
        .flat_map(|piece| {
            let l: Vec<[f64; 2]> = piece.outline.iter().map(|c| c.at).collect();
            let ends = |k: usize| l.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), q| (a.min(q[k]), b.max(q[k])));
            let ((x0, x1), (y0, y1)) = (ends(0), ends(1));
            let plan = (0..24).flat_map(move |i| (0..24).map(move |j| (i, j))).map(move |(i, j)| [x0 + (x1 - x0) * share(i), y0 + (y1 - y0) * share(j)]);
            plan.filter(move |q| crate::build::hull::kernel::inside2(q, &l)).flat_map(move |q| {
                let (a, b) = (crate::interior::shape::floor_at(&piece.floor, &q), crate::interior::shape::ceiling_at(piece, &q));
                (0..8).map(move |k| [f[3] + q[0], f[7] + q[1], f[11] + a + (b - a) * (f64::from(k) + 0.5) / 8.0])
            })
        })
        .collect()
}

/// In a round hull the face under a point slopes, and drawn on over the whole room it leads far out of the ship. A room there stays in the hull, wherever it is asked for.
#[test]
fn a_room_in_a_round_hull_ends_at_the_hull() {
    // A foot in from the skin, all round and at every height, as a click on the hull asks; and in the middle.
    let ball = [hull("sphere", "[[0,0,0],65,48,24]")];
    let mut places: Vec<Vec3> = vec![[0.1, 0.2, 0.3], [0.1, 0.2, -61.0]];
    for up in [-70.0f64, -40.0, -10.0, 25.0, 55.0, 80.0] {
        for round in [3.0f64, 100.0, 215.0] {
            let (a, b) = (up.to_radians(), round.to_radians());
            places.push([a.cos() * b.cos(), a.cos() * b.sin(), a.sin()].map(|x| x * 63.6));
        }
    }
    for at in places {
        let p = asked(&ball, at).unwrap_or_else(|e| panic!("{at:?}: {}", e.message));
        let all = all_over(&p);
        let out = all.iter().filter(|q| length(q) > 65.0).count();
        let far = all.iter().map(length).fold(0.0, f64::max);
        assert!(!all.is_empty() && out * 3 < all.len() && far < 65.0 * 1.15, "{at:?}: {out} of {} places are out of the hull, the farthest {far:.1} ft from its middle", all.len());
        assert!(all.iter().any(|q| distance(q, &at) < 40.0), "{at:?}: not round the place");
        let tall = all.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), q| (a.min(q[2]), b.max(q[2])));
        assert!(tall.1 - tall.0 > 7.0, "{at:?}: nobody can stand in it");
    }
}

/// A round hull part along y, from -30 to 30, of 24 flat sides.
fn tube(radius: f64) -> String {
    const N: usize = 24;
    let ring = |y: f64| (0..N).map(move |k| (k as f64 * std::f64::consts::TAU / N as f64).sin_cos()).map(move |(s, c)| [radius * c, y, radius * s]);
    let corners: Vec<Vec3> = ring(-30.0).chain(ring(30.0)).chain([[0.0, -30.0, 0.0], [0.0, 30.0, 0.0]]).collect();
    let faces: Vec<Vec<usize>> = (0..N).map(|k| (k, (k + 1) % N)).flat_map(|(a, b)| [vec![a, a + N, b + N, b], vec![2 * N, a, b], vec![2 * N + 1, b + N, a + N]]).collect();
    hull("mesh", &format!("[{corners:?},{faces:?}]"))
}
/// How high a proposed room with a level floor and ceiling is, how much of it lies out of a tube, and how far from the tube's middle line it goes.
fn in_tube(p: &Proposal, radius: f64) -> (f64, f64, f64) {
    let all = all_over(p);
    let ends = all.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), q| (a.min(q[2]), b.max(q[2])));
    let off: Vec<f64> = all.iter().map(|q| q[0].hypot(q[2])).collect();
    // The places are the middles of eighths.
    ((ends.1 - ends.0) * 8.0 / 7.0, off.iter().filter(|x| **x > radius).count() as f64 / off.len() as f64, off.iter().copied().fold(0.0, f64::max))
}

/// By the side of a round hull its floor and its ceiling are close together. The room is as high as the hull is farther in: one people can stand in, whose corners the hull hides.
#[test]
fn a_click_near_the_side_makes_a_room_to_stand_in() {
    for x in [9.6, 9.0, -9.6] {
        let p = asked(&[tube(10.0)], [x, 0.2, 0.3]).unwrap_or_else(|e| panic!("{x}: {}", e.message));
        let (high, out, far) = in_tube(&p, 10.0);
        assert!(high >= 7.0 && out < 1.0 / 3.0 && far < 15.0, "{x}: {high:.1} ft high, {out:.2} of it out, {far:.1} ft from the middle");
    }
}

/// In a hull nobody can stand up in, the room is as high as the hull lets it be, and none is refused for that.
#[test]
fn a_low_hull_has_a_low_room() {
    let p = asked(&[tube(3.2)], [3.0, 0.2, 0.1]).unwrap_or_else(|e| panic!("{}", e.message));
    let (high, out, _) = in_tube(&p, 3.2);
    assert!(high > 4.5 && high < 6.4 && out < 1.0 / 3.0, "{high:.1} ft high, {out:.2} of it out");
    for at in [[0.1, 0.2, 2.0], [19.0, -19.0, 0.5]] {
        is(asked(&[hull("box", "[[-20,-20,0],[20,20,4]]")], at), [-20.0, -20.0, 20.0, 20.0, 4.0]);
    }
}

/// A second hull part that reaches down into the first takes nothing from the room under it: what is in either of them is in the ship.
#[test]
fn a_hull_part_through_another_is_no_end_of_the_ship() {
    let wedge = hull("mesh", "[[[-30,-45,-8],[30,-45,-8],[30,50,-2],[-30,50,-2],[-30,-45,14],[30,-45,14],[30,50,6],[-30,50,6]],[[3,2,1,0],[4,5,6,7],[0,1,5,4],[1,2,6,5],[2,3,7,6],[3,0,4,7]]]");
    let p = asked(&[wedge, hull("box", "[[-25,-20,1],[25,45,30]]")], [0.1, -40.0, 0.0]).unwrap_or_else(|e| panic!("{}", e.message));
    let crate::companion::Ceiling::Slope(top) = p.pieces[0].ceiling else { panic!("no slope") };
    assert!((p.pieces[0].floor.y - 6.0 / 95.0).abs() < 1e-6 && (top.y + 8.0 / 95.0).abs() < 1e-6, "{:?} {top:?}", p.pieces[0].floor);
}

/// Slanting floors and ceilings that are flat are the room's as they are.
#[test]
fn a_flat_slope_stays_a_slope() {
    let wedge = [hull("mesh", "[[[-30,-45,-8],[30,-45,-8],[30,50,-2],[-30,50,-2],[-30,-45,14],[30,-45,14],[30,50,6],[-30,50,6]],[[3,2,1,0],[4,5,6,7],[0,1,5,4],[1,2,6,5],[2,3,7,6],[3,0,4,7]]]")];
    for at in [[0.1, 0.2, 0.0], [28.5, -40.0, 2.0], [-20.0, 45.0, 1.0]] {
        let p = asked(&wedge, at).unwrap_or_else(|e| panic!("{at:?}: {}", e.message));
        let crate::companion::Ceiling::Slope(top) = p.pieces[0].ceiling else { panic!("no slope") };
        let floor = p.pieces[0].floor;
        assert!((floor.y - 6.0 / 95.0).abs() < 1e-6 && (top.y + 8.0 / 95.0).abs() < 1e-6 && floor.x.abs() + top.x.abs() < 1e-6, "{at:?}: {floor:?} {top:?}");
    }
}

/// Between the parts of a ship, outside every hull: walls all round it, and a beam that crosses over and under the place, close nothing.
#[test]
fn between_hulls_there_is_no_room() {
    let b = |a: &str| hull("box", a);
    let yard = [b("[[-50,-50,-20],[-40,50,20]]"), b("[[40,-50,-20],[50,50,20]]"), b("[[-50,40,-20],[50,50,20]]"), b("[[-50,-50,-20],[50,-40,20]]"), b("[[-45,-3,12],[45,3,16]]"), b("[[-45,-3,-16],[45,3,-12]]")];
    let why = refused(&yard, [0.1, 0.2, 0.0]);
    assert!(why.contains("would be outside"), "{why}");
}

#[test]
fn three_reasons_each_for_its_own_case() {
    let walls = [slab([-1.0, 0.0, 0.0], [0.0, 20.0, 9.0]), slab([20.0, 0.0, 0.0], [21.0, 20.0, 9.0]), slab([-1.0, 20.0, 0.0], [21.0, 21.0, 9.0]), slab([-1.0, -1.0, 0.0], [21.0, 0.0, 9.0])];
    let (floor, roof) = (slab([-1.0, -1.0, -1.0], [21.0, 21.0, 0.0]), slab([-1.0, -1.0, 9.0], [21.0, 21.0, 10.0]));
    let with = |w: &[String], more: &[&String]| [w.to_vec(), more.iter().map(|x| (*x).clone()).collect()].concat();
    let at = [10.0, 10.0, 3.0];
    let says = [refused(&with(&walls, &[&roof]), at), refused(&with(&walls, &[&floor]), at), refused(&with(&walls[..3], &[&floor, &roof]), at)];
    for (i, words) in ["there is no floor under", "there is nothing over", "isn't closed"].iter().enumerate() {
        assert_eq!(says.each_ref().map(|s| s.contains(words)), std::array::from_fn(|k| k == i), "{says:?}");
    }
    is(asked(&with(&walls, &[&floor, &roof]), at), [0.0, 0.0, 20.0, 20.0, 9.0]);
}
