// SPDX-License-Identifier: MIT
//! The faces a ship's stored faces are joined into, as the companion's text keeps them, and finding them again on a ship that
//! was changed elsewhere (build/hull/FACES.md, "The companion's record"). While a design is open its meshes' `groups` are the
//! truth: the record is made from them when a text is written, put on when one is read, and then let go.
//!
//! The text:
//! ```text
//! "faces": { "version": 1, "parts": { "<part id>": [ <mesh>, ... ] }, "stored"?: { "<part id>": [ <numbers>, ... ] } }
//! mesh  { "state"?: number, "count": number, "anchors": [[number, x, y, z], ...], "points": [x, y, z, x, y, z, ...],
//!         "faces": [ <face>, ... ] }
//!       or { "state": number, "like": number }: its stored faces are joined as those of another state, which comes before it.
//!       So a folding gear, whose states are the landed one moved piece by piece, has its outlines once
//! face  [point, point, ...] for one without a hole, else [[point, ...], [point, ...], ...], the outer loop first
//! numbers  { "state"?: number, "faces": [[number, number, ...], ...] }: the stored faces of each joined face of a mesh
//! ```
//! An outline doesn't tell every face: one may run along a side twice, lie on others, or have a triangle that is turned over. So where a search by the outlines
//! wouldn't give the very same faces on the mesh as it is saved, their numbers are kept as well (`stored`, which 1.0.0 passes over), and go first.
//! Each place is a 32-bit number, in the fewest digits that give it back. The ship's own are doubles, so a place far out is off
//! by its rounding (`rounding_at`).

use super::given::{has_other_keys, id_key, list, num, obj, Out};
use crate::build::hull::faces::{faces_of, same_attr, same_paint, Face, FaceKind};
use crate::build::hull::fold::{plane_of_loops, FacePlane, FACE_FLAT_FT};
use crate::build::hull::kernel::{inside2, plane_axes, to_mesh, HullMesh};
use crate::build::hull::welded_view::welded_view;
use crate::companion::MeshRef;
use crate::format::design::Design;
use crate::format::parts::{Part, PartBody, PartId, StateBody, StateId, StateMesh};
use crate::geometry::rasterise::FUZZ;
use crate::js::json::{Key, Map};
use crate::mesh::{Columns, Mesh};
use crate::model::args::is_int;
use crate::model::index::{Box3, BoxTree};
use crate::planned::Makers;
use crate::vec3::{add, box_of, cross, distance, dot, length, scale, sub, Vec2, Vec3};
use crate::wire::Value;
use std::cell::OnceCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, OnceLock};

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// The key of the companion's text the record stands under, and of the page's section that carries the column (api/ops/mirror.rs).
pub const FACES_KEY: &str = "faces";
pub const FACES_VERSION: u32 = 1;

/// The joined faces of one mesh of a design.
#[derive(Clone, PartialEq, Debug)]
pub struct PartFaces {
    pub on: MeshRef,
    pub of: Joined,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Joined {
    Own(Arc<MeshFaces>),
    /// Stored face for stored face as in this state of the same part, which has its own and comes before it.
    Like(StateId),
}

/// The joined faces of a mesh: its groups of two or more stored faces. All places are rounded to 32 bits.
#[derive(Clone, PartialEq, Debug)]
pub struct MeshFaces {
    /// How many welded points the mesh has.
    pub count: u32,
    /// Four points not in one plane, each by its number in weld order: they tell how a part was moved as a whole. Three not on
    /// a line for a mesh that lies in one plane, none for one that lies on a line.
    pub anchors: Vec<(u32, Vec3)>,
    /// The points the outlines name.
    pub points: Vec<Vec3>,
    /// Each face's loops, as `Face::loops`, by place in `points`. One of two points is a slit, there and back.
    pub faces: Vec<Vec<Vec<u32>>>,
    /// The numbers of the stored faces of each joined face. Empty where the outlines alone give the very same.
    pub stored: Vec<Vec<u32>>,
}

/// Every mesh with joined faces, in file order.
#[derive(Clone, PartialEq, Debug)]
pub struct FaceRecord {
    pub parts: Vec<PartFaces>,
}

/// How the faces of a record were found again.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct FacesFound {
    /// On the same corners.
    pub same: u32,
    /// By one matrix that moved the whole part.
    pub moved: u32,
    /// Filled by other triangles.
    pub refilled: u32,
    /// Not found, by mesh: they came apart, and the app offers Join Flat Faces there.
    pub apart: Vec<(MeshRef, u32)>,
}

// ------------------------------------------------------------------ making the record

/// The record of a design; None when no mesh has a joined face, and then the text has no key. Of parts with one id, the one
/// the game holds.
pub fn record_of(d: &Arc<Design>) -> Option<FaceRecord> {
    let held = d.parts.iter().enumerate().filter(|(i, p)| d.parts.place_of(p.id) == Some(*i as u32));
    let mut parts: Vec<PartFaces> = vec![];
    for (_, p) in held {
        let mut own: Vec<(StateId, &Arc<Mesh>)> = vec![];
        for (state, m) in meshes(p).into_iter().filter(|(_, m)| m.groups.is_some()) {
            let like = own.iter().find(|(_, o)| o.shape.topo == m.shape.topo && o.groups == m.groups).map(|x| Joined::Like(x.0));
            let Some(of) = like.or_else(|| recorded(m).map(Joined::Own)) else { continue };
            if let (Joined::Own(_), Some(s)) = (&of, state) {
                own.push((s, m));
            }
            parts.push(PartFaces { on: MeshRef { part: p.id, state }, of });
        }
    }
    (!parts.is_empty()).then_some(FaceRecord { parts })
}

/// A part's meshes, each by its state where the part has states.
fn meshes(p: &Part) -> Vec<(Option<StateId>, &Arc<Mesh>)> {
    match &p.body {
        PartBody::List { mesh, .. } | PartBody::Quad { mesh, .. } => vec![(None, mesh)],
        PartBody::State(s) => s.meshes.iter().map(|m| (Some(m.state), &m.mesh)).collect(),
        PartBody::Path(_) => vec![],
    }
}

/// A mesh's joined faces, worked out once and kept with it: most meshes are the same from one save to the next.
fn recorded(m: &Arc<Mesh>) -> Option<Arc<MeshFaces>> {
    m.groups.as_ref()?;
    m.memo.get_or_init(Box::default).joined_faces.get_or_init(|| outlined(m)).clone()
}

/// A mesh's columns as its file will have them.
fn as_saved(m: &Mesh) -> Columns {
    let mut c = Columns::of(m);
    if !c.pos.view().iter().flatten().all(|x| f64::from(*x as f32) == *x) {
        c.pos = c.pos.map(|p| p.map(|x| f64::from(x as f32)));
    }
    c
}

/// The outlines of a mesh's joined faces, with the faces' numbers where a search by the outlines finds others or none.
fn outlined(m: &Arc<Mesh>) -> Option<Arc<MeshFaces>> {
    let (mut r, groups) = (outlines(m)?, m.groups.as_ref()?);
    let mut bare = as_saved(m);
    bare.groups = None;
    let on = MeshRef { part: PartId(0), state: None };
    if joined_on(&bare.finish(None), &r, &on, &mut FacesFound::default()).and_then(|f| f.groups.clone()).as_ref() != Some(groups) {
        let mut by: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
        (0..).zip(groups.of.iter()).for_each(|(f, name)| by.entry(*name).or_default().push(f));
        r.stored = by.into_values().filter(|l| l.len() > 1).collect();
    }
    Some(Arc::new(r))
}

