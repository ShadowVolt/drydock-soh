// SPDX-License-Identifier: MIT
//! Which stored faces of a mesh are one face to the user (build/hull/FACES.md): the column, and how `MeshBuilder` makes it.

use super::Mesh;
use crate::model::index::QuickMap;
use crate::rev::Rev;
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

/// Which stored faces are one face. `of[f]` is the lowest stored face of f's group, f itself when it stands alone. So equal
/// content has equal columns, whoever made them and in whatever order.
#[derive(PartialEq, Debug)]
pub struct Groups {
    pub of: Box<[u32]>,
}

impl Groups {
    /// The column of faces given by any names, in order: those of one name are one face, and None stands alone. None when all
    /// of them do.
    pub fn by_name(names: impl IntoIterator<Item = Option<u32>>) -> Option<Arc<Groups>> {
        let mut first: HashMap<u32, u32> = HashMap::new();
        let mut any = false;
        let of: Box<[u32]> = names
            .into_iter()
            .enumerate()
            .map(|(f, name)| {
                let f = f as u32;
                let low = name.map_or(f, |n| *first.entry(n).or_insert(f));
                any |= low != f;
                low
            })
            .collect();
        any.then(|| Arc::new(Groups { of }))
    }

    /// The one form; the very same column when it has it already.
    pub(super) fn one_form(self: Arc<Self>) -> Option<Arc<Groups>> {
        let of = &self.of;
        let right = of.iter().enumerate().all(|(f, &g)| g as usize <= f && of[g as usize] == g);
        if right && of.iter().enumerate().any(|(f, &g)| g as usize != f) {
            return Some(self);
        }
        Groups::by_name(of.iter().map(|g| Some(*g)))
    }

    /// How many stored faces stand in each group, by its lowest face; 0 for a face that isn't one's lowest.
    pub fn sizes(&self) -> Vec<u32> {
        let mut n = vec![0; self.of.len()];
        self.of.iter().for_each(|g| n[*g as usize] += 1);
        n
    }
}

/// A face that stands alone, in `GroupBuild::of`.
const ALONE: u32 = u32::MAX;

/// Groups being made; nothing is written down until a face has one.
#[derive(Default)]
pub(super) struct GroupBuild {
    /// Each face's name so far, a place in `lacks`, or ALONE. May end before the last face.
    of: Vec<u32>,
    /// For each name, how many stored faces its group still lacks. It is a face only at 0.
    lacks: Vec<u32>,
    /// The meshes faces were taken from, and where each is by its number.
    from: Vec<Source>,
    at: HashMap<Rev, usize>,
}

/// A mesh faces are taken from. Its number stands for its content, so it needn't be held. It costs what is taken, not what the
/// mesh has: a mesh may be divided over as many builders as it has faces.
struct Source {
    rev: Rev,
    /// How often each stored face of a group was taken.
    taken: QuickMap<u64, u32>,
    /// The name of each copy of a group: by its lowest face, and in the upper half which copy.
    names: QuickMap<u64, u32>,
}

impl GroupBuild {
    /// These faces are one face.
    pub(super) fn name(&mut self, faces: impl IntoIterator<Item = usize>) {
        let mut faces = faces.into_iter();
        let Some(first) = faces.next() else { return };
        let Some(second) = faces.next() else { return self.write(first, ALONE) };
        self.lacks.push(0);
        let name = self.lacks.len() as u32 - 1;
        [first, second].into_iter().chain(faces).for_each(|f| self.write(f, name));
    }

    /// These faces stand where m's face stood.
    pub(super) fn put(&mut self, faces: Range<usize>, m: &Mesh, face: u32) {
        let Some(g) = &m.groups else {
            return self.name(faces);
        };
        let low = g.of[face as usize];
        let size = m.memo.get_or_init(Box::default).group_sizes.get_or_init(|| g.sizes())[low as usize];
        if size < 2 {
            return self.name(faces);
        }
        let k = self.source(m.rev);
        let s = &mut self.from[k];
        let taken = s.taken.entry(face.into()).or_default();
        let copy = u64::from(*taken);
        *taken += 1;
        let lacks = &mut self.lacks;
        let name = *s.names.entry(copy << 32 | u64::from(low)).or_insert_with(|| {
            lacks.push(size);
            lacks.len() as u32 - 1
        });
        lacks[name as usize] -= 1;
        faces.for_each(|f| self.write(f, name));
    }

    fn source(&mut self, rev: Rev) -> usize {
        // Faces come in runs from one mesh.
        if let Some(k) = self.from.len().checked_sub(1).filter(|k| self.from[*k].rev == rev) {
            return k;
        }
        *self.at.entry(rev).or_insert_with(|| {
            self.from.push(Source { rev, taken: QuickMap::default(), names: QuickMap::default() });
            self.from.len() - 1
        })
    }

