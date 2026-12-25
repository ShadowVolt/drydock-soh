// SPDX-License-Identifier: MIT
//! Texel density: how the UVs stored on a face lay its texture on it, against the scale the texture was meant at.
//!
//! The client draws a ship face's surface texture at the UVs stored at its corners, interpolated across each triangle,
//! with nothing projected or rescaled at draw time (OpenShoresMain@5972fc2
//! src/lib/graphics/resources/shaders/Sc.v.glsl:23 and 78; OpenShoresMain@5972fc2 src/lib/graphics/resources/shaders/Sc.f.glsl:44-73 samples texSurface[slot] at them;
//! OpenShoresMain@5972fc2 src/lib/graphics/auglsl.cpp:294-295 copies each vertex's m_Tx and m_Ty into the VAO as they are). So on each triangle
//! the texture is an affine picture of the image: a foot along the face covers so much of the image one way and so much
//! the other. Those two lengths, set against what the image was drawn for (so many feet to a repeat, each way), say
//! whether it is at its scale and whether it is drawn out one way.
//!
//! A seam check can't see this: both faces at an edge can agree along it and still be stretched across it.

// A comparison is written as the original has it: a NaN goes where it went.
#![allow(clippy::neg_cmp_op_on_partial_ord, clippy::needless_range_loop)]

use crate::format::geometry::decode_face_attr;
use crate::format::design::Design;
use crate::format::parts::{part_type_name, Part, PartBody, PartId, StateId};
use crate::js::jsmath::{hypot2, hypot3};
use crate::js::jsnum::{js_max, js_min};
use crate::mesh::Mesh;
use crate::planned::Makers;
use crate::vec3::{sub, Vec2, Vec3};
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

#[derive(Clone)]
pub struct FaceDensity {
    pub part: PartId,
    pub face: u32,
    /// The door's or gear leg's state the face was read in; absent for a part with one mesh.
    pub state: Option<StateId>,
    pub slot: u8,
    /// The texture's scale on the face the way it is laid finest (`major`) and the way it is laid coarsest (`minor`), each against the scale meant: image-feet drawn per foot of the face (1 is the image at its own size, 2 twice as fine, ...
    pub major: f64,
    pub minor: f64,
    /// How far the texture is drawn out one way against the other: the largest major / minor of its triangles (1 is none).
    pub stretch: f64,
    /// The face's area, in square feet.
    pub area: f64,
    /// A point on the face (its first corner).
    pub at: Vec3,
}

pub struct DensityOptions<'a> {
    pub parts: Option<Box<dyn Fn(&Arc<Part>) -> bool + 'a>>,
    /// The size one repeat of a face's image is meant to cover, [across, up] in feet (u's way and v's way); null leaves the face out (a plain image, or a sheet laid at its own scale).
    pub tile_ft: Box<dyn Fn(&DensityOptionsRef) -> Option<Vec2> + 'a>,
}

#[derive(Clone)]
pub struct DensityOptionsRef {
    pub part: Arc<Part>,
    pub face: u32,
    pub state: Option<StateId>,
    pub slot: u8,
}

/// The meshes a part can show: its own, or every state's of a door or a gear leg.
fn meshes_of(p: &Part) -> Vec<(Option<StateId>, &Arc<Mesh>)> {
    let t = part_type_name(p.ty);
    if t.ends_with("Void") || t.starts_with("Path") || t == "Barrier" {
        return Vec::new();
    }
    match &p.body {
        PartBody::List { mesh, .. } | PartBody::Quad { mesh, .. } => vec![(None, mesh)],
        PartBody::State(s) => s.meshes.iter().map(|m| (Some(m.state), &m.mesh)).collect(),
        PartBody::Path(_) => Vec::new(),
    }
}

/// Whether every corner of a face has one UV, or it has no corner: painted flat, not textured.
pub(crate) fn one_uv(m: &Mesh, f: u32) -> bool {
    let mut uvs = m.corners(f).map(|c| m.uv.at(c));
    let Some(first) = uvs.next() else { return true };
    uvs.all(|u| (u[0] - first[0]).abs() < 1e-9 && (u[1] - first[1]).abs() < 1e-9)
}

/// The slot a face is drawn with: 0 when it names none, or can't be read.
pub(crate) fn slot_of(m: &Mesh, f: u32) -> u8 {
    decode_face_attr(m.attr(f)).ok().and_then(|a| a.tex_index).unwrap_or(0)
}

/// Every textured face of the chosen parts, in every state of a door or gear leg, with its texture's scale against the
/// scale meant and its stretch. A face with one UV at every corner (painted flat) isn't textured and is left out, as is
/// a triangle with no area.
pub fn texel_density(d: &Design, opts: &DensityOptions) -> Vec<FaceDensity> {
    let mut out = Vec::new();
    for p in d.parts.iter() {
        if opts.parts.as_ref().is_some_and(|f| !f(p)) {
            continue;
        }
        for (state, m) in meshes_of(p) {
            let pos = m.shape.pos.view();
            for face in 0..m.faces() {
                if one_uv(m, face) {
                    continue;
                }
                let slot = slot_of(m, face);
                let Some(tile) = (opts.tile_ft)(&DensityOptionsRef { part: p.clone(), face, state, slot }) else { continue };
                let (mut major, mut minor, mut stretch, mut area) = (0.0, f64::INFINITY, 1.0, 0.0);
                for t in m.tris(face) {
                    let [a, b, c] = pos.tri(t);
                    let (e1, e2) = (sub(b, a), sub(c, a));
                    // The triangle's own flat axes: x along its first edge, y square to it.
                    let l1 = hypot3(e1[0], e1[1], e1[2]);
                    if !(l1 > 1e-9) {
                        continue;
                    }
                    let x2 = (e2[0] * e1[0] + e2[1] * e1[1] + e2[2] * e1[2]) / l1;
                    let y2 = js_max(0.0, e2[0] * e2[0] + e2[1] * e2[1] + e2[2] * e2[2] - x2 * x2).sqrt();
                    if !(l1 * y2 > 1e-9) {
                        continue;
                    }
                    area += (l1 * y2) / 2.0;
                    // Image-feet per foot: the UV differences along the two edges, times the tile's size, over the edges.
                    let [u0, u1, u2] = [0, 1, 2].map(|k| m.uv.at(3 * t + k));
                    let (du1, dv1) = ((u1[0] - u0[0]) * tile[0], (u1[1] - u0[1]) * tile[1]);
                    let (du2, dv2) = ((u2[0] - u0[0]) * tile[0], (u2[1] - u0[1]) * tile[1]);
                    let (j11, j21) = (du1 / l1, dv1 / l1);
                    let (j12, j22) = ((du2 - j11 * x2) / y2, (dv2 - j21 * x2) / y2);
                    // The two lengths a unit circle on the face is drawn to in the image (the map's singular values).
                    let (e, f2, g, h) = ((j11 + j22) / 2.0, (j11 - j22) / 2.0, (j21 + j12) / 2.0, (j21 - j12) / 2.0);
                    let (q, r) = (hypot2(e, h), hypot2(f2, g));
                    let (hi, lo0) = (q + r, (q - r).abs());
                    let lo = if lo0 < 1e-9 * hi { 0.0 } else { lo0 };
                    major = js_max(major, hi);
                    minor = js_min(minor, lo);
                    stretch = js_max(stretch, if lo > 0.0 { hi / lo } else { f64::INFINITY });
                }
                if area > 0.0 {
                    out.push(FaceDensity { part: p.id, face, state, slot, major, minor, stretch, area, at: *pos.at(m.corners(face).start) });
                }
            }
        }
    }
    out
}
