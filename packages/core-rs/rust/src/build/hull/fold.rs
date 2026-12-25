// SPDX-License-Identifier: MIT
//! When a face is flat, and how it folds when an edit moves a corner off its plane (FACES.md, "Flat, and folding").

// A NaN is no yes.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::build::cdt::orient;
use crate::build::hull::elements::{points_inside, resolve_points, MeshElements};
use crate::build::hull::faces::{faces_of, Face};
use crate::build::hull::kernel::{inside2, new_group, plane_axes, HullMesh, MeshTri, NEW_FACE, NO_GROUP, SNAP_FT};
use crate::build::hull::recut::{cut_again, hidden_lines, NewOutline, OldFace};
use crate::build::hull::regions::segment_dist;
use crate::build::hull::welded_view::welded_view;
use crate::format::errors::SohError;
use crate::geometry::rasterise::{tri_collapsed, FUZZ};
use crate::js::map::JsMap;
use crate::mesh::Mesh;
use crate::planned::Makers;
use crate::vec3::{add, box_of, cross, distance, dot, length, newell, scale, sub, Vec2, Vec3};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// How far off its fitted plane a face's farthest corner may be for the face to be made or kept.
pub const FACE_FLAT_FT: f64 = 0.001;

/// The plane of a face: through the middle of its outline's points, square to the outline's own area.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct FacePlane {
    /// The unit normal, out of the side from which the loops it was fitted to run counterclockwise. Stored loops run
    /// clockwise seen from outside, so for those it points in.
    pub n: Vec3,
    /// How far along `n` the plane is.
    pub at: f64,
    /// How far off it the farthest corner is.
    pub off: f64,
}

impl FacePlane {
    /// How far a point is from it, on the side `n` points to.
    pub fn above(&self, p: &Vec3) -> f64 {
        dot(p, &self.n) - self.at
    }
}

/// The plane fitted to the points of one closed outline, in order. None when it has no area.
pub fn fitted_plane(points: &[Vec3]) -> Option<FacePlane> {
    plane_of_loops([points])
}

/// The same for an outline with holes, or for several polygons that may lie in one plane: closed loops, holes the other way
/// round.
pub fn plane_of_loops<'a>(loops: impl IntoIterator<Item = &'a [Vec3], IntoIter: Clone>) -> Option<FacePlane> {
    let loops = loops.into_iter();
    // From one of the points, so far from the origin the sums keep their digits.
    let from = *loops.clone().flatten().next()?;
    let (mut n, mut mid, mut count) = ([0.0; 3], [0.0; 3], 0.0);
    for l in loops.clone() {
        let near: Vec<Vec3> = l.iter().map(|p| sub(p, &from)).collect();
        n = add(&n, &newell(&near));
        mid = near.iter().fold(mid, |s, p| add(&s, p));
        count += near.len() as f64;
    }
    let l = length(&n);
    if !(l > 0.0) {
        return None;
    }
    let (n, mid) = (scale(&n, 1.0 / l), scale(&mid, 1.0 / count));
    let off = loops.flatten().fold(0.0, |most: f64, p| {
        let d = dot(&sub(&sub(p, &from), &mid), &n).abs();
        if d > most { d } else { most }
    });
    Some(FacePlane { n, at: dot(&from, &n) + dot(&mid, &n), off })
}

/// Whether polygons that face one way all lie in one plane, near enough to be one face. It doesn't ask whether they touch.
pub(crate) fn flat_together(polys: &[Vec<Vec3>]) -> bool {
    plane_of_loops(polys.iter().map(|p| &p[..])).is_some_and(|p| p.off <= FACE_FLAT_FT)
}

/// What a fold did.
#[derive(Clone, Default)]
pub struct Folds {
    /// The new creases, by the welded points at their ends: new edges, which `relight_around` lights by the crease angle.
    pub creases: Vec<[u32; 2]>,
    /// The faces folded, by the number each had in `before`.
    pub faces: Vec<u32>,
    /// The stored faces of `before` whose triangles others took the place of, folded or not.
    pub recut: Vec<u32>,
}

