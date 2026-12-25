// SPDX-License-Identifier: MIT
//! Pieces of a mesh that move on hinges and slides, some riding on others (build/GEAR.md, "The motion"). It knows no part type:
//! landing gear is its first user.
//!
//! Prior art: the product of exponentials (every axis in one frame, at rest) and glTF's nodes (a place is the parent's times its
//! own, all on one timeline).

use crate::checks::memory::{flat, recalc_normal};
use crate::companion::folding::{moved_how, piece_list_problem, How, Move, Piece};
use crate::format::errors::SohError;
use crate::mesh::{Columns, Edges, Mesh, MeshBuilder, V3};
use crate::model::commands::is_identity;
use crate::model::mat4::{determinant3, identity, multiply, rotation, translation, Mat4};
use crate::model::transform::transform_faces;
use crate::planned::Makers;
use crate::vec3::{scale, Vec3};
use std::collections::HashMap;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

const WHAT: &str = "can't move the pieces";

/// How much of a move is done at time `at` (0 landed, 1 flying): 0 before `go`, 1 from its end, straight between, and the same
/// backward over `back`. Exactly 0 and 1 at the ends. No easing.
pub fn share(x: &Move, at: f64) -> f64 {
    let over = |[from, to]: [f64; 2]| if at <= from { 0.0 } else if at >= to { 1.0 } else { (at - from) / (to - from) };
    over(x.go) - x.back.map_or(0.0, over)
}

/// The matrix of a move done by `part` of it. The angle is divided, never the matrix, so more than half a turn goes the long way.
fn move_matrix(how: &How, part: f64) -> Result<Mat4, SohError> {
    Ok(match how {
        How::Hinge { at, axis, angle_deg } => {
            let turn = rotation(axis, angle_deg * part)?;
            multiply(&translation(at), &multiply(&turn, &translation(&scale(at, -1.0))))
        }
        How::Slide { by } => translation(&scale(by, part)),
    })
}

/// For each piece, `own(piece, what the piece it rides on has)`, whatever order the pieces are in. Refused where they ride in a ring.
fn down_the_chain(pieces: &[Piece], mut own: impl FnMut(usize, &Mat4) -> Result<Mat4, SohError>) -> Result<Vec<Mat4>, SohError> {
    if let Some(why) = piece_list_problem(pieces) {
        return Err(SohError::new(format!("{WHAT}: {why}")));
    }
    let place: HashMap<u32, usize> = pieces.iter().enumerate().map(|(i, p)| (p.key, i)).collect();
    let mut done: Vec<Option<Mat4>> = vec![None; pieces.len()];
    for i in 0..pieces.len() {
        // Up to the first one that is done, then down again.
        let mut chain = vec![];
        let mut at = Some(i);
        while let Some(k) = at.filter(|k| done[*k].is_none()) {
            chain.push(k);
            at = pieces[k].on.and_then(|key| place.get(&key).copied());
        }
        let mut m = at.and_then(|k| done[k]).unwrap_or_else(identity);
        for k in chain.into_iter().rev() {
            m = own(k, &m)?;
            done[k] = Some(m);
        }
    }
    Ok(done.into_iter().map(|m| m.unwrap_or_else(identity)).collect())
}

/// Where each piece is at time `at`: what turns its landed faces, in the order of `pieces`. A piece's own moves, the first one
/// outermost, inside those of the piece it rides on. The identity itself, to the bit, for a piece nothing moves then.
pub fn matrices(pieces: &[Piece], at: f64) -> Result<Vec<Mat4>, SohError> {
    down_the_chain(pieces, |i, on| {
        let mut m = *on;
        for x in &pieces[i].moves {
            let part = share(x, at);
            if part != 0.0 {
                m = multiply(&m, &move_matrix(&x.how, part)?);
            }
        }
        // A whole turn, or moves that undo each other: -0 is 0 here.
        Ok(if is_identity(&m) { identity() } else { m })
    })
}

