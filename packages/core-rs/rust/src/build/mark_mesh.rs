// SPDX-License-Identifier: MIT
//! The faces of marks, decals and copies of the hull (job 3): pieces of a surface lifted off it. Units are feet.
//!
//! **Lifted as one skin.** A piece moved out along its own normal alone would part from its neighbor at every bend. So each corner goes
//! out along the middle of the normals of all the pieces that meet there, far enough that it clears each of them by the whole lift.
//!
//! **Normals** are given by who makes the pieces, the hull's own where the mark is to be lit as the hull is. Each is held against the face
//! as it lies once it is lifted, and where the two don't agree the face's own takes its place.

use crate::build::hull::kernel::Corner;
use crate::build::mark_fit::{from_polygon, unit, Frame, Rect};
use crate::format::binary::QColor;
use crate::format::errors::SohError;
use crate::format::geometry::{encode_face_attr, FaceAttr};
use crate::js::jsnum::fround;
use crate::mesh::{Mesh, MeshBuilder};
use crate::model::index::{Box3, BoxTree};
use crate::texture::decal::MARKING_OPACITY;
use crate::vec3::{add, add_scaled, box_of, cross, dot, length, newell, scale, sub, Bounds, Vec2, Vec3};
use std::collections::BTreeMap;
use std::sync::Arc;

/// A flat convex piece of a surface.
pub(super) struct Bit {
    /// Counter-clockwise as seen from outside, on the surface.
    pub corners: Vec<Corner>,
    /// Outward, of length 1.
    pub n: Vec3,
    pub attr: Vec<u8>,
    /// Pieces of one number are one face.
    pub face: u64,
}

/// Pieces that meet in a point within this share it.
const SAME_FT: f64 = 1e-4;
/// A triangle smaller than this is left out, as nobody sees it and its normal means nothing.
const SLIVER_FT2: f64 = 1e-7;
/// A corner between pieces that lean far apart goes out no more than this many lifts.
const MOST_LIFTS: f64 = 1.5;

/// A color of 0 to 255 as a face's paint, solid.
pub(super) fn paint_of(c: [u8; 3]) -> QColor {
    let [r, g, b] = c.map(|x| u16::from(x) * 0x101);
    QColor { spec: 1, a: 0xffff, r, g, b, pad: 0 }
}

/// The attributes of a mark's or a decal's face. Its slot comes with its texture.
pub(super) fn decal_attr(paint: Option<[u8; 3]>) -> Vec<u8> {
    encode_face_attr(&FaceAttr { opacity: Some(MARKING_OPACITY as f32), paint: paint.map(paint_of), ..FaceAttr::default() })
}

/// The pieces `lift` off their surface, as one mesh.
pub(super) fn lifted(bits: &[Bit], lift: f64) -> Result<Arc<Mesh>, SohError> {
    let around = |p: &[Vec3], by: f64| box_of(p).map_or(Box3::EVERYTHING, |b| Box3::around(&Bounds { min: b.min.map(|x| x - by), max: b.max.map(|x| x + by) }));
    let polys: Vec<Vec<Vec3>> = bits.iter().map(|b| b.corners.iter().map(|c| c.pos).collect()).collect();
    let tree = BoxTree::new(polys.iter().enumerate().map(|(i, p)| (around(p, SAME_FT), i as u32)).collect());
    let mut near = vec![];
    let mut out_of = |p: &Vec3, n: &Vec3| -> Vec3 {
        tree.meeting(&around(std::slice::from_ref(p), 0.0), &mut near);
        // Each way once, so that a surface cut into many pieces on one side doesn't pull the corner over.
        let mut ways: Vec<Vec3> = vec![*n];
        for i in near.iter().map(|i| *i as usize) {
            let m = &bits[i].n;
            if dot(m, n) > 0.1 && ways.iter().all(|w| dot(w, m) < 1.0 - 1e-9) && from_polygon(p, &polys[i]) <= SAME_FT {
                ways.push(*m);
            }
        }
        let way = unit(&ways.iter().fold([0.0; 3], |s, w| add(&s, w))).unwrap_or(*n);
        let least = ways.iter().fold(1.0, |a: f64, w| a.min(dot(&way, w))).max(1.0 / MOST_LIFTS);
        add_scaled(p, &way, lift / least)
    };
    let mut out = MeshBuilder::new(bits.len() * 2, bits.len() * 2);
    let mut made: BTreeMap<u64, Vec<u32>> = BTreeMap::new();
    for b in bits {
        let at: Vec<Vec3> = b.corners.iter().map(|c| out_of(&c.pos, &b.n)).collect();
        for k in 1..at.len().saturating_sub(1) {
            let tri = [0, k, k + 1];
            let c = cross(&sub(&at[k], &at[0]), &sub(&at[k + 1], &at[0]));
            let Some(own) = unit(&c).filter(|_| length(&c) / 2.0 >= SLIVER_FT2) else { continue };
            if dot(&own, &b.n) < 0.5 {
                return Err(SohError::new("a face would turn over when it is lifted off the hull"));
            }
            // Stored clockwise as seen from outside, as the game has it.
            for i in [tri[0], tri[2], tri[1]] {
                let c = &b.corners[i];
                let n = unit(&c.normal).filter(|n| dot(n, &own) > 0.5).unwrap_or(own);
                out.corner(at[i], n, c.uv.map(fround), &c.extra);
            }
            made.entry(b.face).or_default().push(out.face(1, &b.attr, &[], None));
        }
    }
    if made.is_empty() {
        return Err(SohError::new("nothing of the surface is wide enough to make a face of"));
    }
    for faces in made.into_values().filter(|f| f.len() > 1) {
        out.one_face(faces);
    }
    Ok(out.finish(None))
}

