// SPDX-License-Identifier: MIT
//! Edits on the far half of a part with live symmetry (tools/src/live-mirror.ts): the elements they name there are
//! mirrored onto the kept half, before `hand_edits` wraps them, as the page mirrors a pick there. Where every element
//! named is on the far half, a move's matrix and a push's direction are mirrored too, so the far half ends up as asked.
//! An edit that changes only the far half's own faces is refused by withSymmetry, naming the half to edit.
//!
//! `doc.edit` calls `follow`, `trial.make` calls `followed`, and a script's trial asks `step` (ops/tools.rs).

use super::edits_in::read_edits;
use super::hand_edits::{edits_arg, hand_edits};
use super::live_symmetry::{args_of, id_of, live_symmetry_edits, live_symmetry_skipped, op_of, CLIPPED_OPS, WRAPPER};
use super::plain;
use super::plain_out::plain;
use crate::build::hull::elements::{topology, MeshTopology};
use crate::build::hull::faces::{faces_of as whole_of, outline_key, Face};
use crate::build::hull::mirror::{mirror_direction, mirror_matrix, mirror_point, side_of_plane, MirrorMatrixS, MirrorPlane, MirrorPointS};
use crate::build::hull::welded_view::welded_view;
use crate::companion::rec::IdMap;
use crate::companion::types::{Axis, LiveSymmetry};
use crate::companion::{empty_companion, Companion};
use crate::format::design::Design;
use crate::format::parts::PartId;
use crate::js::json::Map;
use crate::js::jsnum::{js_max, js_min, js_round, to_js_string};
use crate::js::map::JsMap;
use crate::mesh::Mesh;
use crate::model::commands::faces_of;
use crate::model::edit::{run_list, Budget, Cx, State};
use crate::vec3::Vec3;
use crate::wire::{SohError, Value};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

const LINKED: &str = "withLinked";

/// Whether every element named on a part was on the far half, or only some.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MirroredPart {
    All,
    Some,
}

/// The parts with elements mirrored, in the order the edits first named them: a tool says them in that order.
pub type Mirrored = JsMap<PartId, MirroredPart>;

/// For a script's trial, which adds one edit at a time: what an earlier call gave for all the edits but the last, and the
/// design those leave before the rebuild.
pub struct ScriptSoFar<'a> {
    pub done: &'a [Value],
    pub mirrored: &'a Mirrored,
    pub now: &'a Arc<Design>,
}

pub struct FarMirrored {
    pub edits: Vec<Value>,
    pub mirrored: Mirrored,
    /// The places in `edits` of those that are not as given.
    pub changed: Vec<usize>,
}

/// What following did, for the words a tool's answer starts with (`Followed` in ops.ts).
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Followed {
    /// The parts rebuilt from their kept half, in the order the edits first name them.
    pub ran: Vec<PartId>,
    /// The parts with live symmetry that a list with a withSymmetry of its own left out, ascending.
    pub skipped: Vec<PartId>,
    pub mirrored: Vec<MirroredOn>,
}
/// A part with elements named on its far half: `all` of them, or only some.
#[derive(Clone, PartialEq, Debug)]
pub struct MirroredOn {
    pub part: PartId,
    pub all: bool,
}
plain! {
    Followed { ran, skipped, mirrored }
    MirroredOn { part, all }
}

impl Followed {
    pub fn mirrored_on(m: &Mirrored) -> Vec<MirroredOn> {
        m.iter().map(|(part, w)| MirroredOn { part: *part, all: *w == MirroredPart::All }).collect()
    }
}

// ------------------------------------------------------------------ words

/// '+x' or '-x': one half of a part with live symmetry.
fn half_name(s: &LiveSymmetry, positive: bool) -> String {
    let axis = match s.axis {
        Axis::X => "x",
        Axis::Y => "y",
        Axis::Z => "z",
    };
    format!("{}{axis}", if positive { '+' } else { '-' })
}

