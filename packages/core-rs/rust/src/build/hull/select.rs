// SPDX-License-Identifier: MIT
//! How a caller names edges and faces of one part (build/hull/select.ts), and finding them in its welded mesh.

// The comparisons are the original's, NaN and all.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::build::hull::faces::{faces_of, two_at, whole_faces, Faces, NONE};
use crate::build::hull::frames::point_text as at;
use crate::build::hull::kernel::{edge_uses, EdgeUses, HullMesh, NO_GROUP};
use crate::build::hull::quads::quad_pairs;
use crate::build::hull::welded_view::welded_view;
use crate::build::hull::similar::{check_like, check_similar_by, similar_in, whole_from_0, SimilarBy};
use crate::format::errors::SohError;
use crate::geometry::rasterise::{fuzzy_eq, tri_collapsed, tri_normal, FUZZ};
use crate::js::jsmath::cos;
use crate::js::jsnum::{js_max, js_min, to_js_string};
use crate::js::json::{stringify, Map};
use crate::js::map::{JsMap, JsSet};
use crate::mesh::Mesh;
use crate::model::args::{quoted, FromValue};
use crate::model::names::{by_fields, check_names};
use crate::planned::Makers;
use crate::vec3::{distance, dot, sub, Vec3};
use crate::wire::Value;
use std::sync::{Arc, OnceLock};

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// The names that mark each face selector form: 'faces', 'seed', 'box' and 'like'.
pub const FACE_FORM_NAMES: &[&str] = &["faces", "seed", "box", "like"];

/// The form that a body alone takes: its areas by their ids (build/body/make.rs `picked_on`). It isn't among FACE_FORM_NAMES, which are the TypeScript core's.
pub const AREA_FORM: &str = "areas";

/// The bend a seed's faces go on over unless told otherwise.
const SEED_ANGLE_DEG: f64 = 20.0;

/// An edge: its two corners (each within FUZZ of the part's corner), or the edge nearest a point.
#[derive(Clone)]
pub enum EdgeRef {
    AB { a: Vec3, b: Vec3 },
    Near { near: Vec3 },
}

/// Faces of one part: by index in its faces; or the faces reached from face `seed` across edges bending less than `maxAngleDeg` (20 by default); or the faces whose corners all lie in the box from `box0` to `box1`; or the faces ...
#[derive(Clone)]
pub enum FaceSelector {
    Faces { faces: Vec<u32> },
    Seed { seed: f64, max_angle_deg: Option<f64> },
    BoxArea { box_: [Vec3; 2] },
    LikeBy { like: Vec<f64>, by: SimilarBy },
    /// The areas of a body, by their ids (`{ areas }`). A part without a net has none.
    Areas { areas: Vec<u32> },
}

/// The names an object has, for a message.
pub(crate) fn keys_text(o: &Map) -> String {
    stringify(&Value::List(o.iter().map(|(k, _)| Value::Str(k.to_string())).collect()), None)
}

fn numbers(p: &[f64]) -> Value {
    Value::List(p.iter().map(|x| Value::Num(*x)).collect())
}

/// A point given as [x, y, z], -0 made 0; anything else refused, naming it.
pub fn point_arg(v: &Value, name: &str, what: &str) -> Result<Vec3, SohError> {
    if let Value::List(l) = v {
        if let [Value::Num(x), Value::Num(y), Value::Num(z)] = l[..] {
            if x.is_finite() && y.is_finite() && z.is_finite() {
                return Ok([x + 0.0, y + 0.0, z + 0.0]);
            }
        }
    }
    Err(SohError::new(format!("{what}: {name} must be [x, y, z], three numbers, got {}", quoted(Some(v)))))
}

/// The same for a point that is one already: its numbers may still not be finite.
pub(crate) fn point_given(p: &Vec3, name: &str, what: &str) -> Result<Vec3, SohError> {
    if p.iter().all(|x| x.is_finite()) { Ok(p.map(|x| x + 0.0)) } else { point_arg(&numbers(p), name, what) }
}

fn arg<'v>(o: &'v Map, k: &str) -> &'v Value {
    o.get(k).unwrap_or(&Value::Undef)
}