fn outlines(m: &Mesh) -> Option<MeshFaces> {
    let sizes = m.groups.as_ref()?.sizes();
    // On a copy, so the welded view goes again: a save would else leave one with every hull.
    let saved = as_saved(m).finish(None);
    let v = welded_view(&saved);
    let at = &v.m.pos;
    let mut number: HashMap<u32, u32> = HashMap::new();
    let (mut points, mut faces) = (vec![], vec![]);
    for f in faces_of(v).all.iter().filter(|f| sizes[f.number as usize] > 1 && !f.loops.is_empty()) {
        let mut name = |p: &u32| {
            *number.entry(*p).or_insert_with(|| {
                points.push(at[*p as usize]);
                points.len() as u32 - 1
            })
        };
        faces.push(f.loops.iter().map(|l| l.iter().map(&mut name).collect()).collect());
    }
    (!faces.is_empty()).then(|| MeshFaces { count: at.len() as u32, anchors: anchors_of(at), points, faces, stored: vec![] })
}

/// Points as far apart as they come, so what a move rounds off is not made larger between them.
fn anchors_of(at: &[Vec3]) -> Vec<(u32, Vec3)> {
    let farthest = |by: &dyn Fn(&Vec3) -> f64| {
        let mut best = (0, -1.0);
        for (i, p) in at.iter().enumerate() {
            let d = by(p);
            if d > best.1 {
                best = (i, d);
            }
        }
        best
    };
    let Some(some) = at.first() else { return vec![] };
    let first = farthest(&|p| distance(p, some)).0;
    let a = at[first];
    let (b, far) = farthest(&|p| distance(p, &a));
    if !(far > FACE_FLAT_FT) {
        return vec![];
    }
    let along = scale(&sub(&at[b], &a), 1.0 / far);
    let (c, off) = farthest(&|p| length(&cross(&sub(p, &a), &along)));
    if !(off > FACE_FLAT_FT) {
        return vec![];
    }
    let n = cross(&along, &sub(&at[c], &a));
    let n = scale(&n, 1.0 / length(&n));
    let (d, high) = farthest(&|p| dot(&sub(p, &a), &n).abs());
    let four = [first, b, c, d];
    four[..if high > FACE_FLAT_FT { 4 } else { 3 }].iter().map(|i| (*i as u32, at[*i])).collect()
}

// ------------------------------------------------------------------ putting it on

/// The design with a record's faces on it, each found by the first of these that fits: the numbers of its stored faces, where the record has
/// them and they give its outlines again; triangles on the same corners fill its outline; the part has as many welded points as then, and
/// one matrix worked out from the anchors takes every point of the record onto one of the part's; other triangles in its plane, facing its way, fill its outline with an equal area. Nothing
/// but `groups` changes, so the design saves the same bytes; it is no edit. A face joined since stays as it is, and one of the
/// record that would take from it is passed over.
pub fn put_on(d: &Arc<Design>, r: &FaceRecord) -> (Arc<Design>, FacesFound) {
    let mut found = FacesFound::default();
    let mut new: BTreeMap<u32, Arc<Part>> = BTreeMap::new();
    for p in &r.parts {
        let Some(place) = d.parts.place_of(p.on.part) else { continue };
        let Some(part) = new.get(&place).or_else(|| d.parts.get(place as usize)).cloned() else { continue };
        let Some((_, mesh)) = meshes(&part).into_iter().find(|(state, _)| *state == p.on.state) else { continue };
        let m = match &p.of {
            Joined::Own(r) => joined_on(mesh, r, &p.on, &mut found),
            Joined::Like(s) => {
                let first = r.parts.iter().find_map(|q| if let Joined::Own(o) = &q.of { (q.on == MeshRef { state: Some(*s), ..p.on }).then_some(o) } else { None });
                let from = meshes(&part).into_iter().find(|(state, _)| *state == Some(*s)).map(|x| x.1);
                first.zip(from).and_then(|(o, from)| joined_like(mesh, from, o.faces.len() as u32, &p.on, &mut found))
            }
        };
        if let Some(m) = m {
            new.insert(place, with_mesh(&part, p.on.state, m));
        }
    }
    if new.is_empty() {
        return (d.clone(), found);
    }
    let new: Vec<(u32, Arc<Part>)> = new.into_iter().collect();
    (d.with_parts(d.parts.with_replaced(&new)), found)
}

fn with_mesh(p: &Part, state: Option<StateId>, mesh: Arc<Mesh>) -> Arc<Part> {
    let body = match &p.body {
        PartBody::List { suffix, .. } => PartBody::List { mesh, suffix: suffix.clone() },
        PartBody::Quad { suffix, .. } => PartBody::Quad { mesh, suffix: suffix.clone() },
        PartBody::State(s) => {
            let one = |m: &StateMesh| StateMesh { state: m.state, mesh: if Some(m.state) == state { mesh.clone() } else { m.mesh.clone() } };
            PartBody::State(Arc::new(StateBody { current: s.current, meshes: s.meshes.iter().map(one).collect(), rest: s.rest.clone(), memo: OnceLock::new() }))
        }
        b @ PartBody::Path(_) => b.clone(),
    };
    Arc::new(p.with_body(body))
}

/// The mesh with the faces of `r` that are found on it; None when it stays as it is.
fn joined_on(mesh: &Arc<Mesh>, r: &MeshFaces, on: &MeshRef, found: &mut FacesFound) -> Option<Arc<Mesh>> {
    if let Some(m) = by_number(mesh, r) {
        found.same += r.faces.len() as u32;
        return Some(m);
    }
    let mut s = Search::new(mesh);
    let by = rounding_at(&r.points);
    let mut all = s.on_corners(r, &Way { ids: r.points.iter().map(|p| s.near(p, by)).collect(), at: r.points.clone(), turn: false, either: false });
    let (mut at, mut turn, mut either) = (r.points.clone(), false, false);
    let mut by = &mut found.same;
    if all.iter().any(Option::is_none) {
        // Before looking for other triangles: a part moved by the width of a panel finds some of its outlines on the panels beside.
        let [moved, mirrored] = s.moved(r);
        if let Some(way) = moved {
            s.taken.fill(false);
            all = s.on_corners(r, &way);
            (at, turn, either) = (way.at, way.turn, way.either);
            by = &mut found.moved;
        }
        let missing = |all: &[Option<Vec<u32>>]| all.iter().filter(|f| f.is_none()).count();
        if let Some(way) = mirrored.filter(|_| missing(&all) > 0) {
            let had = std::mem::replace(&mut s.taken, vec![false; mesh.faces() as usize]);
            let held = s.on_corners(r, &way);
            if missing(&held) < missing(&all) {
                all = held;
                (at, turn, either) = (way.at, way.turn, way.either);
                by = &mut found.moved;
            } else {
                s.taken = had;
            }
        }
    }
    *by += all.iter().flatten().count() as u32;
    for (f, held) in r.faces.iter().zip(&mut all).filter(|(_, held)| held.is_none()) {
        let loops = |turn: bool| -> Vec<Vec<Vec3>> {
            f.iter().map(|l| if turn { l.iter().rev().map(|i| at[*i as usize]).collect() } else { l.iter().map(|i| at[*i as usize]).collect() }).collect()
        };
        *held = s.refilled(&loops(turn)).or_else(|| if either { s.refilled(&loops(!turn)) } else { None });
        found.refilled += u32::from(held.is_some());
    }
    let apart = all.iter().filter(|f| f.is_none()).count() as u32;
    if apart > 0 {
        found.apart.push((*on, apart));
    }
    with_joined(mesh, all.into_iter().flatten().collect())
}

/// The mesh with the stored faces joined that the record names, where that gives the record's own outlines again. None where it names none, and where another program
/// changed the mesh since, so that the numbers may be those of other faces.
fn by_number(mesh: &Arc<Mesh>, r: &MeshFaces) -> Option<Arc<Mesh>> {
    if r.stored.is_empty() || mesh.groups.is_some() || r.stored.iter().flatten().any(|f| *f >= mesh.faces()) {
        return None;
    }
    let mut c = Columns::of(mesh);
    c.set_groups(r.stored.iter().flat_map(|l| l.iter().map(|f| (*f, l[0]))));
    let joined = c.finish(Some(mesh));
    let now = outlines(&joined)?;
    let s = Search::new(mesh);
    ((now.count, &now.points, &now.faces) == (r.count, &r.points, &r.faces) && r.stored.iter().all(|l| s.of_one_paint(l))).then_some(joined)
}

