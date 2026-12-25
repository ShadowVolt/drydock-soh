// SPDX-License-Identifier: MIT
//! Points, directions and moves across a mirror plane, and values found by where they are (build/hull/mirror.ts).

use crate::build::hull::kernel::SNAP_FT;
use crate::js::jsnum::js_max;
use crate::model::index::QuickMap;
use crate::model::mat4::{identity, multiply};
use crate::companion::Axis;
use crate::model::mat4::Mat4;
use crate::planned::Makers;
use crate::vec3::Vec3;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// A part's mirror plane, square to `axis` at `at` feet, and the half kept (the companion's live symmetry entry).
#[derive(Clone)]
pub struct MirrorPlane {
    pub axis: Axis,
    pub at: f64,
    /// The positive side.
    pub keep: bool,
}

#[derive(Clone)]
pub struct MirrorPointS {
    pub axis: Axis,
    pub at: f64,
}

#[derive(Clone)]
pub struct MirrorMatrixS {
    pub axis: Axis,
    pub at: f64,
}

/// Values by where they are, to find the one near a place. A place has any number of coordinates.
pub struct PointLookup<T> {
    tol_ft: f64,
    cells: QuickMap<(i64, i64, i64), Vec<u32>>,
    at: Vec<Vec<f64>>,
    values: Vec<T>,
    first: bool,
}

impl<T> PointLookup<T> {
    /// `first`: the first entry near enough, and not the nearest.
    pub fn new(entries: Vec<(Vec<f64>, T)>, tol_ft: f64, first: bool) -> PointLookup<T> {
        assert!(tol_ft.is_finite() && tol_ft > 0.0, "PointLookup: tolFt must be feet above 0");
        let mut out = PointLookup { tol_ft, cells: QuickMap::default(), at: Vec::with_capacity(entries.len()), values: Vec::with_capacity(entries.len()), first };
        for (i, (at, value)) in entries.into_iter().enumerate() {
            assert!(at.len() == 3 && at.iter().all(|x| x.is_finite()), "PointLookup: entries[{i}].at must be a point [x, y, z] of finite numbers");
            let cell = out.cell(&at);
            out.cells.entry(cell).or_default().push(i as u32);
            out.at.push(at);
            out.values.push(value);
        }
        out
    }

    pub fn near(&self, p: &[f64]) -> Option<&T> {
        let (x, y, z) = self.cell(p);
        let mut best: Option<(u32, f64)> = None;
        for step in 0..27 {
            let cell = (x.saturating_add(step / 9 - 1), y.saturating_add(step / 3 % 3 - 1), z.saturating_add(step % 3 - 1));
            for &i in self.cells.get(&cell).into_iter().flatten() {
                let q = &self.at[i as usize];
                let d = js_max(js_max((q[0] - p[0]).abs(), (q[1] - p[1]).abs()), (q[2] - p[2]).abs());
                if d > self.tol_ft {
                    continue;
                }
                let better = |(b, bd): (u32, f64)| if self.first { i < b } else { d < bd || (d == bd && i < b) };
                if best.is_none_or(better) {
                    best = Some((i, d));
                }
            }
        }
        best.map(|(i, _)| &self.values[i as usize])
    }

    fn cell(&self, p: &[f64]) -> (i64, i64, i64) {
        let c = |x: f64| (x / self.tol_ft).floor() as i64;
        (c(p[0]), c(p[1]), c(p[2]))
    }
}

/// Which side of the plane `p` is on: 1 the kept half, -1 the far half, 0 the seam (within `tolFt` of the plane). (`tol_ft` is SNAP_FT when left out.)
pub fn side_of_plane(p: &[f64], s: &MirrorPlane, tol_ft: Option<f64>) -> f64 {
    let tol = tol_ft.unwrap_or(SNAP_FT);
    let d = (p[s.axis as usize] - s.at) * if s.keep { 1.0 } else { -1.0 };
    if d > tol {
        1.0
    } else if d < -tol {
        -1.0
    } else {
        0.0
    }
}

/// `p` mirrored across the plane.
pub fn mirror_point(p: &[f64], s: &MirrorPointS) -> Vec3 {
    let mut out = [p[0], p[1], p[2]];
    let k = s.axis as usize;
    out[k] = 2.0 * s.at - out[k];
    out
}

/// A direction mirrored across a plane square to `axis`: its part along the axis turned round.
pub fn mirror_direction(v: &[f64], axis: Axis) -> Vec3 {
    let mut out = [v[0], v[1], v[2]];
    out[axis as usize] = -out[axis as usize];
    out
}

/// S·M·S, with S the mirror across the plane: the move `m` as seen in the mirror.
pub fn mirror_matrix(m: &Mat4, s: &MirrorMatrixS) -> Mat4 {
    let k = s.axis as usize;
    let mut mirror = identity();
    mirror[5 * k] = -1.0;
    mirror[4 * k + 3] = 2.0 * s.at;
    multiply(&mirror, &multiply(m, &mirror))
}