/// `ref` checked as an EdgeRef ({ a, b } or { near }), its points copied with -0 made 0.
pub fn check_edge_ref(ref_: &Value, what: &str) -> Result<EdgeRef, SohError> {
    match ref_ {
        Value::Obj(o) if o.get("near").is_some() => {
            check_names(o, &["near"], "the edge", what, &[], None)?;
            Ok(EdgeRef::Near { near: point_arg(arg(o, "near"), "the edge's near", what)? })
        }
        Value::Obj(o) if o.get("a").is_some() && o.get("b").is_some() => {
            check_names(o, &["a", "b"], "the edge", what, &[], None)?;
            Ok(EdgeRef::AB { a: point_arg(arg(o, "a"), "the edge's a", what)?, b: point_arg(arg(o, "b"), "the edge's b", what)? })
        }
        _ => Err(SohError::new(format!("{what}: give the edge as {{ a, b }} (its two corners) or {{ near }} (a point by it), got {}", quoted(Some(ref_))))),
    }
}

/// How far `p` is from the piece from `a` to `b`.
fn to_segment(p: &Vec3, a: &Vec3, b: &Vec3) -> f64 {
    let ab = sub(b, a);
    let l2 = dot(&ab, &ab);
    let t = if l2 > 0.0 { js_max(0.0, js_min(1.0, dot(&sub(p, a), &ab) / l2)) } else { 0.0 };
    distance(p, &[a[0] + t * ab[0], a[1] + t * ab[1], a[2] + t * ab[2]])
}

/// The other half of the quad a triangle is in.
pub(crate) type PairOf<'a> = &'a dyn Fn(u32) -> Option<u32>;

/// Whether an edge between these triangles is one of the part's: not one inside a face (a group, a stored quad or polygon), nor
/// the diagonal of a pair.
fn is_edge(m: &HullMesh, e: (u32, u32), users: &[u32], pair: Option<PairOf<'_>>) -> bool {
    let Some([(i, _), (j, _)]) = two_at(m, e, users) else { return true };
    let (s, t) = (&m.tris[i as usize], &m.tris[j as usize]);
    let one = (s.group != NO_GROUP && s.group == t.group) || (s.quad_of == Some(j) && t.quad_of == Some(i));
    !one && !pair.is_some_and(|p| p(i) == Some(j))
}

/// `edges_of` for a mesh whose edges are known.
pub(crate) fn edges_in(m: &HullMesh, uses: &EdgeUses, pair: Option<PairOf<'_>>) -> Vec<[u32; 2]> {
    uses.iter().filter(|(e, users)| is_edge(m, **e, users, pair)).map(|((a, b), _)| [*a, *b]).collect()
}

/// The part's edges, the lower point first, in the order of `edge_uses`: every edge of its triangles but those inside a face (FACES.md): between two triangles of one group, or the two halves of a stored quad; and, with `pairs`, the one between two triangles that pair as a quad.
pub fn edges_of(m: &HullMesh, pairs: Option<&JsMap<u32, u32>>) -> Vec<[u32; 2]> {
    let pair = |i: u32| pairs.and_then(|p| p.get(&i)).copied();
    edges_in(m, &edge_uses(m), Some(&pair))
}

fn nearest(edges: &[[u32; 2]], cost: impl Fn(&[u32; 2]) -> f64) -> Option<[u32; 2]> {
    let mut best = *edges.first()?;
    let mut least = f64::INFINITY;
    for e in edges {
        let c = cost(e);
        if c < least {
            (least, best) = (c, *e);
        }
    }
    Some(best)
}

