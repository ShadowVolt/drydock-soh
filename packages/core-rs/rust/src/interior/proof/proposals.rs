// SPDX-License-Identifier: MIT
//! A room proposed for a closed space: its walls stop the fill wherever they lie on the grid the fill goes by, and whichever way
//! their faces show.

use super::room_edits::made;
use crate::format::units::FEET_PER_METER;
use crate::interior::read::{propose_room, Proposal};
use crate::vec3::Vec3;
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
    propose_room(made(parts).design(), &at)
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
