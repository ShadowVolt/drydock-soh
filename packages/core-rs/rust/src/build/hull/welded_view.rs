// SPDX-License-Identifier: MIT
//! A mesh as the hull tools and the page's edit mode take it apart (build/hull/welded-view.ts), kept with the mesh, so a
//! row of questions about one mesh welds it once.

use crate::build::hull::elements::ElementsMemo;
use crate::build::hull::faces::Faces;
use crate::build::hull::kernel::{edge_uses, to_mesh, EdgeUses, HullMesh};
use crate::build::hull::on_edges::OnEdge;
use crate::build::hull::quads::{quad_faces, quad_pairs};
use crate::mesh::Mesh;
use crate::planned::Makers;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// A mesh as the hull tools take it apart, kept on the mesh it was made of (`MeshMemo`).
pub struct WeldedView {
    pub m: HullMesh,
    /// The two halves of each bent or flat quad that is a face, by triangle, both ways (quads.rs `quad_faces`).
    pub pairs: HashMap<u32, u32>,
    /// The triangles at each edge, by the edge's two points, the lower first.
    pub uses: EdgeUses,
    /// What elements.rs makes of it.
    pub(crate) elements: ElementsMemo,
    /// Its faces, with their outlines (faces.rs `faces_of`).
    pub(crate) faces: OnceLock<Faces>,
    /// The corners that lie on a neighbor's edge without being joined to it (on_edges.rs).
    pub(crate) on_edges: OnceLock<Vec<OnEdge>>,
}

/// The mesh's welded view, made when first asked. What a tool derives from it is its own field beside it in `MeshMemo`.
pub fn welded_view(m: &Arc<Mesh>) -> &WeldedView {
    m.memo.get_or_init(Box::default).welded.get_or_init(|| new_view(m))
}

fn new_view(m: &Arc<Mesh>) -> WeldedView {
    WeldedView::of(to_mesh(m))
}

impl WeldedView {
    /// The view of a mesh in the middle of an edit, which nobody keeps. Its faces' and groups' numbers have to be as `to_mesh` gives them.
    pub(crate) fn of(m: HullMesh) -> WeldedView {
        WeldedView { pairs: quad_faces(&m, &quad_pairs(&m)).into_entries().collect(), uses: edge_uses(&m), elements: ElementsMemo::default(), faces: OnceLock::new(), on_edges: OnceLock::new(), m }
    }
}

/// What `f` reads off the mesh's welded view, without keeping a view that nobody had asked for: for a question about every
/// part of a ship, whose views would hold far more memory than its answer.
pub(crate) fn with_view<T>(m: &Arc<Mesh>, f: impl FnOnce(&WeldedView) -> T) -> T {
    match m.memo.get().and_then(|x| x.welded.get()) {
        Some(v) => f(v),
        None => f(&new_view(m)),
    }
}
