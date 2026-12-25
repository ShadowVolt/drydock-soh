// SPDX-License-Identifier: MIT
//! The print of a body's faces (companion/body.rs `Print`): a few numbers that say which surface they are, and nothing of the rules that made them.
//!
//! - **They are of the surface:** its area, its first and second moments, and the volume in it. So it doesn't count how it is parted into triangles, nor what it wears, and a
//!   corner that somebody moved, a face that is gone or one turned over does.
//! - **They are taken in the body's own frame,** about the middle of its points and in shares of its size. So one that was moved, turned, mirrored or scaled whole has the
//!   print it had, by an older Drydock too, and so has a linked copy.

use crate::companion::body::{BodyDrawing, PRINT};
use crate::mesh::Mesh;
use crate::model::mat4::{apply_point, determinant3, invert_affine};
use crate::vec3::{add, box_of, cross, distance, dot, length, scale, sub, Vec3};

/// So little do the numbers differ by the rounding of moves and of holes that were closed. A square foot that went a hundredth of a foot on a hull of 100 ft is more.
const SAME: f64 = 1e-8;

/// The print of `faces`, a part's with the holes of its doors and windows closed. `b`: its net, as this part has it. None for a net that is all in one place.
pub(super) fn print(b: &BodyDrawing, faces: &Mesh) -> Option<[f64; PRINT]> {
    let own = box_of(b.points.iter().map(|p| &p.at))?;
    let (middle, long) = (scale(&add(&own.min, &own.max), 0.5), distance(&own.min, &own.max));
    let back = invert_affine(&b.frame).ok().filter(|_| long > 0.0)?;
    let mut out = [0.0; PRINT];
    for t in faces.shape.pos.view().tris() {
        let t: [Vec3; 3] = t.map(|p| scale(&sub(&apply_point(&back, p), &middle), 1.0 / long));
        let n = cross(&sub(&t[2], &t[0]), &sub(&t[1], &t[0]));
        let (area, sum) = (length(&n) / 2.0, add(&add(&t[0], &t[1]), &t[2]));
        out[0] += area;
        (0..3).for_each(|k| out[1 + k] += area * sum[k] / 3.0);
        for (at, [i, j]) in [[0, 0], [1, 1], [2, 2], [0, 1], [1, 2], [2, 0]].into_iter().enumerate() {
            out[4 + at] += area / 12.0 * (sum[i] * sum[j] + t.iter().map(|p| p[i] * p[j]).sum::<f64>());
        }
        out[10] += dot(&t[0], &n) / 6.0;
    }
    // A mirrored part has its triangles turned over, so that they look outward still.
    if determinant3(&b.frame) < 0.0 {
        out[10] = -out[10];
    }
    out.iter().all(|x| x.is_finite()).then(|| out.map(|x| x + 0.0))
}

pub(super) fn same(a: &[f64; PRINT], b: &[f64; PRINT]) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() <= SAME)
}
