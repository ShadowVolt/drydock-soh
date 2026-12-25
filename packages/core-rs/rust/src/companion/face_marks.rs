// SPDX-License-Identifier: MIT
//! What the user marked on faces (hidden, a detail weight, texels of its own, a paint layer's mask) through a new cut.
//!
//! A mark names a stored face by its corners, so a face cut into other triangles would lose it. Here the marks an edit left
//! without their stored face are put on what is there now, by place:
//! - **a mark that all of a face had goes to all of its new triangles,** also where the face grew past its old outline;
//! - **one that only part of it had goes by place:** to the new triangles that lie on the marked part and on nothing else;
//! - **never to a face the user didn't mark.** A new triangle over marked and unmarked faces both gets none.
//!
//! What can't be told stays as it was: the mark waits on corners nothing has, and is stale, as after any edit that took its
//! face away. So a mask that lost some of its area still says so (`lost_mask_notes`).
//!
//! By place, and not by what a tool says of its triangles, because the tools say only which triangles are one face, and most
//! give loose ones where they cut. Two faces lie on one another when they face one way in one plane and their areas meet:
//! two convex polygons clipped, so no sampling can miss a narrow one.
//!
//! **A part made from the faces of another** (`MadeFrom`: a piece taken off, a copy, a door of its leaves) has the marks of the
//! faces it was made of, by the same rule, and the seams, the pinned corners and the overlay mark besides (`marks_of_new_parts`).
//! What of the old part's went over whole is its own no more.
//!
//! **Where an edit says which face went where** (`FaceRun`) nothing is looked for by place: `marks_by_face`, for landing gear.

// A NaN is no yes.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use super::hidden_faces::faces_matched;
use super::surface_sheets::copy_sheets;
use super::surface_uv::{face_corners, faces_at, mark_of, marked_mesh, place, Mark, Place, MARK_PLACES, PIN_FT};
use super::surface_uv_follow::{cell_of, cells_near, pins_held, Cell};
use crate::build::hull::faces::{faces_of, Faces};
use crate::build::hull::fold::plane_of_loops;
use crate::build::hull::symmetry::some_faces;
use crate::build::hull::welded_view::{welded_view, WeldedView};
use crate::companion::{Companion, FaceDetail, FaceOwn, IdMap, LayerMask, MeshRef, PaintLayer, PaintStack, PendingSeam, Rec, SurfaceEntry, UvPin};
use crate::format::design::Design;
use crate::format::part_types::{DECAL, HULL, MESH};
use crate::format::parts::{Part, PartBody, PartId, StateId};
use crate::geometry::rasterise::FUZZ;
use crate::mesh::Mesh;
use crate::model::hull_motion::{FaceRun, MadeFrom};
use crate::model::mat4::{apply_point, determinant3, invert_affine, Mat4};
use crate::vec3::{add, area_twice, box_of, cross, cross2, distance, dot, length, scale, sub, unit_across, Bounds, Vec2, Vec3};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

/// Two faces lie in one plane when no corner of the new one is farther than this from the old one's plane: a hair more than a
/// joined face may be off its own.
const NEAR_FT: f64 = 0.005;

/// Less of the smaller of two triangles than this is a touch along a side.
const LEAST_SHARE: f64 = 0.01;

/// A triangle lies on the marked part of a face when this much of it does.
const MOST: f64 = 0.9;

/// A mark with more of its face than this under triangles that have none is told as lost.
const LOST_SHARE: f64 = 0.05;

/// `c` with the marks that `was` had on stored faces of `before`, and that no stored face of `after` has now, put on the
/// triangles in their place. `c` is `was` with its marks carried on the points that moved, entry for entry; `went` says where a
/// point of a part went, None when it stayed.
pub(crate) fn marks_after_cut(c: &Arc<Companion>, was: &Companion, before: &Design, after: &Design, went: &dyn Fn(PartId, &Vec3) -> Option<Vec3>) -> Arc<Companion> {
    let mut cuts = Cuts::new(before, after, went);
    let hidden = hidden_after(c, &mut cuts);
    let surface = c.surface.as_ref().zip(was.surface.as_ref()).and_then(|(s, old)| surface_after(s, old, &mut cuts));
    if hidden.is_none() && surface.is_none() {
        return c.clone();
    }
    let mut next = (**c).clone();
    if let Some(h) = hidden {
        next.hidden_faces = Arc::new(h);
    }
    if let Some(s) = surface {
        next.surface = Some(Arc::new(s));
    }
    Arc::new(next)
}

/// The hidden faces, or None when they stay. One whose own corner moved shows again, as it always has.
fn hidden_after(c: &Companion, cuts: &mut Cuts<'_>) -> Option<IdMap<Vec<Vec<Vec3>>>> {
    let mut out: Option<IdMap<Vec<Vec<Vec3>>>> = None;
    for (id, stored) in c.hidden_faces.iter() {
        let on = MeshRef { part: *id, state: None };
        let Some((m0, m1)) = cuts.changed(&on) else { continue };
        let there = faces_matched(m1, stored);
        if there.iter().all(|l| !l.is_empty()) {
            continue;
        }
        let held = faces_matched(m0, stored);
        if there.iter().zip(&held).all(|(now, old)| !now.is_empty() || old.is_empty()) {
            continue;
        }
        let r = cuts.recut([on, on], m0, m1);
        let lost: Vec<bool> = there.iter().zip(&held).map(|(now, old)| now.is_empty() && !old.is_empty() && !old.iter().any(|f| r.moved[*f as usize])).collect();
        let to = r.follow(&held, &lost);
        if to.is_empty() {
            continue;
        }
        let new = put(stored, to, &|f| Some(face_corners((m1, f))).filter(|at| at.len() >= MARK_PLACES));
        out.get_or_insert_with(|| (*c.hidden_faces).clone()).insert(*id, new);
    }
    out
}

/// The texture list with its face marks, or None when they stay.
fn surface_after(s: &SurfaceEntry, old: &SurfaceEntry, cuts: &mut Cuts<'_>) -> Option<SurfaceEntry> {
    let mut next = s.clone();
    let mut changed = false;
    if let (Some(now), Some(old)) = (&s.detail, &old.detail) {
        // Each weight by itself: to a face marked High, one marked Low is one without the mark.
        let mut to: HashMap<usize, Vec<FaceDetail>> = HashMap::new();
        for high in [true, false] {
            let at: Vec<usize> = (0..now.len()).filter(|i| now[*i].high == high).collect();
            let was: Vec<&FaceOwn> = old.iter().filter(|x| x.high == high).map(|x| &x.face).collect();
            let r = cuts.follow(&was, &at.iter().map(|i| &now[*i].face).collect::<Vec<_>>());
            to.extend(r.into_iter().map(|(k, l)| (at[k], l.into_iter().map(|face| FaceDetail { face, high }).collect())));
        }
        if !to.is_empty() {
            next.detail = Some(Arc::new(with(now, to)));
            changed = true;
        }
    }
    if let (Some(now), Some(old)) = (&s.own_texels, &old.own_texels) {
        let to = cuts.follow(&old.iter().collect::<Vec<_>>(), &now.iter().collect::<Vec<_>>());
        if !to.is_empty() {
            next.own_texels = Some(Arc::new(with(now, to)));
            changed = true;
        }
    }
    if let (Some(now), Some(old)) = (&s.stacks, &old.stacks) {
        let mut stacks: Option<Rec<Arc<PaintStack>>> = None;
        // A stack of a later version is kept as it was read.
        for (id, stack) in now.iter().filter(|(_, x)| x.as_read.is_none()) {
            let Some(old) = old.get(id) else { continue };
            let mut layers: Option<Vec<PaintLayer>> = None;
            for (i, l) in stack.layers.iter().enumerate() {
                let was = old.layers.iter().find(|x| x.id == l.id).and_then(|x| x.mask.as_ref());
                let (Some(mask), Some(was)) = (&l.mask, was.and_then(LayerMask::faces)) else { continue };
                let Some(now) = mask.faces() else { continue };
                let to = cuts.follow(&was.iter().collect::<Vec<_>>(), &now.iter().collect::<Vec<_>>());
                if !to.is_empty() {
                    layers.get_or_insert_with(|| stack.layers.clone())[i].mask = Some(mask.with_faces(with(now, to)));
                }
            }
            if let Some(layers) = layers {
                stacks.get_or_insert_with(|| (**now).clone()).insert(id.clone(), Arc::new(PaintStack { layers, ..(**stack).clone() }));
            }
        }
        if let Some(stacks) = stacks {
            next.stacks = Some(Arc::new(stacks));
            changed = true;
        }
    }
    changed.then_some(next)
}

/// A list with some of its entries replaced by others, in their place.
fn with<T: Clone>(l: &[T], mut to: HashMap<usize, Vec<T>>) -> Vec<T> {
    l.iter().enumerate().flat_map(|(i, x)| to.remove(&i).unwrap_or_else(|| vec![x.clone()])).collect()
}

/// The marks `l` with those of `to` on their new faces, each made a mark by `made`.
fn put<T: Clone>(l: &[T], to: Vec<Moved>, made: &dyn Fn(u32) -> Option<T>) -> Vec<T> {
    let one = |x: Moved| {
        let own = x.stays.then(|| l[x.mark].clone());
        (x.mark, own.into_iter().chain(x.to.into_iter().filter_map(made)).collect())
    };
    with(l, to.into_iter().map(one).collect())
}

/// Where one mark goes.
struct Moved {
    /// Its place in the list.
    mark: usize,
    /// The stored faces that have it now.
    to: Vec<u32>,
    /// It is kept on its old corners too, stale, as part of its face is under triangles without the mark, or gone.
    stays: bool,
}

/// The meshes an edit changed, each looked at once however many lists name it.
struct Cuts<'a> {
    before: &'a Design,
    after: &'a Design,
    went: &'a dyn Fn(PartId, &Vec3) -> Option<Vec3>,
    /// The marks are those from before a wrapper, held against the ones its edits carried (`marks_over_wrapper`).
    over: bool,
    /// The part another was made from, whose own triangles aren't some other part's; and whether it was mirrored on the way.
    source: Option<PartId>,
    /// A part that was there and took another's faces in (a union): its own triangles aren't that other's.
    into: Option<PartId>,
    flipped: bool,
    /// The triangles of the parts the edit took away: what a union lays beside a marked face was theirs.
    removed: Option<Vec<OldTri>>,
    /// By the mesh the marks were on and the one they go to.
    made: HashMap<[MeshRef; 2], Recut<'a>>,
}

