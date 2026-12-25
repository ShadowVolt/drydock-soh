// SPDX-License-Identifier: MIT
//! The runner's net under faces (build/hull/FACES.md, "Flat, and folding"): what an edit leaves joined is still one face, or it
//! comes apart. It cuts nothing and moves nothing. The runner (edit.rs) calls it after the overlays have followed.

#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::build::crew_spots::own_mesh;
use crate::build::hull::faces::{faces_of, rounding, same_paint, twice_area, Areas, Face, Faces};
use crate::build::hull::fold::FACE_FLAT_FT;
use crate::build::hull::kernel::SNAP_FT;
use crate::build::hull::welded_view::{welded_view, WeldedView};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::parts::{Part, PartBody, StateId};
use crate::mesh::{Columns, Mesh};
use crate::model::commands::{write_mesh_faces, MeshFaces};
use crate::planned::Makers;
use crate::vec3::{box_of, distance, dot};
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// `after` with each group of each mesh `before` doesn't have checked: of one piece over edges of two faces, of one paint, and
/// flat within the larger of FACE_FLAT_FT and what its part's faces were off before, or four-cornered. One that isn't comes apart
/// along the border it broke at and nowhere else: pieces apart, or of two paints, are each still one face, and so is each part of
/// it that is still flat. The very same design when every group holds.
pub fn faces_kept(before: &Arc<Design>, after: &Arc<Design>) -> Result<Arc<Design>, SohError> {
    if before.parts.same(&after.parts) {
        return Ok(after.clone());
    }
    let mut new: Vec<MeshFaces> = vec![];
    for p in after.parts.iter() {
        let was = before.parts.held(p.id);
        // Of two parts with one id the game holds the last, and the other isn't edited.
        if was.is_some_and(|w| w.rev == p.rev) || !after.parts.held(p.id).is_some_and(|q| Arc::ptr_eq(p, q)) {
            continue;
        }
        for (state, m) in meshes_of(p) {
            let old = was.and_then(|w| meshes_of(w).find(|x| x.0 == state)).map(|x| x.1);
            if let Some(faces) = parted(m, old) {
                new.push(MeshFaces { part: p.id, state, faces });
            }
        }
    }
    Ok(if new.is_empty() { after.clone() } else { write_mesh_faces(after, &new)?.design })
}

/// A part's meshes: its own, or its states'.
fn meshes_of(p: &Part) -> impl Iterator<Item = (Option<StateId>, &Arc<Mesh>)> {
    let states = if let PartBody::State(s) = &p.body { &s.meshes[..] } else { &[] };
    own_mesh(p).map(|m| (None, m)).into_iter().chain(states.iter().map(|m| (Some(m.state), &m.mesh)))
}

/// The mesh with the groups that no longer hold taken apart, or None when all of them hold. `old`: what it was before.
fn parted(m: &Arc<Mesh>, old: Option<&Arc<Mesh>>) -> Option<Arc<Mesh>> {
    m.groups.as_ref()?;
    let same = |o: &Arc<Mesh>| Arc::ptr_eq(&o.shape, &m.shape) && o.groups == m.groups && Arc::ptr_eq(&o.attrs, &m.attrs) && o.trail.as_ref().map(Arc::as_ptr) == m.trail.as_ref().map(Arc::as_ptr);
    if old.is_some_and(same) {
        return None;
    }
    let v = welded_view(m);
    let faces = faces_of(v);
    let by = allowed(m, old);
    let broken: Vec<&Face> = faces.all.iter().filter(|f| f.stored.len() > 1 && !holds(v, faces, f, by)).collect();
    if broken.is_empty() {
        return None;
    }
    // Their stored faces, each with its triangles.
    let mut stored: Vec<u32> = vec![];
    let mut units: Vec<Vec<u32>> = vec![];
    for i in broken.iter().flat_map(|f| &f.tris) {
        let f = v.m.tris[*i as usize].face;
        if stored.last() != Some(&f) {
            stored.push(f);
            units.push(vec![]);
        }
        if let Some(u) = units.last_mut() {
            u.push(*i);
        }
    }
    let mut areas = Areas::new(v, units, Box::new(|s, t| faces.of_tri[s.0 as usize] == faces.of_tri[t.0 as usize] && same_paint(&v.m, s, t)));
    let mut parts: Vec<Vec<u32>> = vec![];
    for u in 0..stored.len() as u32 {
        if areas.taken[u as usize] {
            continue;
        }
        let piece = areas.piece(u);
        let (loops, plane) = areas.outline(&piece);
        let tris: usize = piece.iter().map(|u| areas.tris(*u)).sum();
        let four = tris == 2 && matches!(&loops[..], [l] if l.len() == 4);
        if four || (plane.off <= by && piece.iter().all(|u| areas.faces_way(*u, &plane))) {
            piece.iter().for_each(|u| areas.taken[*u as usize] = true);
            parts.push(piece);
        }
    }
    parts.extend(areas.all(by));
    let mut c = Columns::of(m);
    c.set_groups(parts.iter().flat_map(|part| {
        let low = part.iter().map(|u| stored[*u as usize]).min().unwrap_or(0);
        part.iter().map(move |u| (*u, low))
    }).map(|(u, low)| (stored[u as usize], low)));
    Some(c.finish(Some(m)))
}