    fn write(&mut self, face: usize, name: u32) {
        if self.of.len() <= face {
            if name == ALONE {
                return;
            }
            self.of.resize(face + 1, ALONE);
        }
        let was = std::mem::replace(&mut self.of[face], name);
        // A face named anew leaves the group it was put in, which then lacks it for good.
        if was != ALONE && was != name {
            self.lacks[was as usize] += 1;
        }
    }

    /// The column over `faces` faces. A group that lacks a face comes apart.
    pub(super) fn done(self, faces: usize) -> Option<Arc<Groups>> {
        let named = |f: usize| self.of.get(f).copied().filter(|n| *n != ALONE && self.lacks[*n as usize] == 0);
        if self.of.is_empty() { None } else { Groups::by_name((0..faces).map(named)) }
    }
}

#[cfg(test)]
mod tests {
    use crate::mesh::{Columns, Mesh, MeshBuilder};
    use std::sync::Arc;

    /// `n` triangles side by side, with the groups given by name.
    fn row(n: u32, groups: &[(u32, u32)]) -> Arc<Mesh> {
        let mut b = MeshBuilder::new(n as usize, n as usize);
        for f in 0..n {
            (0..3).for_each(|k| b.corner([f64::from(f), f64::from(k), 0.0], [0.0, 0.0, 1.0], [0.0; 2], &[0]));
            b.face(1, &[0], &[], None);
        }
        let mut c = b.columns();
        c.set_groups(groups.iter().copied());
        c.finish(None)
    }
    fn of(m: &Mesh) -> Vec<u32> {
        (0..m.faces()).map(|f| m.group_of(f)).collect()
    }

    #[test]
    fn a_group_is_named_by_its_lowest_face() {
        let m = row(6, &[(1, 4), (4, 4), (5, 4), (0, 3), (3, 3)]);
        assert_eq!(of(&m), [0, 1, 2, 0, 1, 1]);
        // Taken apart, the column is gone; and a join alone keeps the shape and makes another mesh.
        let mut c = Columns::of(&m);
        c.set_groups((0..6).map(|f| (f, f)));
        let apart = c.finish(Some(&m));
        assert!(apart.groups.is_none() && Arc::ptr_eq(&apart.shape, &m.shape) && apart.rev != m.rev);
    }

    #[test]
    fn a_group_comes_along_whole_or_not_at_all() {
        let m = row(5, &[(1, 1), (2, 1), (4, 1)]);
        let copied = |runs: &[std::ops::Range<u32>]| {
            let mut b = MeshBuilder::new(0, 0);
            runs.iter().for_each(|r| {
                b.copy_faces(&m, r.clone());
            });
            of(&b.finish(None))
        };
        assert_eq!(copied(&[0..5]), of(&m));
        assert_eq!(copied(&[4..5, 1..2, 2..3]), [0, 0, 0]);
        assert_eq!(copied(&[0..4]), [0, 1, 2, 3]);
        // Copies are faces of their own, one after another or in turns, and half a copy is none.
        assert_eq!(copied(&[1..5, 1..5]), [0, 0, 2, 0, 4, 4, 6, 4]);
        assert_eq!(copied(&[1..2, 1..2, 2..3, 2..3, 4..5, 4..5]), [0, 1, 0, 1, 0, 1]);
        assert_eq!(copied(&[1..5, 1..3]), [0, 0, 2, 0, 4, 5]);
    }

    #[test]
    fn faces_made_anew_stand_where_they_are_named() {
        let m = row(3, &[(0, 0), (2, 0)]);
        let mut b = MeshBuilder::new(0, 0);
        let mut one = || {
            (0..3).for_each(|_| b.corner([0.0; 3], [0.0; 3], [0.0; 2], &[0]));
            b.face(1, &[0], &[], None)
        };
        (0..5).for_each(|_| {
            one();
        });
        // Two pieces of face 0 with face 2 whole; and two pieces of a face that stood alone.
        b.pieces_in(0..2, &m, 0);
        b.pieces_in(2..4, &m, 1);
        b.as_in(&m, 2);
        assert_eq!(of(&b.finish(None)), [0, 0, 2, 2, 0]);
        // A face named anew leaves its group, which comes apart.
        let mut b = MeshBuilder::new(0, 0);
        b.copy_faces(&m, 0..3);
        b.one_face(1..3);
        assert_eq!(of(&b.finish(None)), [0, 1, 1]);
    }
}