impl<'a> Cuts<'a> {
    fn new(before: &'a Design, after: &'a Design, went: &'a dyn Fn(PartId, &Vec3) -> Option<Vec3>) -> Cuts<'a> {
        Cuts { before, after, went, over: false, source: None, into: None, flipped: false, removed: None, made: HashMap::new() }
    }

    /// The mesh marks were on before, and the one they go to.
    fn meshes(&self, [a, b]: &[MeshRef; 2]) -> Option<(&'a Arc<Mesh>, &'a Arc<Mesh>)> {
        Some((marked_mesh(self.before, a)?, marked_mesh(self.after, b)?))
    }

    /// A mesh before and after, when its shape is another one now.
    fn changed(&self, on: &MeshRef) -> Option<(&'a Arc<Mesh>, &'a Arc<Mesh>)> {
        let rev = |d: &Design| d.parts.held(on.part).map(|p| p.rev);
        if rev(self.before) == rev(self.after) {
            return None;
        }
        let (m0, m1) = (marked_mesh(self.before, on)?, marked_mesh(self.after, on)?);
        (!Arc::ptr_eq(&m0.shape, &m1.shape)).then_some((m0, m1))
    }

    fn recut(&mut self, on: [MeshRef; 2], m0: &'a Arc<Mesh>, m1: &'a Arc<Mesh>) -> &Recut<'a> {
        let (before, after, went, flipped) = (self.before, self.after, self.went, self.flipped);
        let (source, into) = (self.source, self.into);
        let removed = self.removed.get_or_insert_with(|| {
            let gone = before.parts.iter().filter(|p| Some(p.id) != source && (Some(p.id) == into || after.parts.held(p.id).is_none()));
            gone.flat_map(|p| p.meshes()).flat_map(|m| m.shape.pos.view().tris()).filter_map(|t| OldTri::of(None, t.map(|p| *p), None)).collect()
        });
        self.made.entry(on).or_insert_with(|| Recut::of(m0, m1, &|p| went(on[0].part, p), flipped, removed))
    }

    /// For each mark that goes somewhere, by its place in the list, the marks in its stead.
    fn follow(&mut self, was: &[&FaceOwn], now: &[&FaceOwn]) -> HashMap<usize, Vec<FaceOwn>> {
        if self.over {
            return self.follow_over(was, now);
        }
        let mut out = HashMap::new();
        // Lists that don't pair: the edit set its own marks.
        if was.len() != now.len() {
            return out;
        }
        let mut by_mesh: HashMap<MeshRef, Vec<usize>> = HashMap::new();
        was.iter().zip(now).enumerate().filter(|(_, (a, b))| a.on_mesh == b.on_mesh).for_each(|(i, (a, _))| by_mesh.entry(a.on_mesh).or_default().push(i));
        for (on, at) in by_mesh {
            let Some((m0, m1)) = self.changed(&on) else { continue };
            let there = faces_at(m1, at.iter().map(|i| &now[*i].at[..]));
            if there.iter().all(|l| !l.is_empty()) {
                continue;
            }
            let held = faces_at(m0, at.iter().map(|i| &was[*i].at[..]));
            let lost: Vec<bool> = there.iter().zip(&held).map(|(now, old)| now.is_empty() && !old.is_empty()).collect();
            if !lost.contains(&true) {
                continue;
            }
            for x in self.recut([on, on], m0, m1).follow(&held, &lost) {
                let own = x.stays.then(|| now[at[x.mark]].clone());
                out.insert(at[x.mark], own.into_iter().chain(x.to.iter().filter_map(|f| mark_of(on, (m1, *f)))).collect());
            }
        }
        out
    }

    /// The same over a wrapper: `was` are the marks before it, and `now` what its edits made of them. Those of `now` that are on
    /// nothing get the faces that marks of `was` go to and that nothing of `now` is on. The lists needn't pair, but as many must be
    /// lost as are found, or it can't be told which is which: then they stay as they are.
    fn follow_over(&mut self, was: &[&FaceOwn], now: &[&FaceOwn]) -> HashMap<usize, Vec<FaceOwn>> {
        let mut out = HashMap::new();
        let mut by_mesh: HashMap<MeshRef, Vec<usize>> = HashMap::new();
        now.iter().enumerate().for_each(|(i, x)| by_mesh.entry(x.on_mesh).or_default().push(i));
        for (on, at) in by_mesh {
            let Some((m0, m1)) = self.changed(&on) else { continue };
            let there = faces_at(m1, at.iter().map(|i| &now[*i].at[..]));
            if there.iter().all(|l| !l.is_empty()) {
                continue;
            }
            let old: Vec<&FaceOwn> = was.iter().filter(|x| x.on_mesh == on).copied().collect();
            let held = faces_at(m0, old.iter().map(|x| &x.at[..]));
            let stale: HashSet<Mark> = old.iter().zip(&held).filter(|x| x.1.is_empty()).map(|x| Mark::new(&x.0.at)).collect();
            let dead: Vec<usize> = at.iter().zip(&there).filter(|(i, l)| l.is_empty() && !stale.contains(&Mark::new(&now[**i].at))).map(|x| *x.0).collect();
            if dead.is_empty() {
                continue;
            }
            let live: HashSet<u32> = there.iter().flatten().copied().collect();
            let lost: Vec<bool> = held.iter().map(|l| !l.is_empty()).collect();
            let r = self.recut([on, on], m0, m1);
            let mut found = r.follow(&held, &lost);
            found.retain(|x| x.to.iter().all(|f| !live.contains(f)));
            // A mark whose face is told of by another of that face's.
            let faces = |x: &Moved| held[x.mark].iter().filter_map(|f| r.face_of(*f)).collect::<Vec<u32>>();
            let new: HashSet<u32> = found.iter().filter(|x| !x.to.is_empty()).flat_map(&faces).collect();
            found.retain(|x| !x.to.is_empty() || faces(x).iter().any(|f| new.contains(f)));
            if found.len() != dead.len() {
                continue;
            }
            for (i, x) in dead.into_iter().zip(found) {
                let own = x.stays.then(|| now[i].clone());
                out.insert(i, own.into_iter().chain(x.to.iter().filter_map(|f| mark_of(on, (m1, *f)))).collect());
            }
        }
        out
    }
}

/// `c` with the face marks looked at over a wrapper as a whole, after `marks_given_back`, which needs each list to be as long as it
/// was: a face cut into others changes that. The wrapper makes the far half anew, so its marks go where the wrapper took them.
/// `places`: where a corner of a part may be now.
pub(crate) fn marks_over_wrapper(c: &Arc<Companion>, was: &Companion, before: &Design, after: &Design, places: &dyn Fn(PartId, &Vec3) -> Vec<Vec3>) -> Arc<Companion> {
    let Some((s, old)) = c.surface.as_ref().zip(was.surface.as_ref()) else { return c.clone() };
    // The corners there are, by part: of the places a corner may be at, the one where there is one.
    let corners: RefCell<HashMap<PartId, HashMap<Cell, Vec<Vec3>>>> = RefCell::default();
    let went = |part: PartId, p: &Vec3| -> Option<Vec3> {
        let mut all = corners.borrow_mut();
        let mine = all.entry(part).or_insert_with(|| {
            let mut by: HashMap<Cell, Vec<Vec3>> = HashMap::new();
            for q in after.parts.held(part).into_iter().flat_map(|p| p.meshes()).flat_map(|m| m.shape.pos.view().iter()) {
                let l = by.entry(cell_of(q)).or_default();
                if !l.contains(q) {
                    l.push(*q);
                }
            }
            by
        });
        let at = |q: &Vec3| cells_near(q).iter().filter_map(|k| mine.get(k)).flatten().find(|r| (0..3).all(|k| (r[k] - q[k]).abs() <= PIN_FT)).copied();
        places(part, p).iter().find_map(at)
    };
    let mut cuts = Cuts { over: true, ..Cuts::new(before, after, &went) };
    match surface_after(s, old, &mut cuts) {
        Some(s) => Arc::new(Companion { surface: Some(Arc::new(s)), ..(**c).clone() }),
        None => c.clone(),
    }
}

// ------------------------------------------------------------------ parts made from others

/// One part made from another, with the meshes that answer to each other.
struct Origin<'a> {
    cuts: Cuts<'a>,
    from: &'a MadeFrom,
    /// The old mesh, then the new one.
    pairs: Vec<[MeshRef; 2]>,
    /// For each pair, what of the old mesh is near the new one, where that is a small part of it.
    near: &'a [Option<Near>],
}

impl<'a> Origin<'a> {
    /// The meshes of a pair: of the old one, only what is near the new one where that is small.
    fn meshes(&self, k: usize) -> Option<(&'a Arc<Mesh>, &'a Arc<Mesh>)> {
        let (m0, m1) = self.cuts.meshes(&self.pairs[k])?;
        Some((self.near[k].as_ref().map_or(m0, |n| &n.faces), m1))
    }

    /// Whether a mark on these corners may be on the old mesh of a pair as `meshes` gives it.
    fn reaches(&self, k: usize, at: &[Vec3]) -> bool {
        self.near[k].as_ref().is_none_or(|n| at.iter().all(|p| (0..3).all(|k| n.b.min[k] <= p[k] && p[k] <= n.b.max[k])))
    }
}

/// The faces of an old mesh that a new part made of a piece of it can have anything of: without this, each of a thousand pieces
/// is held against every face of the part they were.
struct Near {
    /// Whole faces, as the user has them, those that come near the new part.
    faces: Arc<Mesh>,
    /// A box round all of those.
    b: Bounds,
}

/// Each face of a mesh as the user has it, by its place in `faces_of`, with its box.
fn face_boxes(m: &Arc<Mesh>) -> Vec<Bounds> {
    let v = welded_view(m);
    let none = Bounds { min: [f64::INFINITY; 3], max: [f64::NEG_INFINITY; 3] };
    faces_of(v).all.iter().map(|f| box_of(f.tris.iter().flat_map(|i| v.m.tris[*i as usize].v).map(|p| &v.m.pos[p as usize])).unwrap_or(none)).collect()
}

