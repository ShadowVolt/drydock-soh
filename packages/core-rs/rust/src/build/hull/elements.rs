// SPDX-License-Identifier: MIT
//! Points, edges and faces of one part for the page's edit mode (build/hull/elements.ts): finding the ones a caller names,
//! the welded view they are numbered in, and the edge and face loops of Blender's rule.

// The comparisons are the original's, NaN and all.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::build::hull::faces::{face_numbers, faces_of, inner_edges, is_inner, number_by_stored, Faces, NONE};
use crate::build::hull::frames::point_text as at;
use crate::build::hull::kernel::{HullMesh, NO_GROUP};
use crate::build::hull::loop_cut::{quad_ring, QuadRingOpts};
use crate::build::hull::quads::quad_of;
use crate::build::hull::select::{
    check_edge_ref, check_face_selector, edge_resolver, keys_text, point_arg, point_given, resolve_faces, resolve_in, EdgeRef, FaceSelector, AREA_FORM, FACE_FORM_NAMES,
};
use crate::build::hull::welded_view::{welded_view, WeldedView};
use crate::build::shapes::is_good_quad;
use crate::format::errors::SohError;
use crate::geometry::rasterise::{fuzzy_eq, FUZZ};
use crate::mesh::Mesh;
use crate::model::args::{quoted, FromValue};
use crate::model::names::{by_fields, check_names};
use crate::planned::Makers;
use crate::vec3::{cross, distance, dot, length as len, newell, sub, unit_div_over, Segment, Vec3};
use crate::wire::Value;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, OnceLock};

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// Elements of one Hull or Mesh part, for the edit-mode edits: points (each within FUZZ of a corner of the part), edges, or faces.
#[derive(Clone)]
pub enum MeshElements {
    Points { points: Vec<Vec3> },
    Edges { edges: Vec<EdgeRef> },
    FaceSelector(FaceSelector),
}

/// The part's welded view, as the hull tools see it: points (welded at FUZZ, in to_mesh's order), the edges of its faces (none inside a face), each
/// stored face's welded corners in drawn order, and its faces.
#[derive(Clone)]
pub struct MeshTopology {
    pub points: Vec<Vec3>,
    pub edges: Vec<[u32; 2]>,
    pub faces: Vec<Vec<u32>>,
    pub corners: Vec<Vec<[u32; 3]>>,
    /// The api's `meshTopology` alone gives it; the page goes by `face`.
    pub pairs: Vec<Option<f64>>,
    /// For each stored face, the number of the face it is of: its lowest stored face.
    pub face: Vec<u32>,
    /// Each face's loops of points, by its number, as `Face::loops`.
    pub outlines: Vec<(u32, Vec<Vec<u32>>)>,
    /// The edges inside faces, the lower point first: hidden until Show Triangles.
    pub inner: Vec<[u32; 2]>,
}

/// What is worked out from a welded view, kept beside it (`WeldedView`).
#[derive(Default)]
pub(crate) struct ElementsMemo {
    edges: OnceLock<Vec<[u32; 2]>>,
    paired: OnceLock<Paired>,
    face_edges: OnceLock<HashMap<u32, Vec<u32>>>,
    topology: OnceLock<MeshTopology>,
}

/// The edges by their number, and the faces round them, each by its place in `Faces::all`.
struct Paired {
    /// The faces at each edge.
    edge_faces: Vec<Vec<u32>>,
    index: HashMap<(u32, u32), u32>,
    /// The edges at each point.
    at_point: Vec<Vec<u32>>,
}

named! {
    pub enum CheckElementsResult {
        Points = "points",
        Edges = "edges",
        Faces = "faces",
    }
}

/// The form `sel` takes as MeshElements: 'points', 'edges' or 'faces' (any face selector form).
pub fn check_elements(sel: &Value, what: &str) -> Result<CheckElementsResult, SohError> {
    let refuse = |given: String| {
        Err(SohError::new(format!("{what}: give the elements as one of {{ points }}, {{ edges }} or faces ({{ faces }}, {{ seed, maxAngleDeg? }}, {{ box }} or {{ like, by }}), not {given}")))
    };
    let sel = &*by_fields(sel);
    let Value::Obj(o) = sel else { return refuse(quoted(Some(sel))) };
    let forms: Vec<&str> = ["points", "edges"].iter().chain(FACE_FORM_NAMES).copied().chain([AREA_FORM]).filter(|k| o.get(k).is_some()).collect();
    let &[form] = &forms[..] else {
        return refuse(if forms.is_empty() { keys_text(o) } else { format!("{} together", forms.join(" and ")) });
    };
    if form != "points" && form != "edges" {
        check_face_selector(sel, what)?;
        return Ok(CheckElementsResult::Faces);
    }
    check_names(o, &[form], "the elements", what, &[], None)?;
    let list = match o.get(form) {
        Some(Value::List(l)) if !l.is_empty() => l,
        v => return Err(none_listed(form, v, what)),
    };
    if form == "points" {
        for (i, p) in list.iter().enumerate() {
            point_arg(p, &format!("point {i}"), what)?;
        }
        return Ok(CheckElementsResult::Points);
    }
    for e in list {
        check_edge_ref(e, what)?;
    }
    Ok(CheckElementsResult::Edges)
}