/// A part's live symmetry in feet, as the tools give every number: "x = 0 ft, +x kept".
fn in_feet(s: &LiveSymmetry) -> String {
    let at = js_round(s.at * 100.0) / 100.0;
    format!("{} = {} ft, {} kept", &half_name(s, true)[1..], to_js_string(if at == 0.0 { 0.0 } else { at }), half_name(s, s.keep_positive))
}

// ------------------------------------------------------------------ points and faces across the plane

/// How many of an edit's elements were on each side; one on the seam counts as neither.
#[derive(Default)]
struct Tally {
    far: u32,
    kept: u32,
}

#[derive(Clone, Copy)]
struct Plane<'a>(&'a LiveSymmetry);

impl Plane<'_> {
    /// 1 the kept half, -1 the far half, 0 the seam.
    fn side(self, p: &[f64]) -> i8 {
        side_of_plane(p, &MirrorPlane { axis: self.0.axis, at: self.0.at, keep: self.0.keep_positive }, None) as i8
    }
    fn mirror(self, p: &[f64]) -> Vec3 {
        mirror_point(p, &MirrorPointS { axis: self.0.axis, at: self.0.at })
    }
}

/// A part's faces, with a lookup of the face whose outline is the mirror of another's.
struct FaceMirror<'a> {
    mesh: Arc<Mesh>,
    s: Plane<'a>,
    /// Each face's number by where its outline is.
    by_key: HashMap<Vec<[i64; 3]>, u32>,
}

impl<'a> FaceMirror<'a> {
    fn new(mesh: Arc<Mesh>, s: Plane<'a>) -> FaceMirror<'a> {
        let mut by_key = HashMap::new();
        let v = welded_view(&mesh);
        for f in &whole_of(v).all {
            by_key.entry(outline_key(&v.m, f, &|p| *p)).or_insert(f.number);
        }
        FaceMirror { mesh, s, by_key }
    }

    fn t(&self) -> &MeshTopology {
        topology(&self.mesh)
    }

    /// The face that a caller's number, any stored face's, names, if there is one.
    fn face(&self, i: f64) -> Option<&Face> {
        let whole = i >= 0.0 && i.fract() == 0.0;
        if whole { whole_of(welded_view(&self.mesh)).of(i as u32) } else { None }
    }

    /// The face's side: -1 when all its corners are on the far half or the seam and one or more on the far half.
    fn side(&self, i: f64) -> i8 {
        let Some(f) = self.face(i) else { return 0 };
        let m = &welded_view(&self.mesh).m;
        let (mut far, mut kept) = (false, false);
        for p in f.tris.iter().flat_map(|t| m.tris[*t as usize].v) {
            let side = self.s.side(&m.pos[p as usize]);
            far |= side < 0;
            kept |= side > 0;
        }
        if kept { 1 } else { -i8::from(far) }
    }

    /// The face whose outline mirrors that of face `i` here: however the two are cut.
    fn own(&self, i: f64) -> Option<f64> {
        let mirrored = outline_key(&welded_view(&self.mesh).m, self.face(i)?, &|p| self.s.mirror(p));
        self.by_key.get(&mirrored).map(|i| f64::from(*i))
    }

    /// Whether `o` has the same faces on the same corners by index, wherever the corners now are.
    fn same_faces(&self, o: &FaceMirror) -> bool {
        let (a, b) = (self.t(), o.t());
        a.points.len() == b.points.len() && a.faces == b.faces && a.face == b.face
    }
}

/// The faces of the part an edit names, as the edits before it leave them, and the part before the whole list: a face with
/// no mirror now is matched through that one where the earlier edits only moved corners.
struct Faces<'a> {
    now: FaceMirror<'a>,
    start: Option<FaceMirror<'a>>,
    /// What is said of a far face matched neither way; None leaves it as given.
    refusal: Option<SohError>,
}

impl Faces<'_> {
    fn twin(&self, i: f64) -> Result<f64, SohError> {
        if let Some(here) = self.now.own(i) {
            return Ok(here);
        }
        if let Some(there) = self.start.as_ref().filter(|s| s.same_faces(&self.now)).and_then(|s| s.own(i)) {
            return Ok(there);
        }
        self.refusal.clone().map_or(Ok(i), Err)
    }
}