/// `resolve_edge` for a mesh whose edges are known; `face_edges` gives those a point is near one of.
pub(crate) fn resolve_in<'e>(m: &HullMesh, uses: &EdgeUses, face_edges: impl FnOnce() -> &'e [[u32; 2]], r: &EdgeRef, what: &str) -> Result<[u32; 2], SohError> {
    let pos = |i: u32| &m.pos[i as usize];
    let none = || SohError::new(format!("{what}: the part has no edges"));
    match r {
        EdgeRef::Near { near } => {
            let near = point_given(near, "the edge's near", what)?;
            let [x, y] = nearest(face_edges(), |[x, y]| to_segment(&near, pos(*x), pos(*y))).ok_or_else(none)?;
            Ok(if distance(&near, pos(y)) < distance(&near, pos(x)) { [y, x] } else { [x, y] })
        }
        EdgeRef::AB { a, b } => {
            let (a, b) = (point_given(a, "the edge's a", what)?, point_given(b, "the edge's b", what)?);
            if !uses.iter().any(|(e, users)| is_edge(m, *e, users, None)) {
                return Err(none());
            }
            let find = |q: &Vec3| m.pos.iter().position(|p| fuzzy_eq(p, q)).map(|i| i as u32);
            if let (Some(ia), Some(ib)) = (find(&a), find(&b)) {
                let e = (ia.min(ib), ia.max(ib));
                if ia != ib && uses.get(&e).is_some_and(|users| is_edge(m, e, users, None)) {
                    return Ok([ia, ib]);
                }
            }
            let [x, y] = nearest(&edges_in(m, uses, None), |[x, y]| to_segment(&a, pos(*x), pos(*y)) + to_segment(&b, pos(*x), pos(*y))).ok_or_else(none)?;
            Err(SohError::new(format!("{what}: there is no edge from {} to {}; the nearest edge runs from {} to {}", at(&a), at(&b), at(pos(x)), at(pos(y)))))
        }
    }
}

/// The welded corner ids of the edge `ref` names in `m`: for { a, b }, the corners within FUZZ of a and of b, in that order, which must be the two ends of one of the part's edges; for { near }, the ends of the edge nearest the ...
pub fn resolve_edge(m: &HullMesh, ref_: &EdgeRef, what: &str, pairs: Option<&JsMap<u32, u32>>) -> Result<[u32; 2], SohError> {
    edge_resolver(m, pairs).edge(ref_, what)
}

/// Finds edges of one mesh, whose lists are made once, when first needed.
pub struct EdgeResolver<'a> {
    m: &'a HullMesh,
    pairs: Option<&'a JsMap<u32, u32>>,
    uses: OnceLock<EdgeUses>,
    face_edges: OnceLock<Vec<[u32; 2]>>,
}

impl EdgeResolver<'_> {
    /// As `resolve_edge`.
    pub fn edge(&self, ref_: &EdgeRef, what: &str) -> Result<[u32; 2], SohError> {
        let uses = self.uses.get_or_init(|| edge_uses(self.m));
        let face_edges = || {
            &self.face_edges.get_or_init(|| {
                let made;
                let pairs = match self.pairs {
                    Some(p) => p,
                    None => {
                        made = quad_pairs(self.m);
                        &made
                    }
                };
                edges_in(self.m, uses, Some(&|i| pairs.get(&i).copied()))
            })[..]
        };
        resolve_in(self.m, uses, face_edges, ref_, what)
    }
}

/// resolveEdge for many edges of one mesh: the edge lists are built once, on first need, and shared by every call, so k edges cost one pass over the mesh rather than k.
pub fn edge_resolver<'a>(m: &'a HullMesh, pairs: Option<&'a JsMap<u32, u32>>) -> EdgeResolver<'a> {
    EdgeResolver { m, pairs, uses: OnceLock::new(), face_edges: OnceLock::new() }
}

/// The box's corners, the low one first.
fn box_given(b: &[Vec3; 2], what: &str) -> Result<[Vec3; 2], SohError> {
    let lo = point_given(&b[0], "the box's low corner", what)?;
    let hi = point_given(&b[1], "the box's high corner", what)?;
    if !(lo[0] <= hi[0] && lo[1] <= hi[1] && lo[2] <= hi[2]) {
        return Err(SohError::new(format!("{what}: the box's first corner must be its low one on every axis, got {} and {}", at(&lo), at(&hi))));
    }
    Ok([lo, hi])
}

fn check_angle(deg: f64, given: &Value, what: &str) -> Result<f64, SohError> {
    if deg > 0.0 && deg <= 180.0 {
        return Ok(deg);
    }
    Err(SohError::new(format!("{what}: maxAngleDeg must be a number of degrees above 0, at most 180, got {}", quoted(Some(given)))))
}