/// Folds the faces whose moved corners left their plane: `m` is `before` as `to_mesh` gives it with its points moved,
/// `moved[v]` says whether welded point v was, and `into` which points are about to be merged into which (`merge_in_mesh`,
/// after this). A face folds only when a moved corner ends off its plane by more than the larger of FACE_FLAT_FT and the
/// face's own `off` before, and it doesn't lie flat as a whole where it is now (all of it moved, or it turned about one of
/// its sides). A face of four corners cut in two bends and never folds. Each side that is flat is one face.
///
/// The creases, for each run of moved corners: the line between the unmoved neighbors at its two ends, and for a run of three
/// or more the line between its first and its last, where those lie inside the face; what is between the two is a strip of four
/// corners, which may bend. Else the cut's own lines, each triangle with moved and unmoved corners a side of its own. A crease
/// both sides of which end in one plane is left out.
///
/// Where the points move each its own way (proportional editing, a slide), what moved need not be flat any more. It comes apart
/// along its cut, and what still lies in one plane stays one face; two triangles alone may bend, as four corners do.
///
/// A face that stays flat, and whose cut no longer fits its outline (a corner slid over one of its lines, or onto one), is cut again whole.
/// Where that can't be done it is left as it is, and the runner's net parts it.
pub fn fold_moved(before: &Arc<Mesh>, m: &mut HullMesh, moved: &[bool], into: &JsMap<u32, u32>, what: &str) -> Folds {
    let v = welded_view(before);
    let to = |p: u32| into.get(&p).copied().unwrap_or(p);
    let mut out = Folds::default();
    let mut new: Vec<(&Face, Vec<MeshTri>)> = vec![];
    for f in &faces_of(v).all {
        let went = |p: &u32| moved[*p as usize];
        let corners = || f.tris.iter().flat_map(|i| v.m.tris[*i as usize].v);
        if f.tris.len() < 2 || f.four_cornered() || !f.plane.off.is_finite() || !corners().any(|p| went(&p)) {
            continue;
        }
        let at = |p: u32| m.pos[to(p) as usize];
        let by = FACE_FLAT_FT.max(f.plane.off);
        let left = corners().filter(went).any(|p| !(f.plane.above(&at(p)).abs() <= by));
        // Where the whole of it is now.
        let whole = if left { fit(corners().map(at), f.tris.iter().map(|i| v.m.tris[*i as usize].v.map(at))) } else { Some(f.plane) };
        if let Some(plane) = whole.filter(|p| p.off <= by) {
            let turned = |i: &u32| {
                let t = v.m.tris[*i as usize].v;
                // One whose corners came to lie on one line has no area, and none is stored so.
                let lies_flat = |now: &[Vec3; 3]| tri_collapsed(now) || !faces_as(now, &plane);
                distinct(t.map(to)) && (turned_over(&t.map(at), &plane) || (t.iter().any(went) && lies_flat(&t.map(at)) && faces_as(&t.map(|p| v.m.pos[p as usize]), &f.plane)))
            };
            if f.tris.iter().any(turned) {
                if let Some(tris) = cut_whole(&v.m, f, &m.pos, &to, what) {
                    new.push((f, tris));
                }
            }
            continue;
        }
        let mut r = folded(&v.m, f, &|p| moved[p as usize], what);
        // A face made larger may be off its plane by as much more, as the runner's net has it.
        let size = |at: &dyn Fn(u32) -> Vec3| box_of(corners().map(at).collect::<Vec<_>>().iter()).map_or(0.0, |b| distance(&b.min, &b.max));
        let grown = (size(&at) / size(&|p| v.m.pos[p as usize])).max(1.0);
        r.part_bent(&at, FACE_FLAT_FT.max(f.plane.off * grown * 1.001 + 1e-7));
        r.join_flat(&at, by);
        let creases = r.creases();
        if creases.is_empty() {
            continue;
        }
        out.creases.extend(creases.iter().map(|e| e.map(to)).filter(|[a, b]| a != b));
        out.faces.push(f.number);
        let groups: HashMap<usize, u32> = r.sizes().into_iter().map(|(p, n)| (p, if n > 1 { new_group() } else { NO_GROUP })).collect();
        if r.recut {
            r.tris.iter_mut().zip(&r.piece).for_each(|(t, p)| t.group = groups[p]);
            new.push((f, r.tris));
        } else {
            f.tris.iter().zip(&r.piece).for_each(|(i, p)| m.tris[*i as usize].group = groups[p]);
        }
    }
    out.recut = new.iter().flat_map(|(f, _)| &f.stored).copied().collect();
    put(m, new);
    out
}