// ------------------------------------------------------------------ elements as data

fn point(v: Option<&Value>) -> Option<Vec3> {
    let Some(Value::List(l)) = v else { return None };
    let n = |i: usize| if let Value::Num(x) = l[i] { Some(x).filter(|x| x.is_finite()) } else { None };
    if l.len() == 3 { Some([n(0)?, n(1)?, n(2)?]) } else { None }
}

fn point_value(p: Vec3) -> Value {
    Value::List(p.map(Value::Num).to_vec())
}

fn with(m: &Map, fields: impl IntoIterator<Item = (&'static str, Value)>) -> Value {
    let mut m = m.clone();
    for (k, v) in fields {
        m.insert(k.to_owned(), v);
    }
    Value::Obj(m)
}

/// Whether two points' box or edge lies on the far half, touching the seam at most.
fn both_far(a: i8, b: i8) -> bool {
    a <= 0 && b <= 0 && (a < 0 || b < 0)
}

/// An edge reference ({ a, b } or { near }) moved to the kept half when it lies on the far half.
fn mirror_edge(e: &Value, s: Plane, t: &mut Tally) -> Value {
    let Value::Obj(m) = e else { return e.clone() };
    if let Some(near) = point(m.get("near")) {
        let side = s.side(&near);
        if side < 0 {
            t.far += 1;
            return with(m, [("near", point_value(s.mirror(&near)))]);
        }
        t.kept += u32::from(side > 0);
    } else if let (Some(a), Some(b)) = (point(m.get("a")), point(m.get("b"))) {
        let (x, y) = (s.side(&a), s.side(&b));
        if both_far(x, y) {
            t.far += 1;
            return with(m, [("a", point_value(s.mirror(&a))), ("b", point_value(s.mirror(&b)))]);
        }
        t.kept += u32::from(x > 0 || y > 0);
    }
    e.clone()
}

/// A knife's lines ({ lines: [{ points, eye or along }, ...] }) with those on the far half mirrored onto the kept half, view and
/// all. One that goes over the plane stays, and its mirror image comes beside it: the kept half then has all of it, and the
/// far half is made from that.
fn mirror_lines(cut: &Value, s: Plane, t: &mut Tally) -> Value {
    let Value::Obj(m) = cut else { return cut.clone() };
    let Some(Value::List(lines)) = m.get("lines") else { return cut.clone() };
    let mut out = Vec::with_capacity(lines.len());
    for l in lines {
        let Value::Obj(line) = l else { return cut.clone() };
        let Some(Value::List(given)) = line.get("points") else { return cut.clone() };
        let Some(points) = given.iter().map(|p| point(Some(p))).collect::<Option<Vec<Vec3>>>() else { return cut.clone() };
        let far = points.iter().any(|p| s.side(p) < 0);
        let kept = points.iter().any(|p| s.side(p) > 0);
        t.kept += u32::from(kept);
        t.far += u32::from(far);
        if kept || !far {
            out.push(l.clone());
        }
        if far {
            let mut other = line.clone();
            other.insert("points".to_owned(), Value::List(points.iter().map(|p| point_value(s.mirror(p))).collect()));
            if let Some(eye) = point(line.get("eye")) {
                other.insert("eye".to_owned(), point_value(s.mirror(&eye)));
            }
            if let Some(along) = point(line.get("along")) {
                other.insert("along".to_owned(), point_value(mirror_direction(&along, s.0.axis)));
            }
            out.push(Value::Obj(other));
        }
    }
    with(m, [("lines", Value::List(out))])
}

/// Whether a JavaScript Set holds two values as one: objects never are, as each was made apart.
fn same_in_set(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Num(x), Value::Num(y)) => x == y || (x.is_nan() && y.is_nan()),
        (Value::Null, Value::Null) | (Value::Undef, Value::Undef) => true,
        (Value::Bool(_), Value::Bool(_)) | (Value::Str(_), Value::Str(_)) | (Value::Wtf16(_), Value::Wtf16(_)) => a == b,
        _ => false,
    }
}