/// `sel` read as a FaceSelector, and its form's name: exactly one form, no name that form doesn't take, and its values.
fn read_face_selector(sel: &Value, what: &str) -> Result<(&'static str, FaceSelector), SohError> {
    let refuse = |text: String| Err(SohError::new(format!("{what}: {text}")));
    let sel = &*by_fields(sel);
    let Value::Obj(o) = sel else {
        return refuse(format!("give the faces as {{ faces }}, {{ seed, maxAngleDeg? }}, {{ box }} or {{ like, by }}, got {}", quoted(Some(sel))));
    };
    let forms: Vec<&'static str> = FACE_FORM_NAMES.iter().copied().chain([AREA_FORM]).filter(|k| o.get(k).is_some()).collect();
    let &[form] = &forms[..] else {
        let given = if forms.is_empty() { keys_text(o) } else { format!("{} together", forms.join(" and ")) };
        return refuse(format!("give the faces as one of {{ faces }}, {{ seed, maxAngleDeg? }}, {{ box }} or {{ like, by }}, not {given}"));
    };
    let names = |names: &[&str]| check_names(o, names, "the face selector", what, &[], None);
    let v = arg(o, form);
    let read = match form {
        "faces" => {
            names(&["faces"])?;
            let Value::List(l) = v else { return refuse(format!("faces must be a list of face numbers, got {}", quoted(Some(v)))) };
            let mut faces = Vec::with_capacity(l.len());
            for i in l {
                let Some(x) = whole_from_0(i) else { return refuse(format!("face {} isn't a face number; give whole numbers from 0", quoted(Some(i)))) };
                faces.push(x as u32);
            }
            FaceSelector::Faces { faces }
        }
        AREA_FORM => {
            names(&[AREA_FORM])?;
            let ids = if let Value::List(l) = v { l.iter().map(|x| whole_from_0(x).filter(|x| *x >= 1.0).map(|x| x as u32)).collect::<Option<Vec<_>>>() } else { None };
            let Some(areas) = ids.filter(|l| !l.is_empty()) else { return refuse(format!("areas must be a list of a body's area ids, at least one, got {}", quoted(Some(v)))) };
            FaceSelector::Areas { areas }
        }
        "seed" => {
            names(&["seed", "maxAngleDeg"])?;
            let Some(seed) = whole_from_0(v) else { return refuse(format!("the seed must be a face number, a whole number from 0, got {}", quoted(Some(v)))) };
            let max_angle_deg = match arg(o, "maxAngleDeg") {
                Value::Undef | Value::Null => None,
                v => Some(check_angle(if let Value::Num(x) = v { *x } else { f64::NAN }, v, what)?),
            };
            FaceSelector::Seed { seed, max_angle_deg }
        }
        "box" => {
            names(&["box"])?;
            let Value::List(l) = v else { return refuse(box_text(v)) };
            let [lo, hi] = &l[..] else { return refuse(box_text(v)) };
            let box_ = [point_arg(lo, "the box's low corner", what)?, point_arg(hi, "the box's high corner", what)?];
            FaceSelector::BoxArea { box_: box_given(&box_, what)? }
        }
        _ => {
            names(&["like", "by"])?;
            let like = check_like(v, what)?.into_iter().map(f64::from).collect();
            FaceSelector::LikeBy { like, by: check_similar_by(arg(o, "by"), what)? }
        }
    };
    Ok((form, read))
}

fn box_text(v: &Value) -> String {
    format!("the box must be [[x, y, z], [x, y, z]], its low and high corners, got {}", quoted(Some(v)))
}

/// `sel` checked as a FaceSelector before any part is read, for an edit made ahead of running: exactly one form, no name that form doesn't take, and its values (FORM_CHECKS), as loopCut checks its edge's points.
pub fn check_face_selector(sel: &Value, what: &str) -> Result<String, SohError> {
    Ok(read_face_selector(sel, what)?.0.to_owned())
}