/// A face that will fold, before anything moved.
#[derive(Clone)]
pub struct FoldAhead {
    /// Its number.
    pub face: u32,
    /// Its creases and its new triangles, by the welded points of the mesh as it is.
    pub creases: Vec<[u32; 2]>,
    pub tris: Vec<[u32; 3]>,
}

/// The faces that fold once the points `sel` names leave their plane, ascending: the creases `fold_moved` will make, which
/// depend on the points alone and not on where they go. For the page to show from the start of a drag. `fold_moved` leaves out
/// a crease whose two sides end in one plane, as when a side of the face turns about its hinge. With proportional editing `sel`
/// is every point reached; `fold_moved` then also parts what moved along the cut given here, or along the face's own where all of
/// it moved, wherever that ends bent.
pub fn folds_ahead(m: &Arc<Mesh>, sel: &MeshElements, what: &str) -> Result<Vec<FoldAhead>, SohError> {
    let v = welded_view(m);
    let mut moved = vec![false; v.m.pos.len()];
    let named = resolve_points(&v.m, m, sel, what)?;
    named.iter().chain(&points_inside(m, &named)).for_each(|p| moved[*p as usize] = true);
    let mut out = vec![];
    for f in &faces_of(v).all {
        let count = |went: bool| f.tris.iter().flat_map(|i| v.m.tris[*i as usize].v).any(|p| moved[p as usize] == went);
        if f.tris.len() < 2 || f.four_cornered() || !f.plane.off.is_finite() || !count(true) || !count(false) {
            continue;
        }
        let r = folded(&v.m, f, &|p| moved[p as usize], what);
        let creases = r.creases();
        if !creases.is_empty() {
            out.push(FoldAhead { face: f.number, creases, tris: r.tris.iter().map(|t| t.v).collect() });
        }
    }
    Ok(out)
}

// ------------------------------------------------------------------ one face

fn distinct([a, b, c]: [u32; 3]) -> bool {
    a != b && b != c && c != a
}

/// Whether a triangle lies in a plane with its back to it, by more than rounding.
fn turned_over([a, b, c]: &[Vec3; 3], plane: &FacePlane) -> bool {
    let (e, f) = (sub(b, a), sub(c, a));
    dot(&cross(&e, &f), &plane.n) < -FUZZ * (length(&e) + length(&f) + length(&sub(c, b)))
}

/// Whether a triangle lies in a plane with its front to it, by more than rounding.
fn faces_as([a, b, c]: &[Vec3; 3], plane: &FacePlane) -> bool {
    let (e, f) = (sub(b, a), sub(c, a));
    dot(&cross(&e, &f), &plane.n) > FUZZ * (length(&e) + length(&f) + length(&sub(c, b)))
}

/// The plane of some triangles that lie side by side, by their areas and the middle of their corners.
fn fit(points: impl Iterator<Item = Vec3> + Clone, tris: impl Iterator<Item = [Vec3; 3]>) -> Option<FacePlane> {
    let from = points.clone().next()?;
    let n = tris.fold([0.0; 3], |n, [a, b, c]| add(&n, &cross(&sub(&b, &a), &sub(&c, &a))));
    let l = length(&n);
    if !(l > 0.0) {
        return None;
    }
    let n = scale(&n, 1.0 / l);
    let off = points.clone().map(|p| dot(&sub(&p, &from), &n));
    let (lo, hi) = off.fold((0.0f64, 0.0f64), |(lo, hi), d| (lo.min(d), hi.max(d)));
    Some(FacePlane { n, at: dot(&from, &n) + (lo + hi) / 2.0, off: (hi - lo) / 2.0 })
}

/// A face cut in the pieces it folds into.
struct Folded {
    tris: Vec<MeshTri>,
    /// Each triangle's piece, by one of its triangles.
    piece: Vec<usize>,
    /// Whether the triangles are other ones than the face had.
    recut: bool,
}