/// How far off the points of a record may be: the record rounds them to 32 bits, and another program moves such points with a
/// 32-bit matrix, so the farther out, the more.
fn rounding_at<'p>(points: impl IntoIterator<Item = &'p Vec3>) -> f64 {
    FUZZ.max(points.into_iter().flatten().fold(0.0, |m: f64, x| m.max(x.abs())) * 2e-6)
}

/// The mesh with these stored faces joined, each list into one face; None when that changes nothing.
fn with_joined(mesh: &Arc<Mesh>, all: Vec<Vec<u32>>) -> Option<Arc<Mesh>> {
    let sizes = mesh.groups.as_ref().map(|g| g.sizes());
    let joined = |f: &u32| sizes.as_ref().is_some_and(|s| s[mesh.group_of(*f) as usize] > 1);
    let new: Vec<Vec<u32>> = all.into_iter().filter(|l| l.len() > 1 && !l.iter().any(joined)).collect();
    if new.is_empty() {
        return None;
    }
    let mut c = Columns::of(mesh);
    c.set_groups(new.iter().flat_map(|l| l.iter().map(|f| (*f, l[0]))));
    Some(c.finish(Some(mesh)))
}

/// The mesh with its stored faces joined as `from`'s are now, which had `most` faces when the text was written. Only where the
/// two still have the same stored faces, and only what is a face here too: another program may have changed one state alone.
fn joined_like(mesh: &Arc<Mesh>, from: &Arc<Mesh>, most: u32, on: &MeshRef, found: &mut FacesFound) -> Option<Arc<Mesh>> {
    let mut good: Vec<Vec<u32>> = vec![];
    if let Some(g) = from.groups.as_ref().filter(|_| mesh.shape.topo == from.shape.topo) {
        let mut c = Columns::of(mesh);
        c.groups = Some(g.clone());
        // Made anew, so the welded view goes again.
        let tried = c.finish(None);
        let s = Search::new(&tried);
        let flat = |f: &&Face| f.stored.len() > 1 && !f.loops.is_empty() && (f.kind == FaceKind::Flat || f.four_cornered());
        good = faces_of(welded_view(&tried)).all.iter().filter(flat).filter(|f| tried.group_of(f.stored[1]) == f.number && s.in_one_piece(&f.stored) && s.of_one_paint(&f.stored)).map(|f| f.stored.clone()).collect();
    }
    found.same += good.len() as u32;
    let apart = most.saturating_sub(good.len() as u32);
    if apart > 0 {
        found.apart.push((*on, apart));
    }
    with_joined(mesh, good)
}

/// Where the record's points are on a mesh.
struct Way {
    /// The mesh's welded point for each, None where there is none.
    ids: Vec<Option<u32>>,
    at: Vec<Vec3>,
    /// The part was mirrored, so its outlines run the other way round.
    turn: bool,
    /// They may run the other way than `turn` says too: a part in one plane doesn't tell whether it was mirrored, and another
    /// program may mirror the points and leave the winding.
    either: bool,
}

/// A mesh being searched for outlines.
struct Search<'a> {
    mesh: &'a Mesh,
    m: HullMesh,
    /// The triangles that run from one welded point to another, by the two; none that is collapsed.
    from_to: HashMap<(u32, u32), Vec<u32>>,
    /// The welded points by x.
    by_x: Vec<(f64, u32)>,
    /// The stored faces by their boxes, for `refilled`.
    boxes: OnceCell<BoxTree>,
    /// The stored faces a face was found of.
    taken: Vec<bool>,
}

/// An outline's plane, and how far off it a point of its face may lie.
struct Lies {
    plane: FacePlane,
    within: f64,
    /// Not a flat face: a quad that was bent. Its triangles may well face apart.
    bent: bool,
}

fn sides(l: &[u32]) -> impl Iterator<Item = (u32, u32)> + '_ {
    (0..l.len()).map(|i| (l[i], l[(i + 1) % l.len()]))
}

impl<'a> Search<'a> {
    fn new(mesh: &'a Arc<Mesh>) -> Search<'a> {
        let m = to_mesh(mesh);
        let mut from_to: HashMap<(u32, u32), Vec<u32>> = HashMap::new();
        for (i, t) in m.tris.iter().enumerate().filter(|(_, t)| !collapsed(&t.v)) {
            sides(&t.v).for_each(|e| from_to.entry(e).or_default().push(i as u32));
        }
        let mut by_x: Vec<(f64, u32)> = m.pos.iter().enumerate().map(|(i, p)| (p[0], i as u32)).collect();
        by_x.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        Search { mesh, from_to, by_x, boxes: OnceCell::new(), taken: vec![false; mesh.faces() as usize], m }
    }

    /// The nearest welded point within `by` of `p` along each axis.
    fn near(&self, p: &Vec3, by: f64) -> Option<u32> {
        let from = self.by_x.partition_point(|x| x.0 < p[0] - by);
        let close = self.by_x[from..].iter().take_while(|x| x.0 <= p[0] + by).map(|x| x.1);
        let far = |i: &u32| distance(&self.m.pos[*i as usize], p);
        close.filter(|i| (0..3).all(|k| (self.m.pos[*i as usize][k] - p[k]).abs() <= by)).min_by(|a, b| far(a).total_cmp(&far(b)))
    }

    /// The triangles of a stored face that aren't collapsed.
    fn tris(&self, face: u32) -> impl Iterator<Item = u32> + '_ {
        self.mesh.tris(face).filter(|t| !collapsed(&self.m.tris[*t as usize].v))
    }

    fn corners(&self, t: u32) -> [Vec3; 3] {
        self.m.tris[t as usize].v.map(|i| self.m.pos[i as usize])
    }

    fn lies(&self, loops: &[Vec<Vec3>]) -> Option<Lies> {
        let plane = plane_of_loops(loops.iter().map(|l| &l[..]))?;
        // Twice, as a point inside the face may be off where its outline isn't, and the file rounds.
        let most = if plane.off > FACE_FLAT_FT { plane.off } else { FACE_FLAT_FT };
        Some(Lies { plane, within: most * 2.0, bent: plane.off > FACE_FLAT_FT * 2.0 })
    }

    /// Whether a stored face lies in the plane.
    fn in_plane(&self, face: u32, l: &Lies) -> bool {
        self.tris(face).flat_map(|t| self.corners(t)).all(|p| (dot(&p, &l.plane.n) - l.plane.at).abs() <= l.within)
    }

    /// Whether each triangle of a stored face faces the way the outline does. A sliver's own facing is rounding.
    fn faces_so(&self, face: u32, l: &Lies) -> bool {
        self.tris(face).all(|t| {
            let [a, b, c] = self.corners(t);
            let long = distance(&a, &b).max(distance(&b, &c)).max(distance(&c, &a));
            dot(&cross(&sub(&b, &a), &sub(&c, &a)), &l.plane.n) >= -long * FACE_FLAT_FT
        })
    }

    /// For each face of the record, the stored faces between the same corners, ascending. What is found is taken.
    fn on_corners(&mut self, r: &MeshFaces, way: &Way) -> Vec<Option<Vec<u32>>> {
        let mut out = Vec::with_capacity(r.faces.len());
        for f in &r.faces {
            let ids = |turn: bool| -> Option<Vec<Vec<u32>>> {
                f.iter().map(|l| l.iter().map(|i| way.ids[*i as usize]).collect::<Option<Vec<u32>>>().map(|mut l| { if turn { l.reverse() } l })).collect()
            };
            let held = ids(way.turn).and_then(|l| self.filled(&l)).or_else(|| if way.either { self.filled(&ids(!way.turn)?) } else { None });
            held.iter().flatten().for_each(|f| self.taken[*f as usize] = true);
            out.push(held);
        }
        out
    }

