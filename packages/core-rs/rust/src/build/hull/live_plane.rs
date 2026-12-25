// SPDX-License-Identifier: MIT
//! Where live symmetry puts a part's plane when it is turned on, and which half it keeps (build/hull/live-plane.ts). A part
//! across the ship's centerline keeps the centerline (a hull whose halves differ is still mirrored about it); a part wholly
//! to one side mirrors about the middle of its own box. The kept half holds more of the part's area.

#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::build::hull::kernel::SNAP_FT;
use crate::build::hull::mirror::MirrorPlane;
use crate::companion::Axis;
use crate::js::jsmath::hypot3;
use crate::js::jsnum::{js_max, js_min};
use crate::mesh::Mesh;
use crate::planned::Makers;
use crate::vec3::{cross, sub, Vec3};
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// Twice a triangle's area.
fn area2(a: &Vec3, b: &Vec3, c: &Vec3) -> f64 {
    let n = cross(&sub(b, a), &sub(c, a));
    hypot3(n[0], n[1], n[2])
}

/// Whether the positive side of the plane `axis` = `at` holds more of the part's area, each triangle counted on the side its center lies on (none for a center within SNAP_FT of the plane); a tie is the positive side's.
pub fn kept_side(faces: &Arc<Mesh>, axis: Axis, at: f64) -> bool {
    let a = axis as usize;
    let (mut pos, mut neg) = (0.0, 0.0);
    for [p, q, r] in faces.shape.pos.view().tris() {
        let center = (p[a] + q[a] + r[a]) / 3.0 - at;
        if center.abs() <= SNAP_FT {
            continue;
        }
        *(if center > 0.0 { &mut pos } else { &mut neg }) += area2(p, q, r);
    }
    !(neg > pos)
}

/// Where the plane square to `axis` goes: 0 for a part across the ship's centerline on that axis (or whose middle is within SNAP_FT of it), so a centerline hull whose halves differ keeps the centerline. A part wholly on one side gets the middle of its box on that axis, so a side part keeps its own plane when moved.
pub fn plane_at(faces: &Arc<Mesh>, axis: Axis) -> f64 {
    let a = axis as usize;
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for p in faces.shape.pos.view().iter() {
        lo = js_min(lo, p[a]);
        hi = js_max(hi, p[a]);
    }
    if !(lo <= hi) || (lo < -SNAP_FT && hi > SNAP_FT) {
        return 0.0;
    }
    let mid = (lo + hi) / 2.0;
    if mid.abs() <= SNAP_FT { 0.0 } else { mid }
}

/// The plane live symmetry takes on a part of `faces` square to `axis`: where planeAt puts it, keeping keptSide's half.
pub fn live_plane_for(faces: &Arc<Mesh>, axis: &Axis) -> MirrorPlane {
    let at = plane_at(faces, *axis);
    MirrorPlane { axis: *axis, at, keep: kept_side(faces, *axis, at) }
}