/// The indices into `faces` (the part's faces; `m` is to_mesh(faces)) that `sel` picks, ascending. **Always whole faces** (FACES.md): with a
/// stored face come the others of its group, and a loose triangle's partner. { faces }: those named; { seed, maxAngleDeg? }: the seed's face and
/// every face reached from it across edges where two faces bend less than the angle; { box }: the faces with every corner in the box; { like, by }:
/// the faces alike to those. Refused, `what` first: a face the part hasn't, and a selection that picks none.
pub fn resolve_faces(m: &HullMesh, faces: &Arc<Mesh>, sel: &FaceSelector, what: &str) -> Result<JsSet<u32>, SohError> {
    let n = faces.faces();
    let last = f64::from(n) - 1.0;
    let out: Vec<u32> = match sel {
        FaceSelector::Faces { faces: named } => {
            if let Some(i) = named.iter().filter(|i| **i >= n).min() {
                return Err(SohError::new(format!("{what}: face {i} isn't one of the part's faces (0 to {last})")));
            }
            whole_faces(faces, named)
        }
        FaceSelector::Seed { seed, max_angle_deg } => {
            let deg = max_angle_deg.unwrap_or(SEED_ANGLE_DEG);
            check_angle(deg, &Value::Num(deg), what)?;
            if whole_from_0(&Value::Num(*seed)).is_none() {
                return Err(SohError::new(format!("{what}: the seed must be a face number, a whole number from 0, got {}", quoted(Some(&Value::Num(*seed))))));
            }
            if *seed >= f64::from(n) {
                return Err(SohError::new(format!("{what}: the seed must be one of the part's faces, 0 to {last}, got {}", to_js_string(*seed))));
            }
            reached(m, faces_of(welded_view(faces)), *seed as u32, cos((deg * std::f64::consts::PI) / 180.0))
        }
        FaceSelector::BoxArea { box_ } => {
            let [lo, hi] = box_given(box_, what)?;
            let in_box = |p: &Vec3| (0..3).all(|k| p[k] >= lo[k] - FUZZ && p[k] <= hi[k] + FUZZ);
            let pos = faces.shape.pos.view();
            let whole = |f: &u32| pos.iter_of(faces.corners(*f)).all(in_box);
            let mut out: Vec<u32> = faces_of(welded_view(faces)).all.iter().filter(|f| f.stored.iter().all(whole)).flat_map(|f| &f.stored).copied().collect();
            if out.is_empty() {
                return Err(SohError::new(format!("{what}: there are no faces wholly inside the box from {} to {}; make it larger", at(&lo), at(&hi))));
            }
            out.sort_unstable();
            out
        }
        // Alike by what is on a face, which is one all over it.
        FaceSelector::LikeBy { like, by } => similar_in(faces, &check_like(&numbers(like), what)?, *by, what)?,
        FaceSelector::Areas { .. } => return Err(SohError::new(format!("{what}: areas are those of a body that keeps its lines, and this part keeps none; name its faces"))),
    };
    if out.is_empty() {
        return Err(SohError::new(format!("{what}: the selection has no faces; name at least one")));
    }
    Ok(out.into_iter().collect())
}

/// The stored faces of those reached from a stored face's own over edges between two faces bent less than the angle, ascending.
fn reached(m: &HullMesh, faces: &Faces, seed: u32, cos_max: f64) -> Vec<u32> {
    let normal = |i: u32| {
        let t = m.tris[i as usize].v.map(|v| m.pos[v as usize]);
        (!tri_collapsed(&t)).then(|| tri_normal(&t))
    };
    let Some(first) = faces.of_stored.get(seed as usize).filter(|f| **f != NONE) else { return vec![seed] };
    let mut seen = vec![false; faces.all.len()];
    seen[*first as usize] = true;
    let mut todo = vec![*first];
    let mut out: Vec<u32> = vec![];
    while let Some(f) = todo.pop() {
        let face = &faces.all[f as usize];
        out.extend(&face.stored);
        for (i, k) in face.tris.iter().flat_map(|i| (0..3).map(move |k| (*i, k))) {
            let Some((j, _)) = faces.across.at(i, k) else { continue };
            let g = faces.of_tri[j as usize];
            if seen[g as usize] {
                continue;
            }
            if let (Some(a), Some(b)) = (normal(i), normal(j)) {
                if dot(&a, &b) > cos_max {
                    seen[g as usize] = true;
                    todo.push(g);
                }
            }
        }
    }
    out.sort_unstable();
    out
}

/// `place` begins the refusal: "can't cut a loop round part 5".
impl FromValue for EdgeRef {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        check_edge_ref(v, place)
    }
}

/// `place` begins the refusal: "can't inset the faces of part 5".
impl FromValue for FaceSelector {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        Ok(read_face_selector(v, place)?.1)
    }
}