    /// The stored faces that fill an outline to its sides and go no farther: found by going from each side over every line that
    /// is no side of it.
    fn filled(&self, loops: &[Vec<u32>]) -> Option<Vec<u32>> {
        let border: HashSet<(u32, u32)> = loops.iter().flat_map(|l| sides(l)).collect();
        if border.len() != loops.iter().map(Vec::len).sum::<usize>() || border.iter().any(|(a, b)| a == b) {
            return None;
        }
        let places: Vec<Vec<Vec3>> = loops.iter().map(|l| l.iter().map(|i| self.m.pos[*i as usize]).collect()).collect();
        // Four corners may be folded flat onto each other. Their two triangles face apart in one plane then, or the outline has no plane at all, so between
        // four corners a triangle is known by those alone.
        let four = if let [l] = loops { Some(l).filter(|l| l.len() == 4) } else { None };
        let lies = self.lies(&places);
        if lies.is_none() && four.is_none() {
            return None;
        }
        let between = |f: u32| four.is_some_and(|l| self.tris(f).all(|t| self.m.tris[t as usize].v.iter().all(|p| l.contains(p))));
        // Where two sheets lie on each other a line has more triangles than one a side: the one that faces the outline's way is
        // taken, and of two like it the one nearest in the file, as a copy's faces follow each other. So it is too where a bent
        // face turned over beside another. There the one between its four corners goes before all, as others near its plane may
        // face any way.
        let next = |e: &(u32, u32), inside: &HashSet<u32>, last: Option<u32>| {
            let free = self.from_to.get(e)?.iter().map(|t| self.m.tris[*t as usize].face).filter(|f| !self.taken[*f as usize] && !inside.contains(f));
            let ranked = free.filter_map(|f| {
                let (own, so) = (between(f), lies.as_ref().is_some_and(|l| self.faces_so(f, l)));
                let fits = own || lies.as_ref().is_some_and(|l| self.in_plane(f, l) && (l.bent || so));
                fits.then(|| (!own, !so, last.map_or(0, |l| l.abs_diff(f)), f))
            });
            ranked.min().map(|x| x.3)
        };
        let mut inside: HashSet<u32> = HashSet::new();
        let mut runs: HashMap<(u32, u32), i32> = HashMap::new();
        let run = |runs: &HashMap<(u32, u32), i32>, e: (u32, u32)| runs.get(&e).copied().unwrap_or(0);
        let mut last = None;
        for e in loops.iter().flat_map(|l| sides(l)) {
            if run(&runs, e) > 0 {
                continue;
            }
            let mut open = vec![next(&e, &inside, last)?];
            while let Some(f) = open.pop() {
                if !inside.insert(f) {
                    continue;
                }
                last = Some(f);
                let own: Vec<(u32, u32)> = self.tris(f).flat_map(|t| sides(&self.m.tris[t as usize].v).collect::<Vec<_>>()).collect();
                own.iter().for_each(|e| *runs.entry(*e).or_insert(0) += 1);
                for (a, b) in own.into_iter().filter(|e| !border.contains(e)) {
                    // Another face still to be taken in may close this line; what is left open shows at the end.
                    let waits = |f: &u32| self.tris(*f).any(|t| sides(&self.m.tris[t as usize].v).any(|e| e == (b, a)));
                    if run(&runs, (b, a)) < run(&runs, (a, b)) && !open.iter().any(waits) {
                        open.push(next(&(b, a), &inside, last)?);
                    }
                }
            }
        }
        let is_side = |e: &(u32, u32)| i32::from(border.contains(e));
        let closed = runs.keys().chain(&border).all(|&(a, b)| run(&runs, (a, b)) - run(&runs, (b, a)) == is_side(&(a, b)) - is_side(&(b, a)));
        let mut inside: Vec<u32> = inside.into_iter().collect();
        inside.sort_unstable();
        (closed && self.of_one_paint(&inside)).then_some(inside)
    }

    /// Whether one comes from each of these stored faces to every other over their sides.
    fn in_one_piece(&self, faces: &[u32]) -> bool {
        let mut left: HashSet<u32> = faces.iter().copied().collect();
        let mut open: Vec<u32> = faces.iter().copied().filter(|f| self.tris(*f).next().is_some()).take(1).collect();
        left.retain(|f| !open.contains(f));
        while let Some(f) = open.pop() {
            for (a, b) in self.tris(f).flat_map(|t| sides(&self.m.tris[t as usize].v).collect::<Vec<_>>()) {
                let beside = self.from_to.get(&(b, a)).into_iter().flatten().map(|t| self.m.tris[*t as usize].face);
                open.extend(beside.filter(|g| left.remove(g)));
            }
        }
        // A collapsed one has no sides, and does no harm.
        left.iter().all(|f| self.tris(*f).next().is_none())
    }

    /// Whether these stored faces are painted as one: no border between two of them that a join would refuse.
    fn of_one_paint(&self, faces: &[u32]) -> bool {
        let inside: HashSet<u32> = faces.iter().copied().collect();
        let attr = |f: u32| self.mesh.attr(f);
        faces.iter().all(|f| same_attr(attr(*f), attr(faces[0])))
            && faces.iter().flat_map(|f| self.tris(*f)).all(|t| {
                sides(&self.m.tris[t as usize].v).enumerate().all(|(k, (a, b))| {
                    let beside = self.from_to.get(&(b, a)).into_iter().flatten().filter(|u| inside.contains(&self.m.tris[**u as usize].face));
                    // Of two sheets on each other each line has two; one that goes on in the same paint is enough.
                    let mut beside = beside.peekable();
                    beside.peek().is_none() || beside.any(|u| sides(&self.m.tris[*u as usize].v).position(|e| e == (b, a)).is_some_and(|l| same_paint(&self.m, (t, k), (*u, l))))
                })
            })
    }

    /// Where the points of the record are when the whole part was moved, turned, scaled or mirrored: first by the points' numbers as they are, then as they
    /// were before each triangle was turned round. A mirror does that here (model/transform.rs `reversed`), and Reverse Faces in the game's designer
    /// (AuScTri::ReverseFacing, OpenShoresMain@063e763 src/lib/math/auscface.h:843-848).
    fn moved(&self, r: &MeshFaces) -> [Option<Way>; 2] {
        if r.count as usize != self.m.pos.len() || r.anchors.len() < 3 {
            return [None, None];
        }
        let mut seen = vec![false; self.m.pos.len()];
        let before = self.m.tris.iter().flat_map(|t| [t.v[2], t.v[1], t.v[0]]).filter(|i| !std::mem::replace(&mut seen[*i as usize], true));
        let before: Vec<Vec3> = before.map(|i| self.m.pos[i as usize]).collect();
        [self.moved_as(r, &self.m.pos), self.moved_as(r, &before)]
    }

    /// The same by the matrix the record's anchors tell, `pos` being the points by their numbers. None when they didn't move, or some point isn't where it says.
    fn moved_as(&self, r: &MeshFaces, pos: &[Vec3]) -> Option<Way> {
        let was: Vec<Vec3> = r.anchors.iter().map(|a| a.1).collect();
        let now: Vec<Vec3> = r.anchors.iter().map(|a| pos.get(a.0 as usize).copied()).collect::<Option<_>>()?;
        if was.iter().zip(&now).all(|(a, b)| distance(a, b) <= FUZZ) {
            return None;
        }
        let arms = |p: &[Vec3]| {
            let (a, b) = (sub(&p[1], &p[0]), sub(&p[2], &p[0]));
            let up = || {
                let n = cross(&a, &b);
                scale(&n, 1.0 / length(&n))
            };
            [a, b, p.get(3).map_or_else(up, |c| sub(c, &p[0]))]
        };
        let (e, f) = (arms(&was), arms(&now));
        let volume = |x: &[Vec3; 3]| dot(&x[0], &cross(&x[1], &x[2]));
        let (v, w) = (volume(&e), volume(&f));
        // Not a part pressed flat, nor anchors that say nothing.
        if !(v.abs() > 0.0 && (w / v).abs() > 1e-6 && (w / v).is_finite()) {
            return None;
        }
        let along = [cross(&e[1], &e[2]), cross(&e[2], &e[0]), cross(&e[0], &e[1])].map(|x| scale(&x, 1.0 / v));
        let to = |p: &Vec3| {
            let q = sub(p, &was[0]);
            (0..3).fold(now[0], |s, k| add(&s, &scale(&f[k], dot(&q, &along[k]))))
        };
        let at: Vec<Vec3> = r.points.iter().map(to).collect();
        let by = rounding_at(r.points.iter().chain(&at));
        let ids: Vec<Option<u32>> = at.iter().map(|p| self.near(p, by)).collect();
        let flat = r.anchors.len() == 3;
        ids.iter().all(Option::is_some).then_some(Way { ids, at, turn: !flat && w / v < 0.0, either: flat || w / v < 0.0 })
    }