/// How a face folds when some of its points move, worked out on the face as it is.
fn folded(m: &HullMesh, f: &Face, moved: &dyn Fn(u32) -> bool, what: &str) -> Folded {
    let hidden = hidden_lines(m, &f.tris);
    let (chords, strips) = chords(m, f, moved, &hidden);
    let old: Vec<MeshTri> = f.tris.iter().map(|i| m.tris[*i as usize].clone()).collect();
    let has: HashSet<(u32, u32)> = old.iter().flat_map(|t| sides(t.v)).collect();
    let mut out = Folded { piece: vec![], tris: old, recut: false };
    // The cut it has does where it has those lines.
    if chords.iter().any(|[a, b]| !has.contains(&(*a, *b)) && !has.contains(&(*b, *a))) {
        let lines: Vec<[u32; 2]> = hidden.iter().chain(&chords).copied().collect();
        let cut = cut_again(&OldFace { m, tris: &f.tris }, &NewOutline { loops: &f.loops, lines: &lines, pos: &m.pos }, what);
        if let Some(cut) = cut.ok().filter(|c| c.border.is_empty()) {
            out = Folded { piece: vec![], tris: cut.tris, recut: true };
        }
    }
    out.piece = (0..out.tris.len()).collect();
    let kind = |t: &MeshTri| t.v.iter().filter(|p| moved(**p)).count();
    let in_strip = |v: [u32; 3]| strips.iter().position(|s| v.iter().all(|p| s.contains(p)));
    let kinds: Vec<usize> = out.tris.iter().map(kind).collect();
    let strip: Vec<Option<usize>> = out.tris.iter().map(|t| in_strip(t.v)).collect();
    // Two triangles are the strip; a third with those corners would be none of it.
    let strip_of = |i: usize| strip[i].filter(|s| kinds[i] % 3 != 0 && strip.iter().filter(|x| **x == Some(*s)).count() == 2);
    for (i, j, _) in out.beside() {
        if (kinds[i] == kinds[j] && kinds[i] % 3 == 0) || (strip_of(i).is_some() && strip_of(i) == strip_of(j)) {
            out.unite(i, j);
        }
    }
    out
}

fn sides([a, b, c]: [u32; 3]) -> [(u32, u32); 3] {
    [(a, b), (b, c), (c, a)]
}

impl Folded {
    /// The triangles beside one another, with the edge between them.
    fn beside(&self) -> Vec<(usize, usize, [u32; 2])> {
        let mut at: HashMap<(u32, u32), usize> = HashMap::new();
        for (i, t) in self.tris.iter().enumerate() {
            sides(t.v).into_iter().for_each(|e| {
                at.insert(e, i);
            });
        }
        let mut out = vec![];
        for (i, t) in self.tris.iter().enumerate() {
            for (a, b) in sides(t.v).into_iter().filter(|(a, b)| a < b) {
                out.extend(at.get(&(b, a)).filter(|j| **j != i).map(|j| (i, *j, [a, b])));
            }
        }
        out
    }

    fn unite(&mut self, i: usize, j: usize) {
        let (a, b) = (self.piece[i], self.piece[j]);
        self.piece.iter_mut().filter(|p| **p == b).for_each(|p| *p = a);
    }

    /// The edges between two pieces.
    fn creases(&self) -> Vec<[u32; 2]> {
        self.beside().into_iter().filter(|(i, j, _)| self.piece[*i] != self.piece[*j]).map(|x| x.2).collect()
    }

    /// How many triangles each piece has.
    fn sizes(&self) -> HashMap<usize, usize> {
        let mut out = HashMap::new();
        self.piece.iter().for_each(|p| *out.entry(*p).or_insert(0) += 1);
        out
    }

    /// Pieces of three triangles or more that don't lie in one plane, with their points at `at`, become their triangles.
    fn part_bent(&mut self, at: &dyn Fn(u32) -> Vec3, by: f64) {
        for (p, _) in self.sizes().into_iter().filter(|(_, n)| *n > 2) {
            let own: Vec<usize> = (0..self.tris.len()).filter(|i| self.piece[*i] == p).collect();
            let tris: Vec<[Vec3; 3]> = own.iter().map(|i| self.tris[*i].v.map(at)).collect();
            let flat = fit(tris.iter().flatten().copied(), tris.iter().copied());
            // A piece is named by one of its own triangles, so these names are free.
            if !flat.is_some_and(|f| f.off <= by) {
                own.into_iter().for_each(|i| self.piece[i] = i);
            }
        }
    }

    /// Pieces side by side that lie in one plane, with their points at `at`, become one.
    fn join_flat(&mut self, at: &dyn Fn(u32) -> Vec3, by: f64) {
        for (i, j, _) in self.beside() {
            let (a, b) = (self.piece[i], self.piece[j]);
            if a == b {
                continue;
            }
            let tris: Vec<[Vec3; 3]> = self.tris.iter().zip(&self.piece).filter(|(_, p)| **p == a || **p == b).map(|(t, _)| t.v.map(at)).collect();
            let plane = fit(tris.iter().flatten().copied(), tris.iter().copied());
            if plane.is_some_and(|p| p.off <= by && !tris.iter().any(|t| turned_over(t, &p))) {
                self.unite(i, j);
            }
        }
    }
}

