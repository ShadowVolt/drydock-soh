// SPDX-License-Identifier: MIT
//! Picked parts taken together with their panel lines and decals, to be made into another part: each part's own faces, and after them
//! those of the lines that lie on it (build/belongs.rs). It knows nothing of what is made of them.

use crate::build::belongs::lines_of_picked;
use crate::build::door_motion::joined;
use crate::companion::Companion;
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::geometry::rasterise::part_faces;
use crate::mesh::{Mesh, MeshBuilder};
use crate::model::change::{merge_changes, ChangeEvent};
use crate::model::commands::{delete_part, find_part, write_mesh_faces, MeshFaces};
use crate::planned::Makers;
use std::collections::BTreeMap;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// A picked part and what lies on it.
#[derive(Clone)]
pub struct PartWithLines {
    pub part: PartId,
    /// Its own faces, then those of its lines, in the order of `lines`.
    pub mesh: Arc<Mesh>,
    /// Ascending.
    pub lines: Vec<PartId>,
}

#[derive(Clone)]
pub struct PartsWithLines {
    /// In the order picked.
    pub parts: Vec<PartWithLines>,
    /// Parts of lines all of whose faces were taken.
    gone: Vec<PartId>,
    /// Those that lie on other parts as well, with the faces that stay.
    left: Vec<(PartId, Arc<Mesh>)>,
}

/// Parts `ids`, each once and each with faces of its own, with their lines. Lines that are picked themselves are nobody's. A part of
/// lines over several of them is divided by face, and one over other parts too keeps the faces that lie there. A face of it on nothing
/// goes with the last of those picked, when none of it stays.
pub fn with_lines(d: &Arc<Design>, c: &Arc<Companion>, ids: &[PartId]) -> Result<PartsWithLines, SohError> {
    let faces_of = |id: PartId| {
        let p = find_part(d, id)?;
        part_faces(p).cloned().ok_or_else(|| SohError::new(format!("part {id} has no faces of its own")))
    };
    // For each part of lines, whose each of its faces is.
    let mut whose: BTreeMap<PartId, (Arc<Mesh>, Vec<Option<usize>>)> = BTreeMap::new();
    for (line, on) in lines_of_picked(d, c, ids)? {
        let mut of: Vec<Option<usize>> = on.iter().map(|h| ids.iter().position(|id| Some(*id) == *h)).collect();
        if on.iter().flatten().all(|h| ids.contains(h)) {
            let last = of.iter().flatten().copied().max();
            of.iter_mut().for_each(|o| *o = o.or(last));
        }
        whose.insert(line, (faces_of(line)?, of));
    }
    let some = |m: &Arc<Mesh>, of: &[Option<usize>], who: Option<usize>| {
        let faces: Vec<u32> = (0..m.faces()).filter(|f| of[*f as usize] == who).collect();
        if faces.is_empty() || faces.len() == m.faces() as usize {
            return (!faces.is_empty()).then(|| m.clone());
        }
        let mut b = MeshBuilder::new(faces.iter().map(|f| m.tris(*f).len()).sum(), faces.len());
        for f in faces {
            b.copy_face(m, f);
        }
        Some(b.finish(None))
    };
    let mut out = PartsWithLines { parts: vec![], gone: vec![], left: vec![] };
    for (i, id) in ids.iter().enumerate() {
        let (mut meshes, mut lines) = (vec![faces_of(*id)?], vec![]);
        for (line, (m, of)) in &whose {
            if let Some(m) = some(m, of, Some(i)) {
                meshes.push(m);
                lines.push(*line);
            }
        }
        out.parts.push(PartWithLines { part: *id, mesh: joined(&meshes), lines });
    }
    for (line, (m, of)) in &whose {
        match some(m, of, None) {
            None => out.gone.push(*line),
            Some(m) => out.left.push((*line, m)),
        }
    }
    Ok(out)
}

impl PartsWithLines {
    /// The design without them: the parts are deleted as deletePart does it, with their lines, and lines that lie on other parts as well
    /// keep the faces there.
    pub fn taken_out(&self, d: &Arc<Design>) -> Result<(Arc<Design>, ChangeEvent), SohError> {
        let (mut out, mut told) = (d.clone(), ChangeEvent::nothing());
        for id in self.parts.iter().map(|p| p.part).chain(self.gone.iter().copied()) {
            let (next, change) = delete_part(&out, id)?;
            (out, told) = (next, merge_changes(&told, &change));
        }
        if !self.left.is_empty() {
            let faces: Vec<MeshFaces> = self.left.iter().map(|(part, m)| MeshFaces { part: *part, state: None, faces: m.clone() }).collect();
            let r = write_mesh_faces(&out, &faces)?;
            (out, told) = (r.design, merge_changes(&told, &r.change));
        }
        Ok((out, told))
    }

    /// Every part some of whose faces were taken, with the place of the picked part they went with.
    pub fn made_of(&self) -> impl Iterator<Item = (usize, PartId)> + '_ {
        self.parts.iter().enumerate().flat_map(|(i, p)| std::iter::once(p.part).chain(p.lines.iter().copied()).map(move |id| (i, id)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::build::box_faces;
    use crate::format::part_types::MESH;
    use crate::format::parts::{Part, PartBody};
    use crate::model::testing::{design, plain};
    use crate::vec3::Vec3;

    fn part(id: u16, mesh: Arc<Mesh>) -> Arc<Part> {
        Arc::new(plain(id, MESH, 0, PartBody::List { mesh, suffix: Arc::default() }))
    }
    fn boxed(id: u16, lo: Vec3, hi: Vec3) -> Arc<Part> {
        part(id, box_faces(&lo, &hi))
    }
    /// The top of a box alone: a plate that faces up.
    fn plate(id: u16, lo: Vec3, hi: Vec3) -> Arc<Part> {
        let m = box_faces(&lo, &hi);
        let up = (0..6).find(|f| m.nrm.view().at(m.corners(*f).start)[2] > 0.5).unwrap();
        let mut b = MeshBuilder::new(2, 1);
        b.copy_face(&m, up);
        part(id, b.finish(None))
    }

    #[test]
    fn a_plate_on_a_picked_mesh_part_is_part_of_it_and_a_box_beside_it_is_not() {
        let d = design(vec![boxed(1, [0.0; 3], [4.0, 4.0, 1.0]), plate(2, [1.0, 1.0, 0.0], [2.0, 2.0, 1.02]), boxed(3, [4.0, 0.0, 0.0], [6.0, 4.0, 1.0])]);
        let g = with_lines(&d, &Arc::default(), &[PartId(1)]).unwrap();
        assert!(g.parts[0].lines == [PartId(2)] && g.parts[0].mesh.faces() == 7);
        let (left, _) = g.taken_out(&d).unwrap();
        assert!(left.parts.iter().map(|p| p.id).eq([PartId(3)]));
        // The plate's own lines are none of the box beside it.
        assert!(with_lines(&d, &Arc::default(), &[PartId(3)]).unwrap().parts[0].lines.is_empty());
    }
}
