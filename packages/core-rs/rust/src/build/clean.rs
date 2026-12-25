// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! Cleaning the geometry Drydock makes, before it reaches a design: degenerate triangles dropped, bent quads split,
//! corner normals turned to the side their face faces. Only geometry Drydock makes from scratch goes through this: the
//! shape builders, `mesh`, and the mesh importer, which builds its faces anew from a mesh file. Geometry Drydock didn't
//! make is never cleaned silently.

use crate::geometry::rasterise::{fuzzy_zero, tri_collapsed, tri_normal, Tri};
use crate::mesh::{Mesh, MeshBuilder};
use crate::planned::Makers;
use crate::vec3::{dot, sub, Vec3};
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// What cleanFaces did.
#[derive(Clone)]
pub struct Cleaned {
    /// The faces kept, in their order; the same mesh as came in when nothing happened to any.
    pub faces: Arc<Mesh>,
    /// Degenerate triangles dropped (a tri face, a quad's half, a polygon's triangle).
    pub dropped: f64,
    /// Quads that weren't flat, each now two tri faces.
    pub split_quads: f64,
    /// Corner normals negated because they pointed against their face's facing.
    pub flipped_normals: f64,
    /// Corner normals of zero length, each replaced with its triangle's own normal.
    pub zero_normals: f64,
}

/// What is done to one corner's normal.
enum Fix {
    Keep,
    /// It had no length: its triangle's own.
    Own,
    /// It points against its face: negated.
    Flip,
}

fn fix_of(n: &Vec3, facing: &Vec3) -> Fix {
    if n[0] == 0.0 && n[1] == 0.0 && n[2] == 0.0 {
        Fix::Own
    } else if dot(n, facing) < 0.0 {
        Fix::Flip
    } else {
        Fix::Keep
    }
}

/// The faces being kept: `run` is the first of the whole ones not copied yet. With no builder nothing has changed.
struct Out<'a> {
    m: &'a Arc<Mesh>,
    b: Option<MeshBuilder>,
    run: u32,
    flipped: f64,
    zero: f64,
}

impl Out<'_> {
    /// The builder, with every whole face before `f` in it; the next whole run starts after `f`.
    fn at(&mut self, f: u32) -> &mut MeshBuilder {
        let m = self.m;
        let b = self.b.get_or_insert_with(|| MeshBuilder::new(m.corners_len() / 3, m.faces() as usize));
        if self.run < f {
            b.copy_faces(m, self.run..f);
        }
        self.run = f + 1;
        b
    }

    /// A new face of kind `kind` from `tris` of face `f`, its normals put right (geometry/normals.ts faceFacing: the
    /// facing is the first triangle's, none being degenerate here).
    fn put(&mut self, f: u32, kind: u8, tris: impl Iterator<Item = u32>, facing: &Vec3) {
        let m = self.m;
        let (mut flipped, mut zero) = (0.0, 0.0);
        let b = self.at(f);
        let (pos, nrm) = (m.shape.pos.view(), m.nrm.view());
        for t in tris {
            let mut own = None;
            for c in t * 3..t * 3 + 3 {
                let n = nrm.at(c);
                let n = match fix_of(n, facing) {
                    Fix::Keep => *n,
                    Fix::Own => {
                        zero += 1.0;
                        own.get_or_insert_with(|| tri_normal(&pos.tri(t).map(|p| *p))).map(|x| x + 0.0)
                    }
                    Fix::Flip => {
                        flipped += 1.0;
                        n.map(|x| -x + 0.0)
                    }
                };
                b.corner(*pos.at(c), n, m.uv.at(c), m.trailer(c));
            }
        }
        b.face(kind, m.attr(f), if kind == 1 { &[] } else { m.face_edges(f) }, m.hint(f));
        self.flipped += flipped;
        self.zero += zero;
    }

    /// The last `n` faces are what is left of face `f`: they stand where it stood, and it takes nothing from its group.
    fn stand(&mut self, f: u32, n: u32) {
        if let Some(b) = &mut self.b {
            b.pieces_in(b.faces() - n..b.faces(), self.m, f);
        }
    }
}

/// The faces cleaned for the game, in their order:
/// - degenerate triangles (AuScTri::Collapsed, `tri_collapsed`) are dropped. A tri face goes; a quad with one bad half
///   keeps the other as a tri face (the half the game draws: AuScFaceQuad::Triangles, OpenShoresMain@1c4a45c
///   src/lib/math/auscface.cpp:2952-2996) and goes when both are bad; a polygon loses that triangle (its outline edges
///   stay) and goes when it has none left;
/// - a quad that isn't flat to FUZZ (AuScFaceQuad::IsPlane, OpenShoresMain@1c4a45c src/lib/math/auscface.cpp:2881-2889)
///   becomes its two triangles as tri faces, as stored, since the game would draw a 4-triangle fan;
/// - a corner normal of zero length becomes its triangle's own normal (a choice);
/// - any other corner normal with a dot below 0 against its face's facing is negated. The winding is the truth, so
///   corners are never reordered.
///
/// Attribute bytes, UVs, vertex trailers and mapping hints go with their faces.
pub fn clean_faces(faces: &Arc<Mesh>) -> Cleaned {
    let m = faces;
    let mut out = Out { m, b: None, run: 0, flipped: 0.0, zero: 0.0 };
    let (mut dropped, mut split_quads) = (0.0, 0.0);
    let (pos, nrm) = (m.shape.pos.view(), m.nrm.view());
    let tri = |t: u32| -> Tri { pos.tri(t).map(|p| *p) };
    let bad = |t: u32| tri_collapsed(&tri(t));
    for f in 0..m.faces() {
        let r = m.tris(f);
        let n_bad = r.clone().filter(|t| bad(*t)).count();
        dropped += n_bad as f64;
        if n_bad == r.len() {
            out.at(f);
            out.stand(f, 0);
            continue;
        }
        let kind = m.kind(f);
        if n_bad > 0 {
            let first = r.clone().find(|t| !bad(*t)).unwrap_or(r.start);
            let kind = if kind == 2 { 1 } else { kind };
            out.put(f, kind, r.filter(|t| !bad(*t)), &tri_normal(&tri(first)));
            out.stand(f, 1);
            continue;
        }
        let facing = tri_normal(&tri(r.start));
        // IsPlane: Tri2's V1, the corner not shared, within FUZZ of Tri1's plane through its V0.
        if kind == 2 && !fuzzy_zero(dot(&sub(pos.at(r.start * 3 + 4), pos.at(r.start * 3)), &facing)) {
            split_quads += 1.0;
            out.put(f, 1, std::iter::once(r.start), &facing);
            out.put(f, 1, std::iter::once(r.start + 1), &tri_normal(&tri(r.start + 1)));
            out.stand(f, 2);
            continue;
        }
        if nrm.iter_of(m.corners(f)).any(|n| !matches!(fix_of(n, &facing), Fix::Keep)) {
            out.put(f, kind, r, &facing);
            out.stand(f, 1);
        }
    }
    let faces = if out.b.is_none() {
        m.clone()
    } else {
        out.at(m.faces());
        out.b.map_or_else(|| m.clone(), |b| b.finish(Some(m)))
    };
    Cleaned { faces, dropped, split_quads, flipped_normals: out.flipped, zero_normals: out.zero }
}