/// Elements (points, edges, or a face selector) with those on the far half mirrored onto the kept half. Faces by index and
/// a seed go through `faces`; a box wholly on the far half is mirrored; { like, by } is left alone, since it names faces
/// on both halves alike.
fn mirror_elements<'a>(sel: &Value, s: Plane<'a>, faces: &mut dyn FnMut() -> Result<Faces<'a>, SohError>, t: &mut Tally) -> Result<Value, SohError> {
    let Value::Obj(m) = sel else { return Ok(sel.clone()) };
    if let Some(Value::List(points)) = m.get("points") {
        let mut one = |v: &Value| {
            let Some(p) = point(Some(v)) else { return v.clone() };
            let side = s.side(&p);
            t.kept += u32::from(side > 0);
            if side >= 0 {
                return v.clone();
            }
            t.far += 1;
            point_value(s.mirror(&p))
        };
        return Ok(with(m, [("points", Value::List(points.iter().map(&mut one).collect()))]));
    }
    if let Some(Value::List(edges)) = m.get("edges") {
        return Ok(with(m, [("edges", Value::List(edges.iter().map(|e| mirror_edge(e, s, t)).collect()))]));
    }
    if let Some(Value::List(given)) = m.get("faces") {
        let fm = faces()?;
        let mut out: Vec<Value> = Vec::with_capacity(given.len());
        let mut numbers = HashSet::new();
        for v in given {
            let next = if let Value::Num(i) = v {
                let side = fm.now.side(*i);
                t.kept += u32::from(side > 0);
                t.far += u32::from(side < 0);
                Value::Num(if side < 0 { fm.twin(*i)? } else { *i })
            } else {
                v.clone()
            };
            let new = if let Value::Num(x) = next { numbers.insert((x + 0.0).to_bits()) } else { !out.iter().any(|o| same_in_set(o, &next)) };
            if new {
                out.push(next);
            }
        }
        return Ok(with(m, [("faces", Value::List(out))]));
    }
    if let Some(Value::Num(seed)) = m.get("seed") {
        let fm = faces()?;
        let side = fm.now.side(*seed);
        t.kept += u32::from(side > 0);
        if side >= 0 {
            return Ok(sel.clone());
        }
        t.far += 1;
        return Ok(with(m, [("seed", Value::Num(fm.twin(*seed)?))]));
    }
    if let Some(Value::List(corners)) = m.get("box") {
        if let (Some(p), Some(q)) = (point(corners.first()), point(corners.get(1))) {
            let (a, b) = (s.side(&p), s.side(&q));
            if both_far(a, b) {
                t.far += 1;
                let (p, q) = (s.mirror(&p), s.mirror(&q));
                let of = |f: fn(f64, f64) -> f64| point_value([0, 1, 2].map(|k| f(p[k], q[k])));
                return Ok(with(m, [("box", Value::List(vec![of(js_min), of(js_max)]))]));
            }
            t.kept += u32::from(a > 0 || b > 0);
        }
    }
    Ok(sel.clone())
}

// ------------------------------------------------------------------ a list of edits

/// The edits whose second argument names elements of the part (MeshElements or a face region).
const ELEMENT_OPS: [&str; 10] = ["moveElements", "mergePoints", "dissolve", "deleteElements", "pushPull", "inset", "extrudeEdges", "shadeFaces", "markEdges", "slideElements"];

/// The design as the first edits of a list leave it, run as withSymmetry runs them (moveElements clipped at the plane),
/// before its rebuild. Each edit is run once, however often a later one asks.
struct BeforeRebuild {
    /// None once an edit was refused: the whole list is, in the core's own words, when it runs.
    state: Option<State>,
    /// How many edits it has run.
    ran: usize,
    budget: Budget,
}

impl BeforeRebuild {
    fn new(d: &Arc<Design>) -> BeforeRebuild {
        BeforeRebuild { state: Some(State::new(d.clone(), empty_companion())), ran: 0, budget: Budget::default() }
    }