/// One flat face of four corners over `r`, `lift` off the plane of `f`, with the UVs `uv` gives for a point of the frame.
pub(super) fn quad(f: &Frame, r: &Rect, lift: f64, uv: &dyn Fn(Vec2) -> Vec2, attr: &[u8]) -> Result<Arc<Mesh>, SohError> {
    let flat = r.corners();
    let at = flat.map(|c| f.from(&[c[0], c[1], lift]));
    // Counter-clockwise from outside, so its own normal is the way out.
    let mid = scale(&at.iter().fold([0.0; 3], |s, p| add(&s, p)), 0.25);
    let n = unit(&newell(&at.map(|p| sub(&p, &mid)))).filter(|n| dot(n, &f.n) > 0.999).ok_or_else(|| SohError::new("it is too small to make a face of"))?;
    let mut out = MeshBuilder::new(2, 1);
    // The game's quad: corners A, B, C, then C, D, A, clockwise as seen from outside (format/build.rs box_faces).
    for i in [0, 3, 2, 2, 1, 0] {
        out.corner(at[i], n, uv(flat[i]).map(fround), &[0]);
    }
    out.face(2, attr, &[], None);
    Ok(out.finish(None))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two pieces that meet at a bend of 20 degrees: lifted, they still share the edge, clear of both by the lift.
    #[test]
    fn a_bend_doesnt_open_when_it_is_lifted() {
        let (s, c) = 20f64.to_radians().sin_cos();
        let corner = |pos: Vec3, normal: Vec3| Corner { pos, uv: [0.0; 2], normal, extra: vec![0] };
        let (a, b): (Vec3, Vec3) = ([0.0, 0.0, 1.0], [s, 0.0, c]);
        let bits = [
            Bit { corners: [[-1.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 1.0, 0.0], [-1.0, 1.0, 0.0]].map(|p| corner(p, a)).to_vec(), n: a, attr: vec![0], face: 0 },
            Bit { corners: [[0.0, 0.0, 0.0], [c, 0.0, -s], [c, 1.0, -s], [0.0, 1.0, 0.0]].map(|p| corner(p, b)).to_vec(), n: b, attr: vec![0], face: 1 },
        ];
        let m = lifted(&bits, 0.03).unwrap();
        let pos = m.shape.pos.view();
        let edge: Vec<&Vec3> = pos.iter().filter(|p| p[0].abs() < 0.1).collect();
        assert!(edge.len() >= 4 && edge.iter().all(|p| (p[0] - edge[0][0]).abs() < 1e-12 && (p[2] - edge[0][2]).abs() < 1e-12));
        assert!((dot(edge[0], &a) - 0.03).abs() < 1e-9 && (edge[0][0] * b[0] + edge[0][2] * b[2] - 0.03).abs() < 1e-9);
        assert_eq!(m.groups.as_ref().map(|g| g.of.to_vec()), Some(vec![0, 0, 2, 2]));
    }
}