impl Near {
    /// None where the new mesh `m1` is no small part of `m0`, whose faces' boxes are `boxes`, moved by `m`.
    fn of(m0: &Arc<Mesh>, boxes: &[Bounds], m1: &Mesh, m: &Mat4) -> Option<Near> {
        let back = invert_affine(m).ok()?;
        let points: Vec<Vec3> = m1.shape.pos.view().iter().map(|p| apply_point(&back, p)).collect();
        let b = box_of(&points)?;
        // More than a facet may pass by the one it replaces (`Recut::of`), and more than a mark's places are rounded by.
        let by = 0.2 * distance(&b.min, &b.max) + 2.0 * NEAR_FT;
        let all = &faces_of(welded_view(m0)).all;
        let meets = |x: &Bounds| (0..3).all(|k| x.min[k] <= b.max[k] + by && x.max[k] >= b.min[k] - by);
        let mut ids: Vec<u32> = vec![];
        let mut round = b;
        for (f, x) in all.iter().zip(boxes).filter(|(_, x)| meets(x)) {
            ids.extend(&f.stored);
            // Past half of it nothing is saved.
            if ids.len() * 2 > m0.faces() as usize {
                return None;
            }
            for k in 0..3 {
                (round.min[k], round.max[k]) = (round.min[k].min(x.min[k]), round.max[k].max(x.max[k]));
            }
        }
        ids.sort_unstable();
        for k in 0..3 {
            (round.min[k], round.max[k]) = (round.min[k] - NEAR_FT, round.max[k] + NEAR_FT);
        }
        Some(Near { faces: some_faces(m0, &ids), b: round })
    }
}

/// The meshes marks are kept by, of a part: its own, or its states'.
fn refs_of(p: &Part) -> Vec<Option<StateId>> {
    match &p.body {
        PartBody::State(s) => s.meshes.iter().map(|m| Some(m.state)).collect(),
        PartBody::Path(_) => vec![],
        _ => vec![None],
    }
}

/// `c` with what the user marked on the faces that parts were made from on those parts too: hidden faces, detail, own texels,
/// masks, seams and pinned corners, each where the new part has it, and the overlay mark. `was`: the companion before the edit,
/// which still knows the parts it took away. A mark that the old part has no face for any more, and a new one has, moves over; one
/// both have, as after a copy, is on both. A stale one stays put.
pub(crate) fn marks_of_new_parts(c: &Arc<Companion>, was: &Companion, before: &Design, after: &Design, made: &[MadeFrom]) -> Arc<Companion> {
    let marked: HashSet<PartId> = marked_parts(was);
    let made: Vec<&MadeFrom> = made.iter().filter(|x| marked.contains(&x.of)).collect();
    if made.is_empty() {
        return c.clone();
    }
    let ways: Vec<Box<dyn Fn(PartId, &Vec3) -> Option<Vec3>>> = made.iter().map(|x| {
        let m = x.m;
        Box::new(move |_: PartId, p: &Vec3| Some(apply_point(&m, p))) as Box<dyn Fn(PartId, &Vec3) -> Option<Vec3>>
    }).collect();
    // Each origin with its pairs of meshes, and what of the old ones is near the new.
    let mut boxes: HashMap<MeshRef, Vec<Bounds>> = HashMap::new();
    let mut each = vec![];
    for (from, went) in made.iter().zip(&ways) {
        let (Some(p), Some(q)) = (before.parts.held(from.of), after.parts.held(from.new)) else { continue };
        let mut pairs = vec![];
        for a in refs_of(p) {
            // A part with one mesh made into a door is in each state the door has; a state is that state again.
            let to = refs_of(q).into_iter().filter(|b| a.is_none() || *b == a);
            pairs.extend(to.map(|b| [MeshRef { part: from.of, state: a }, MeshRef { part: from.new, state: b }]));
        }
        let near: Vec<Option<Near>> = pairs.iter().map(|[a, b]| {
            let (m0, m1) = (marked_mesh(before, a)?, marked_mesh(after, b)?);
            Near::of(m0, boxes.entry(*a).or_insert_with(|| face_boxes(m0)), m1, &from.m)
        }).collect();
        each.push((*from, went, pairs, near));
    }
    let mut origins: Vec<Origin<'_>> = vec![];
    for (from, went, pairs, near) in &each {
        let into = before.parts.held(from.new).map(|p| p.id);
        let cuts = Cuts { source: Some(from.of), into, flipped: determinant3(&from.m) < 0.0, ..Cuts::new(before, after, &**went) };
        origins.push(Origin { cuts, from, pairs: pairs.clone(), near });
    }

    let mut next = (**c).clone();
    if let Some(h) = hidden_of_new(c, was, after, &mut origins) {
        next.hidden_faces = Arc::new(h);
    }
    if let Some(s) = c.surface.as_ref().zip(was.surface.as_ref()).and_then(|(s, old)| surface_of_new(s, old, before, after, &mut origins)) {
        next.surface = Some(Arc::new(s));
    }
    Arc::new(next)
}

/// The parts that have any mark.
fn marked_parts(c: &Companion) -> HashSet<PartId> {
    let mut out: HashSet<PartId> = c.hidden_faces.keys().copied().collect();
    let Some(s) = &c.surface else { return out };
    out.extend(s.detail.iter().flat_map(|l| l.iter()).map(|x| x.face.on_mesh.part));
    out.extend(s.own_texels.iter().flat_map(|l| l.iter()).map(|x| x.on_mesh.part));
    out.extend(s.seams.iter().flat_map(|l| l.iter()).map(|x| x.on_mesh.part));
    out.extend(s.uv_pins.iter().flat_map(|l| l.iter()).map(|x| x.on_mesh.part));
    out.extend(s.overlays.iter().flat_map(|o| o.keys()).copied());
    // Marks and panel lines (surface_sheets.rs).
    out.extend(s.marks.iter().flat_map(|m| m.keys()).chain(s.lines.iter().flat_map(|l| l.keys())).copied());
    let layers = s.stacks.iter().flat_map(|s| s.values()).filter(|s| s.as_read.is_none()).flat_map(|s| &s.layers);
    for l in layers {
        if let Some(f) = l.mask.as_ref().and_then(LayerMask::faces) {
            out.extend(f.iter().map(|x| x.on_mesh.part));
        }
    }
    out
}

