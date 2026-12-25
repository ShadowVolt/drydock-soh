// SPDX-License-Identifier: MIT
//! UV projections for applyTexture (texture/project.ts): the game's Unwrap by Facing (ported in game_projections.rs), a box
//! projection, and fitting a picture to faces. Each takes faces and gives each face's UVs, corner by corner in triangle
//! order (as setUVs takes them), in plain numbers. UV 1.0 is one repeat of the slot's image; `size_ft` is the feet one
//! repeat covers. box_uv and fit_uv read unmirrored from the face's outside (u runs to the right and v up as one looks at
//! the face); facing_uv lays the texture as the game's own frame does.

use crate::format::clamp::FaceOf;
use crate::format::errors::SohError;
use crate::js::jsnum::{js_max, js_min};
use crate::planned::Makers;
use crate::texture::charts::face_geom;
use crate::texture::game_projections::{check_size, FrameOptions};
use crate::vec3::{cross, dot, length, scale, sub, unit_recip_over, Vec2, Vec3};

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

const Y: Vec3 = [0.0, 1.0, 0.0];
const Z: Vec3 = [0.0, 0.0, 1.0];

/// Which way u and v run on a plane.
struct Basis {
    right: Vec3,
    up: Vec3,
}

/// A plane's two directions for normal `n` (unit): `up` is the first of `axes` that doesn't lie along `n`, as it lies in
/// the plane, and `right` is up x n, so u runs right and v up as one looks at the face from its outside.
fn basis(n: &Vec3, axes: &[Vec3]) -> Basis {
    for a in axes {
        // The axis as it lies in the plane; none when it is along the normal.
        let flat = sub(a, &scale(n, dot(a, n)));
        if let Some(up) = unit_recip_over(&flat, length(&flat), 1e-9) {
            return Basis { right: cross(&up, n), up };
        }
    }
    Basis { right: [1.0, 0.0, 0.0], up: Y }
}

/// Each corner of a face, triangle by triangle, as [p·right, p·up] / size.
fn project((m, f): FaceOf<'_>, b: &Basis, size: f64) -> Vec<Vec2> {
    m.shape.pos.view().iter_of(m.corners(f)).map(|p| [dot(p, &b.right) / size, dot(p, &b.up) / size]).collect()
}

/// Unwrap by Facing, ported number for number (texture/game_projections.rs facing_frame_uv, from OpenShoresMain@1c4a45c
/// src/lib/math/auscface.cpp:5918-5990): faces grouped by facing (within `angle_tol_deg`, the dialog's 2 degrees, of the
/// first face not done), each group on its reference face's plane through the design's origin, its v following grid axis
/// `align_axis` (the dialog's grid Y, OpenShoresMain@1c4a45c
/// src/lib/designer/spacecraft/appearance/ausctextureunwrapdlg.cpp:56-61), so the texture reads as the game's own Unwrap
/// by Facing lays it. `grid` is the designer's grid plane (grid coordinates to the design's); left out, the design's own
/// axes and origin.
pub fn facing_uv(faces: &[FaceOf<'_>], size_ft: f64, o: &FrameOptions) -> Result<Vec<Vec<Vec2>>, SohError> {
    check_size("facingUV", size_ft)?;
    o.frame_uv(faces, size_ft, o.angle_tol_deg.unwrap_or(2.0))
}

/// A box projection: each face onto the design plane facing nearest its normal, through the origin, `size_ft` feet a
/// repeat; v runs up (design z) on a wall and forward (design y) on a floor or ceiling.
pub fn box_uv(faces: &[FaceOf<'_>], size_ft: f64) -> Result<Vec<Vec<Vec2>>, SohError> {
    check_size("boxUV", size_ft)?;
    let lay = |f: &FaceOf<'_>| {
        let n = face_geom(*f).normal;
        let k = (1..3).fold(0, |best, a| if n[a].abs() > n[best].abs() { a } else { best });
        let mut side = [0.0; 3];
        side[k] = if n[k] < 0.0 { -1.0 } else { 1.0 };
        project(*f, &basis(&side, &[if k == 2 { Y } else { Z }]), size_ft)
    };
    Ok(faces.iter().map(lay).collect())
}

/// A picture fitted to faces: their area-weighted plane (v up the design's z as it lies in the plane, or forward along y
/// on a floor or ceiling), and the image, aspect `w / h` kept, scaled to cover the faces' bounds there and centered;
/// what overhangs is cropped (Surface A plan, Defaults: "fit for pictures"). Every UV lies in 0-1, and a panel of the
/// image's own aspect shows all of it.
pub fn fit_uv(faces: &[FaceOf<'_>], w: f64, h: f64) -> Result<Vec<Vec<Vec2>>, SohError> {
    if !(w > 0.0 && h > 0.0) {
        return Err(SohError::new("fitUV: the image size is two numbers above 0"));
    }
    let unit = |v: &Vec3| unit_recip_over(v, length(v), 1e-9);
    let mut sum = [0.0; 3];
    for f in faces {
        let g = face_geom(*f);
        if let Some(n) = unit(&g.normal) {
            for k in 0..3 {
                sum[k] += n[k] * g.area;
            }
        }
    }
    let n = unit(&sum).unwrap_or([0.0, -1.0, 0.0]);
    let b = basis(&n, if n[2].abs() > 0.9 { &[Y] } else { &[Z, Y] });
    let mut flat: Vec<Vec<Vec2>> = faces.iter().map(|f| project(*f, &b, 1.0)).collect();
    if flat.iter().all(|f| f.is_empty()) {
        return Ok(flat);
    }
    let over = |k: usize, start: f64, pick: fn(f64, f64) -> f64| flat.iter().flatten().fold(start, |m, p| pick(m, p[k]));
    let (x0, x1) = (over(0, f64::INFINITY, js_min), over(0, f64::NEG_INFINITY, js_max));
    let (y0, y1) = (over(1, f64::INFINITY, js_min), over(1, f64::NEG_INFINITY, js_max));
    // No width, or none that is a number, goes for a hair.
    let some = |x: f64| if x == 0.0 || x.is_nan() { 1e-9 } else { x };
    let (bw, bh) = (some(x1 - x0), some(y1 - y0));
    let aspect = w / h;
    // Covered: the image's width on the faces is the bounds' when they are wider than the image, else their height times
    // its aspect.
    let iw = if bw / bh > aspect { bw } else { bh * aspect };
    let ih = iw / aspect;
    let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let within = |v: f64| js_min(1.0, js_max(0.0, v));
    for p in flat.iter_mut().flatten() {
        *p = [within((p[0] - cx) / iw + 0.5), within((p[1] - cy) / ih + 0.5)];
    }
    Ok(flat)
}
