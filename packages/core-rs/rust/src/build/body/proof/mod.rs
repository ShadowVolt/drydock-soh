// SPDX-License-Identifier: MIT
//! What bodies are held to in tests alone, and the small bodies the tests are made of. None of them is a real ship's.

mod building;
mod cutters;
mod cutting;
mod make;
mod net;
mod skin;
mod ways;

use super::net::pair;
use crate::companion::body::{BodyArea, BodyDrawing, BodyLine, BodyPoint};
use crate::geometry::rasterise::{mesh_tris, tri_collapsed, tri_normal};
use crate::mesh::Mesh;
use crate::vec3::{dot, Vec3};
use std::collections::BTreeSet;

/// A body of these places and rings, each ring by the places' numbers and counterclockwise from outside. Its points get the ids 1 and on in the order given, then its lines
/// in the order the rings meet them, then its areas. `hard` says it of a line by the numbers of its ends, the lower first.
pub(super) fn made(places: &[Vec3], rings: &[&[u32]], hard: impl Fn(u32, u32) -> bool) -> BodyDrawing {
    let mut b = BodyDrawing::empty();
    for at in places {
        let id = b.new_id();
        b.points.push(BodyPoint { id, at: *at, corner: false });
    }
    let mut seen = BTreeSet::new();
    for r in rings {
        for k in 0..r.len() {
            let [p, q] = pair(r[k], r[(k + 1) % r.len()]);
            if seen.insert([p, q]) {
                let id = b.new_id();
                b.lines.push(BodyLine { id, ends: [p + 1, q + 1], straight: false, hard: hard(p, q), handles: None, held: false, steps: None });
            }
        }
    }
    for r in rings {
        let id = b.new_id();
        b.areas.push(BodyArea { id, ring: r.iter().map(|p| p + 1).collect(), inner: None, turned: false });
    }
    b
}

/// The id of a place's point, of the line between two places, and of a ring's area in a body that `made` made.
pub(super) fn line_of(b: &BodyDrawing, p: u32, q: u32) -> u32 {
    b.lines.iter().find(|l| pair(l.ends[0], l.ends[1]) == pair(p + 1, q + 1)).unwrap_or_else(|| panic!("no line {p} {q}")).id
}
pub(super) fn area_of(b: &BodyDrawing, ring: usize) -> u32 {
    b.areas[ring].id
}

/// The places of a box and its rings: bottom, top, front (−y), right (+x), back, left. All its lines are hard.
pub(super) const BOX_RINGS: [&[u32]; 6] = [&[0, 3, 2, 1], &[4, 5, 6, 7], &[0, 1, 5, 4], &[1, 2, 6, 5], &[2, 3, 7, 6], &[3, 0, 4, 7]];
pub(super) fn box_of(lo: Vec3, hi: Vec3) -> BodyDrawing {
    let at = |x: usize, y: usize, z: usize| [[lo[0], hi[0]][x], [lo[1], hi[1]][y], [lo[2], hi[2]][z]];
    made(&[at(0, 0, 0), at(1, 0, 0), at(1, 1, 0), at(0, 1, 0), at(0, 0, 1), at(1, 0, 1), at(1, 1, 1), at(0, 1, 1)], &BOX_RINGS, |_, _| true)
}

/// Rings of `n` points round the y axis, each at its `y` with its half width and half height, closed by an area at each end. The ends' rims are hard, the rest is soft.
/// The place of the `k`th point of ring `i` is `n * i + k`.
pub(super) fn rings(n: u32, at: &[[f64; 3]]) -> BodyDrawing {
    let turn = std::f64::consts::TAU / f64::from(n);
    // From half a step on, so that no point lies on the plane between the halves.
    let places: Vec<Vec3> = at.iter().flat_map(|[y, w, h]| (0..n).map(move |k| {
        let a = (f64::from(k) + 0.5) * turn;
        [w * crate::js::jsmath::cos(a), *y, h * crate::js::jsmath::sin(a)]
    })).collect();
    let last = at.len() as u32 - 1;
    let mut all: Vec<Vec<u32>> = (0..last).flat_map(|i| (0..n).map(move |k| {
        let (a, b) = (n * i + k, n * i + (k + 1) % n);
        vec![b, a, a + n, b + n]
    })).collect();
    all.push((0..n).collect());
    all.push((0..n).rev().map(|k| n * last + k).collect());
    let ends = |p: u32, q: u32| q < n || p >= n * last;
    made(&places, &all.iter().map(|r| &r[..]).collect::<Vec<_>>(), ends)
}

/// A smooth hull of 40 areas between two flat ends: fuller in the middle, and flatter than it is wide.
pub(super) fn smooth_hull() -> BodyDrawing {
    rings(8, &[[0.0, 3.0, 2.0], [6.0, 7.0, 4.5], [14.0, 9.0, 5.5], [24.0, 8.5, 5.0], [32.0, 6.0, 3.5], [38.0, 2.5, 1.5]])
}

/// The same body with all of its lines straight, and new ones too, as one made from faces is.
pub(super) fn straight(mut b: BodyDrawing) -> BodyDrawing {
    b.lines.iter_mut().for_each(|l| l.straight = true);
    b.plain_lines = true;
    b
}

/// How far the light of a mesh is off its triangles where it is most, in degrees.
pub(super) fn light_off(m: &Mesh) -> f64 {
    let least = mesh_tris(m).zip(m.nrm.view().tris()).filter(|(t, _)| !tri_collapsed(t)).flat_map(|(t, n)| {
        let own = tri_normal(&t);
        n.map(|n| dot(n, &own))
    });
    least.fold(1.0, f64::min).clamp(-1.0, 1.0).acos().to_degrees()
}

/// Its mirror plane, x = 0.
pub(super) fn middle() -> crate::build::hull::symmetry::Symmetry {
    crate::build::hull::symmetry::checked(&Default::default(), "test").unwrap_or_else(|e| panic!("{}", e.message))
}