fn hidden_of_new(c: &Companion, was: &Companion, after: &Design, origins: &mut [Origin<'_>]) -> Option<IdMap<Vec<Vec<Vec3>>>> {
    let mut out: Option<IdMap<Vec<Vec<Vec3>>>> = None;
    let mut new: IdMap<Vec<Vec<Vec3>>> = IdMap::new();
    let mut went: HashMap<PartId, HashSet<usize>> = HashMap::new();
    for o in origins.iter_mut() {
        let Some(stored) = was.hidden_faces.get(&o.from.of).filter(|l| !l.is_empty()) else { continue };
        if !after.parts.held(o.from.new).is_some_and(|p| matches!(p.ty, HULL | MESH)) {
            continue;
        }
        for (k, pair) in o.pairs.clone().into_iter().enumerate().filter(|(_, p)| p[0].state.is_none() && p[1].state.is_none()) {
            let Some((m0, m1)) = o.meshes(k) else { continue };
            let at: Vec<usize> = (0..stored.len()).filter(|i| o.reaches(k, &stored[*i])).collect();
            let held = faces_matched(m0, &at.iter().map(|i| stored[*i].clone()).collect::<Vec<_>>());
            let lost: Vec<bool> = held.iter().map(|l| !l.is_empty()).collect();
            // The number of a part that is new may have been one's that left some: they are replaced.
            let mine = new.entry(o.from.new).or_insert_with(|| if o.cuts.into.is_some() { c.hidden_faces.get(&o.from.new).cloned().unwrap_or_default() } else { vec![] });
            if !lost.contains(&true) {
                continue;
            }
            for x in o.cuts.recut(pair, m0, m1).follow(&held, &lost) {
                let faces: Vec<Vec<Vec3>> = x.to.iter().map(|f| face_corners((m1, *f))).filter(|at| at.len() >= MARK_PLACES).collect();
                if !faces.is_empty() {
                    went.entry(o.from.of).or_default().insert(at[x.mark]);
                }
                mine.extend(faces);
            }
        }
    }
    for (id, mut l) in new {
        let mut seen: HashSet<Mark> = HashSet::new();
        l.retain(|at| seen.insert(Mark::new(at)));
        let out = out.get_or_insert_with(|| (*c.hidden_faces).clone());
        if l.is_empty() { drop(out.remove(&id)) } else { drop(out.insert(id, l)) }
    }
    for (id, marks) in went {
        let (Some(stored), Some(m)) = (was.hidden_faces.get(&id), marked_mesh(after, &MeshRef { part: id, state: None })) else { continue };
        let there = faces_matched(m, stored);
        let off: Vec<&Vec<Vec3>> = marks.into_iter().filter(|i| there[*i].is_empty()).map(|i| &stored[i]).collect();
        let Some(out) = out.as_mut().filter(|_| !off.is_empty()) else { continue };
        if let Some(l) = out.get_mut(&id) {
            l.retain(|x| !off.contains(&x));
            if l.is_empty() {
                out.remove(&id);
            }
        }
    }
    out
}

/// What a list gains and what leaves it.
struct Handed<T> {
    add: Vec<T>,
    off: Vec<T>,
}

impl<T: Clone + PartialEq> Handed<T> {
    /// The list with it, or None when it stays. An empty one is none.
    fn on(self, now: &Option<Arc<Vec<T>>>) -> Option<Option<Arc<Vec<T>>>> {
        let was: &[T] = now.as_ref().map_or(&[], |l| l);
        let l = self.of(was)?;
        Some((!l.is_empty()).then(|| Arc::new(l)))
    }

    fn of(self, was: &[T]) -> Option<Vec<T>> {
        if self.add.is_empty() && self.off.is_empty() {
            return None;
        }
        let mut l: Vec<T> = was.iter().filter(|x| !self.off.contains(x)).cloned().collect();
        l.extend(self.add);
        Some(l)
    }
}

fn surface_of_new(s: &SurfaceEntry, old: &SurfaceEntry, before: &Design, after: &Design, origins: &mut [Origin<'_>]) -> Option<SurfaceEntry> {
    let mut next = s.clone();
    let mut changed = false;
    let detail = {
        let mut all = Handed { add: vec![], off: vec![] };
        for high in [true, false] {
            let list: Vec<&FaceOwn> = old.detail.iter().flat_map(|l| l.iter()).filter(|x| x.high == high).map(|x| &x.face).collect();
            let h = faces_handed(&list, after, origins);
            all.add.extend(h.add.into_iter().map(|face| FaceDetail { face, high }));
            all.off.extend(h.off.into_iter().map(|face| FaceDetail { face, high }));
        }
        all
    };
    if let Some(l) = detail.on(&s.detail) {
        next.detail = l;
        changed = true;
    }
    if let Some(l) = faces_handed(&old.own_texels.iter().flat_map(|l| l.iter()).collect::<Vec<_>>(), after, origins).on(&s.own_texels) {
        next.own_texels = l;
        changed = true;
    }
    if let Some(l) = seams_handed(old, before, after, origins).on(&s.seams) {
        next.seams = l;
        changed = true;
    }
    if let Some(l) = pins_handed(old, before, after, origins).on(&s.uv_pins) {
        next.uv_pins = l;
        changed = true;
    }
    if let (Some(now), Some(old)) = (&s.stacks, &old.stacks) {
        let mut stacks: Option<Rec<Arc<PaintStack>>> = None;
        for (id, stack) in now.iter().filter(|(_, x)| x.as_read.is_none()) {
            let Some(old) = old.get(id) else { continue };
            let mut layers: Option<Vec<PaintLayer>> = None;
            for (i, l) in stack.layers.iter().enumerate() {
                let was = old.layers.iter().find(|x| x.id == l.id).and_then(|x| x.mask.as_ref());
                let (Some(mask), Some(was)) = (&l.mask, was.and_then(LayerMask::faces)) else { continue };
                let Some(now) = mask.faces() else { continue };
                if let Some(faces) = faces_handed(&was.iter().collect::<Vec<_>>(), after, origins).of(now) {
                    layers.get_or_insert_with(|| stack.layers.clone())[i].mask = Some(mask.with_faces(faces));
                }
            }
            if let Some(layers) = layers {
                stacks.get_or_insert_with(|| (**now).clone()).insert(id.clone(), Arc::new(PaintStack { layers, ..(**stack).clone() }));
            }
        }
        if let Some(stacks) = stacks {
            next.stacks = Some(Arc::new(stacks));
            changed = true;
        }
    }
    // An overlay, or a part that never follows, in pieces is that still.
    for o in origins.iter().filter(|o| o.cuts.into.is_none() && o.pairs.iter().any(|p| p[1].state.is_none())) {
        let Some(mode) = old.overlays.as_ref().and_then(|l| l.get(&o.from.of)) else { continue };
        let mut all = next.overlays.as_deref().cloned().unwrap_or_default();
        all.insert(o.from.new, *mode);
        next.overlays = Some(Arc::new(all));
        changed = true;
    }
    // A Decal part made whole from a mark or from panel lines is one as well. A piece of one isn't.
    let faces = |d: &Design, id: PartId| d.parts.held(id).filter(|p| p.ty == DECAL).and_then(|p| Some(p.meshes().next()?.faces()));
    let whole = |o: &Origin<'_>| o.cuts.into.is_none() && faces(before, o.from.of).is_some_and(|n| faces(after, o.from.new) == Some(n));
    let alone = |x: &MadeFrom| origins.iter().filter(|o| o.from.new == x.new).count() == 1;
    let copies: Vec<&MadeFrom> = origins.iter().filter(|o| whole(o) && alone(o.from)).map(|o| o.from).collect();
    if let Some(e) = copy_sheets(&next, old, &copies) {
        next = e;
        changed = true;
    }
    changed.then_some(next)
}

/// Face marks of one list on the parts made from those they are on.
fn faces_handed(was: &[&FaceOwn], after: &Design, origins: &mut [Origin<'_>]) -> Handed<FaceOwn> {
    let (mut add, mut went) = (vec![], HashSet::new());
    let mut seen: HashSet<(MeshRef, Mark)> = HashSet::new();
    let mut by_mesh: HashMap<MeshRef, Vec<usize>> = HashMap::new();
    was.iter().enumerate().for_each(|(i, x)| by_mesh.entry(x.on_mesh).or_default().push(i));
    for o in origins.iter_mut() {
        for (k, pair) in o.pairs.clone().iter().enumerate() {
            let Some(at) = by_mesh.get(&pair[0]) else { continue };
            let at: Vec<usize> = at.iter().copied().filter(|i| o.reaches(k, &was[*i].at)).collect();
            let Some((m0, m1)) = o.meshes(k).filter(|_| !at.is_empty()) else { continue };
            let held = faces_at(m0, at.iter().map(|i| &was[*i].at[..]));
            let lost: Vec<bool> = held.iter().map(|l| !l.is_empty()).collect();
            if !lost.contains(&true) {
                continue;
            }
            for x in o.cuts.recut(*pair, m0, m1).follow(&held, &lost) {
                for face in x.to.iter().filter_map(|f| mark_of(pair[1], (m1, *f))) {
                    went.insert(at[x.mark]);
                    if seen.insert((pair[1], Mark::new(&face.at))) {
                        add.push(face);
                    }
                }
            }
        }
    }
    let mut off = vec![];
    for (on, at) in by_mesh {
        let at: Vec<usize> = at.into_iter().filter(|i| went.contains(i)).collect();
        let Some(m) = marked_mesh(after, &on).filter(|_| !at.is_empty()) else { continue };
        let there = faces_at(m, at.iter().map(|i| &was[*i].at[..]));
        off.extend(at.iter().zip(there).filter(|x| x.1.is_empty()).map(|(i, _)| was[*i].clone()));
    }
    Handed { add, off }
}

fn seams_handed(old: &SurfaceEntry, before: &Design, after: &Design, origins: &[Origin<'_>]) -> Handed<PendingSeam> {
    let mut out = Handed { add: vec![], off: vec![] };
    let Some(seams) = old.seams.as_ref().filter(|l| !l.is_empty()) else { return out };
    let edges = |d: &Design, on: &MeshRef| -> HashSet<Mark> {
        let tris = marked_mesh(d, on).into_iter().flat_map(|m| m.shape.pos.view().tris());
        tris.flat_map(|[a, b, c]| [[*a, *b], [*b, *c], [*c, *a]]).map(|e| Mark::new(&e)).collect()
    };
    let mut went: HashMap<MeshRef, Vec<&PendingSeam>> = HashMap::new();
    // The seams on each old mesh that are on an edge of it, found once for all its pieces.
    let mut live: HashMap<MeshRef, Vec<&PendingSeam>> = HashMap::new();
    for o in origins {
        for [a, b] in &o.pairs {
            let mine = live.entry(*a).or_insert_with(|| {
                let mine: Vec<&PendingSeam> = seams.iter().filter(|x| x.on_mesh == *a).collect();
                let was = if mine.is_empty() { HashSet::new() } else { edges(before, a) };
                mine.into_iter().filter(|x| was.contains(&Mark::new(&[x.a, x.b]))).collect()
            });
            if mine.is_empty() {
                continue;
            }
            let now = edges(after, b);
            for x in mine.iter().copied() {
                let to = PendingSeam { on_mesh: *b, a: apply_point(&o.from.m, &x.a), b: apply_point(&o.from.m, &x.b), on: x.on };
                if now.contains(&Mark::new(&[to.a, to.b])) {
                    out.add.push(to);
                    went.entry(*a).or_default().push(x);
                }
            }
        }
    }
    for (on, l) in went.into_iter().filter(|(on, _)| marked_mesh(after, on).is_some()) {
        let there = edges(after, &on);
        out.off.extend(l.into_iter().filter(|x| !there.contains(&Mark::new(&[x.a, x.b]))).cloned());
    }
    out
}

fn pins_handed(old: &SurfaceEntry, before: &Design, after: &Design, origins: &[Origin<'_>]) -> Handed<UvPin> {
    let mut out = Handed { add: vec![], off: vec![] };
    let Some(pins) = old.uv_pins.as_ref().filter(|l| !l.is_empty()) else { return out };
    let (was, stays) = (pins_held(before, pins), pins_held(after, pins));
    let mut tries: Vec<(usize, UvPin)> = vec![];
    for o in origins {
        for [a, b] in &o.pairs {
            let mine = pins.iter().enumerate().filter(|(i, x)| was[*i] && x.on_mesh == *a);
            tries.extend(mine.map(|(i, x)| (i, UvPin { on_mesh: *b, at: apply_point(&o.from.m, &x.at), ..x.clone() })));
        }
    }
    let held = pins_held(after, &tries.iter().map(|x| x.1.clone()).collect::<Vec<_>>());
    let mut went = HashSet::new();
    for ((i, x), _) in tries.into_iter().zip(held).filter(|x| x.1) {
        went.insert(i);
        out.add.push(x);
    }
    let there = |x: &UvPin| marked_mesh(after, &x.on_mesh).is_some();
    out.off.extend(pins.iter().enumerate().filter(|(i, x)| went.contains(i) && !stays[*i] && there(x)).map(|x| x.1.clone()));
    out
}

// ------------------------------------------------------------------ faces taken over one by one

/// Where marks come from, face by face: `companion` has them on the meshes of `design`.
pub(crate) struct FacesFrom<'a> {
    pub companion: &'a Companion,
    pub design: &'a Design,
    pub runs: &'a [FaceRun],
}

/// `c` with the detail weights, own texels and mask faces of faces that were taken over one by one. A face of `after` in some run has the
/// marks of the faces it was, whatever `c` says of it; of two detail weights the first source's. Faces in no run keep what they have.
/// On a mesh with a run, a mark that lies on nothing any more goes: the runs say where its face is. Hidden faces aren't among them, as
/// only Mesh and Hull parts have any.
pub(crate) fn marks_by_face(c: &Arc<Companion>, after: &Design, from: &[FacesFrom<'_>]) -> Arc<Companion> {
    let Some(s) = &c.surface else { return c.clone() };
    let old: Vec<Option<&Arc<SurfaceEntry>>> = from.iter().map(|x| x.companion.surface.as_ref()).collect();
    let mut next: Option<SurfaceEntry> = None;

    let weights = |s: &SurfaceEntry| -> Vec<(FaceOwn, bool)> { s.detail.iter().flat_map(|l| l.iter()).map(|x| (x.face.clone(), x.high)).collect() };
    if let Some(l) = by_face(&weights(s), &old.iter().map(|s| s.map_or_else(Vec::new, |s| weights(s))).collect::<Vec<_>>(), after, from) {
        let l: Vec<FaceDetail> = l.into_iter().map(|(face, high)| FaceDetail { face, high }).collect();
        next.get_or_insert_with(|| (**s).clone()).detail = (!l.is_empty()).then(|| Arc::new(l));
    }
    let plain = |l: &[FaceOwn]| -> Vec<(FaceOwn, ())> { l.iter().map(|x| (x.clone(), ())).collect() };
    let texels = |s: &SurfaceEntry| s.own_texels.as_ref().map_or_else(Vec::new, |l| plain(l));
    if let Some(l) = by_face(&texels(s), &old.iter().map(|s| s.map_or_else(Vec::new, |s| texels(s))).collect::<Vec<_>>(), after, from) {
        let l: Vec<FaceOwn> = l.into_iter().map(|x| x.0).collect();
        next.get_or_insert_with(|| (**s).clone()).own_texels = (!l.is_empty()).then(|| Arc::new(l));
    }
    // A stack of a later version is kept as it was read.
    let mut stacks: Option<Rec<Arc<PaintStack>>> = None;
    for (id, stack) in s.stacks.iter().flat_map(|l| l.iter()).filter(|(_, x)| x.as_read.is_none()) {
        let mut layers: Option<Vec<PaintLayer>> = None;
        for (i, l) in stack.layers.iter().enumerate() {
            let Some((mask, now)) = l.mask.as_ref().and_then(|m| Some((m, m.faces()?))) else { continue };
            let was = |s: &Option<&Arc<SurfaceEntry>>| {
                let old = s.and_then(|s| s.stacks.as_ref()?.get(id)).and_then(|x| x.layers.iter().find(|x| x.id == l.id));
                old.and_then(|x| x.mask.as_ref()?.faces()).map_or_else(Vec::new, |l| plain(l))
            };
            if let Some(faces) = by_face(&plain(now), &old.iter().map(was).collect::<Vec<_>>(), after, from) {
                layers.get_or_insert_with(|| stack.layers.clone())[i].mask = Some(mask.with_faces(faces.into_iter().map(|x| x.0).collect()));
            }
        }
        if let (Some(layers), Some(all)) = (layers, &s.stacks) {
            stacks.get_or_insert_with(|| (**all).clone()).insert(id.clone(), Arc::new(PaintStack { layers, ..(**stack).clone() }));
        }
    }
    if let Some(l) = stacks {
        next.get_or_insert_with(|| (**s).clone()).stacks = Some(Arc::new(l));
    }
    next.map_or_else(|| c.clone(), |s| Arc::new(Companion { surface: Some(Arc::new(s)), ..(**c).clone() }))
}

/// One list of marks for `marks_by_face`, each with what it says of its face; None when it stays. `old`: the list as each source has it.
fn by_face<K: Copy + PartialEq>(now: &[(FaceOwn, K)], old: &[Vec<(FaceOwn, K)>], after: &Design, from: &[FacesFrom<'_>]) -> Option<Vec<(FaceOwn, K)>> {
    if now.is_empty() && old.iter().all(Vec::is_empty) {
        return None;
    }
    // What a mesh's faces have, by the number of the face.
    let on_faces = |l: &[(FaceOwn, K)], d: &Design, on: &MeshRef| -> HashMap<u32, K> {
        let mine: Vec<&(FaceOwn, K)> = l.iter().filter(|x| x.0.on_mesh == *on).collect();
        let Some(m) = marked_mesh(d, on).filter(|_| !mine.is_empty()) else { return HashMap::new() };
        let held = faces_at(m, mine.iter().map(|x| &x.0.at[..]));
        mine.iter().zip(held).flat_map(|(x, faces)| faces.into_iter().map(|f| (f, x.1))).collect()
    };
    // By mesh: the faces in runs, and what each is to have.
    let mut taken: HashMap<MeshRef, (HashSet<u32>, BTreeMap<u32, K>)> = HashMap::new();
    for (x, l) in from.iter().zip(old) {
        let mut held: HashMap<MeshRef, HashMap<u32, K>> = HashMap::new();
        for r in x.runs {
            let Some(m) = marked_mesh(after, &r.to) else { continue };
            let marks = held.entry(r.from).or_insert_with(|| on_faces(l, x.design, &r.from));
            let (faces, want) = taken.entry(r.to).or_default();
            for i in (0..r.faces).filter(|i| r.at + i < m.faces()) {
                faces.insert(r.at + i);
                if let Some(k) = marks.get(&(r.first + i)) {
                    want.entry(r.at + i).or_insert(*k);
                }
            }
        }
    }
    let mut keep = vec![true; now.len()];
    let mut add = vec![];
    // In an order of their own, so that the same edit always gives the same list.
    let mut meshes: Vec<_> = taken.into_iter().collect();
    meshes.sort_by_key(|(on, _)| (on.part, on.state));
    for (on, (faces, mut want)) in meshes {
        let Some(m) = marked_mesh(after, &on) else { continue };
        let mine: Vec<usize> = (0..now.len()).filter(|i| now[*i].0.on_mesh == on).collect();
        let held = if mine.is_empty() { vec![] } else { faces_at(m, mine.iter().map(|i| &now[*i].0.at[..])) };
        for (i, held) in mine.into_iter().zip(held) {
            // One mark may lie on several faces in one place.
            let right = |f: &u32| !faces.contains(f) || want.get(f) == Some(&now[i].1);
            keep[i] = !held.is_empty() && held.iter().all(right);
            if keep[i] {
                want.retain(|f, _| !held.contains(f));
            }
        }
        add.extend(want.into_iter().filter_map(|(f, k)| Some((mark_of(on, (m, f))?, k))));
    }
    if add.is_empty() && !keep.contains(&false) {
        return None;
    }
    Some(now.iter().zip(keep).filter(|x| x.1).map(|x| x.0.clone()).chain(add).collect())
}

/// A triangle that was there before, where the edit's moves put it.
struct OldTri {
    /// Its stored face; None for one of another part.
    face: Option<u32>,
    p: [Vec3; 3],
    /// The plane it lies in: its face's where that is flat, else its own.
    n: Vec3,
    at: f64,
    area: f64,
    around: f64,
    b: Bounds,
}

/// A triangle's own plane, as its unit normal and how far along that it lies. None for one so narrow that rounding made it.
fn plane_of(p: &[Vec3; 3]) -> Option<(Vec3, f64)> {
    let n = cross(&sub(&p[1], &p[0]), &sub(&p[2], &p[0]));
    let l = length(&n);
    if !(l > 2.0 * FUZZ * around(p)) {
        return None;
    }
    let n = scale(&n, 1.0 / l);
    Some((n, dot(&n, &p[0])))
}

fn around(p: &[Vec3; 3]) -> f64 {
    distance(&p[0], &p[1]) + distance(&p[1], &p[2]) + distance(&p[2], &p[0])
}

fn area_of(p: &[Vec3; 3]) -> f64 {
    length(&cross(&sub(&p[1], &p[0]), &sub(&p[2], &p[0]))) / 2.0
}

impl OldTri {
    fn of(face: Option<u32>, p: [Vec3; 3], plane: Option<(Vec3, f64)>) -> Option<OldTri> {
        let own = plane_of(&p)?;
        let (n, at) = plane.unwrap_or(own);
        Some(OldTri { face, p, n, at, area: area_of(&p), around: around(&p), b: box_of(&p)? })
    }
}

/// How a new stored face lies on an old one.
struct Over {
    face: Option<u32>,
    area: f64,
    /// In its plane; else it only passes close by, as the facets of a bent surface do that is cut with fewer.
    flat: bool,
}

/// One mesh whose stored faces an edit made anew, in part or whole.
struct Recut<'a> {
    v0: &'a WeldedView,
    v1: &'a WeldedView,
    /// For each old stored face, whether a corner of it moved.
    moved: Vec<bool>,
    /// For each old stored face, the new ones on its corners.
    stays: Vec<Vec<u32>>,
    /// For each new stored face, the old ones on its corners.
    from: Vec<Vec<u32>>,
    /// The area of the old stored faces that are gone; 0 for one of needles alone.
    gone: HashMap<u32, f64>,
    /// The new stored faces on nobody's corners: what they lie on, and their areas.
    over: HashMap<u32, (Vec<Over>, f64)>,
    /// The faces that have some of those, as places in `faces_of(v1).all`.
    cut: Vec<u32>,
    /// The old faces (places in `faces_of(v0).all`) that lie in no plane any more, with the way they faced.
    bent: HashMap<u32, Vec3>,
    /// The old faces with gone stored faces that have a corner at a place.
    corners: HashMap<Place, Vec<u32>>,
}

/// What a new stored face lies on, as one list of marks sees it.
#[derive(Default)]
struct Seen {
    /// The face of the first marked one under it.
    hit: Option<u32>,
    /// How much of it lies on marked ones.
    share: f64,
    /// It lies on an unmarked one, or passes close by one.
    other: bool,
    beside: bool,
    /// Told by its corners: its face was folded.
    folded: bool,
}

impl<'a> Recut<'a> {
    fn of(m0: &'a Arc<Mesh>, m1: &'a Arc<Mesh>, went: &dyn Fn(&Vec3) -> Option<Vec3>, flipped: bool, removed: &[OldTri]) -> Recut<'a> {
        let (v0, v1) = (welded_view(m0), welded_view(m1));
        let (f0, f1) = (faces_of(v0), faces_of(v1));
        // Each place asked once: many corners share it.
        let mut known: HashMap<[u64; 3], Option<Vec3>> = HashMap::new();
        let mut to = |p: &Vec3| *known.entry(p.map(|x| (x + 0.0).to_bits())).or_insert_with(|| went(p).filter(|q| q != p));

        let mut there: HashMap<Mark, Vec<u32>> = HashMap::new();
        (0..m1.faces()).for_each(|f| there.entry(Mark::new(&face_corners((m1, f)))).or_default().push(f));
        let (mut stays, mut from) = (vec![vec![]; m0.faces() as usize], vec![vec![]; m1.faces() as usize]);
        let mut moved = vec![false; m0.faces() as usize];
        for f in 0..m0.faces() {
            let at: Vec<Vec3> = m0.shape.pos.view().iter_of(m0.corners(f)).map(|p| {
                let q = to(p);
                moved[f as usize] |= q.is_some();
                q.unwrap_or(*p)
            }).collect();
            if let Some(l) = there.get(&Mark::new(&at)) {
                l.iter().for_each(|t| from[*t as usize].push(f));
                stays[f as usize].clone_from(l);
            }
        }

        let (mut olds, mut gone, mut bent, mut corners) = (vec![], HashMap::new(), HashMap::new(), HashMap::<Place, Vec<u32>>::new());
        let mut planes: HashMap<u32, Option<(Vec3, f64)>> = HashMap::new();
        for f in (0..m0.faces()).filter(|f| stays[*f as usize].is_empty()) {
            let of = f0.of_stored.get(f as usize).copied();
            let plane = of.and_then(|n| {
                let face = f0.all.get(n as usize)?;
                *planes.entry(n).or_insert_with(|| {
                    let points = face.tris.iter().flat_map(|i| v0.m.tris[*i as usize].v);
                    points.map(|p| place(&to(&v0.m.pos[p as usize]).unwrap_or(v0.m.pos[p as usize]))).collect::<HashSet<Place>>().into_iter().for_each(|p| corners.entry(p).or_default().push(n));
                    let now = if face.stored.iter().any(|f| moved[*f as usize]) {
                        let loops: Vec<Vec<Vec3>> = face.loops.iter().map(|l| l.iter().map(|p| &v0.m.pos[*p as usize]).map(|p| to(p).unwrap_or(*p)).collect()).collect();
                        plane_of_loops(loops.iter().map(|l| &l[..])).unwrap_or(face.plane)
                    } else {
                        face.plane
                    };
                    // Mirrored, its loops run the other way round, and the new part's triangles were turned to face as they did.
                    let side = if flipped { -1.0 } else { 1.0 };
                    let flat = now.off <= NEAR_FT;
                    if !flat {
                        bent.insert(n, scale(&now.n, side));
                    }
                    flat.then_some((scale(&now.n, side), now.at * side))
                })
            });
            let mut area = 0.0;
            for t in m0.shape.pos.view().tris_of(m0.tris(f)) {
                let mut t = t.map(|p| to(p).unwrap_or(*p));
                if flipped {
                    t.swap(1, 2);
                }
                if let Some(t) = OldTri::of(Some(f), t, plane) {
                    area += t.area;
                    olds.push(t);
                }
            }
            gone.insert(f, area);
        }

        let mut all: Vec<&OldTri> = olds.iter().chain(removed).collect();
        all.sort_by(|a, b| a.b.min[0].total_cmp(&b.b.min[0]));
        // How far the triangles up to each one reach.
        let reach: Vec<f64> = all.iter().scan(f64::NEG_INFINITY, |r, t| {
            *r = r.max(t.b.max[0]);
            Some(*r)
        }).collect();
        let mut over = HashMap::new();
        for f in (0..m1.faces()).filter(|f| from[*f as usize].is_empty()) {
            let (mut on, mut area) = (HashMap::<(Option<u32>, bool), f64>::new(), 0.0);
            for t in m1.shape.pos.view().tris_of(m1.tris(f)) {
                let t = t.map(|p| *p);
                let (Some((n, _)), Some(b)) = (plane_of(&t), box_of(&t)) else { continue };
                area += area_of(&t);
                // How close by a facet it replaces may pass.
                let close = (0..3).fold(NEAR_FT, |far: f64, k| far.max(0.1 * distance(&t[k], &t[(k + 1) % 3])));
                let end = all.partition_point(|o| o.b.min[0] <= b.max[0] + close);
                for k in (0..end).rev() {
                    if reach[k] < b.min[0] - close {
                        break;
                    }
                    let o = all[k];
                    if (0..3).any(|k| o.b.min[k] > b.max[k] + close || o.b.max[k] < b.min[k] - close) {
                        continue;
                    }
                    if let Some((flat, x)) = lies_on(&t, &n, close, o) {
                        *on.entry((o.face, flat)).or_default() += x;
                    }
                }
            }
            let mut on: Vec<Over> = on.into_iter().map(|((face, flat), area)| Over { face, area, flat }).collect();
            on.sort_by_key(|x| (x.face, x.flat));
            over.insert(f, (on, area));
        }
        let mut cut: Vec<u32> = over.keys().filter_map(|f| f1.of_stored.get(*f as usize).copied()).filter(|n| (*n as usize) < f1.all.len()).collect();
        cut.sort_unstable();
        cut.dedup();
        Recut { v0, v1, moved, stays, from, gone, over, cut, bent, corners }
    }

    /// The place in `faces_of(v0).all` of an old stored face's face.
    fn face_of(&self, f: u32) -> Option<u32> {
        let faces: &Faces = faces_of(self.v0);
        faces.of_stored.get(f as usize).copied().filter(|n| (*n as usize) < faces.all.len())
    }

    /// The old faces that have all corners of a new stored face, when every one of them has the mark whole and one of them, folded
    /// since, faced its way.
    fn by_corners(&self, f: u32, whole: &dyn Fn(u32) -> bool) -> Option<u32> {
        if self.bent.is_empty() {
            return None;
        }
        let m = &self.v1.m;
        let face = faces_of(self.v1).of(f)?;
        let tris = || face.tris.iter().map(|i| &m.tris[*i as usize]).filter(|t| t.face == f);
        let mut on: Option<Vec<u32>> = None;
        for p in tris().flat_map(|t| t.v) {
            let l = self.corners.get(&place(&m.pos[p as usize]))?;
            on = Some(on.map_or_else(|| l.clone(), |o| o.into_iter().filter(|n| l.contains(n)).collect()));
        }
        let on = on.filter(|o| o.iter().all(|n| whole(*n)))?;
        let way = tris().fold([0.0; 3], |s, t| {
            let [a, b, c] = t.v.map(|p| m.pos[p as usize]);
            add(&s, &cross(&sub(&b, &a), &sub(&c, &a)))
        });
        on.into_iter().find(|n| self.bent.get(n).is_some_and(|b| dot(b, &way) > 0.0))
    }

    /// Where the marks of one list go. `held`: the old stored faces each was on; `lost`: which are to be put somewhere. Those that
    /// stay as they are aren't in the answer.
    fn follow(&self, held: &[Vec<u32>], lost: &[bool]) -> Vec<Moved> {
        let marked: HashSet<u32> = held.iter().flatten().copied().collect();
        let old = faces_of(self.v0);
        let new = faces_of(self.v1);
        let whole = |n: u32| old.all[n as usize].stored.iter().all(|f| marked.contains(f));
        // The first of the marks to be put somewhere that a face had: its new triangles stand there in the list.
        let mut first: HashMap<u32, usize> = HashMap::new();
        for (k, f) in held.iter().enumerate().filter(|(k, _)| lost[*k]).flat_map(|(k, l)| l.iter().map(move |f| (k, *f))) {
            if let Some(n) = self.face_of(f).filter(|_| self.gone.contains_key(&f)) {
                first.entry(n).or_insert(k);
            }
        }
        // On the same corners still, where the marks weren't carried there (a merge).
        let mut to: Vec<Vec<u32>> = held.iter().zip(lost).map(|(l, lost)| if *lost { l.iter().flat_map(|f| &self.stays[*f as usize]).copied().collect() } else { vec![] }).collect();
        let carried: Vec<bool> = to.iter().map(|l| !l.is_empty()).collect();

        let (mut given, mut put): (HashSet<u32>, HashSet<u32>) = (HashSet::new(), HashSet::new());
        for g in &self.cut {
            let face = &new.all[*g as usize];
            let news: Vec<(u32, Seen, f64)> = face.stored.iter().filter_map(|f| self.over.get(f).map(|(on, area)| (*f, self.seen(*f, on, &marked, &whole), *area))).collect();
            let Some(one) = news.iter().find_map(|x| x.1.hit) else { continue };
            // All of it is what became of faces marked whole, and of nothing else.
            let clean = news.iter().all(|(_, s, area)| !s.other && !(s.beside && s.share < MOST * area) && s.hit.is_none_or(whole))
                && face.stored.iter().all(|f| self.over.contains_key(f) || self.from[*f as usize].iter().any(|o| marked.contains(o)));
            for (f, s, area) in &news {
                let by_place = s.hit.is_some() && !s.other && (s.folded || s.share >= MOST * area && *area > 0.0);
                if !(clean || by_place) {
                    continue;
                }
                let of = s.hit.unwrap_or(one);
                if let Some(k) = first.get(&of) {
                    to[*k].push(*f);
                    given.insert(*f);
                    put.insert(of);
                }
            }
        }

        // How much of each old stored face lies under new ones with the mark, and under ones without it.
        let mut under: HashMap<u32, [f64; 2]> = HashMap::new();
        for (f, (on, _)) in &self.over {
            for x in on.iter().filter(|x| x.flat) {
                if let Some(o) = x.face {
                    under.entry(o).or_default()[usize::from(!given.contains(f))] += x.area;
                }
            }
        }
        let mut out = vec![];
        for (mark, to) in to.into_iter().enumerate().filter(|(k, _)| lost[*k]) {
            let (mut area, mut has, mut lacks) = (0.0, 0.0, 0.0);
            for f in &held[mark] {
                area += self.gone.get(f).copied().unwrap_or(0.0);
                let [x, y] = under.get(f).copied().unwrap_or_default();
                (has, lacks) = (has + x, lacks + y);
            }
            let faces = || held[mark].iter().filter_map(|f| self.face_of(*f));
            // A needle lies on nothing that can be told, and a folded face's triangles left their planes: they go by their face.
            let by_face = area == 0.0 || faces().any(|n| self.bent.contains_key(&n));
            let went = carried[mark] || faces().any(|n| put.contains(&n)) && (has > 0.0 || by_face);
            let stays = !went || lacks > LOST_SHARE * area;
            if !(stays && to.is_empty()) {
                out.push(Moved { mark, to, stays });
            }
        }
        out
    }

    fn seen(&self, f: u32, on: &[Over], marked: &HashSet<u32>, whole: &dyn Fn(u32) -> bool) -> Seen {
        let mut s = Seen::default();
        for x in on {
            match (x.face.filter(|o| marked.contains(o)), x.flat) {
                (Some(o), true) => {
                    s.hit = s.hit.or_else(|| self.face_of(o));
                    s.share += x.area;
                }
                (Some(_), false) => {}
                (None, true) => s.other = true,
                (None, false) => s.beside = true,
            }
        }
        if s.hit.is_none() && !s.other {
            s.hit = self.by_corners(f, whole);
            s.folded = s.hit.is_some();
        }
        s
    }
}

/// How much of the new triangle `t` (its unit normal `n`) lies on the old one, and whether in its plane; None when they only
/// touch, face different ways, or lie farther apart than `close`.
fn lies_on(t: &[Vec3; 3], n: &Vec3, close: f64, o: &OldTri) -> Option<(bool, f64)> {
    let way = dot(n, &o.n);
    if way < 0.5 {
        return None;
    }
    let flat = way > 0.9 && t.iter().all(|p| (dot(p, &o.n) - o.at).abs() <= NEAR_FT);
    // Seen along the old plane's normal, from a corner of the new one, so that far from the origin the areas keep their digits.
    let u = unit_across(&o.n);
    let v = cross(&o.n, &u);
    let down = |p: &Vec3| -> Vec2 {
        let e = sub(p, &t[0]);
        [dot(&e, &u), dot(&e, &v)]
    };
    let both = clipped(t.iter().map(down).collect(), &o.p.map(|p| down(&p)));
    let area = area_twice(&both) / 2.0;
    if !(area > (LEAST_SHARE * o.area.min(area_of(t))).max(FUZZ * o.around.min(around(t)))) {
        return None;
    }
    if !flat {
        let k = 1.0 / both.len() as f64;
        let mid = both.iter().fold([0.0; 2], |s: Vec2, p| [s[0] + p[0] * k, s[1] + p[1] * k]);
        // The new triangle's own height over the old plane there.
        let foot = add(&add(&t[0], &scale(&u, mid[0])), &scale(&v, mid[1]));
        let up = dot(&sub(&t[0], &foot), n) / way;
        if (dot(&foot, &o.n) + up - o.at).abs() > close {
            return None;
        }
    }
    Some((flat, area))
}

/// What of a polygon lies inside a triangle, both counterclockwise (Sutherland and Hodgman's clip).
fn clipped(mut poly: Vec<Vec2>, by: &[Vec2; 3]) -> Vec<Vec2> {
    for k in 0..3 {
        let (a, b) = (by[k], by[(k + 1) % 3]);
        let side = |p: &Vec2| cross2(&[b[0] - a[0], b[1] - a[1]], &[p[0] - a[0], p[1] - a[1]]);
        let mut out = Vec::with_capacity(poly.len() + 1);
        for (i, p) in poly.iter().enumerate() {
            let q = &poly[(i + 1) % poly.len()];
            let (sp, sq) = (side(p), side(q));
            if sp >= 0.0 {
                out.push(*p);
            }
            if (sp >= 0.0) != (sq >= 0.0) {
                let t = sp / (sp - sq);
                out.push([p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t]);
            }
        }
        poly = out;
    }
    poly
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::parts::PartBody;
    use crate::mesh::MeshBuilder;
    use crate::model::testing::{design, plain};

    const ON: MeshRef = MeshRef { part: PartId(1), state: None };

    /// Triangles in stored winding over these points, the groups given by stored faces.
    fn mesh(points: &[Vec3], tris: &[[usize; 3]], groups: &[&[u32]]) -> Arc<Mesh> {
        let mut b = MeshBuilder::new(tris.len(), tris.len());
        for t in tris {
            t.iter().for_each(|p| b.corner(points[*p], [0.0, 0.0, 1.0], [0.0; 2], &[0]));
            b.face(1, &[0], &[], None);
        }
        let mut c = b.columns();
        c.set_groups(groups.iter().flat_map(|g| g.iter().map(|f| (*f, g[0]))));
        c.finish(None)
    }

    fn ship(m: &Arc<Mesh>) -> Arc<Design> {
        design(vec![Arc::new(plain(1, crate::format::part_types::MESH, 0x11, PartBody::List { mesh: m.clone(), suffix: [].into() }))])
    }

    /// The stored faces of `now` that are hidden and have texels of their own, when those of `was` were.
    fn after(was: &Arc<Mesh>, on: &[u32], now: &Arc<Mesh>, went: &dyn Fn(PartId, &Vec3) -> Option<Vec3>) -> [Vec<u32>; 2] {
        let own: Vec<FaceOwn> = on.iter().filter_map(|f| mark_of(ON, (was, *f))).collect();
        let c = Arc::new(Companion {
            hidden_faces: Arc::new([(PartId(1), own.iter().map(|x| x.at.clone()).collect())].into()),
            surface: Some(Arc::new(SurfaceEntry { own_texels: Some(Arc::new(own)), ..SurfaceEntry::default() })),
            ..Companion::default()
        });
        let c = marks_after_cut(&c, &c, &ship(was), &ship(now), went);
        let sorted = |l: Vec<Vec<u32>>| {
            let mut l = l.concat();
            l.sort_unstable();
            l
        };
        let own = c.surface.as_ref().and_then(|s| s.own_texels.clone()).unwrap_or_default();
        [sorted(faces_matched(now, &c.hidden_faces[&PartId(1)])), sorted(faces_at(now, own.iter().map(|x| &x.at[..])))]
    }

    /// Two squares side by side, two feet by one, each cut in two; `m` is the point in the middle below.
    const POINTS: [Vec3; 6] = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0], [2.0, 1.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]];
    const TWO: [[usize; 3]; 4] = [[0, 1, 4], [0, 4, 5], [1, 2, 3], [1, 3, 4]];

    #[test]
    fn a_mark_all_of_a_face_had_goes_to_all_of_its_new_triangles() {
        let stay = |_: PartId, _: &Vec3| None;
        let was = mesh(&POINTS, &TWO, &[&[0, 1, 2, 3]]);
        // Cut another way, and grown by a foot to the right.
        let fan = mesh(&POINTS, &[[0, 1, 5], [1, 4, 5], [1, 2, 4], [2, 3, 4]], &[&[0, 1, 2, 3]]);
        assert_eq!(after(&was, &[0, 1, 2, 3], &fan, &stay), [[0, 1, 2, 3], [0, 1, 2, 3]]);
        let wide = POINTS.map(|p| if p[0] == 2.0 { [3.0, p[1], 0.0] } else { p });
        let wide = mesh(&wide, &[[0, 1, 5], [1, 4, 5], [1, 2, 4], [2, 3, 4]], &[&[0, 1, 2, 3]]);
        assert_eq!(after(&was, &[0, 1, 2, 3], &wide, &stay), [[0, 1, 2, 3], [0, 1, 2, 3]]);
    }

    #[test]
    fn a_mark_part_of_a_face_had_goes_by_place_and_never_on_the_rest() {
        let stay = |_: PartId, _: &Vec3| None;
        let was = mesh(&POINTS, &TWO, &[&[0, 1, 2, 3]]);
        // The left square was marked. Cut within the squares, its two new triangles have the mark.
        let within = mesh(&POINTS, &[[0, 1, 5], [1, 4, 5], [1, 2, 4], [2, 3, 4]], &[&[0, 1, 2, 3]]);
        assert_eq!(after(&was, &[0, 1], &within, &stay), [[0, 1], [0, 1]]);
        // Cut from corner to corner over both, no triangle lies on the marked square alone but the one in its corner.
        let over = mesh(&POINTS, &[[0, 1, 5], [1, 2, 5], [2, 4, 5], [2, 3, 4]], &[&[0, 1, 2, 3]]);
        assert_eq!(after(&was, &[0, 1], &over, &stay), [[0], [0]]);
    }

    #[test]
    fn a_union_puts_no_mark_on_what_was_the_other_parts() {
        let part = |id: u16, m: Arc<Mesh>| Arc::new(plain(id, crate::format::part_types::MESH, 0x11, PartBody::List { mesh: m, suffix: [].into() }));
        // The left square was part 1, all of it marked; the right one was part 2, which the union took away.
        let left = mesh(&POINTS, &TWO[..2], &[&[0, 1]]);
        let before = design(vec![part(1, left.clone()), part(2, mesh(&POINTS, &TWO[2..], &[]))]);
        let one = mesh(&POINTS, &[[0, 1, 5], [1, 4, 5], [1, 2, 4], [2, 3, 4]], &[&[0, 1, 2, 3]]);
        let own = Arc::new(vec![mark_of(ON, (&left, 0)).unwrap(), mark_of(ON, (&left, 1)).unwrap()]);
        let c = Arc::new(Companion { surface: Some(Arc::new(SurfaceEntry { own_texels: Some(own), ..SurfaceEntry::default() })), ..Companion::default() });
        let c = marks_after_cut(&c, &c, &before, &ship(&one), &|_, _| None);
        let own = c.surface.as_ref().and_then(|s| s.own_texels.clone()).unwrap();
        assert_eq!(faces_at(&one, own.iter().map(|x| &x.at[..])), [[0], [1]]);
        // Marked on part 2 instead, they come with its faces, and part 1's get none.
        let right = marked_mesh(&before, &MeshRef { part: PartId(2), state: None }).unwrap();
        let own = Arc::new((0..2).filter_map(|f| mark_of(MeshRef { part: PartId(2), state: None }, (right, f))).collect::<Vec<_>>());
        let was = Companion { surface: Some(Arc::new(SurfaceEntry { own_texels: Some(own), ..SurfaceEntry::default() })), ..Companion::default() };
        let left_over = Arc::new(Companion { surface: Some(Arc::new(SurfaceEntry::default())), ..Companion::default() });
        let from = MadeFrom { new: PartId(1), of: PartId(2), m: crate::model::mat4::identity() };
        let c = marks_of_new_parts(&left_over, &was, &before, &ship(&one), &[from]);
        let own = c.surface.as_ref().and_then(|s| s.own_texels.clone()).unwrap();
        assert_eq!(faces_at(&one, own.iter().map(|x| &x.at[..])), [[2], [3]]);
    }

    #[test]
    fn a_piece_and_a_mirrored_copy_have_the_marks_of_the_faces_they_were_made_of() {
        let part = |id: u16, m: &Arc<Mesh>| Arc::new(plain(id, MESH, 0x11, PartBody::List { mesh: m.clone(), suffix: [].into() }));
        let was = mesh(&POINTS, &TWO, &[&[0, 1], &[2, 3]]);
        let two = MeshRef { part: PartId(2), state: None };
        let faces: Vec<FaceOwn> = (0..4).filter_map(|f| mark_of(ON, (&was, f))).collect();
        let seam = |on_mesh: MeshRef, x: f64| PendingSeam { on_mesh, a: [x, 0.0, 0.0], b: [x, 1.0, 0.0], on: true };
        let pin = |on_mesh: MeshRef, x: f64| UvPin { on_mesh, at: [x, 0.0, 0.0], uv: [0.0; 2], layer: crate::companion::UvLayer::Base };
        let surface = SurfaceEntry {
            own_texels: Some(Arc::new(faces.clone())),
            seams: Some(Arc::new(vec![seam(ON, 2.0)])),
            uv_pins: Some(Arc::new(vec![pin(ON, 2.0)])),
            overlays: Some(Arc::new([(PartId(1), crate::companion::OverlayMode::Never)].into())),
            ..SurfaceEntry::default()
        };
        let c = Arc::new(Companion { hidden_faces: Arc::new([(PartId(1), faces.iter().map(|x| x.at.clone()).collect())].into()), surface: Some(Arc::new(surface)), ..Companion::default() });
        let own = |c: &Companion, on: MeshRef, m: &Mesh| {
            let l = c.surface.as_ref().and_then(|s| s.own_texels.clone()).unwrap_or_default();
            faces_at(m, l.iter().filter(|x| x.on_mesh == on).map(|x| &x.at[..]))
        };
        // The right square taken off as part 2: its marks go with it, and leave part 1.
        let (left, right) = (mesh(&POINTS, &TWO[..2], &[&[0, 1]]), mesh(&POINTS, &TWO[2..], &[&[0, 1]]));
        let (before, m) = (design(vec![part(1, &was)]), crate::model::mat4::identity());
        let now = marks_of_new_parts(&c, &c, &before, &design(vec![part(1, &left), part(2, &right)]), &[MadeFrom { new: PartId(2), of: PartId(1), m }]);
        assert_eq!((own(&now, ON, &left), own(&now, two, &right)), (vec![vec![0], vec![1]], vec![vec![0], vec![1]]));
        assert_eq!((now.hidden_faces[&PartId(1)].len(), now.hidden_faces[&PartId(2)].len()), (2, 2));
        let s = now.surface.as_ref().unwrap();
        assert_eq!((s.seams.as_ref().unwrap().to_vec(), s.uv_pins.as_ref().unwrap().to_vec(), s.overlays.as_ref().unwrap().len()), (vec![seam(two, 2.0)], vec![pin(two, 2.0)], 2));
        // A copy mirrored across x = 0 and cut another way: both have them.
        let mut m = crate::model::mat4::identity();
        m[0] = -1.0;
        let across = POINTS.map(|p| apply_point(&m, &p));
        let copy = mesh(&across, &[[0, 5, 1], [1, 5, 4], [1, 4, 2], [2, 4, 3]], &[&[0, 1], &[2, 3]]);
        let now = marks_of_new_parts(&c, &c, &before, &design(vec![part(1, &was), part(2, &copy)]), &[MadeFrom { new: PartId(2), of: PartId(1), m }]);
        assert_eq!((own(&now, ON, &was).len(), own(&now, two, &copy).concat()), (4, vec![0, 1, 2, 3]));
    }

    #[test]
    fn each_of_many_pieces_is_held_against_what_was_near_it_alone() {
        // Twenty squares ten feet apart, every third one marked, each taken off as a part of its own.
        let part = |id: u16, m: &Arc<Mesh>| Arc::new(plain(id, MESH, 0x11, PartBody::List { mesh: m.clone(), suffix: [].into() }));
        let square = |k: u32| [0, 1, 4, 5].map(|i: usize| [POINTS[i][0] + 10.0 * f64::from(k), POINTS[i][1], 0.0]);
        let points: Vec<Vec3> = (0..20).flat_map(square).collect();
        let was = mesh(&points, &(0..20).flat_map(|k| [[4 * k, 4 * k + 1, 4 * k + 2], [4 * k, 4 * k + 2, 4 * k + 3]]).collect::<Vec<_>>(), &[]);
        let piece = |k: u32| mesh(&square(k), &[[0, 1, 2], [0, 2, 3]], &[]);
        let marked: Vec<FaceOwn> = (0..40).filter(|f| f / 2 % 3 == 0).filter_map(|f| mark_of(ON, (&was, f))).collect();
        let c = Arc::new(Companion {
            hidden_faces: Arc::new([(PartId(1), marked.iter().map(|x| x.at.clone()).collect())].into()),
            surface: Some(Arc::new(SurfaceEntry { own_texels: Some(Arc::new(marked)), ..SurfaceEntry::default() })),
            ..Companion::default()
        });
        let m = crate::model::mat4::identity();
        let near = Near::of(&was, &face_boxes(&was), &piece(7), &m).unwrap();
        assert_eq!((near.faces.faces(), near.b.min[0] > 69.0, near.b.max[0] < 72.0), (2, true, true));
        let pieces: Vec<Arc<Mesh>> = (0..20).map(piece).collect();
        let after = design(pieces.iter().zip(1..).map(|(m, id)| part(id, m)).collect());
        let made: Vec<MadeFrom> = (2..21).map(|id| MadeFrom { new: PartId(id), of: PartId(1), m }).collect();
        let now = marks_of_new_parts(&c, &c, &design(vec![part(1, &was)]), &after, &made);
        let own = now.surface.as_ref().and_then(|s| s.own_texels.clone()).unwrap();
        for (k, m) in pieces.iter().enumerate() {
            let id = PartId(k as u16 + 1);
            let here = || own.iter().filter(|x| x.on_mesh.part == id);
            let want = if k % 3 == 0 { 2 } else { 0 };
            assert_eq!((here().count(), now.hidden_faces.get(&id).map_or(0, Vec::len)), (want, want), "piece {k}");
            assert!(faces_at(m, here().map(|x| &x.at[..])).iter().all(|l| l.len() == 1));
        }
    }

    #[test]
    fn over_a_wrapper_a_lost_mark_goes_where_the_far_half_was_made() {
        // The left square's corner was moved by a foot, and its marks are carried nowhere; the right one was cut anew by the edits.
        let was = mesh(&POINTS, &TWO, &[&[0, 1], &[2, 3]]);
        let to = |p: &Vec3| if *p == [0.0, 0.0, 0.0] { [-1.0, 0.0, 0.0] } else { *p };
        let now = mesh(&POINTS.map(|p| to(&p)), &[[0, 1, 4], [0, 4, 5], [1, 2, 4], [2, 3, 4]], &[&[0, 1], &[2, 3]]);
        let marks = |m: &Arc<Mesh>, l: &[u32]| l.iter().filter_map(|f| mark_of(ON, (m, *f))).collect::<Vec<FaceOwn>>();
        let with = |l: Vec<FaceOwn>| Arc::new(Companion { surface: Some(Arc::new(SurfaceEntry { own_texels: Some(Arc::new(l)), ..SurfaceEntry::default() })), ..Companion::default() });
        let nowhere = |mut x: FaceOwn| {
            x.at[0] = [9.0, 9.0, 9.0];
            x
        };
        let c = with(marks(&was, &[0, 1]).into_iter().map(nowhere).chain(marks(&now, &[2, 3])).collect());
        let c = marks_over_wrapper(&c, &with(marks(&was, &[0, 1, 2])), &ship(&was), &ship(&now), &|_, p| vec![to(p)]);
        let own = c.surface.as_ref().and_then(|s| s.own_texels.clone()).unwrap();
        assert_eq!(faces_at(&now, own.iter().map(|x| &x.at[..])), [[0], [1], [2], [3]]);
    }

    #[test]
    fn the_faces_of_a_mask_by_shape_go_by_their_numbers_too() {
        use crate::companion::shape_mask::ShapeMask;
        let m = mesh(&POINTS, &TWO, &[]);
        let two = MeshRef { part: PartId(2), state: None };
        let part = |id: u16| Arc::new(plain(id, MESH, 0x11, PartBody::List { mesh: m.clone(), suffix: [].into() }));
        let d = design(vec![part(1), part(2)]);
        let mask = LayerMask::Shape(ShapeMask { rules: vec![], noise: None, faces: Some(vec![mark_of(ON, (&m, 1)).unwrap()]) });
        let layer = PaintLayer {
            id: "layer-1".into(), name: "Fill".into(), kind: crate::companion::LayerKind::Fill, visible: true, opacity: 1.0, blend: crate::companion::Blend::Normal,
            mask: Some(mask), file: None, sha256: None, fill: None, recipe: None, extra: None,
        };
        let stack = PaintStack { size: [64, 64], layers: vec![layer], committed: None, planned_bytes: None, as_read: None, extra: None };
        let stacks = Some(Arc::new([("stack-1".into(), Arc::new(stack))].into_iter().collect()));
        let c = Arc::new(Companion { surface: Some(Arc::new(SurfaceEntry { stacks, ..SurfaceEntry::default() })), ..Companion::default() });
        let runs = [FaceRun { from: ON, first: 0, to: two, at: 0, faces: m.faces() }];
        let now = marks_by_face(&c, &d, &[FacesFrom { companion: &c, design: &d, runs: &runs }]);
        let mask = now.surface.as_ref().unwrap().stacks.as_ref().unwrap().values().next().unwrap().layers[0].mask.clone().unwrap();
        assert!(matches!(mask, LayerMask::Shape(_)));
        let on: Vec<FaceOwn> = mask.faces().unwrap().iter().filter(|x| x.on_mesh == two).cloned().collect();
        assert_eq!(faces_at(&m, on.iter().map(|x| &x.at[..])), [[1]]);
    }

    #[test]
    fn a_folded_face_keeps_its_mark_but_a_moved_hidden_one_shows_again() {
        // The corner at (2,1) pulled up by half a foot: the far triangle is one the fold made.
        let up = |_: PartId, p: &Vec3| (*p == [2.0, 1.0, 0.0]).then_some([2.0, 1.0, 0.5]);
        let was = mesh(&POINTS, &TWO, &[&[0, 1, 2, 3]]);
        let points = POINTS.map(|p| up(PartId(1), &p).unwrap_or(p));
        let folded = mesh(&points, &[[0, 1, 4], [0, 4, 5], [1, 2, 4], [2, 3, 4]], &[&[0, 1, 2]]);
        let [hidden, own] = after(&was, &[0, 1, 2, 3], &folded, &up);
        assert_eq!(own, [0, 1, 2, 3]);
        assert_eq!(hidden, [0, 1]);
    }
}
