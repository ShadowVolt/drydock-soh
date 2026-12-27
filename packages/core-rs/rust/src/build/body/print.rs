// SPDX-License-Identifier: MIT
//! The print of a part's faces: a few numbers that say which faces they are, and nothing of the rules that made them. A body has one (companion/body.rs `Print`), and so
//! does a form (companion/drawings.rs `FormPrint`).
//!
//! - **They are of the surface:** its area, its first and second moments, and the volume in it. So it doesn't count how it is parted into triangles, nor what it wears, and a
//!   corner that somebody moved, a face that is gone or one turned over does.
//! - **A form's has three more,** how many triangles there are, how many of them are joined to another in one face, and the length of all their edges: a line that was cut
//!   into it by hand leaves the surface as it was, and one along an edge inside a face leaves the triangles too.
//! - **They are taken in the part's own frame,** about the middle of its points and in shares of its size. So one that was moved, turned, mirrored or scaled whole has the
//!   print it had, by an older Drydock too, and so has a linked copy.

use crate::companion::body::{BodyDrawing, PRINT};
use crate::companion::drawings::{FormDrawing, FormPrint};
use crate::mesh::Mesh;
use crate::model::mat4::{apply_point, determinant3, invert_affine, Mat4};
use crate::vec3::{add, box_of, cross, distance, dot, length, scale, sub, Vec3};

/// So little do the numbers differ by the rounding of moves and of holes that were closed. A square foot that went a hundredth of a foot on a hull of 100 ft is more.
const SAME: f64 = 1e-8;
/// A form's are held to less, as what they pass isn't looked at again: a square foot that went a hundredth of a foot on a hull of 1,000 ft is more. Where a closed hole
/// differs by more than that, the form is made again and compared, which is only slower.
const SAME_FORM: f64 = 1e-12;
/// A small form is as far from the ship's middle as a large one, and its corners are rounded by as many feet.
const ROUNDED_FT: f64 = 1e-10;

/// What is measured of some faces.
struct Measured {
    surface: [f64; PRINT],
    /// The length of the edges of all triangles, in the part's own feet.
    edges: f64,
    /// The size that the surface is in shares of.
    long: f64,
}

/// `points`: those that the part is drawn with, in its own frame, and `frame` from there to the ship. None for points that are all in one place.
fn measured<'a>(points: impl Iterator<Item = &'a Vec3>, frame: &Mat4, faces: &Mesh) -> Option<Measured> {
    let own = box_of(points)?;
    let (middle, long) = (scale(&add(&own.min, &own.max), 0.5), distance(&own.min, &own.max));
    let back = invert_affine(frame).ok().filter(|_| long > 0.0)?;
    let (mut out, mut edges) = ([0.0; PRINT], 0.0);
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
        edges += distance(&t[0], &t[1]) + distance(&t[1], &t[2]) + distance(&t[2], &t[0]);
    }
    // A mirrored part has its triangles turned over, so that they look outward still.
    if determinant3(frame) < 0.0 {
        out[10] = -out[10];
    }
    let edges = edges * long;
    (edges.is_finite() && out.iter().all(|x| x.is_finite())).then(|| Measured { surface: out.map(|x| x + 0.0), edges, long })
}

/// The print of `faces`, a part's with the holes of its doors and windows closed. `b`: its net, as this part has it. None for a net that is all in one place.
pub(super) fn print(b: &BodyDrawing, faces: &Mesh) -> Option<[f64; PRINT]> {
    measured(b.points.iter().map(|p| &p.at), &b.frame, faces).map(|m| m.surface)
}

pub(super) fn same(a: &[f64; PRINT], b: &[f64; PRINT]) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() <= SAME)
}

fn of_form(f: &FormDrawing, faces: &Mesh) -> Option<Measured> {
    measured(f.sections.iter().flat_map(|s| &s.places), &f.frame, faces)
}

fn triangles(m: &Mesh) -> u32 {
    (m.corners_len() / 3) as u32
}

/// How many triangles fewer it would take with one for each face: a line cut through a face makes it two.
fn joined(m: &Mesh) -> u32 {
    let faces = (0..m.faces()).filter(|f| m.group_of(*f) == *f).count() as u32;
    triangles(m).saturating_sub(faces)
}

/// The print of a form's faces, with its holes closed. `f`: the form as this part has it.
pub(crate) fn form_print(f: &FormDrawing, faces: &Mesh) -> FormPrint {
    of_form(f, faces).map_or(FormPrint::None, |m| FormPrint::Of { surface: m.surface, triangles: triangles(faces), joined: joined(faces), edges: m.edges })
}

/// Whether `faces` are still those that the form had its print from.
pub(crate) fn has_form_print(f: &FormDrawing, faces: &Mesh) -> bool {
    let FormPrint::Of { surface, triangles: many, joined: inside, edges } = &f.print else { return false };
    if triangles(faces) != *many || joined(faces) != *inside {
        return false;
    }
    let Some(now) = of_form(f, faces) else { return false };
    let off = SAME_FORM.max(ROUNDED_FT / now.long);
    now.surface.iter().zip(surface).all(|(x, y)| (x - y).abs() <= off) && (now.edges - edges).abs() <= off * now.edges
}