/// How far off its plane a face of a mesh may be: FACE_FLAT_FT, or as far as the worst one was before, by as much more as the
/// part has grown (a ship scaled up scales that too). Of a part that wasn't there there is nothing to go by (a copy of such a
/// part, say): the sliver line then.
fn allowed(m: &Arc<Mesh>, old: Option<&Arc<Mesh>>) -> f64 {
    let Some(old) = old else { return SNAP_FT };
    if old.groups.is_none() {
        return FACE_FLAT_FT;
    }
    let size = |m: &Arc<Mesh>| box_of(m.shape.pos.view().iter()).map_or(0.0, |b| distance(&b.min, &b.max));
    let grown = (size(m) / size(old)).max(1.0);
    let joined = faces_of(welded_view(old)).all.iter().filter(|f| f.stored.len() > 1 && !f.four_cornered() && f.plane.off.is_finite());
    let worst = joined.fold(0.0, |w: f64, f| w.max(f.plane.off));
    // A hair more, for the rounding of a move.
    FACE_FLAT_FT.max(if grown.is_finite() { worst * grown * 1.001 + 1e-7 } else { worst })
}

fn holds(v: &WeldedView, faces: &Faces, f: &Face, by: f64) -> bool {
    let flat = || f.plane.off <= by && f.tris.iter().all(|i| dot(&twice_area(&v.m, *i), &f.plane.n) >= -rounding(&v.m, *i));
    (f.four_cornered() || flat()) && of_one_piece(v, faces, f)
}

/// Whether a face's stored faces are all reached from the first over edges of two faces with one paint.
fn of_one_piece(v: &WeldedView, faces: &Faces, f: &Face) -> bool {
    let of = faces.of_tri[f.tris[0] as usize];
    // A stored polygon is one piece whatever its triangles do.
    let place = |i: u32| f.stored.binary_search(&v.m.tris[i as usize].face).unwrap_or(0);
    let mut tris: Vec<Vec<u32>> = vec![vec![]; f.stored.len()];
    f.tris.iter().for_each(|i| tris[place(*i)].push(*i));
    let mut seen = vec![false; f.stored.len()];
    seen[0] = true;
    let mut todo = vec![0];
    let mut count = 1;
    while let Some(s) = todo.pop() {
        for (i, k) in tris[s].iter().flat_map(|i| (0..3).map(move |k| (*i, k))) {
            let Some((j, l)) = faces.across.at(i, k).filter(|(j, _)| faces.of_tri[*j as usize] == of) else { continue };
            let t = place(j);
            if !seen[t] && same_paint(&v.m, (i, k), (j, l)) {
                seen[t] = true;
                count += 1;
                todo.push(t);
            }
        }
    }
    count == f.stored.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::hull::faces::tests::{frame, joined};

    #[test]
    fn a_group_that_breaks_comes_apart_where_it_broke() {
        let of = |m: &Mesh| (0..m.faces()).map(|f| m.group_of(f)).collect::<Vec<_>>();
        let whole = joined(&frame(|_| 1), &[0, 1, 2, 3, 4, 5, 6, 7]);
        assert!(parted(&whole, None).is_none());
        // Bent along x = 2: two flat sides.
        let mut c = Columns::of(&whole);
        c.pos = c.pos.map(|p| if p[0] == 3.0 { [3.0, p[1], 0.5] } else { *p });
        let bent = parted(&c.finish(None), Some(&whole)).unwrap();
        assert_eq!(of(&bent), [0, 0, 2, 0, 2, 0, 0, 2]);
        // Painted in part, and two pieces apart.
        assert_eq!(of(&parted(&joined(&frame(|i| u8::from(i > 2)), &[0, 1, 2, 3, 4, 5, 6, 7]), Some(&whole)).unwrap()), [0, 0, 0, 3, 3, 3, 3, 3]);
        assert_eq!(of(&parted(&joined(&frame(|_| 1), &[0, 1, 6, 7]), Some(&whole)).unwrap()), [0, 0, 2, 3, 4, 5, 6, 6]);
    }
}