    /// The design after `out`, which begins with the edits it was asked for before.
    fn after(&mut self, out: &[Value], live: &IdMap<LiveSymmetry>) -> Option<Arc<Design>> {
        let state = self.state.take()?;
        self.state = self.run(state, out, live).ok();
        self.state.as_ref().map(|s| s.design().clone())
    }

    fn run(&mut self, state: State, out: &[Value], live: &IdMap<LiveSymmetry>) -> Result<State, SohError> {
        // Wrapped whole: what one edit becomes hangs on itself alone, but whether they go together hangs on all.
        let mut wrapped = live_symmetry_edits(out.to_vec(), live)?;
        if wrapped.len() == 1 && op_of(&wrapped[0]) == WRAPPER {
            wrapped = inner_of(&wrapped[0]);
        }
        let edits = read_edits(&wrapped[self.ran..], &mut self.budget)?;
        self.ran = wrapped.len();
        Ok(run_list(&edits, &state, &mut Cx::default())?.state)
    }
}

fn inner_of(wrapper: &Value) -> Vec<Value> {
    if let Some(Value::List(l)) = args_of(wrapper).get(1) { l.clone() } else { vec![] }
}

/// One edit at place `out.len()` of its list, with the elements it names on the far half mirrored; None as it is given.
fn mirror_one(e: &Value, d: &Arc<Design>, out: &[Value], live: &IdMap<LiveSymmetry>, script: Option<&ScriptSoFar>, before: &mut BeforeRebuild, mirrored: &mut Mirrored) -> Result<Option<Value>, SohError> {
    let Some((id, live_here)) = args_of(e).first().and_then(id_of).and_then(|id| Some((id, live.get(&id)?))) else { return Ok(None) };
    let s = Plane(live_here);
    let mut faces = || -> Result<Faces, SohError> {
        let start = FaceMirror::new(faces_of(d, id, None)?, s);
        let now = match script {
            _ if out.is_empty() => None,
            Some(script) => Some(script.now.clone()),
            None => before.after(out, live),
        };
        let Some(now) = now else { return Ok(Faces { now: start, start: None, refusal: None }) };
        let first = !out.iter().any(|x| args_of(x).first().and_then(id_of) == Some(id));
        let refusal = (!first).then(|| {
            let (far, kept) = (half_name(live_here, !live_here.keep_positive), half_name(live_here, live_here.keep_positive));
            let head = format!("part {id} has live symmetry on ({}). Its faces named by index on the {far} half can't be matched to the {kept} half after the", in_feet(live_here));
            let message = if script.is_some() {
                format!("{head} edits made since the script last read the design, so the edit wasn't made. Name the {kept} faces instead, or read the part's faces again first.")
            } else {
                format!("edit {}: {head} earlier edits in this call, so nothing was changed. Name the {kept} faces instead, or send this edit in its own call.", out.len() + 1)
            };
            // The tools' own refusal and not the core's: a script is told the two apart by the error's name.
            SohError { kind: "Error", ..SohError::new(message) }
        });
        Ok(Faces { now: FaceMirror::new(faces_of(&now, id, None)?, s), start: Some(start), refusal })
    };
    let mut t = Tally::default();
    let mut args = args_of(e).to_vec();
    let op = op_of(e);
    let second = args.get(1).cloned().unwrap_or(Value::Undef);
    let next = match (op, &second) {
        _ if ELEMENT_OPS.contains(&op) => mirror_elements(&second, s, &mut faces, &mut t)?,
        ("mergeByDistance", Value::Obj(m)) => match m.get("elements") {
            None | Some(Value::Undef) => return Ok(None),
            Some(l) => with(m, [("elements", mirror_elements(l, s, &mut faces, &mut t)?)]),
        },
        ("knifeCut", _) => mirror_lines(&second, s, &mut t),
        ("loopCut", _) => mirror_edge(&second, s, &mut t),
        ("bevelEdges", Value::Obj(m)) => match m.get("edges") {
            Some(Value::List(l)) => with(m, [("edges", Value::List(l.iter().map(|x| mirror_edge(x, s, &mut t)).collect()))]),
            _ => return Ok(None),
        },
        _ => return Ok(None),
    };
    if t.far == 0 {
        return Ok(None);
    }
    args[1] = next;
    let all = t.kept == 0;
    if all {
        let turned = |field: &'static str| {
            let Some(Value::Obj(m)) = args.get(2) else { return None };
            Some(with(m, [(field, point_value(mirror_direction(&point(m.get(field))?, live_here.axis)))]))
        };
        let third = match (op, args.get(2)) {
            ("moveElements", Some(m @ Value::List(_))) => {
                let m = plain::matrix(m, "mirrorMatrix: m")?;
                Some(Value::List(mirror_matrix(&m, &MirrorMatrixS { axis: live_here.axis, at: live_here.at }).iter().map(|x| Value::Num(*x)).collect()))
            }
            ("pushPull", _) => turned("direction"),
            ("extrudeEdges", _) => turned("offset"),
            ("slideElements", _) => turned("side"),
            _ => None,
        };
        if let Some(v) = third {
            args[2] = v;
        }
    }
    let so_far = mirrored.get(&id).is_none_or(|w| *w == MirroredPart::All);
    mirrored.set(id, if so_far && all { MirroredPart::All } else { MirroredPart::Some });
    let Value::Obj(m) = e else { return Ok(None) };
    Ok(Some(with(m, [("args", Value::List(args))])))
}