/// The lines a face folds along when some of its points move, those that lie inside it; and for each run of two moved corners or
/// more the four corners of the strip between the moved side and the one that stays.
fn chords(m: &HullMesh, f: &Face, moved: &dyn Fn(u32) -> bool, hidden: &[[u32; 2]]) -> (Vec<[u32; 2]>, Vec<[u32; 4]>) {
    let [e1, e2] = plane_axes(&f.plane.n);
    // From one of the face's points, so far from the origin the places keep their digits.
    let from = m.pos[m.tris[f.tris[0] as usize].v[0] as usize];
    let to2 = |p: u32| {
        let q = sub(&m.pos[p as usize], &from);
        [dot(&q, &e1), dot(&q, &e2)]
    };
    let round = |l: &[u32]| (0..l.len()).map(|k| [l[k], l[(k + 1) % l.len()]]).collect::<Vec<_>>();
    let mut lines: Vec<[u32; 2]> = f.loops.iter().flat_map(|l| round(l)).chain(hidden.iter().copied()).collect();
    let loops: Vec<Vec<Vec2>> = f.loops.iter().map(|l| l.iter().map(|p| to2(*p)).collect()).collect();
    let (mut out, mut strips) = (vec![], vec![]);
    let mut take = |a: u32, b: u32| {
        // One that is a side of the face is there already, and is no crease.
        if a == b || lines.iter().any(|l| *l == [a, b] || *l == [b, a]) {
            return;
        }
        let (p, q) = (to2(a), to2(b));
        let half = [(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0];
        let inside = loops.iter().filter(|l| inside2(&half, l)).count() % 2 == 1;
        let clear = |[c, d]: &[u32; 2]| {
            let near = |x: u32| x != a && x != b && segment_dist(&to2(x), &p, &q) <= SNAP_FT;
            if near(*c) || near(*d) {
                return false;
            }
            let (r, s) = (to2(*c), to2(*d));
            let cross = |a: f64, b: f64| (a > 0.0 && b < 0.0) || (a < 0.0 && b > 0.0);
            [*c, *d].iter().any(|x| *x == a || *x == b) || !(cross(orient(&p, &q, &r), orient(&p, &q, &s)) && cross(orient(&r, &s, &p), orient(&r, &s, &q)))
        };
        if inside && lines.iter().all(clear) {
            lines.push([a, b]);
            out.push([a, b]);
        }
    };
    for l in &f.loops {
        let n = l.len();
        let Some(still) = (0..n).find(|k| !moved(l[*k])) else { continue };
        let mut k = 1;
        while k < n {
            let at = |k: usize| l[(still + k) % n];
            if !moved(at(k)) {
                k += 1;
                continue;
            }
            let first = k;
            while k < n && moved(at(k)) {
                k += 1;
            }
            let (a, c, d, b) = (at(first - 1), at(first), at(k - 1), at(k));
            take(a, b);
            if k - first >= 3 {
                take(c, d);
            }
            if k - first >= 2 && a != b {
                strips.push([a, c, d, b]);
            }
        }
    }
    (out, strips)
}

/// A face that stays flat cut again whole, with its points at `pos` and merged by `to`; None where that can't be done.
fn cut_whole(m: &HullMesh, f: &Face, pos: &[Vec3], to: &dyn Fn(u32) -> u32, what: &str) -> Option<Vec<MeshTri>> {
    let mut loops: Vec<Vec<u32>> = vec![];
    for l in &f.loops {
        // Without the sides a merge took, and without a spur it left, there and back.
        let mut out: Vec<u32> = vec![];
        for p in l.iter().map(|p| to(*p)) {
            if out.last() == Some(&p) {
                continue;
            }
            if l.len() > 2 && out.len() > 1 && out[out.len() - 2] == p {
                out.pop();
                continue;
            }
            out.push(p);
        }
        while out.len() > 1 && out.first() == out.last() {
            out.pop();
        }
        if out.len() > 2 || (l.len() == 2 && out.len() == 2) {
            loops.push(out);
        }
    }
    let lines: Vec<[u32; 2]> = hidden_lines(m, &f.tris).into_iter().map(|l| l.map(to)).filter(|[a, b]| a != b).collect();
    let cut = cut_again(&OldFace { m, tris: &f.tris }, &NewOutline { loops: &loops, lines: &lines, pos }, what).ok()?;
    cut.border.is_empty().then_some(cut.tris)
}

/// Puts new triangles in the place of some faces' own, each face's where its first one was.
fn put(m: &mut HullMesh, new: Vec<(&Face, Vec<MeshTri>)>) {
    if new.is_empty() {
        return;
    }
    let mut gone = vec![false; m.tris.len()];
    let mut at: HashMap<usize, Vec<MeshTri>> = HashMap::new();
    for (f, tris) in new {
        f.tris.iter().for_each(|i| gone[*i as usize] = true);
        at.insert(f.tris[0] as usize, tris);
    }
    // Where each old triangle goes.
    let mut now: Vec<Option<u32>> = Vec::with_capacity(gone.len());
    let mut n = 0;
    for (i, gone) in gone.iter().enumerate() {
        n += at.get(&i).map_or(0, |l| l.len() as u32);
        now.push((!gone).then_some(n));
        n += u32::from(!gone);
    }
    for (i, t) in std::mem::take(&mut m.tris).into_iter().enumerate() {
        // The halves of a new quad name each other by their places in the cut.
        let first = m.tris.len() as u32;
        m.tris.extend(at.remove(&i).into_iter().flatten().map(|t| MeshTri { face: NEW_FACE, quad_of: t.quad_of.map(|q| first + q), ..t }));
        if !gone[i] {
            m.tris.push(MeshTri { quad_of: t.quad_of.and_then(|q| now[q as usize]), ..t });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::hull::kernel::{faces_from_corners, mesh_faces, to_mesh, Corner, Poly};
    use crate::vec3::add_scaled;

    #[test]
    fn a_plane_is_fitted_to_all_corners_and_keeps_its_digits_far_out() {
        let far = |p: [f64; 3]| add(&p, &[65.0, 65.0, 65.0]);
        let ring = [[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [2.0, 2.0, 0.0], [0.0, 2.0, 0.0]].map(far);
        let p = fitted_plane(&ring).unwrap();
        assert!(p.off < 1e-12 && p.n == [0.0, 0.0, 1.0] && (p.at - 65.0).abs() < 1e-12);
        // One corner lifted: it and its neighbors share the error.
        let mut bent = ring;
        bent[2][2] += 0.004;
        assert!((fitted_plane(&bent).unwrap().off - 0.001).abs() < 1e-5);
        assert!(fitted_plane(&[[0.0; 3], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0]]).is_none() && fitted_plane(&[]).is_none());
    }

    /// A flat octagon seen from above, one face.
    fn octagon() -> Arc<Mesh> {
        let at = [[0.0, 1.0], [1.0, 0.0], [2.0, 0.0], [3.0, 1.0], [3.0, 2.0], [2.0, 3.0], [1.0, 3.0], [0.0, 2.0]];
        let corners = at.iter().map(|[x, y]| Corner { pos: [*x, *y, 0.0], uv: [*x, *y], normal: [0.0, 0.0, 1.0], extra: vec![0] }).collect();
        faces_from_corners(&[Poly { corners, attr: vec![0] }], "test").unwrap()
    }

    /// The octagon with the corners `up` names raised by `by`, folded: how many triangles each face has, most first, and the
    /// creases as places.
    fn raised(m: &Arc<Mesh>, up: &[[f64; 2]], by: &dyn Fn([f64; 2]) -> f64) -> (Vec<usize>, Vec<[Vec3; 2]>) {
        let mut h = to_mesh(m);
        let moved: Vec<bool> = h.pos.iter().map(|p| up.contains(&[p[0], p[1]])).collect();
        h.pos.iter_mut().zip(&moved).filter(|x| *x.1).for_each(|(p, _)| p[2] += by([p[0], p[1]]));
        let r = fold_moved(m, &mut h, &moved, &JsMap::new(), "test");
        let out = mesh_faces(&h, Some(m), None).unwrap();
        let mut sizes: Vec<usize> = faces_of(welded_view(&out)).all.iter().map(|f| f.tris.len()).collect();
        sizes.sort_unstable_by(|a, b| b.cmp(a));
        (sizes, r.creases.iter().map(|e| e.map(|p| h.pos[p as usize])).collect())
    }

    #[test]
    fn a_face_folds_along_the_line_beside_what_moved() {
        let m = octagon();
        // One corner up: a triangle, and the rest stays one face.
        let (sizes, creases) = raised(&m, &[[3.0, 1.0]], &|_| 0.5);
        assert_eq!((sizes, creases.len()), (vec![5, 1], 1));
        assert!([[2.0, 0.0, 0.0], [3.0, 2.0, 0.0]].iter().all(|p| creases[0].contains(p)));
        // Four corners up: they are one face, a strip of four corners bends or lies between, and the rest stays. The page is
        // shown the same.
        let side = [[3.0, 1.0], [3.0, 2.0], [2.0, 3.0], [2.0, 0.0]];
        assert_eq!(raised(&m, &side, &|_| 0.5).0, [2, 2, 2]);
        let points = side.iter().map(|[x, y]| [*x, *y, 0.0]).collect();
        let ahead = folds_ahead(&m, &MeshElements::Points { points }, "test").unwrap();
        assert_eq!((ahead.len(), ahead[0].creases.len(), ahead[0].tris.len()), (1, 2, 6));
        // Moved within the tolerance, or all together, nothing folds.
        assert_eq!(raised(&m, &[[3.0, 1.0]], &|_| 0.0005).0, [6]);
        let all: Vec<[f64; 2]> = to_mesh(&m).pos.iter().map(|p| [p[0], p[1]]).collect();
        assert_eq!(raised(&m, &all, &|p| p[0]).0, [6]);
        // All of them, each its own way: it comes apart along its cut. (Two loose triangles may count as one bent quad again.)
        let (sizes, creases) = raised(&m, &all, &|p| p[0] * p[0]);
        assert!(sizes.iter().sum::<usize>() == 6 && sizes.len() > 1 && creases.len() + 1 >= sizes.len());
    }

    #[test]
    fn a_corner_moved_onto_a_line_of_the_cut_has_the_face_cut_again() {
        // A wall with a gable, level and at a slant. Whichever corner the cut has as an ear goes down to the line between the two beside it.
        let turn = |a: f64| move |p: Vec3| [p[0] * a.cos() - p[1] * a.sin(), p[0] * a.sin() + p[1] * a.cos(), p[2]];
        for t in [turn(0.0), turn(0.7)] {
            let ring = [[0.1, 0.0, 0.0], [8.3, 0.0, 0.0], [8.3, 5.1, 0.0], [3.3, 9.0, 0.0], [0.1, 5.1, 0.0]].map(t);
            let corners = ring.iter().map(|p| Corner { pos: *p, uv: [p[0], p[1]], normal: [0.0, 0.0, 1.0], extra: vec![0] }).collect();
            let m = faces_from_corners(&[Poly { corners, attr: vec![0] }], "test").unwrap();
            let h = to_mesh(&m);
            let place = |h: &HullMesh, k: usize| h.pos.iter().position(|p| distance(p, &ring[k % 5]) < 1e-9).unwrap() as u32;
            let ears: Vec<[u32; 3]> = (0..5).map(|k| [place(&h, k), place(&h, k + 1), place(&h, k + 2)]).filter(|e| h.tris.iter().any(|t| e.iter().all(|p| t.v.contains(p)))).collect();
            assert_eq!(ears.len(), 2);
            for [a, ear, b] in ears {
                let mut h = h.clone();
                h.pos[ear as usize] = add_scaled(&h.pos[a as usize], &sub(&h.pos[b as usize], &h.pos[a as usize]), 0.39);
                let moved: Vec<bool> = (0..h.pos.len() as u32).map(|i| i == ear).collect();
                let r = fold_moved(&m, &mut h, &moved, &JsMap::new(), "test");
                assert!(r.creases.is_empty() && !r.recut.is_empty());
                let out = mesh_faces(&h, Some(&m), Some("test")).unwrap();
                let all = &faces_of(welded_view(&out)).all;
                assert_eq!((all.len(), all[0].tris.len(), all[0].loops[0].len()), (1, 3, 5));
            }
        }
    }

    #[test]
    fn a_quad_bends_and_never_folds() {
        let corner = |p: Vec3| Corner { pos: p, uv: [0.0; 2], normal: [0.0, 0.0, 1.0], extra: vec![0] };
        let m = faces_from_corners(&[Poly { corners: [[0.0; 3], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]].map(corner).to_vec(), attr: vec![0] }], "test").unwrap();
        assert!(raised(&m, &[[1.0, 1.0]], &|_| 0.5).1.is_empty());
    }
}