/// The landed mesh with each piece where it is at time `at`: the same faces in the same order, their corners and normals turned,
/// everything else copied, groups too. A piece that nothing moves is copied byte for byte, and with none moved the mesh is `landed`
/// itself. Refused when `pieces_problem` finds something.
pub fn posed(landed: &Arc<Mesh>, pieces: &[Piece], at: f64) -> Result<Arc<Mesh>, SohError> {
    turned(landed, pieces, &matrices(pieces, at)?)
}

/// Each piece's faces turned by a matrix of its own: what `posed` does, and what turning a piece once in the landed mesh takes
/// (modeled flying, stay open). `by` has one for each piece, none of them a mirror; the identity copies byte for byte.
pub fn turned(mesh: &Arc<Mesh>, pieces: &[Piece], by: &[Mat4]) -> Result<Arc<Mesh>, SohError> {
    if let Some(why) = pieces_problem(pieces, mesh.faces()) {
        return Err(SohError::new(format!("{WHAT}: {why}")));
    }
    if by.len() != pieces.len() || by.iter().any(|m| determinant3(m) < 0.0) {
        return Err(SohError::new(format!("{WHAT}: each needs one matrix, and none may be a mirror")));
    }
    if by.iter().all(is_identity) {
        return Ok(mesh.clone());
    }
    let (mut pos, mut nrm): (Vec<(u32, V3)>, Vec<(u32, V3)>) = (vec![], vec![]);
    let mut seg = mesh.edges.as_ref().map(|e| e.seg.clone());
    let mut first = 0;
    for (p, m) in pieces.iter().zip(by) {
        let run = first..first + p.faces;
        first = run.end;
        if is_identity(m) {
            continue;
        }
        let mut b = MeshBuilder::new(run.clone().map(|f| mesh.tris(f).len()).sum(), run.len());
        b.copy_faces(mesh, run.clone());
        let own = b.finish(None);
        let to = transform_faces(&own, m)?;
        let from = mesh.tris(run.start).start * 3;
        let normals = with_own_normals(&own, &to);
        pos.extend(to.shape.pos.view().iter().enumerate().map(|(k, q)| (from + k as u32, *q)));
        nrm.extend(normals.into_iter().enumerate().map(|(k, q)| (from + k as u32, q)));
        if let (Some(seg), Some(e)) = (&mut seg, &mesh.edges) {
            let at = e.start[run.start as usize] as usize;
            run.clone().flat_map(|f| to.face_edges(f - run.start)).enumerate().for_each(|(k, s)| seg[at + k] = *s);
        }
    }
    // The other columns are the mesh's own.
    let mut c = Columns::of(mesh);
    c.pos = c.pos.set(pos);
    c.nrm = c.nrm.set(nrm);
    if let (Some(seg), Some(e)) = (seg, &mesh.edges) {
        c.edges = Some(Arc::new(Edges { start: e.start.clone(), seg }));
    }
    Ok(c.finish(Some(mesh)))
}

/// The normals of `to`, which is `from` turned: as turned, but the game's own again (`recalc_normal`) where they were that in `from`,
/// since the game then stores none. Both triangles of a quad or neither, and only where both get the same: a quad whose shared
/// corners differ in a bit is stored as two whole triangles, which costs far more. A polygon stores its normals in any case.
fn with_own_normals(from: &Mesh, to: &Mesh) -> Vec<V3> {
    let mut out: Vec<V3> = to.nrm.view().iter().copied().collect();
    let pos = to.shape.pos.view();
    let own = |t: u32| {
        let [a, b, c] = pos.tri(t);
        recalc_normal(a, b, c)
    };
    for f in (0..from.faces()).filter(|f| from.kind(*f) != 3) {
        let tris = from.tris(f);
        if tris.is_empty() || !tris.clone().all(|t| flat(from, t)) {
            continue;
        }
        let n = own(tris.start);
        if tris.clone().all(|t| own(t).map(f64::to_bits) == n.map(f64::to_bits)) {
            from.corners(f).for_each(|k| out[k as usize] = n);
        }
    }
    out
}