/// `edits` with the elements named on the far half of a part in `live` mirrored onto its kept half; the same edits when
/// none are, and for a list with a withSymmetry of its own. Faces by index are read on the part as the earlier edits in the
/// list leave it, since withSymmetry runs them in turn before it rebuilds. A far face whose mirror can't be found there is
/// left as given in the first edit on its part (it wasn't symmetric to start with); in a later one the list is refused, in
/// the words the tools always had. `edits` holds `script.done` first, where there is one.
pub fn mirror_far_elements(d: &Arc<Design>, edits: Vec<Value>, live: &IdMap<LiveSymmetry>, script: Option<&ScriptSoFar>) -> Result<FarMirrored, SohError> {
    let mut mirrored: Mirrored = script.map_or_else(JsMap::new, |s| s.mirrored.clone());
    let mut changed = vec![];
    if live.is_empty() || edits.iter().any(|e| op_of(e) == WRAPPER) {
        return Ok(FarMirrored { edits, mirrored, changed });
    }
    let mut out: Vec<Value> = script.map_or_else(Vec::new, |s| s.done.to_vec());
    let mut before = BeforeRebuild::new(d);
    for e in edits.into_iter().skip(out.len()) {
        let next = mirror_one(&e, d, &out, live, script, &mut before, &mut mirrored)?;
        if next.is_some() {
            changed.push(out.len());
        }
        out.push(next.unwrap_or(e));
    }
    Ok(FarMirrored { edits: out, mirrored, changed })
}

/// Refuses a list that isn't one of edits, naming the function that wraps it first.
fn checked(edits: Vec<Value>, c: &Companion) -> Result<Vec<Value>, SohError> {
    match (c.symmetry.is_empty(), c.links.is_empty()) {
        (false, _) => edits_arg("liveSymmetryEdits", Value::List(edits)),
        (true, false) => edits_arg("handEdits", Value::List(edits)),
        // Nothing to follow: `read_edits` refuses it, by its number.
        (true, true) => Ok(edits),
    }
}

/// The parts the withSymmetry that `hand_edits` made rebuilds, in its order; none for one the caller gave
/// (`own`), nor for one inside a withLinked of the caller's (`own_linked`).
fn ran(wrapped: &[Value], own: bool, own_linked: bool) -> Vec<PartId> {
    let linked = !own_linked && matches!(wrapped, [one] if op_of(one) == LINKED);
    let top = if linked { inner_of(&wrapped[0]) } else { wrapped.to_vec() };
    let [one] = &top[..] else { return vec![] };
    if own || op_of(one) != WRAPPER {
        return vec![];
    }
    let Some(Value::List(links)) = args_of(one).first() else { return vec![] };
    links.iter().filter_map(|l| if let Value::Obj(l) = l { l.get("part").and_then(id_of) } else { None }).collect()
}