fn none_listed(form: &str, v: Option<&Value>, what: &str) -> SohError {
    SohError::new(format!("{what}: {form} must be a list with at least one in it, got {}", quoted(v)))
}

/// The welded corner ids of `m` (toMesh(faces)) that `sel` names, ascending, each once: points matched within FUZZ (the weld's own test), each refused when no corner is that near, naming the point and the nearest corner; edges ...
pub fn resolve_points(m: &HullMesh, faces: &Arc<Mesh>, sel: &MeshElements, what: &str) -> Result<Vec<u32>, SohError> {
    let empty = |form: &str| Err(none_listed(form, Some(&Value::List(vec![])), what));
    let mut out: Vec<u32> = vec![];
    match sel {
        MeshElements::Points { points } if points.is_empty() => return empty("points"),
        MeshElements::Edges { edges } if edges.is_empty() => return empty("edges"),
        MeshElements::Points { points } => {
            let points = points.iter().enumerate().map(|(i, p)| point_given(p, &format!("point {i}"), what)).collect::<Result<Vec<_>, _>>()?;
            if m.pos.is_empty() {
                return Err(SohError::new(format!("{what}: the part has no corners")));
            }
            let corners = CornerIndex::new(&m.pos);
            for p in &points {
                let Some(id) = corners.find(p) else {
                    let mut best = (&m.pos[0], distance(&m.pos[0], p));
                    for q in &m.pos[1..] {
                        let d = distance(q, p);
                        if d < best.1 {
                            best = (q, d);
                        }
                    }
                    return Err(SohError::new(format!("{what}: there is no corner at {}; the nearest is at {}", at(p), at(best.0))));
                };
                out.push(id);
            }
        }
        MeshElements::Edges { edges } => {
            let resolver = edge_resolver(m, None);
            for e in edges {
                out.extend(resolver.edge(e, what)?);
            }
        }
        MeshElements::FaceSelector(s) => {
            let picked = resolve_faces(m, faces, s, what)?;
            out.extend(m.tris.iter().filter(|t| picked.has(&t.face)).flat_map(|t| t.v));
        }
    }
    out.sort_unstable();
    out.dedup();
    Ok(out)
}

/// The points inside a face, on no outline, that go where these go: those of every face whose outline has all of its points
/// among them, ascending. `m` is to_mesh(faces). Nobody can pick them, so whoever moves or merges points adds them.
pub(crate) fn points_inside(faces: &Arc<Mesh>, ids: &[u32]) -> Vec<u32> {
    let of = faces_of(welded_view(faces));
    let named: HashSet<u32> = ids.iter().copied().collect();
    let mut goes: HashMap<u32, bool> = HashMap::new();
    let whole = |f: u32| of.all[f as usize].loops.iter().flatten().all(|p| named.contains(p));
    let inside = of.inside.iter().enumerate().filter(|(p, f)| **f != NONE && !named.contains(&(*p as u32)));
    inside.filter(|(_, f)| *goes.entry(**f).or_insert_with(|| whole(**f))).map(|(p, _)| p as u32).collect()
}

/// The part's welded view: see MeshTopology.
pub fn mesh_topology(faces: &Arc<Mesh>) -> MeshTopology {
    topology(faces).clone()
}

