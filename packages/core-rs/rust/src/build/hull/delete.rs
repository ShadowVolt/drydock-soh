// SPDX-License-Identifier: MIT
//! Faces of a mesh taken out by points, edges or faces (build/hull/delete.ts).

use crate::build::hull::arrange::ekey;
use crate::build::hull::elements::{resolve_points, MeshElements};
use crate::build::hull::faces::faces_of;
use crate::build::hull::quads::quad_pairs;
use crate::build::hull::select::{edge_resolver, resolve_faces};
use crate::build::hull::welded_view::welded_view;
use crate::format::errors::SohError;
use crate::geometry::relight::relight_around;
use crate::js::map::JsSet;
use crate::mesh::{Mesh, MeshBuilder};
use crate::planned::Makers;
use crate::vec3::Moved;
use std::collections::HashSet;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// What deleteFaces did: the faces left, and how many stored faces went.
#[derive(Clone)]
pub struct DeleteResult {
    pub faces: Arc<Mesh>,
    pub deleted: f64,
}

/// `faces` (one part's mesh) with the faces `sel` names taken out. Points: every face with a corner at a named point; edges: every face with that edge (the diagonal of a quad is no edge); an edge inside a face is no edge. Faces: those faces. Always whole faces (FACES.md), a tri face's quad partner too. The faces left keep their order; those with a corner at a point of a deleted face are relit, the rest keep their bytes. Refused, with `what` first: the elements, and a delete taking every face of the part (`name`).
pub fn delete_faces(faces: &Arc<Mesh>, sel: &MeshElements, what: &str, name: &str) -> Result<DeleteResult, SohError> {
    let v = welded_view(faces);
    let m = &v.m;
    let mut gone = vec![false; faces.faces() as usize];
    let whole = faces_of(v);
    // Triangle i's face goes.
    let mut take = |i: u32| whole.all[whole.of_tri[i as usize] as usize].stored.iter().for_each(|f| gone[*f as usize] = true);
    match sel {
        MeshElements::Points { .. } => {
            let ids: HashSet<u32> = resolve_points(m, faces, sel, what)?.into_iter().collect();
            for (i, t) in m.tris.iter().enumerate() {
                if t.v.iter().any(|p| ids.contains(p)) {
                    take(i as u32);
                }
            }
        }
        MeshElements::Edges { edges } => {
            let pairs = quad_pairs(m);
            let resolver = edge_resolver(m, Some(&pairs));
            for e in edges {
                let [a, b] = resolver.edge(e, what)?;
                v.uses.get(&ekey(a, b)).into_iter().flatten().for_each(|i| take(*i));
            }
        }
        MeshElements::FaceSelector(s) => {
            for f in resolve_faces(m, faces, s, what)?.iter() {
                gone[*f as usize] = true;
            }
        }
    }
    let deleted = gone.iter().filter(|g| **g).count();
    if deleted >= gone.len() {
        return Err(SohError::new(format!("{what}: that would delete every face of {name}; delete the part instead (deletePart)")));
    }

    // The rim: the points of deleted faces that a face left still uses.
    let mut deleted_at: JsSet<u32> = JsSet::new();
    let mut kept_at = vec![false; m.pos.len()];
    for t in &m.tris {
        for p in t.v {
            if gone[t.face as usize] {
                deleted_at.add(p);
            } else {
                kept_at[p as usize] = true;
            }
        }
    }
    let rim: Vec<Moved> = deleted_at.iter().filter(|p| kept_at[**p as usize]).map(|p| m.pos[*p as usize]).map(|p| Moved { from: p, to: p }).collect();
    let mut left = MeshBuilder::new(m.tris.len(), gone.len() - deleted);
    for f in (0..faces.faces()).filter(|f| !gone[*f as usize]) {
        left.copy_face(faces, f);
    }
    Ok(DeleteResult { faces: relight_around(faces, &left.finish(Some(faces)), &rim)?, deleted: deleted as f64 })
}