/// What every follow does, in its order: the picks on the far half, then symmetry and links (hand_edits.rs); and what it did.
pub fn follow(d: &Arc<Design>, c: &Companion, edits: Vec<Value>) -> Result<(Vec<Value>, Followed), SohError> {
    let own = edits.iter().any(|e| op_of(e) == WRAPPER);
    let skipped = if own { live_symmetry_skipped(&edits, &c.symmetry) } else { vec![] };
    let own_linked = edits.iter().any(|e| op_of(e) == LINKED);
    let far = mirror_far_elements(d, edits, &c.symmetry, None)?;
    let wrapped = hand_edits(checked(far.edits, c)?, &c.symmetry, &c.links)?;
    let ran = ran(&wrapped, own, own_linked);
    Ok((wrapped, Followed { ran, skipped, mirrored: Followed::mirrored_on(&far.mirrored) }))
}

/// `follow`, for a caller that has nothing to say of it.
pub fn followed(d: &Arc<Design>, c: &Companion, edits: Vec<Value>) -> Result<Vec<Value>, SohError> {
    follow(d, c, edits).map(|(edits, _)| edits)
}

// ------------------------------------------------------------------ a script's step, an edit at a time

/// An edit that is not the one given at its place.
pub struct EditAt {
    pub at: u32,
    pub edit: Value,
}
/// What a list of edits becomes when it is followed, told by what is not as given, so that a script's long list doesn't
/// cross whole at each edit it adds.
pub struct Step {
    /// The edits with elements mirrored, among those not in `script.done`.
    pub picked: Vec<EditAt>,
    /// Those that run otherwise inside the wrapper: a move held at its part's plane.
    pub inner: Vec<EditAt>,
    /// The first argument of the withSymmetry round the edits, and of the withLinked round that.
    pub symmetry: Option<Value>,
    pub linked: Option<Value>,
    pub followed: Followed,
}
plain! {
    EditAt { at, edit }
    Step { picked, inner, symmetry, linked, followed }
}

/// `follow` for a script's trial. `edits` holds `script.done` first.
pub fn step(d: &Arc<Design>, c: &Companion, edits: Vec<Value>, script: Option<&ScriptSoFar>) -> Result<Step, SohError> {
    let own = edits.iter().any(|e| op_of(e) == WRAPPER);
    let skipped = if own { live_symmetry_skipped(&edits, &c.symmetry) } else { vec![] };
    let own_linked = edits.iter().any(|e| op_of(e) == LINKED);
    let far = mirror_far_elements(d, edits, &c.symmetry, script)?;
    let picked = far.changed.iter().map(|i| EditAt { at: *i as u32, edit: far.edits[*i].clone() }).collect();
    let edits = checked(far.edits, c)?;
    let mut wrapped = hand_edits(edits.clone(), &c.symmetry, &c.links)?;
    let ran = ran(&wrapped, own, own_linked);
    let mut take = |name: &str, had: bool| {
        if had || wrapped.len() != 1 || op_of(&wrapped[0]) != name {
            return None;
        }
        let first = args_of(&wrapped[0]).first().cloned();
        wrapped = inner_of(&wrapped[0]);
        first
    };
    let linked = take(LINKED, own_linked);
    let symmetry = take(WRAPPER, own);
    let held = |(i, (a, b)): (usize, (&Value, &Value))| (CLIPPED_OPS.iter().any(|(op, _)| *op == op_of(a)) && a != b).then(|| EditAt { at: i as u32, edit: b.clone() });
    let inner = edits.iter().zip(&wrapped).enumerate().filter_map(held).collect();
    Ok(Step { picked, inner, symmetry, linked, followed: Followed { ran, skipped, mirrored: Followed::mirrored_on(&far.mirrored) } })
}