/// The same by reference, kept with the mesh.
pub(crate) fn topology(faces: &Arc<Mesh>) -> &MeshTopology {
    let v = welded_view(faces);
    v.elements.topology.get_or_init(|| {
        let m = &v.m;
        let mut by_face: Vec<Vec<u32>> = vec![vec![]; faces.faces() as usize];
        for (i, t) in m.tris.iter().enumerate() {
            by_face[t.face as usize].push(i as u32);
        }
        let drawn = |(f, ts): (usize, &Vec<u32>)| {
            if let (2, &[i, j]) = (faces.kind(f as u32), &ts[..]) {
                if let Some(q) = quad_of(m, i, j) {
                    return q.v.to_vec();
                }
            }
            let mut round: Vec<u32> = vec![];
            for p in ts.iter().flat_map(|i| m.tris[*i as usize].v) {
                if !round.contains(&p) {
                    round.push(p);
                }
            }
            round
        };
        let pair = |(f, ts): (usize, &Vec<u32>)| {
            let &[i] = &ts[..] else { return None };
            v.pairs.get(&i).map(|j| m.tris[*j as usize].face).filter(|g| *g as usize != f).map(f64::from)
        };
        let (numbers, whole) = (face_numbers(v), faces_of(v));
        MeshTopology {
            points: m.pos.clone(),
            edges: edges_of_view(v).to_vec(),
            faces: by_face.iter().enumerate().map(drawn).collect(),
            corners: by_face.iter().map(|ts| ts.iter().map(|i| m.tris[*i as usize].v).collect()).collect(),
            pairs: by_face.iter().enumerate().map(pair).collect(),
            face: number_by_stored(whole, faces.faces()),
            outlines: whole.all.iter().map(|f| (f.number, f.loops.clone())).collect(),
            inner: inner_edges(v, &numbers),
        }
    })
}

/// The edge loop through `edge`, Blender's rule (see the file's head), as { a, b } refs in walk order, `edge` first: the edge as named (for { near }, from its end nearer the point), then the walk on from its `b` end, then the walk ... (`what` is "can't find the edge loop" when left out.)
pub fn edge_loop(faces: &Arc<Mesh>, edge: &EdgeRef, what: Option<&str>) -> Result<Vec<Segment>, SohError> {
    let what = what.unwrap_or("can't find the edge loop");
    let v = welded_view(faces);
    let (m, edges, pv) = (&v.m, edges_of_view(v), paired(v));
    let [a0, b0] = resolve_in(m, &v.uses, || edges_of_view(v), edge, what)?;
    let pos = |i: u32| m.pos[i as usize];
    let Some(&start) = pv.index.get(&(a0.min(b0), a0.max(b0))) else {
        return Err(SohError::new(format!("{what}: the edge from {} to {} runs corner to corner across a four-sided face; select one of its sides", at(&pos(a0)), at(&pos(b0)))));
    };
    let on = |e: u32| &pv.edge_faces[e as usize][..];
    let boundary = on(start).len() == 1;
    let border = if boundary { None } else { ngon_border(v, start) };
    let mut used_edges = HashSet::from([start]);
    let mut used_points = HashSet::from([a0, b0]);
    let mut closed = false;
    let mut walk = |mut p: u32, mut e: u32, home: u32, closed: &mut bool| {
        let mut out: Vec<[u32; 2]> = vec![];
        loop {
            let here = &pv.at_point[p as usize];
            let mut others = here.iter().copied().filter(|x| *x != e);
            let next: Vec<u32> = if boundary {
                others.filter(|x| on(*x).len() == 1).collect()
            } else if let Some(b) = &border {
                if here.iter().any(|x| on(*x).len() > 2) {
                    return out;
                }
                let beside = b.quad_of(on(e));
                others.filter(|x| b.quad_of(on(*x)).is_some_and(|q| Some(q) != beside)).collect()
            } else {
                if here.len() != 4 || here.iter().any(|x| on(*x).len() != 2) {
                    return out;
                }
                others.by_ref().filter(|x| !on(*x).iter().any(|f| on(e).contains(f))).collect()
            };
            let &[n] = &next[..] else { return out };
            if n == start {
                *closed = true;
                return out;
            }
            if !used_edges.insert(n) {
                return out;
            }
            let [x, y] = edges[n as usize];
            let w = if x == p { y } else { x };
            out.push([p, w]);
            if w == home {
                *closed = true;
                return out;
            }
            if !used_points.insert(w) {
                return out;
            }
            (p, e) = (w, n);
        }
    };
    let mut all = vec![[a0, b0]];
    all.extend(walk(b0, start, a0, &mut closed));
    if !closed {
        all.extend(walk(a0, start, b0, &mut closed));
    }
    Ok(all.into_iter().map(|[x, y]| Segment { a: pos(x), b: pos(y) }).collect())
}

/// The face loop through `edge` (Blender's face loop select): the ring of four-sided faces crossed through it, as loop cut walks it (quadRing) but stopping where Blender stops, as face indices ascending; a bent quad stored as two ... (`what` is "can't find the face loop" when left out.)
pub fn face_loop(faces: &Arc<Mesh>, edge: &EdgeRef, what: Option<&str>) -> Result<Vec<u32>, SohError> {
    let what = what.unwrap_or("can't find the face loop");
    let v = welded_view(faces);
    let edge = resolve_in(&v.m, &v.uses, || edges_of_view(v), edge, what)?;
    let ring = quad_ring(&v.m, edge, &v.pairs, Some(what), Some(&v.uses), &QuadRingOpts { stop: Some(true) })?;
    let mut out: Vec<u32> = ring.tris.iter().map(|i| v.m.tris[*i as usize].face).collect();
    out.sort_unstable();
    out.dedup();
    Ok(out)
}