/// Pieces whose covers `keys` stay open when landed, or no longer do (`open` false), and the matrix that turns each piece's landed
/// faces for it, once, the pieces riding on them too. A move there and back becomes its way back alone, with the axis the other way
/// round, and `opens` keeps the way there; and the same undone. GEAR.md has the sums and an example.
pub fn stay_open(pieces: &[Piece], keys: &[u32], open: bool) -> Result<(Vec<Piece>, Vec<Mat4>), SohError> {
    let mut next = pieces.to_vec();
    let by = down_the_chain(pieces, |i, on| {
        let mut k = *on;
        for (x, new) in pieces[i].moves.iter().zip(&mut next[i].moves) {
            if !is_identity(&k) {
                new.how = moved_how(&x.how, &k);
            }
            let there = if open { x.back.map(|back| Move { opens: Some(x.go), go: back, back: None, ..new.clone() }) } else { x.opens.map(|opens| Move { opens: None, go: opens, back: Some(x.go), ..new.clone() }) };
            let Some(there) = there.filter(|_| keys.contains(&pieces[i].key)) else { continue };
            *new = Move { how: the_other_way(&there.how), ..there };
            k = multiply(&k, &move_matrix(&x.how, 1.0)?);
        }
        Ok(if is_identity(&k) { identity() } else { k })
    })?;
    Ok((next, by))
}

/// The move that undoes this one.
fn the_other_way(how: &How) -> How {
    let back = |v: &Vec3| v.map(|x| 0.0 - x);
    match how {
        How::Hinge { at, axis, angle_deg } => How::Hinge { at: *at, axis: back(axis), angle_deg: *angle_deg },
        How::Slide { by } => How::Slide { by: back(by) },
    }
}