    /// The stored faces in an outline's plane that fill it, though their corners are others: all inside, facing its way, and as
    /// large together as it is.
    fn refilled(&mut self, loops: &[Vec<Vec3>]) -> Option<Vec<u32>> {
        let l = self.lies(loops)?;
        let [u, v] = plane_axes(&l.plane.n);
        let flat = |p: &Vec3| -> Vec2 { [dot(p, &u), dot(p, &v)] };
        let sides: Vec<[Vec2; 2]> = loops.iter().flat_map(|l| (0..l.len()).map(|i| [flat(&l[i]), flat(&l[(i + 1) % l.len()])])).collect();
        let outline: Vec<Vec<Vec2>> = loops.iter().map(|l| l.iter().map(flat).collect()).collect();
        let on_side = |p: &Vec2| sides.iter().any(|s| to_side(p, s) <= l.within);
        let within = |p: &Vec2| outline.iter().filter(|o| inside2(p, o)).count() % 2 == 1;
        // From a place on it, so far from the ship's middle the area keeps its digits.
        let o = outline.first()?.first().copied()?;
        let turned = |a: &Vec2, b: &Vec2| (a[0] - o[0]) * (b[1] - o[1]) - (b[0] - o[0]) * (a[1] - o[1]);
        let area = sides.iter().map(|[a, b]| turned(a, b)).sum::<f64>().abs() / 2.0;
        let around: f64 = sides.iter().map(|[a, b]| crate::js::jsmath::hypot2(a[0] - b[0], a[1] - b[1])).sum();

        let all = box_of(loops.iter().flatten())?;
        let grown = crate::vec3::Bounds { min: all.min.map(|x| x - l.within), max: all.max.map(|x| x + l.within) };
        let mut close = vec![];
        self.boxes().meeting(&Box3::around(&grown), &mut close);
        let is_in = |t: u32| {
            let p = self.corners(t).map(|p| flat(&p));
            let half = |a: &Vec2, b: &Vec2| [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
            let middle = [0, 1].map(|k| (p[0][k] + p[1][k] + p[2][k]) / 3.0);
            let rim = [p[0], p[1], p[2], half(&p[0], &p[1]), half(&p[1], &p[2]), half(&p[2], &p[0]), middle];
            rim.iter().all(|q| within(q) || on_side(q))
        };
        let fits = |f: &u32| !self.taken[*f as usize] && self.tris(*f).next().is_some() && self.in_plane(*f, &l) && self.faces_so(*f, &l) && self.tris(*f).all(is_in);
        let held: Vec<u32> = close.into_iter().filter(fits).collect();
        let filled: f64 = held.iter().flat_map(|f| self.tris(*f)).map(|t| {
            let [a, b, c] = self.corners(t);
            length(&cross(&sub(&b, &a), &sub(&c, &a))) / 2.0
        }).sum();
        // A bent quad's halves are larger than it is seen along its plane.
        let by = around * if l.bent { l.within } else { FACE_FLAT_FT };
        if held.is_empty() || !((filled - area).abs() <= by) || !self.of_one_paint(&held) {
            return None;
        }
        held.iter().for_each(|f| self.taken[*f as usize] = true);
        Some(held)
    }

    fn boxes(&self) -> &BoxTree {
        self.boxes.get_or_init(|| {
            let one = |f: u32| {
                let p: Vec<Vec3> = self.tris(f).flat_map(|t| self.corners(t)).collect();
                Some((Box3::around(&box_of(&p)?), f))
            };
            BoxTree::new((0..self.mesh.faces()).filter_map(one).collect())
        })
    }
}

fn collapsed(v: &[u32; 3]) -> bool {
    v[0] == v[1] || v[1] == v[2] || v[2] == v[0]
}

/// How far a place is from a side.
fn to_side(p: &Vec2, [a, b]: &[Vec2; 2]) -> f64 {
    let (d, q) = ([b[0] - a[0], b[1] - a[1]], [p[0] - a[0], p[1] - a[1]]);
    let long = d[0] * d[0] + d[1] * d[1];
    let t = if long > 0.0 { ((q[0] * d[0] + q[1] * d[1]) / long).clamp(0.0, 1.0) } else { 0.0 };
    crate::js::jsmath::hypot2(q[0] - d[0] * t, q[1] - d[1] * t)
}

// ------------------------------------------------------------------ the text

/// What a text's `faces` hold.
#[derive(Default)]
pub(super) struct Read {
    pub record: Option<FaceRecord>,
    /// What couldn't be used, to be written back as it was read.
    pub left: Option<Value>,
    pub warnings: Vec<String>,
}

pub(super) fn read(v: &Value) -> Read {
    let whole = |why: &str| Read { left: Some(v.clone()), warnings: vec![format!("Left out the joined faces: {why}.")], record: None };
    let Some(m) = obj(v) else { return whole("they aren't an object") };
    match is_int(m.get("version"), 1.0, f64::from(u32::MAX)) {
        Some(n) if n > f64::from(FACES_VERSION) => return whole("a newer Drydock wrote them"),
        Some(_) => {}
        None => return whole("their version isn't a whole number from 1"),
    }
    let Some(all) = m.get("parts").and_then(obj) else { return whole("their parts aren't an object") };
    let (mut parts, mut bad, mut warnings) = (vec![], Map::new(), vec![]);
    for (k, v) in all.iter() {
        match read_part(k, v) {
            Ok(l) => parts.extend(l),
            Err(why) => {
                warnings.push(format!("Left out the joined faces of part \"{k}\": {why}."));
                bad.insert_key(k.clone(), v.clone());
            }
        }
    }
    // Those that can't be read are left out: the outlines are there still.
    let stored = m.get("stored").and_then(obj);
    for p in &mut parts {
        let numbers = stored.and_then(|s| read_stored(s.get(&p.on.part.to_string())?, p.on.state));
        if let (Joined::Own(of), Some(l)) = (&mut p.of, numbers) {
            Arc::make_mut(of).stored = l;
        }
    }
    let left = (!bad.is_empty()).then(|| versioned(bad, None));
    Read { record: (!parts.is_empty()).then_some(FaceRecord { parts }), left, warnings }
}

fn versioned(parts: Map, stored: Option<Map>) -> Value {
    Out::new().put("version", Value::Num(f64::from(FACES_VERSION))).put("parts", Value::Obj(parts)).maybe("stored", stored.map(Value::Obj)).done()
}

/// The numbers of the stored faces of each joined face, for one mesh of a part.
fn read_stored(part: &Value, state: Option<StateId>) -> Option<Vec<Vec<u32>>> {
    let own = |m: &&Value| obj(m).is_some_and(|m| is_int(m.get("state"), 0.0, 255.0).map(|s| StateId(s as u8)) == state);
    let one = list(Some(part))?.iter().find(own)?;
    let numbers = |l: &Value| -> Option<Vec<u32>> { list(Some(l))?.iter().map(|f| is_int(Some(f), 0.0, f64::from(u32::MAX)).map(|f| f as u32)).collect() };
    list(obj(one)?.get("faces"))?.iter().map(numbers).collect()
}

fn read_part(k: &Key, v: &Value) -> Result<Vec<PartFaces>, String> {
    let part = id_key(k).ok_or("the key must be a part id")?;
    let mut out: Vec<PartFaces> = vec![];
    for m in list(Some(v)).filter(|l| !l.is_empty()).ok_or("it must be a list of the part's meshes")? {
        let p = read_like(part, m).or_else(|| read_mesh(part, m)).ok_or("a mesh must be { state?, count, anchors, points, faces }, each face by places in points, or { state, like }")?;
        if let Joined::Like(s) = p.of {
            if !out.iter().any(|q| q.on.state == Some(s) && matches!(q.of, Joined::Own(_))) {
                return Err("a state must be like one before it that has its own faces".to_owned());
            }
        }
        if out.iter().any(|q| q.on == p.on) {
            return Err("it has the same mesh twice".to_owned());
        }
        out.push(p);
    }
    Ok(out)
}

fn read_like(part: PartId, v: &Value) -> Option<PartFaces> {
    let m = obj(v).filter(|m| !has_other_keys(m, &["state", "like"]))?;
    let state = |k: &str| is_int(m.get(k), 0.0, 255.0).map(|x| StateId(x as u8));
    Some(PartFaces { on: MeshRef { part, state: Some(state("state")?) }, of: Joined::Like(state("like")?) })
}

fn read_mesh(part: PartId, v: &Value) -> Option<PartFaces> {
    let m = obj(v).filter(|m| !has_other_keys(m, &["state", "count", "anchors", "points", "faces"]))?;
    let state = match m.get("state") {
        None => None,
        s => Some(StateId(is_int(s, 0.0, 255.0)? as u8)),
    };
    // A place is the 32-bit number again: what the text has is only its shortest name.
    let place = |x: &[Value]| -> Option<Vec3> {
        let p = [num(x.first())?, num(x.get(1))?, num(x.get(2))?].map(|x| f64::from(x as f32));
        p.iter().all(|x| x.is_finite()).then_some(p)
    };
    let count = is_int(m.get("count"), 3.0, f64::from(u32::MAX))? as u32;
    let anchor = |v: &Value| {
        let l = list(Some(v)).filter(|l| l.len() == 4)?;
        Some((is_int(l.first(), 0.0, f64::from(count - 1))? as u32, place(&l[1..])?))
    };
    let anchors: Vec<(u32, Vec3)> = list(m.get("anchors"))?.iter().map(anchor).collect::<Option<_>>()?;
    let points = list(m.get("points")).filter(|l| l.len().is_multiple_of(3))?;
    let points: Vec<Vec3> = points.chunks(3).map(place).collect::<Option<_>>()?;
    let around = |v: &Value| -> Option<Vec<u32>> {
        let l = list(Some(v)).filter(|l| l.len() >= 2)?;
        l.iter().map(|x| is_int(Some(x), 0.0, points.len() as f64 - 1.0).map(|x| x as u32)).collect()
    };
    let face = |v: &Value| -> Option<Vec<Vec<u32>>> {
        let l = list(Some(v)).filter(|l| !l.is_empty())?;
        if matches!(l[0], Value::Num(_)) { Some(vec![around(v)?]) } else { l.iter().map(around).collect() }
    };
    let faces: Vec<Vec<Vec<u32>>> = list(m.get("faces"))?.iter().map(face).collect::<Option<_>>()?;
    Some(PartFaces { on: MeshRef { part, state }, of: Joined::Own(Arc::new(MeshFaces { count, anchors, points, faces, stored: vec![] })) })
}

/// The text's `faces`: the record over what a read left (`Read::left`). None for neither.
pub(super) fn written(r: Option<&FaceRecord>, left: Option<&Value>) -> Option<Value> {
    let Some(r) = r else { return left.cloned() };
    // A newer Drydock's are not mixed with these: the design has its own now.
    let mine = left.and_then(obj).filter(|m| m.get("version") == Some(&Value::Num(f64::from(FACES_VERSION))));
    let mut parts = mine.and_then(|m| m.get("parts")).and_then(obj).cloned().unwrap_or_default();
    let mut by_part: BTreeMap<PartId, Vec<Value>> = BTreeMap::new();
    r.parts.iter().for_each(|p| by_part.entry(p.on.part).or_default().push(write_mesh(p)));
    by_part.into_iter().for_each(|(id, l)| drop(parts.insert(id.to_string(), Value::List(l))));
    let mut stored: BTreeMap<PartId, Vec<Value>> = BTreeMap::new();
    for p in &r.parts {
        let Joined::Own(of) = &p.of else { continue };
        if of.stored.is_empty() {
            continue;
        }
        let faces = of.stored.iter().map(|l| Value::List(l.iter().map(|f| Value::Num(f64::from(*f))).collect())).collect();
        let state = p.on.state.map(|s| Value::Num(f64::from(s.0)));
        stored.entry(p.on.part).or_default().push(Out::new().maybe("state", state).put("faces", Value::List(faces)).done());
    }
    let mut by_id = Map::new();
    stored.into_iter().for_each(|(id, l)| drop(by_id.insert(id.to_string(), Value::List(l))));
    Some(versioned(parts, (!by_id.is_empty()).then_some(by_id)))
}

fn write_mesh(p: &PartFaces) -> Value {
    let whole = |n: u32| Value::Num(f64::from(n));
    let state = p.on.state.map(|s| whole(u32::from(s.0)));
    let of = match &p.of {
        Joined::Own(of) => of,
        Joined::Like(s) => return Out::new().maybe("state", state).put("like", whole(u32::from(s.0))).done(),
    };
    let numbers = |l: &Vec<u32>| Value::List(l.iter().map(|i| whole(*i)).collect());
    let face = |f: &Vec<Vec<u32>>| if let [one] = &f[..] { numbers(one) } else { Value::List(f.iter().map(numbers).collect()) };
    let anchor = |(i, at): &(u32, Vec3)| Value::List([whole(*i)].into_iter().chain(at.map(short)).collect());
    Out::new()
        .maybe("state", state)
        .put("count", whole(of.count))
        .put("anchors", Value::List(of.anchors.iter().map(anchor).collect()))
        .put("points", Value::List(of.points.iter().flatten().map(|x| short(*x)).collect()))
        .put("faces", Value::List(of.faces.iter().map(face).collect()))
        .done()
}

/// A 32-bit number as the double with the fewest digits that rounds back to it.
fn short(x: f64) -> Value {
    let x = x as f32;
    let few = x.to_string().parse::<f64>().ok().filter(|y| *y as f32 == x);
    Value::Num(few.unwrap_or(f64::from(x)) + 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::companion::inside::{bytes_with_faces, design_with_faces, take_in, text_of};
    use crate::companion::index::ReadCompanionO;
    use crate::companion::Companion;
    use crate::format::container::FileVersion;
    use crate::format::design::{load_soh, save_soh};
    use crate::format::part_types::MESH;
    use crate::mesh::MeshBuilder;
    use crate::model::testing::{design, mesh_of, plain};
    use crate::model::transform::transform_faces;

    /// Triangles given counterclockwise seen from outside, stored the game's way.
    fn sheet(tris: &[[Vec3; 3]]) -> Arc<Mesh> {
        let mut b = MeshBuilder::new(tris.len(), tris.len());
        for [p, q, r] in tris {
            [p, r, q].into_iter().for_each(|p| b.corner(*p, [0.0, 0.0, 1.0], [0.0; 2], &[0]));
            b.face(1, &[0], &[], None);
        }
        b.finish(None)
    }

    /// A box of 1 ft whose top is these triangles, which come first.
    fn boxed(top: &[[Vec2; 3]]) -> Arc<Mesh> {
        let quad = |a: Vec3, b: Vec3, c: Vec3, d: Vec3| [[a, b, c], [a, c, d]];
        let up = |[x, y]: [f64; 2]| [x, y, 1.0];
        let low = |[x, y]: [f64; 2]| [x, y, 0.0];
        let round = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        let mut all: Vec<[Vec3; 3]> = top.iter().map(|t| t.map(up)).collect();
        all.extend((0..4).map(|i| (round[i], round[(i + 1) % 4])).flat_map(|(a, b)| quad(low(a), low(b), up(b), up(a))));
        all.extend(quad(low(round[0]), low(round[3]), low(round[2]), low(round[1])));
        sheet(&all)
    }
    const HALVES: [[Vec2; 3]; 2] = [[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]], [[0.0, 0.0], [1.0, 1.0], [0.0, 1.0]]];

    fn ship(m: &Arc<Mesh>) -> Arc<Design> {
        design(vec![Arc::new(plain(4, MESH, 0x11, PartBody::List { mesh: m.clone(), suffix: [].into() }))])
    }
    /// The top of `boxed` as one face.
    fn top(m: &Arc<Mesh>) -> FaceRecord {
        let points = vec![[0.0, 0.0, 1.0], [0.0, 1.0, 1.0], [1.0, 1.0, 1.0], [1.0, 0.0, 1.0]];
        let at = to_mesh(m).pos;
        let of = MeshFaces { count: at.len() as u32, anchors: anchors_of(&at), points, faces: vec![vec![vec![0, 1, 2, 3]]], stored: vec![] };
        FaceRecord { parts: vec![PartFaces { on: MeshRef { part: PartId(4), state: None }, of: Joined::Own(Arc::new(of)) }] }
    }
    fn put(m: &Arc<Mesh>, r: &FaceRecord) -> (Vec<u32>, FacesFound) {
        let (d, found) = put_on(&ship(m), r);
        let m = mesh_of(d.parts.get(0).unwrap()).clone();
        ((0..m.faces()).filter(|f| m.group_of(*f) == 0).collect(), found)
    }

    #[test]
    fn a_face_is_found_on_its_corners_after_a_move_and_under_another_cut() {
        let r = top(&boxed(&HALVES));
        let one = |same: u32, moved: u32, refilled: u32| FacesFound { same, moved, refilled, apart: vec![] };
        assert_eq!(put(&boxed(&HALVES), &r), (vec![0, 1], one(1, 0, 0)));
        // Cut from a point in its middle: the same corners all the same.
        let (o, c) = ([0.5, 0.5], [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]);
        let fan: Vec<[Vec2; 3]> = (0..4).map(|i| [o, c[i], c[(i + 1) % 4]]).collect();
        assert_eq!(put(&boxed(&fan), &r), (vec![0, 1, 2, 3], one(1, 0, 0)));
        // A quarter turn about x, a mirror, and a shift.
        let moved = transform_faces(&boxed(&HALVES), &[-1.0, 0.0, 0.0, 7.0, 0.0, 0.0, -1.0, 2.0, 0.0, 1.0, 0.0, -3.0, 0.0, 0.0, 0.0, 1.0]).unwrap();
        assert_eq!(put(&moved, &r), (vec![0, 1], one(0, 1, 0)));
        // A point more on one side.
        let m = [0.5, 0.0];
        assert_eq!(put(&boxed(&[[c[0], m, c[3]], [m, c[1], c[2]], [m, c[2], c[3]]]), &r), (vec![0, 1, 2], one(0, 0, 1)));
    }

    #[test]
    fn a_face_far_out_is_found_on_its_corners_though_the_text_rounds_them() {
        // Doubles that no 32-bit number is, some 3000 ft out.
        let far = [1.0, 0.0, 0.0, 3000.100_07, 0.0, 1.0, 0.0, -2000.200_03, 0.0, 0.0, 1.0, 1500.300_04, 0.0, 0.0, 0.0, 1.0];
        let bare = transform_faces(&boxed(&HALVES), &far).unwrap();
        let mut c = Columns::of(&bare);
        c.set_groups([(1, 0)]);
        let r = record_of(&ship(&c.finish(Some(&bare)))).unwrap();
        assert_eq!(put(&bare, &r), (vec![0, 1], FacesFound { same: 1, moved: 0, refilled: 0, apart: vec![] }));
    }

    #[test]
    fn a_state_joined_like_another_takes_its_faces_from_it_where_they_still_are_faces() {
        let landed = boxed(&HALVES);
        let mut c = Columns::of(&landed);
        c.set_groups([(1, 0)]);
        let landed = c.finish(Some(&landed));
        let up = transform_faces(&landed, &[1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 5.0, 0.0, 0.0, 0.0, 1.0]).unwrap();
        let bare = |m: &Arc<Mesh>| {
            let mut c = Columns::of(m);
            c.groups = None;
            c.finish(None)
        };
        let gear = |a: Arc<Mesh>, b: Arc<Mesh>| {
            let meshes = [(1, a), (2, b)].map(|(s, mesh)| StateMesh { state: StateId(s), mesh });
            design(vec![Arc::new(plain(4, MESH, 0x11, PartBody::State(Arc::new(StateBody { current: StateId(1), meshes: meshes.into(), rest: [].into(), memo: OnceLock::new() }))))])
        };
        let r = record_of(&gear(landed.clone(), up.clone())).unwrap();
        assert_eq!(r.parts.iter().map(|p| matches!(p.of, Joined::Like(StateId(1)))).collect::<Vec<_>>(), [false, true]);
        let of = |d: &Arc<Design>| d.parts.get(0).unwrap().meshes().map(|m| m.group_of(1)).collect::<Vec<_>>();
        let (d, found) = put_on(&gear(bare(&landed), bare(&up)), &r);
        assert_eq!((of(&d), found.same, found.apart.len()), (vec![0, 0], 2, 0));
        // The second state had its top torn in two elsewhere.
        let torn = |corners: &[u32]| {
            let mut c = Columns::of(&bare(&up));
            c.pos = c.pos.set(corners.iter().map(|k| (*k, [c.pos.view().at(*k)[0], c.pos.view().at(*k)[1], 9.0])).collect::<Vec<_>>());
            c.finish(None)
        };
        let (d, found) = put_on(&gear(bare(&landed), torn(&[3, 4, 5])), &r);
        assert_eq!((of(&d), found.apart.len()), (vec![0, 1], 1));
    }

    #[test]
    fn a_four_cornered_face_folded_flat_onto_itself_is_found_again() {
        // The second triangle lies back on the first: with its last corner at (8, 3) as large as that, so the outline has no area of its own.
        for d in [[3.0, 1.0, 2.0], [8.0, 3.0, 2.0]] {
            let (a, b, c) = ([0.0, 0.0, 2.0], [4.0, 0.0, 2.0], [4.0, 3.0, 2.0]);
            let bare = sheet(&[[a, b, c], [a, c, d]]);
            let mut j = Columns::of(&bare);
            j.set_groups([(1, 0)]);
            let r = record_of(&ship(&j.finish(Some(&bare)))).unwrap();
            assert_eq!(put(&bare, &r), (vec![0, 1], FacesFound { same: 1, ..FacesFound::default() }), "{d:?}");
        }
    }

    #[test]
    fn a_bent_face_turned_over_is_found_beside_one_along_the_same_side() {
        // The upper face runs along the side from b to c the same way as the bent one, and comes before it.
        let (a, b, c, d) = ([0.0, 0.0, 0.0], [0.0, 1.0, 0.0], [4.0, 1.0, 0.0], [1.0, 2.0, -3.0]);
        let bare = sheet(&[[[0.0, 1.0, 1.0], b, c], [a, b, c], [a, c, d]]);
        let mut j = Columns::of(&bare);
        j.set_groups([(2, 1)]);
        let r = record_of(&ship(&j.finish(Some(&bare)))).unwrap();
        let (d, found) = put_on(&ship(&bare), &r);
        let m = mesh_of(d.parts.get(0).unwrap());
        assert_eq!(((0..3).map(|f| m.group_of(f)).collect::<Vec<_>>(), found), (vec![0, 1, 1], FacesFound { same: 1, ..FacesFound::default() }));
    }

    /// A loose triangle, a square of two, and a flat face that its outline doesn't tell, one kind of it in each list.
    fn untold() -> [Vec<[Vec3; 3]>; 2] {
        let loose = [[0.0, 0.0, 9.0], [1.0, 0.0, 9.0], [1.0, 1.0, 9.0]];
        let square = HALVES.map(|t| t.map(|[x, y]| [x, y, 5.0]));
        let (a, b, c, p) = ([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 6.0, 0.0], [0.5, 5.0, 0.0]);
        // Its triangles lie over each other, so its outline runs along three sides twice.
        let over = [[b, c, p], [p, a, b], [a, p, c], [a, b, c]];
        let (b, c, d, e) = ([4.0, 0.0, 0.0], [1.0, 4.0, 0.0], [2.0, 4.5, 0.0], [-1.0, 4.0, 0.0]);
        // The one in the middle is turned over.
        let turned = [[a, b, c], [c, d, a], [e, a, d]];
        [&over[..], &turned[..]].map(|l| [&[loose][..], &square[..], l].concat())
    }
    fn with_untold_joined(tris: &[[Vec3; 3]]) -> Arc<Mesh> {
        let bare = sheet(tris);
        let mut c = Columns::of(&bare);
        c.set_groups([(2, 1)].into_iter().chain((4..bare.faces()).map(|f| (f, 3))));
        c.finish(Some(&bare))
    }

    #[test]
    fn a_face_that_its_outline_doesnt_tell_is_kept_by_number() {
        for tris in untold() {
            let joined = with_untold_joined(&tris);
            let text = text_of(&ship(&joined), &Arc::default(), &[0.0; 3], None);
            assert!(text.contains(r#""stored""#), "{text}");
            let file = save_soh(&ship(&joined), FileVersion::Compressed).unwrap();
            let read = take_in(&load_soh(&file).unwrap(), &text, &ReadCompanionO::default());
            assert_eq!(mesh_of(read.design.parts.get(0).unwrap()).groups, joined.groups);
            assert_eq!((read.warnings.len(), read.apart.len()), (0, 0));
            assert_eq!(text_of(&read.design, &read.companion, &[0.0; 3], None), text);
        }
    }

    #[test]
    fn the_numbers_of_a_mesh_that_was_changed_elsewhere_arent_taken() {
        for tris in untold() {
            let r = record_of(&ship(&with_untold_joined(&tris))).unwrap();
            let Joined::Own(of) = &r.parts[0].of else { panic!("not its own") };
            assert_eq!(of.stored, [vec![1u32, 2], (3..tris.len() as u32).collect::<Vec<u32>>()]);
            let outlines = FaceRecord { parts: vec![PartFaces { on: r.parts[0].on, of: Joined::Own(Arc::new(MeshFaces { stored: vec![], ..(**of).clone() })) }] };
            let without = |k: usize| tris.iter().enumerate().filter(|(i, _)| *i != k).map(|(_, t)| *t).collect::<Vec<_>>();
            let back: Vec<[Vec3; 3]> = tris.iter().rev().copied().collect();
            let on = [&tris[1..], &tris[..1]].concat();
            // The square is found by its outline wherever it is now, and the other comes apart, as without the numbers.
            for (now, square) in [(without(0), 0), (without(4), 1), (back, tris.len() as u32 - 3), (on, 0)] {
                let now = ship(&sheet(&now));
                let (d, found) = put_on(&now, &r);
                let m = mesh_of(d.parts.get(0).unwrap());
                let want: Vec<u32> = (0..m.faces()).map(|f| if f == square + 1 { square } else { f }).collect();
                assert_eq!((0..m.faces()).map(|f| m.group_of(f)).collect::<Vec<_>>(), want);
                assert_eq!((found.same, found.apart.len(), &found), (1, 1, &put_on(&now, &outlines).1));
            }
        }
    }

    #[test]
    fn a_face_that_is_no_longer_one_comes_apart() {
        let r = top(&boxed(&HALVES));
        // Its middle is pulled out of its plane.
        let o = [0.5, 0.5, 1.5];
        let c = [[0.0, 0.0, 1.0], [1.0, 0.0, 1.0], [1.0, 1.0, 1.0], [0.0, 1.0, 1.0]];
        let roof: Vec<[Vec3; 3]> = (0..4).map(|i| [o, c[i], c[(i + 1) % 4]]).collect();
        let (faces, found) = put(&sheet(&roof), &r);
        assert_eq!((faces, found.apart), (vec![0], vec![(MeshRef { part: PartId(4), state: None }, 1)]));
    }

    #[test]
    fn of_two_sheets_back_to_back_the_one_that_faces_its_way_is_taken() {
        let c = [[0.0, 0.0, 1.0], [1.0, 0.0, 1.0], [1.0, 1.0, 1.0], [0.0, 1.0, 1.0]];
        let back = [[c[0], c[2], c[1]], [c[0], c[3], c[2]]];
        let front = [[c[0], c[1], c[2]], [c[0], c[2], c[3]]];
        let both = sheet(&[back, front].concat());
        let (d, found) = put_on(&ship(&both), &top(&both));
        let m = mesh_of(d.parts.get(0).unwrap());
        assert_eq!(((0..4).map(|f| m.group_of(f)).collect::<Vec<_>>(), found.same), (vec![0, 1, 2, 2], 1));
    }

    #[test]
    fn a_text_and_a_clip_carry_the_faces_and_the_ship_keeps_its_bytes() {
        let plain = boxed(&HALVES);
        let mut c = Columns::of(&plain);
        c.set_groups([(1, 0)]);
        let d = ship(&c.finish(Some(&plain)));
        let none = Arc::new(Companion::default());
        assert!(!text_of(&ship(&plain), &none, &[0.0; 3], None).contains(FACES_KEY));
        let text = text_of(&d, &none, &[0.0; 3], None);
        assert!(!text.contains("stored"));
        let file = save_soh(&d, FileVersion::Compressed).unwrap();
        assert_eq!(file, save_soh(&ship(&plain), FileVersion::Compressed).unwrap());
        let read = take_in(&load_soh(&file).unwrap(), &text, &ReadCompanionO::default());
        assert_eq!((mesh_of(read.design.parts.get(0).unwrap()).group_of(1), read.warnings.len(), read.apart.len()), (0, 0, 0));
        assert_eq!(text_of(&read.design, &read.companion, &[0.0; 3], None), text);
        let clip = bytes_with_faces(&d, FileVersion::Compressed).unwrap();
        assert!(clip.starts_with(&file));
        assert_eq!(mesh_of(design_with_faces(&clip).unwrap().parts.get(0).unwrap()).group_of(1), 0);
    }

    #[test]
    fn faces_a_text_has_wrong_are_written_back_and_a_newer_drydocks_too() {
        for (text, said) in [(r#"{"drydock": 1, "faces": {"version": 2, "loops": []}}"#, "newer"), (r#"{"drydock": 1, "faces": {"version": 1, "parts": {"4": [{"count": 3}]}}}"#, "part \"4\"")] {
            let read = take_in(&ship(&boxed(&HALVES)), text, &ReadCompanionO::default());
            assert!(read.readable && read.warnings.len() == 1 && read.warnings[0].contains(said), "{:?}", read.warnings);
            let again = crate::js::json::parse(&text_of(&read.design, &read.companion, &[0.0; 3], None)).unwrap();
            // The text's keys are sorted, so the order they were given in isn't kept.
            let as_text = |v: &Value| {
                let mut out = String::new();
                crate::companion::text::json(obj(v).unwrap().get(FACES_KEY).unwrap(), "", Some(0), &mut out);
                out
            };
            assert_eq!(as_text(&again), as_text(&crate::js::json::parse(text).unwrap()));
        }
    }
}