/// `place` begins the refusal: "can't delete elements of part 5".
impl FromValue for MeshElements {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        let form = check_elements(v, place)?;
        let list = |k: &str| match v {
            Value::Obj(o) => match o.get(k) {
                Some(Value::List(l)) => &l[..],
                _ => &[],
            },
            _ => &[],
        };
        Ok(match form {
            CheckElementsResult::Points => MeshElements::Points { points: list("points").iter().map(|p| point_arg(p, "the point", place)).collect::<Result<_, _>>()? },
            CheckElementsResult::Edges => MeshElements::Edges { edges: list("edges").iter().map(|e| check_edge_ref(e, place)).collect::<Result<_, _>>()? },
            CheckElementsResult::Faces => MeshElements::FaceSelector(FaceSelector::from_value(v, place)?),
        })
    }
}

// ------------------------------------------------------------------ the parts

/// The size of the cells corners are looked up in.
const CELL: f64 = 4.0 * FUZZ;

fn cell_of(x: f64) -> i64 {
    (x / CELL).floor() as i64
}

/// The corners by where they are.
struct CornerIndex<'a> {
    pos: &'a [Vec3],
    cells: HashMap<[i64; 3], Vec<u32>>,
}

impl CornerIndex<'_> {
    fn new(pos: &[Vec3]) -> CornerIndex<'_> {
        let mut cells: HashMap<[i64; 3], Vec<u32>> = HashMap::new();
        for (i, q) in pos.iter().enumerate() {
            cells.entry(q.map(cell_of)).or_default().push(i as u32);
        }
        CornerIndex { pos, cells }
    }

    /// The lowest corner within FUZZ of a point.
    fn find(&self, p: &Vec3) -> Option<u32> {
        let (lo, hi) = (p.map(|x| cell_of(x - 2.0 * FUZZ)), p.map(|x| cell_of(x + 2.0 * FUZZ)));
        let mut best: Option<u32> = None;
        for x in lo[0]..=hi[0] {
            for y in lo[1]..=hi[1] {
                for z in lo[2]..=hi[2] {
                    for i in self.cells.get(&[x, y, z]).into_iter().flatten() {
                        if best.is_none_or(|b| *i < b) && fuzzy_eq(&self.pos[*i as usize], p) {
                            best = Some(*i);
                        }
                    }
                }
            }
        }
        best
    }
}

/// The view's edges: those of its faces.
fn edges_of_view(v: &WeldedView) -> &[[u32; 2]] {
    v.elements.edges.get_or_init(|| {
        let numbers = face_numbers(v);
        v.uses.iter().filter(|(e, users)| !is_inner(&v.m, &numbers, **e, users)).map(|((a, b), _)| [*a, *b]).collect()
    })
}

fn paired(v: &WeldedView) -> &Paired {
    v.elements.paired.get_or_init(|| {
        let (edges, faces) = (edges_of_view(v), faces_of(v));
        let mut out = Paired { edge_faces: Vec::with_capacity(edges.len()), index: HashMap::with_capacity(edges.len()), at_point: vec![vec![]; v.m.pos.len()] };
        for (i, &[x, y]) in edges.iter().enumerate() {
            let mut on: Vec<u32> = Vec::with_capacity(2);
            for t in v.uses.get(&(x, y)).into_iter().flatten() {
                let f = faces.of_tri[*t as usize];
                if !on.contains(&f) {
                    on.push(f);
                }
            }
            out.edge_faces.push(on);
            out.index.insert((x, y), i as u32);
            out.at_point[x as usize].push(i as u32);
            out.at_point[y as usize].push(i as u32);
        }
        out
    })
}

/// How far off its first triangle's plane a corner of a flat face of many triangles may be.
const NGON_PLANE_FT: f64 = 0.001;

/// A face of many sides that a loop runs round, as Blender walks round an n-gon: one face, or, on a ship nobody has joined, the
/// loose triangles of one flat place.
struct NgonBorder<'a> {
    m: &'a HullMesh,
    v: &'a WeldedView,
    faces: &'a Faces,
    region: HashSet<u32>,
}