/// Why these pieces can't be those of a mesh of `faces` stored faces, or None.
pub fn pieces_problem(pieces: &[Piece], faces: u32) -> Option<String> {
    let total: u64 = pieces.iter().map(|p| u64::from(p.faces)).sum();
    piece_list_problem(pieces).or_else(|| (total != u64::from(faces)).then(|| format!("its pieces have {total} faces and the mesh has {faces}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::companion::folding::Pose;
    use crate::format::build::box_faces;
    use crate::model::mat4::apply_point;

    fn piece(key: u32, on: Option<u32>, moves: Vec<Move>) -> Piece {
        Piece { key, name: None, faces: 6, on, modeled: Pose::Landed, moves, extra: None }
    }
    fn hinge(at: Vec3, axis: Vec3, angle_deg: f64, go: [f64; 2], back: Option<[f64; 2]>) -> Move {
        Move { how: How::Hinge { at, axis, angle_deg }, go, back, opens: None }
    }
    /// Where the last piece has a landed point in a state.
    fn at(pieces: &[Piece], state: u8, p: Vec3) -> Vec3 {
        apply_point(matrices(pieces, f64::from(state) / 10.0).unwrap().last().unwrap(), &p)
    }
    fn near(a: Vec3, b: Vec3) {
        assert!((0..3).all(|k| (a[k] - b[k]).abs() < 1e-6), "{a:?} isn't {b:?}");
    }

    #[test]
    fn the_worked_examples_of_gear_md() {
        let quarter = [piece(1, None, vec![hinge([0.0, 0.0, 4.0], [1.0, 0.0, 0.0], 90.0, [0.0, 1.0], None)])];
        near(at(&quarter, 5, [0.0; 3]), [0.0, 2.828427, 1.171573]);
        assert_eq!(at(&quarter, 10, [0.0; 3]), [0.0, 4.0, 4.0]);
        // The foot is listed before the strut it rides on just as well.
        let strut = piece(1, None, vec![hinge([0.0, 0.0, 4.0], [1.0, 0.0, 0.0], 90.0, [0.3, 0.7], None)]);
        let foot = piece(2, Some(1), vec![hinge([0.0; 3], [-1.0, 0.0, 0.0], 90.0, [0.3, 0.7], None)]);
        let leg = [strut.clone(), foot.clone()];
        assert_eq!(at(&leg, 3, [0.0, 1.0, 0.0]), [0.0, 1.0, 0.0]);
        near(at(&leg, 5, [0.0, 1.0, 0.0]), [0.0, 3.828427, 1.171573]);
        near(at(&leg, 7, [0.0, 1.0, 0.0]), [0.0, 5.0, 4.0]);
        assert_eq!(matrices(&[foot, strut], 0.5).unwrap()[0], matrices(&leg, 0.5).unwrap()[1]);
        let cover = [piece(1, None, vec![hinge([1.0, 0.0, 4.0], [0.0, -1.0, 0.0], 90.0, [0.0, 0.3], Some([0.7, 1.0]))])];
        near(at(&cover, 1, [0.0, 0.0, 4.0]), [0.133975, 0.0, 3.5]);
        near(at(&cover, 5, [0.0, 0.0, 4.0]), [1.0, 0.0, 3.0]);
        near(at(&cover, 8, [0.0, 0.0, 4.0]), [0.5, 0.0, 3.133975]);
        assert_eq!(matrices(&cover, 1.0).unwrap()[0], identity());
    }

    #[test]
    fn more_than_half_a_turn_goes_the_long_way() {
        let p = [piece(1, None, vec![hinge([0.0; 3], [0.0, 0.0, 1.0], 270.0, [0.0, 1.0], None)])];
        // A third of it is a quarter turn to the left; the short way would be 30 degrees to the right.
        near(apply_point(&matrices(&p, 1.0 / 3.0).unwrap()[0], &[1.0, 0.0, 0.0]), [0.0, 1.0, 0.0]);
    }

    #[test]
    fn a_cover_that_stays_open_is_where_it_was_from_its_opening_on_and_so_is_what_rides_on_it() {
        let flap = hinge([0.0, 0.0, 4.0], [0.0, 1.0, 0.0], 45.0, [0.2, 0.9], None);
        let p = [piece(1, None, vec![hinge([1.0, 0.0, 4.0], [0.0, -1.0, 0.0], 90.0, [0.0, 0.3], Some([0.7, 1.0]))]), piece(2, Some(1), vec![flap])];
        let (open, by) = stay_open(&p, &[1], true).unwrap();
        near(apply_point(&by[0], &[0.0, 0.0, 4.0]), [1.0, 0.0, 3.0]);
        assert_eq!(open[0].moves[0].how, How::Hinge { at: [1.0, 0.0, 4.0], axis: [0.0, 1.0, 0.0], angle_deg: 90.0 });
        assert!(open[0].moves[0].back.is_none() && open[0].moves[0].opens == Some([0.0, 0.3]));
        for state in 3..=10 {
            near(at(&open, state, apply_point(&by[1], &[0.0, 2.0, 4.0])), at(&p, state, [0.0, 2.0, 4.0]));
        }
        let (shut, back) = stay_open(&open, &[1], false).unwrap();
        near(apply_point(&back[1], &apply_point(&by[1], &[0.0, 2.0, 4.0])), [0.0, 2.0, 4.0]);
        assert!(shut[0].moves == p[0].moves);
    }

    #[test]
    fn a_turned_flat_triangle_has_the_games_own_normal_and_an_unmoved_piece_its_bytes() {
        let mut b = MeshBuilder::new(24, 12);
        for x in [0.0, 5.0] {
            b.copy_faces(&box_faces(&[x, 0.0, 0.0], &[x + 1.0, 2.0, 3.0]), 0..6);
        }
        let landed = b.finish(None);
        let p = [piece(1, None, vec![]), piece(2, None, vec![hinge([5.0, 0.0, 3.0], [1.0, 0.3, 0.0], 77.0, [0.0, 1.0], None)])];
        assert!(Arc::ptr_eq(&posed(&landed, &p, 0.0).unwrap(), &landed));
        let half = posed(&landed, &p, 0.5).unwrap();
        assert!(half.shape.pos.same_run(0..36, &landed.shape.pos, 0) && !half.shape.pos.same_run(36..72, &landed.shape.pos, 36));
        for f in (0..12).filter(|f| landed.tris(*f).all(|t| flat(&landed, t))) {
            let own = half.tris(f).filter(|t| flat(&half, *t)).count();
            assert!(own == 0 || own == half.tris(f).len());
            let n = half.nrm.view();
            assert!(half.corners(f).all(|k| n.at(k) == n.at(half.corners(f).start)));
        }
    }
}