impl NgonBorder<'_> {
    /// Whether a face is loose triangles: one, or two that pair.
    fn is_loose(&self, f: u32) -> bool {
        self.faces.all[f as usize].tris.iter().all(|t| {
            let t = &self.m.tris[*t as usize];
            t.group == NO_GROUP && t.quad_of.is_none()
        })
    }

    /// A four-sided face as the loop goes past it: a stored quad, a face joined of two triangles, or two loose triangles too
    /// bent to be one flat face.
    fn outside_quad(&self, f: u32) -> bool {
        let face = &self.faces.all[f as usize];
        let &[i, j] = &face.tris[..] else { return false };
        if !self.is_loose(f) {
            return self.v.pairs.get(&i) == Some(&j);
        }
        let Some(q) = quad_of(self.m, i, j) else { return false };
        let [a, b, c, d] = q.v.map(|i| self.m.pos[i as usize]);
        let nn = newell(&[d, c, b, a]);
        let Some(n) = unit_div_over(&nn, len(&nn), 0.0) else { return true };
        !(is_good_quad(&[d, c, b, a], &n) && is_good_quad(&[b, a, d, c], &n))
    }

    /// The face of many sides that `seed` is, or that it lies in: loose triangles joined over edges between two faces, in one
    /// plane and facing one way.
    fn region_of(&self, seed: u32, face_edges: &HashMap<u32, Vec<u32>>, edge_faces: &[Vec<u32>]) -> Option<HashSet<u32>> {
        if !self.is_loose(seed) {
            return (!self.outside_quad(seed)).then(|| HashSet::from([seed]));
        }
        let tris = |f: u32| self.faces.all[f as usize].tris.iter().map(|t| self.m.tris[*t as usize].v.map(|i| self.m.pos[i as usize]));
        let square = |[a, b, c]: [Vec3; 3]| cross(&sub(&b, &a), &sub(&c, &a));
        let first = tris(seed).next()?;
        let a = first[0];
        let n0 = square(first);
        let n = unit_div_over(&n0, len(&n0), 0.0)?;
        let flat = |f: u32| self.is_loose(f) && tris(f).flatten().all(|p| dot(&sub(&p, &a), &n).abs() <= NGON_PLANE_FT) && tris(f).next().is_some_and(|t| dot(&square(t), &n) > 0.0);
        if !flat(seed) {
            return None;
        }
        let mut region = HashSet::from([seed]);
        let mut todo = vec![seed];
        while let Some(f) = todo.pop() {
            for e in face_edges.get(&f).into_iter().flatten() {
                let &[x, y] = &edge_faces[*e as usize][..] else { continue };
                let g = if x == f { y } else { x };
                if !region.contains(&g) && flat(g) {
                    region.insert(g);
                    todo.push(g);
                }
            }
        }
        Some(region)
    }

    /// The four-sided face beside the many-sided one at an edge of its border, by the faces at the edge.
    fn quad_of(&self, on: &[u32]) -> Option<u32> {
        let &[f, g] = on else { return None };
        match (self.region.contains(&f), self.region.contains(&g)) {
            (true, false) => Some(g),
            (false, true) => Some(f),
            _ => None,
        }
        .filter(|q| self.outside_quad(*q))
    }
}

/// The face of more than four sides that edge `start` borders with a four-sided face on its other side, if it does.
fn ngon_border(v: &WeldedView, start: u32) -> Option<NgonBorder<'_>> {
    let edge_faces = &paired(v).edge_faces;
    let &[f0, f1] = &edge_faces[start as usize][..] else { return None };
    let face_edges = v.elements.face_edges.get_or_init(|| {
        let mut out: HashMap<u32, Vec<u32>> = HashMap::new();
        for (e, on) in edge_faces.iter().enumerate() {
            on.iter().for_each(|f| out.entry(*f).or_default().push(e as u32));
        }
        out
    });
    let mut b = NgonBorder { m: &v.m, v, faces: faces_of(v), region: HashSet::new() };
    // Two loose triangles that lie flat may be part of a larger flat place: only `region_of` tells.
    let four = |f: u32| b.outside_quad(f) && !b.is_loose(f);
    let (side, other) = if b.outside_quad(f0) && !four(f1) {
        (f1, f0)
    } else if b.outside_quad(f1) && !four(f0) {
        (f0, f1)
    } else {
        return None;
    };
    b.region = b.region_of(side, face_edges, edge_faces)?;
    if b.region.contains(&other) {
        return None;
    }
    let edges = b.region.iter().filter_map(|f| face_edges.get(f)).flatten();
    let round = edges.filter(|e| edge_faces[**e as usize].iter().filter(|g| b.region.contains(g)).count() == 1).count();
    (round > 4).then_some(b)
}
