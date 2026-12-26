// SPDX-License-Identifier: MIT
//! Symmetry: a part rebuilt from one half, or the mirror image of a part as a twin. Nothing here is ported from the game;
//! the game rules it relies on are cited where used (OpenShoresMain@5972fc2 src/lib/...). Units are feet. No DOM, Node
//! or Electron APIs.
//!
//! How a part is made whole. Where a face crosses the plane, the faces are split along it (sliceFaces, split mode),
//! which snaps corners within SNAP_FT onto the plane. A second pass then sets every corner within SNAP_FT of the plane
//! to the plane's place exactly, so each seam point is the same double on both halves: the mirror reflects a coordinate
//! c to 2·at − c, which for c = at is at again, exactly. Faces on the far side, and faces lying in the plane (a cap
//! closing the half, or a fin), are dropped; the kept half and its mirror (build/shapes.ts mirror) are the result. No
//! weld by distance follows: a seam point that didn't match would be a bug, and the open-edge guard names it.
//!
//! As in Blender's Symmetrize and the Mirror modifier, the mirrored faces carry the kept faces' UVs, so a texture shows
//! mirrored on the other half (lettering reads backwards there). The far half's own UVs, paint and glow are never kept:
//! each rebuild takes them from the kept half again. Lettering that must read the right way on both sides belongs on a
//! separate part (a decal plate) that isn't linked.
//! import { Writer, type Vec3 } from '../../format/binary';
//! import { SohError } from '../../format/errors';
//! import type { Design } from '../../format/design';
//! import { writeFaceList, type Face } from '../../format/geometry';

// `!(a > b)` is as the original has it: true for a NaN.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::build::body::tools::{both_halves, OnNet};
use crate::build::crew_spots::own_mesh;
use crate::build::hull::contacts;
use crate::build::hull::bevel::common::{PosKey, pair_key, pos_key};
use crate::build::hull::faces::{Face, FaceKind, faces_of, same_attr};
use crate::build::hull::fold::FACE_FLAT_FT;
use crate::build::hull::frames::point_text as at3;
use crate::build::hull::hints::builds_hint;
use crate::build::hull::kernel::{SNAP_FT, Tri, inside2, mesh_faces, plane_axes, snap_text, to_mesh};
use crate::build::hull::refusal::{Caught, Stop};
use crate::build::hull::slice::{Plane, SliceOptions, SliceOptionsMode, slice_as, sliver_near};
use crate::build::hull::thin::{faults_by_face, first_fault, first_noted, same_places};
use crate::build::hull::welded_view::welded_view;
use crate::build::rooms::{InTurnResult, Step, in_turn};
use crate::build::shapes::mirror;
use crate::checks::diagnostics_shape::is_sliver;
use crate::checks::report::design_triangle_count;
use crate::checks::triangle_budget::{max_shape_triangles, over_budget, triangles as triangles_text};
use crate::companion::links::{MovedWhole, carry_linked, link_group_problem, moved_whole_by, read_link_group};
use crate::companion::surface_uv_follow::{moved_map, PinPlane};
use crate::companion::{Axis, LinkGroup};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::{HULL, MESH, WINDOW};
use crate::format::parts::{Part, PartId};
use crate::format::units::FEET_PER_METER;
use crate::geometry::normals::SMOOTH_CREASE_DEG;
use crate::geometry::rasterise::{FUZZ, tri_collapsed};
use crate::geometry::relight::{cos_same, relight_around};
use crate::geometry::voids::open_edges;
use crate::given::{Twin, plural as count_of};
use crate::js::json::Map;
use crate::js::jsmath::cos;
use crate::js::jsnum::{js_max, js_round, parse_js_number, to_fixed, to_js_string, to_locale_en_us};
use crate::js::map::JsMap;
use crate::mesh::{Columns, Groups, Mesh, MeshBuilder};
use crate::model::args::{Args, FromValue, quoted};
use crate::model::body_common::describe_part;
use crate::model::change::{ChangeEvent, NoteWarning, merge_changes};
use super::overlay_follow::motion_by_points;
use crate::model::commands::{ReplaceGeometryOpts, motions_with_reseats, replace_geometry};
use crate::model::edit::{Budget, Cx, Edit, Made, Op, State, read_list, run_list};
use crate::model::hull_motion::HullMotion;
use crate::model::index::QuickMap;
use crate::model::mat4::{apply_point, invert_affine, multiply};
use crate::model::names::{by_fields, check_names};
use crate::planned::Makers;
use crate::texture::symmetry::MATE_FT;
use crate::vec3::{Moved, Segment, Vec2, Vec3, cross, dot, length as len, sub, unit_div_hypot};
use crate::wire::Value;
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.add("withSymmetry", |a, b| Ok(Arc::new(WithSymmetry::read(a, b)?)));
    makers.add("withLinked", |a, b| Ok(Arc::new(WithLinked::read(a, b)?)));
}

/// Where a symmetry's plane is and what it does. See symmetrize_faces and the symmetrizePart edit.
#[derive(Clone, Default)]
pub struct SymmetrySpec {
    /// The axis square to the plane: 'x' (the default), 'y' or 'z'.
    pub axis: Option<Axis>,
    /// Where the plane crosses the axis, feet; 0 by default.
    pub at: Option<f64>,
    /// Whether the positive side is kept and mirrored (the default), else the negative.
    pub keep: Option<bool>,
    /// symmetrizePart only: a part to make the mirror image of the part, or 'new' for a new part.
    pub twin: Option<Twin>,
}

/// A SymmetrySpec checked: the axis and its index, the plane's place (-0 made 0), the kept side's sign, and any twin.
#[derive(Clone)]
pub struct Symmetry {
    pub axis: Axis,
    pub k: usize,
    pub at: f64,
    /// Whether the positive side is kept.
    pub keep: bool,
    /// 1 for the positive side, -1 for the negative.
    pub sgn: f64,
    pub twin: Option<Twin>,
}

/// How near the plane an open edge of the kept half must lie, both ends, to count as meant to close there: ten times
/// SNAP_FT (3 mm), so 0.1 ft, about 3 cm. A corner within SNAP_FT is snapped; one a little farther is a half the mirror
/// would leave slit..
const REACH_FT: f64 = 10.0 * SNAP_FT;

/// How far off the plane the edits in a withSymmetry list may move the part's seam corners (its corners lying on the
/// plane before them) for the rebuild to put them back on it: 5 cm. On hull bodies 1.5 to 3 m across and 2 to 4 m high,
/// a twist of 1 or 2 degrees moves the seam corners 1.2 to 4.9 cm; one of 5 degrees moves them 6 cm or more, and is left
/// as it was..
const SEAM_BACK_FT: f64 = 0.05 * FEET_PER_METER;

fn axis_name(a: Axis) -> &'static str {
    match a {
        Axis::X => "x",
        Axis::Y => "y",
        Axis::Z => "z",
    }
}

/// A part id a caller gave: a whole number from 0 to 65535.
fn part_id(v: &Value) -> Option<PartId> {
    match v {
        Value::Num(n) if n.fract() == 0.0 && (0.0..=65535.0).contains(n) => Some(PartId(*n as u16)),
        _ => None,
    }
}

/// Checks a SymmetrySpec for `what`: an unknown name, or a value that doesn't fit, is refused. Null counts as left out.
pub fn check_symmetry(sym: &Value, what: &str) -> Result<Symmetry, SohError> {
    let sym = by_fields(sym);
    if matches!(&sym, Cow::Owned(Value::Obj(o)) if o.is_empty()) {
        // An empty typed array: what the original reads as its `at` is the array's own method of that name.
        return Err(SohError::new(format!("{what}: at must be a number of feet, got undefined")));
    }
    let sym = &*sym;
    match sym {
        Value::Null | Value::Undef => checked(&SymmetrySpec::default(), what),
        Value::Obj(o) => {
            check_names(o, &["axis", "at", "keep", "twin"], "the symmetry", what, &[], None)?;
            read_symmetry(o, what)
        }
        _ => Err(SohError::new(format!("{what}: the symmetry must be {{ axis?, at?, keep?, twin? }}, got {}", quoted(Some(sym))))),
    }
}

/// The symmetry of an object whose names are checked.
fn read_symmetry(o: &Map, what: &str) -> Result<Symmetry, SohError> {
    let refuse = |text: &str, v: &Value| Err(SohError::new(format!("{what}: {text}, got {}", quoted(Some(v)))));
    let given = |name: &str| o.get(name).filter(|v| !matches!(v, Value::Null | Value::Undef));
    let text = |v: &Value| if let Value::Str(s) = v { s.clone() } else { String::new() };
    let axis = match given("axis") {
        None => None,
        Some(v) => match &text(v)[..] {
            "x" => Some(Axis::X),
            "y" => Some(Axis::Y),
            "z" => Some(Axis::Z),
            _ => return refuse("the axis must be 'x', 'y' or 'z'", v),
        },
    };
    let at = match given("at") {
        None => None,
        Some(Value::Num(n)) if n.is_finite() => Some(*n),
        Some(v) => return refuse("at must be a number of feet", v),
    };
    let keep = match given("keep") {
        None => None,
        Some(v) => match &text(v)[..] {
            "positive" => Some(true),
            "negative" => Some(false),
            _ => return refuse("keep must be 'positive' or 'negative'", v),
        },
    };
    let twin = match given("twin") {
        None => None,
        Some(v) if text(v) == "new" => Some(Twin::New),
        Some(v) => match part_id(v) {
            Some(id) => Some(Twin::Part(id)),
            None => return refuse("twin must be a part id, a whole number from 0 to 65535, or 'new'", v),
        },
    };
    checked(&SymmetrySpec { axis, at, keep, twin }, what)
}

/// A spec already read, checked.
pub fn checked(o: &SymmetrySpec, what: &str) -> Result<Symmetry, SohError> {
    let (axis, at, keep) = (o.axis.unwrap_or(Axis::X), o.at.unwrap_or(0.0), o.keep.unwrap_or(true));
    if !at.is_finite() {
        return Err(SohError::new(format!("{what}: at must be a number of feet, got {}", quoted(Some(&Value::Num(at))))));
    }
    let k = match axis {
        Axis::X => 0,
        Axis::Y => 1,
        Axis::Z => 2,
    };
    // + 0 turns a -0 into 0.
    Ok(Symmetry { axis, k, at: at + 0.0, keep, sgn: if keep { 1.0 } else { -1.0 }, twin: o.twin })
}

impl FromValue for SymmetrySpec {
    /// With the argument's place for the edit's name: an op that names its part calls check_symmetry.
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        let s = check_symmetry(v, place)?;
        Ok(SymmetrySpec { axis: Some(s.axis), at: Some(s.at), keep: Some(s.keep), twin: s.twin })
    }
}

impl Symmetry {
    /// How far a point lies on the kept side of the plane (negative on the far side).
    fn side(&self, p: &Vec3) -> f64 {
        self.sgn * (p[self.k] - self.at)
    }

    /// A point with its place across the plane set.
    fn across(&self, p: &Vec3, x: f64) -> Vec3 {
        let mut q = *p;
        q[self.k] = x;
        q
    }

    /// Its mirror image.
    fn reflect(&self, p: &Vec3) -> Vec3 {
        self.across(p, 2.0 * self.at - p[self.k])
    }

    fn on(&self, p: &Vec3) -> bool {
        p[self.k] == self.at
    }
}

/// A point in meters, to the millimeter.
fn metres3(p: &Vec3) -> String {
    let [x, y, z] = p.map(|c| to_fixed(js_round((c / FEET_PER_METER) * 1000.0) / 1000.0 + 0.0, 3));
    format!("({x}, {y}, {z}) m")
}

/// A distance in feet, either way, as a person reads it, in metric.
pub fn metric(ft: f64) -> String {
    contacts::metric(ft.abs())
}

/// The plane for a message: "x = 0 m", its place in meters to the centimeter.
pub fn plane_text(s: &Symmetry) -> String {
    format!("{} = {} m", axis_name(s.axis), to_js_string(parse_js_number(&to_fixed(s.at / FEET_PER_METER, 2)) + 0.0))
}

/// The kept side for a message: "+x" or "-x". (`keep` is s.sgn when left out.)
pub fn side_text(s: &Symmetry, keep: Option<f64>) -> String {
    format!("{}{}", if keep.unwrap_or(s.sgn) > 0.0 { '+' } else { '-' }, axis_name(s.axis))
}

fn plural(n: usize, one: &str) -> String {
    count_of(n as f64, one, &format!("{one}s"))
}

fn triangles_of(m: &Mesh) -> f64 {
    (m.corners_len() / 3) as f64
}

/// Each triangle's edges, in order.
fn edges_of(t: &[&Vec3; 3]) -> [(Vec3, Vec3); 3] {
    [0, 1, 2].map(|j| (*t[j], *t[(j + 1) % 3]))
}

/// Face f's corners' places.
fn points(m: &Mesh, f: u32) -> impl ExactSizeIterator<Item = &Vec3> + Clone {
    m.shape.pos.view().iter_of(m.corners(f))
}

/// Faces `ids` of a mesh, as one of their own.
pub(crate) fn some_faces(m: &Arc<Mesh>, ids: &[u32]) -> Arc<Mesh> {
    if ids.len() == m.faces() as usize {
        return m.clone();
    }
    let mut b = MeshBuilder::new(0, ids.len());
    ids.iter().for_each(|f| {
        b.copy_face(m, *f);
    });
    b.finish(None)
}

/// A point where `faces` cross the plane (an edge with one end beyond FUZZ on each side), or null when they lie on one
/// side of it (or on it).
pub fn crossing_of(faces: &Arc<Mesh>, s: &Symmetry) -> Option<Vec3> {
    for (a, b) in faces.shape.pos.view().tris().flat_map(|t| edges_of(&t)) {
        let (da, db) = (a[s.k] - s.at, b[s.k] - s.at);
        if (da > FUZZ && db < -FUZZ) || (da < -FUZZ && db > FUZZ) {
            let u = da / (da - db);
            return Some([0, 1, 2].map(|k| a[k] + u * (b[k] - a[k])));
        }
    }
    None
}

fn wound(t: &[Vec3; 3]) -> Vec3 {
    cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0]))
}

/// Whether a triangle is a sliver as face_faults counts one: is_sliver on twice its area over its longest edge.
fn thin3(t: &[Vec3; 3]) -> bool {
    let longest = js_max(js_max(len(&sub(&t[1], &t[0])), len(&sub(&t[2], &t[1]))), len(&sub(&t[0], &t[2])));
    is_sliver(len(&wound(t)) / longest, longest)
}

/// What a move of a triangle's corners did wrong.
#[derive(Clone, Copy)]
enum Spoilt {
    Turned,
    Sliver,
}

impl Spoilt {
    fn of(was: &Vec3, now: &[Vec3; 3]) -> Option<Spoilt> {
        if tri_collapsed(now) || !(dot(&wound(now), was) > 0.0) {
            Some(Spoilt::Turned)
        } else if thin3(now) {
            Some(Spoilt::Sliver)
        } else {
            None
        }
    }

    fn text(self) -> &'static str {
        match self {
            Spoilt::Turned => "turn a face over",
            Spoilt::Sliver => "leave a sliver, a triangle too thin to keep",
        }
    }
}

/// Adds face f of `m` to `out` made again with its points moved by `to`: welded first where `weld_first`, then moved, or
/// the other way round. A quad is kept where is_good_quad still takes it, else it is two triangles.
fn put_moved(out: &mut MeshBuilder, m: &Arc<Mesh>, f: u32, to: &dyn Fn(&Vec3) -> Vec3, weld_first: bool, what: &str) -> Result<(), SohError> {
    let mut one = some_faces(m, &[f]);
    if !weld_first {
        let mut c = Columns::of(&one);
        c.pos = c.pos.map(to);
        one = c.finish(None);
    }
    let mut w = to_mesh(&one);
    if weld_first {
        w.pos.iter_mut().for_each(|p| *p = to(p));
    }
    let made = mesh_faces(&w, None, Some(what))?;
    let first = out.copy_faces(&made, 0..made.faces());
    out.pieces_in(first..first + made.faces(), m, f);
    Ok(())
}

/// The second snap: every corner of a face not wholly beyond SNAP_FT on the far side whose coordinate isn't exactly
/// the plane's but within SNAP_FT of it is set to the plane's place exactly. Faces with no such corner come back as the
/// same objects; a face with one is rebuilt (a quad kept where is_good_quad still takes it, else two triangles). A move
/// that turns a triangle over or lays it flat, or leaves a sliver at fault (hull/thin.rs), is refused, naming the corner. `snapped` counts the
/// points moved that were more than FUZZ off the plane (those nearer were on it already, to the game's weld). Every
/// corner round a point moved more than FUZZ is relit after it (relightAround, the normals rule), following the part's
/// own smoothing.
fn snap_onto(faces: &Arc<Mesh>, s: &Symmetry, what: &str) -> Result<(Arc<Mesh>, usize), Stop> {
    let (k, at) = (s.k, s.at);
    let near = |p: &Vec3| p[k] != at && (p[k] - at).abs() < SNAP_FT;
    let to = |p: &Vec3| if near(p) { s.across(p, at) } else { *p };
    let mut moved: JsMap<PosKey, Moved> = JsMap::new();
    let mut out = MeshBuilder::new(faces.corners_len() / 3, faces.faces() as usize);
    let pos = faces.shape.pos.view();
    let mut any = false;
    // The triangles the move leaves thin, each with its refusal.
    let mut thin: Vec<(Tri, Stop)> = vec![];
    for f in 0..faces.faces() {
        // A face going anyway (beyond SNAP_FT on the far side) is left for the drop.
        if !points(faces, f).any(near) || points(faces, f).any(|p| s.side(p) <= -SNAP_FT) {
            out.copy_face(faces, f);
            continue;
        }
        any = true;
        for t in faces.tris(f) {
            let t = pos.tri(t).map(|p| *p);
            let was = wound(&t);
            let Some(p) = t.iter().find(|p| near(p)) else { continue };
            if !(len(&was) > 0.0) || tri_collapsed(&t) {
                continue;
            }
            let now = t.map(|p| to(&p));
            if let Some(spoilt) = Spoilt::of(&was, &now) {
                let said = SohError::new(format!(
                    "{what}: the corner at {} is {} from {}, and moving it onto the plane would {}; move the plane away from that corner, or onto it",
                    at3(p),
                    metric(p[k] - at),
                    plane_text(s),
                    spoilt.text()
                ));
                // A sliver is a refusal withSymmetry can word for edits that gave no plane.
                match spoilt {
                    Spoilt::Turned => return Err(said.into()),
                    Spoilt::Sliver => thin.push((now, Caught::Sliver { said, corner: *p, away_ft: (p[k] - at).abs() }.into())),
                }
            }
        }
        // A corner within FUZZ was on the plane already, to the game's weld: setting it exactly changes no lighting, so
        // only the corners really moved are relit round.
        for p in points(faces, f).filter(|p| near(p) && (p[k] - at).abs() > FUZZ) {
            moved.set(pos_key(p), Moved { from: *p, to: to(p) });
        }
        put_moved(&mut out, faces, f, &to, true, what)?;
    }
    let out = if any { out.finish(Some(faces)) } else { faces.clone() };
    if let Some(e) = first_noted(&out, thin) {
        return Err(e);
    }
    let snapped = moved.len();
    let moved: Vec<Moved> = moved.values().cloned().collect();
    Ok((if snapped > 0 { relight_around(faces, &out, &moved)? } else { out }, snapped))
}

/// What seam_back did: the faces, how many seam corners it put back that were more than FUZZ off the plane, and how far
/// off the plane the farthest of them was, feet.
struct SeamBack {
    faces: Arc<Mesh>,
    count: usize,
    farthest: f64,
}

/// `now` (a linked part's faces after the edits) with its seam corners put back on the plane: the corners that lay on it
/// in `old` (the part before the edits), within FUZZ (the game's weld, what the second snap counts as on it already), and that the edits moved off it, each given the plane's place in the
/// axis and keeping the other two coordinates, when the farthest of them is no more than SEAM_BACK_FT off. Past that,
/// or when the corners can't be followed, `now` comes back as it was. A corner off the plane before the edits is never
/// moved, however near it they leave it (the second snap in symmetrizeFaces still takes one within SNAP_FT).
///
/// The corners are followed slot by slot: `old` and `now` read in order (faces, triangles, corners) must have as many
/// corners, each keeping its UV and trailer, and the slots must give one place in `now` for each place in `old` and no
/// place in `now` from two in `old`. A deformer keeps its corners so; an edit that adds, drops or reorders corners
/// (a push-pull, a loop cut, a trim) doesn't, and then nothing is followed. A move, turn or scale of the part keeps them
/// too, but the caller runs this after deforms only (symmetricCommand's `opts.seamBack`).
///
/// A face with a corner put back is rebuilt as the second snap rebuilds one (a quad kept where is_good_quad still takes
/// it). Then every corner round a corner put back is relit (relightAround, the normals rule), so a face the move tilts
/// (a keel strip) is lit as it now lies, and so are its neighbors at the points round it. A triangle that lay on the kept side (or on the plane) before the edits and that the move would turn over, lay
/// flat or leave a sliver at fault (hull/thin.rs) is refused with `refuse`, naming the seam corner after the edits and how far off it was.
fn seam_back(old: &Arc<Mesh>, now: &Arc<Mesh>, s: &Symmetry, what: &str, refuse: &dyn Fn(&Vec3, f64, &str) -> Stop) -> Result<SeamBack, Stop> {
    let (k, at) = (s.k, s.at);
    let none = || Ok(SeamBack { faces: now.clone(), count: 0, farthest: 0.0 });
    let (was, is) = (old.shape.pos.view(), now.shape.pos.view());
    let on = |p: &Vec3| (p[k] - at).abs() <= FUZZ;
    if old.corners_len() != now.corners_len() || !was.iter().any(on) {
        return none();
    }
    let mut fwd: JsMap<PosKey, (Vec3, Vec3)> = JsMap::new();
    let mut from: HashMap<PosKey, PosKey> = HashMap::new();
    for (i, (a, b)) in was.iter().zip(is.iter()).enumerate() {
        let i = i as u32;
        if old.uv.at(i) != now.uv.at(i) || old.trailer(i) != now.trailer(i) {
            return none();
        }
        let (ka, kb) = (pos_key(a), pos_key(b));
        let split = match fwd.get(&ka) {
            Some((_, q)) => pos_key(q) != kb,
            None => from.get(&kb).is_some_and(|x| *x != ka),
        };
        if split {
            return none();
        }
        fwd.set(ka, (*a, *b));
        from.insert(kb, ka);
    }
    // The seam corners where the edits left them, and where they go.
    let mut to: HashMap<PosKey, Vec3> = HashMap::new();
    let mut moved: Vec<Moved> = vec![];
    let mut farthest = 0.0;
    for (p, q) in fwd.values() {
        if !on(p) || q[k] == at {
            continue;
        }
        let away = (q[k] - at).abs();
        farthest = js_max(farthest, away);
        let back = s.across(q, at);
        to.insert(pos_key(q), back);
        // Within FUZZ it was on the plane to the game's weld already: put exactly back, it needs no relight.
        if away > FUZZ {
            moved.push(Moved { from: *q, to: back });
        }
    }
    if to.is_empty() || farthest > SEAM_BACK_FT {
        return none();
    }
    let put = |p: &Vec3| to.get(&pos_key(p)).copied().unwrap_or(*p);
    let moves = |p: &&Vec3| to.contains_key(&pos_key(p));
    let mut out = MeshBuilder::new(now.corners_len() / 3, now.faces() as usize);
    let mut thin: Vec<(Tri, Stop)> = vec![];
    for f in 0..now.faces() {
        if !points(now, f).any(|p| moves(&p)) {
            out.copy_face(now, f);
            continue;
        }
        for t in now.tris(f) {
            let ps = is.tri(t).map(|p| *p);
            let n0 = wound(&ps);
            // A triangle on the kept side before the edits (or on the plane) is checked; the rest goes, or is split, anyway.
            let before = was.tri(t).map(|p| s.side(p));
            let Some(mover) = ps.iter().filter(moves).reduce(|a, b| if (b[k] - at).abs() > (a[k] - at).abs() { b } else { a }) else { continue };
            if !(len(&n0) > 0.0) || tri_collapsed(&ps) || before.iter().any(|d| *d < -FUZZ) || !before.iter().any(|d| *d > FUZZ) {
                continue;
            }
            let there = ps.map(|p| put(&p));
            if let Some(spoilt) = Spoilt::of(&n0, &there) {
                let said = refuse(mover, mover[k] - at, spoilt.text());
                match spoilt {
                    Spoilt::Turned => return Err(said),
                    Spoilt::Sliver => thin.push((there, said)),
                }
            }
        }
        // The stored normals are copied as they were: relight_around reads them as the part's smoothing before the move.
        put_moved(&mut out, now, f, &put, false, what)?;
    }
    let out = out.finish(Some(now));
    if let Some(e) = first_noted(&out, thin) {
        return Err(e);
    }
    Ok(SeamBack { faces: if moved.is_empty() { out } else { relight_around(now, &out, &moved)? }, count: moved.len(), farthest })
}

fn root(parent: &mut [usize], mut i: usize) -> usize {
    while parent[i] != i {
        parent[i] = parent[parent[i]];
        i = parent[i];
    }
    i
}

/// Of the faces lying in the plane, how many aren't part of a cap: a cap is a group of them joined edge to edge whose
/// outline runs only through points of the kept faces (it closed the half), so the mirror closes it again.
fn loose_in_plane(m: &Mesh, in_plane: &[u32], kept: &[u32]) -> usize {
    if in_plane.is_empty() {
        return 0;
    }
    let kept_points: HashSet<PosKey> = kept.iter().flat_map(|f| points(m, *f)).map(pos_key).collect();
    let pos = m.shape.pos.view();
    let edges = |f: u32| m.tris(f).flat_map(move |t| edges_of(&pos.tri(t)));
    // Faces joined by an edge, found with a union-find over the faces.
    let mut parent: Vec<usize> = (0..in_plane.len()).collect();
    let mut by_edge: HashMap<(PosKey, PosKey), (usize, u32)> = HashMap::new();
    for (i, f) in in_plane.iter().enumerate() {
        for (a, b) in edges(*f) {
            let (first, uses) = by_edge.entry(pair_key(&a, &b)).or_insert((i, 0));
            *uses += 1;
            let (x, y) = (root(&mut parent, *first), root(&mut parent, i));
            parent[x] = y;
        }
    }
    let mut loose = HashSet::new();
    for (i, f) in in_plane.iter().enumerate() {
        if edges(*f).any(|(a, b)| by_edge[&pair_key(&a, &b)].1 == 1 && !(kept_points.contains(&pos_key(&a)) && kept_points.contains(&pos_key(&b)))) {
            loose.insert(root(&mut parent, i));
        }
    }
    (0..in_plane.len()).filter(|i| loose.contains(&root(&mut parent, *i))).count()
}

/// The normals of a part's corners at the edges lying in the plane, by the corner's end and the edge's other one: those on
/// the kept side, and those on the far side.
type SeamCorners = HashMap<(PosKey, PosKey), [Vec<Vec3>; 2]>;

fn seam_corners(m: &Mesh, s: &Symmetry) -> SeamCorners {
    let mut out = SeamCorners::new();
    for (t, ns) in m.shape.pos.view().tris().zip(m.nrm.view().tris()) {
        if tri_collapsed(&t.map(|p| *p)) {
            continue;
        }
        for j in 0..3 {
            let k = (j + 1) % 3;
            let off = s.side(t[(j + 2) % 3]);
            if s.on(t[j]) && s.on(t[k]) && off != 0.0 {
                for (x, y) in [(j, k), (k, j)] {
                    out.entry((pos_key(t[x]), pos_key(t[y]))).or_default()[usize::from(off < 0.0)].push(unit_div_hypot(ns[x]));
                }
            }
        }
    }
    out
}

/// What the edges in the plane showed before the edits, and show after them.
struct SeamMarks {
    before: SeamCorners,
    now: SeamCorners,
}

impl SeamMarks {
    /// Whether the edge from `p` to `q` is smooth at `p`; None where nothing shows it, as at an edge the edits made.
    /// Two sides that differ now mark a sharp edge when they did before too, or when they are each other's mirror image, as
    /// Mark Sharp leaves them. Otherwise the edits changed the kept side alone, and the far side is only out of date.
    fn smooth(&self, p: PosKey, q: PosKey, s: &Symmetry) -> Option<bool> {
        let cos = cos_same();
        let [near, far] = self.now.get(&(p, q)).filter(|x| x.iter().all(|l| !l.is_empty()))?;
        let apart = |[near, far]: [&Vec<Vec3>; 2]| near.iter().any(|a| far.iter().any(|b| !(dot(a, b) >= cos)));
        if !apart([near, far]) {
            return Some(true);
        }
        let mirrored = near.iter().all(|a| far.iter().any(|b| dot(&s.across(a, -a[s.k]), b) >= cos));
        let was = || self.before.get(&(p, q)).is_some_and(|[a, b]| apart([a, b]));
        (mirrored || was()).then_some(false)
    }
}

/// The kept faces with their seam normals set: at a corner on the plane, where the face and its mirror bend less than
/// SMOOTH_CREASE_DEG across its edge on the plane, the corner normal's axis part is set to 0 and the normal made unit
/// again, so the two copies (the mirror reflects it) are equal and the seam is lit smooth; past that bend (a keel) it is
/// left. A corner touching the plane where its own face has no edge on it follows the seam edges at that point: set
/// where they are all smooth. Faces whose normals don't change come back as the same objects. With `marks` an edge the part
/// had goes by what its normals show, at each end, and the bend decides for new edges alone.
fn seam_normals(kept: &Arc<Mesh>, s: &Symmetry, marks: Option<&SeamMarks>) -> Arc<Mesh> {
    let cos_crease = cos((SMOOTH_CREASE_DEG * std::f64::consts::PI) / 180.0);
    let pos = kept.shape.pos.view();
    let seam: Vec<u32> = (0..kept.faces()).filter(|f| points(kept, *f).any(|p| s.on(p))).collect();
    if seam.is_empty() {
        return kept.clone();
    }
    let seam_edges = |f: u32| kept.tris(f).flat_map(move |t| edges_of(&pos.tri(t)).map(|e| (t, e))).filter(|(_, (a, b))| s.on(a) && s.on(b));
    let mut uses: HashMap<(PosKey, PosKey), u32> = HashMap::new();
    for (_, (a, b)) in seam.iter().flat_map(|f| seam_edges(*f)) {
        *uses.entry(pair_key(&a, &b)).or_default() += 1;
    }
    // Each face's seam points, smooth or sharp by its own edges there; and every seam point's, over all faces.
    #[derive(Clone, Copy, Default)]
    struct Seen {
        smooth: bool,
        sharp: bool,
    }
    let mut own: HashMap<(u32, PosKey), Seen> = HashMap::new();
    let mut all: HashMap<PosKey, Seen> = HashMap::new();
    for f in &seam {
        for (t, (a, b)) in seam_edges(*f) {
            if uses[&pair_key(&a, &b)] != 1 {
                continue;
            }
            let n = wound(&pos.tri(t).map(|p| *p));
            let l = len(&n);
            if !(l > 0.0) {
                continue;
            }
            // The face and its mirror: their normals differ only in the axis part, so cos(bend) = 1 - 2 n_k².
            let nk = n[s.k] / l;
            let bends_little = 1.0 - 2.0 * nk * nk > cos_crease;
            for (p, q) in [(a, b), (b, a)].map(|(p, q)| (pos_key(&p), pos_key(&q))) {
                let smooth = marks.and_then(|m| m.smooth(p, q, s)).unwrap_or(bends_little);
                for seen in [own.entry((*f, p)).or_default(), all.entry(p).or_default()] {
                    seen.smooth |= smooth;
                    seen.sharp |= !smooth;
                }
            }
        }
    }
    let nrm = kept.nrm.view();
    let (mut normals, mut faces) = (vec![], vec![]);
    for f in seam {
        let first = normals.len();
        for c in kept.corners(f).filter(|c| s.on(pos.at(*c))) {
            let key = pos_key(pos.at(c));
            let seen = own.get(&(f, key)).or_else(|| all.get(&key)).copied().unwrap_or_default();
            let n = nrm.at(c);
            if !seen.smooth || seen.sharp || n[s.k].to_bits() == 0 {
                continue;
            }
            let n = s.across(n, 0.0);
            let l = len(&n);
            if l > 0.0 {
                normals.push((c, n.map(|x| x / l + 0.0)));
            }
        }
        if normals.len() > first {
            faces.push((f, None));
        }
    }
    if faces.is_empty() {
        return kept.clone();
    }
    let mut c = Columns::of(kept);
    c.nrm = c.nrm.set(normals);
    c.set_hints(faces);
    c.finish(Some(kept))
}

/// What symmetrize_faces made: the faces, the faces dropped, the seam's points, the corners snapped, and its notes.
#[derive(Clone)]
pub struct Symmetrized {
    pub faces: Arc<Mesh>,
    /// Faces dropped: those on the far side (after the split) and those lying in the plane.
    pub dropped: f64,
    /// Points on the plane the two halves share.
    pub seam_points: f64,
    /// Corners moved onto the plane, by the split's snap and the exact pass after it.
    pub snapped: f64,
    /// What a person should hear: faces in the plane that weren't a cap.
    pub notes: Vec<String>,
}

/// `faces` (one part's mesh) made whole from one half: the side `sym.keep` of the plane `sym.axis` = `sym.at` (x = 0,
/// keeping +x, by default) kept and its mirror image added across the plane. Where a face crosses the plane the faces
/// are split along it first (sliceFaces, split mode); every corner within SNAP_FT (3 mm) of the plane is moved onto it
/// exactly (`snapped`), so each seam point is the same double on both halves. Faces with a corner beyond FUZZ on the far
/// side, and faces lying in the plane, are dropped (`dropped`); the notes say how many in the plane weren't a cap. At
/// a seam corner where a face and its mirror bend less than SMOOTH_CREASE_DEG (40 degrees), the corner normal's axis
/// part is set to 0, on both copies; a sharper seam (a keel) keeps its normals. Mirrored normals are reflected
/// (decision 25), and the mirrored faces carry the same UVs and trailers. Kept faces with no corner on the plane come
/// back as the same objects. Refused, naming the place: nothing on the kept side, a snap that would turn a face over or
/// leave a sliver, past the most triangles a design can hold (with `others` triangles elsewhere in it), a `twin` (that
/// is the edit's), a half with faces on both sides of an edge lying in the plane (the two halves would touch along that
/// line only, four faces on one edge), and, as a guard against a fault in the tool, a result open where the kept half
/// wasn't.
/// (`name` is 'the faces' when left out, `others` is 0 when left out.)
pub fn symmetrize_faces(faces: &Arc<Mesh>, sym: &SymmetrySpec, what: &str, name: Option<&str>, others: Option<f64>) -> Result<Symmetrized, Stop> {
    symmetrize_with(faces, &checked(sym, what)?, what, name.unwrap_or("the faces"), others.unwrap_or(0.0), true, None)
}

/// Whether a refusal is one, and no fault of the code.
fn refused(e: &Stop) -> bool {
    !matches!(e, Stop::Refused(e) if e.kind != "SohError")
}

/// Which face a kept stored face is of, by a name, and which its mirror image is of.
struct FaceName {
    kept: u32,
    mirrored: u32,
}

/// The faces of a part made whole from its stored faces `kept` of `exact`, or None where it has no joined ones. Each has its mirror
/// image; and a joined face of the part as given (`faces`) that crosses the plane square to it, so that its image goes on in its own
/// plane, is still one face over the seam, whatever the cut along the plane made of it.
fn face_names(faces: &Arc<Mesh>, exact: &Arc<Mesh>, kept: &[u32], s: &Symmetry) -> Option<Vec<FaceName>> {
    if faces.groups.is_none() && exact.groups.is_none() {
        return None;
    }
    let was = welded_view(faces);
    let crossing: Vec<&Face> = if faces.groups.is_none() {
        vec![]
    } else {
        let on = |f: &Face, side: f64| f.loops.iter().flatten().any(|p| side * s.side(&was.m.pos[*p as usize]) > FUZZ);
        faces_of(was).all.iter().filter(|f| f.stored.len() > 1 && f.kind == FaceKind::Flat && on(f, 1.0) && on(f, -1.0)).collect()
    };
    // Each with its outline in its plane.
    let outlines: Vec<_> = crossing
        .iter()
        .map(|f| {
            let [e1, e2] = plane_axes(&f.plane.n);
            let to2 = move |p: &Vec3| [dot(p, &e1), dot(p, &e2)];
            let loops: Vec<Vec<Vec2>> = f.loops.iter().map(|l| l.iter().map(|p| to2(&was.m.pos[*p as usize])).collect()).collect();
            let far = f.loops.iter().flatten().map(|p| s.side(&was.m.pos[*p as usize])).fold(0.0, js_max);
            let level = f.plane.n[s.k].abs() * far <= FACE_FLAT_FT;
            (to2, loops, level)
        })
        .collect();
    let pos = exact.shape.pos.view();
    // Names of its own past every stored face's.
    let (first, image) = (exact.faces(), exact.faces() + crossing.len() as u32);
    let name = |f: u32| {
        // Its widest triangle says where it lies.
        let widest = exact.tris(f).map(|t| pos.tri(t).map(|p| *p)).map(|t| (wound(&t), t)).reduce(|a, b| if len(&b.0) > len(&a.0) { b } else { a });
        let inside = widest.and_then(|(n, t)| {
            let mid: Vec3 = std::array::from_fn(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0);
            crossing.iter().zip(&outlines).position(|(c, (to2, loops, _))| {
                dot(&n, &c.plane.n) > 0.99 * len(&n)
                    && c.plane.above(&mid).abs() <= SNAP_FT
                    && same_attr(exact.attr(f), &was.m.tris[c.tris[0] as usize].attr)
                    && loops.iter().filter(|l| inside2(&to2(&mid), l)).count() % 2 == 1
            })
        });
        match inside {
            Some(k) => FaceName { kept: first + k as u32, mirrored: first + k as u32 + if outlines[k].2 { 0 } else { image } },
            None => FaceName { kept: exact.group_of(f), mirrored: exact.group_of(f) + image },
        }
    };
    Some(kept.iter().map(|f| name(*f)).collect())
}

/// symmetrize_faces; `hints` false for a try of builds_hint (a refusal inside a try names no other value). `was`: the part
/// before the edits it is made whole after (live symmetry), so that sharp and smooth edges on the seam are kept.
fn symmetrize_with(faces: &Arc<Mesh>, s: &Symmetry, what: &str, name: &str, others: f64, hints: bool, was: Option<&Arc<Mesh>>) -> Result<Symmetrized, Stop> {
    let refuse = |text: String| -> Result<Symmetrized, Stop> { Err(SohError::new(format!("{what}: {text}")).into()) };
    if s.twin.is_some() {
        return refuse("twin is for symmetrizePart, which makes a twin part; leave it out here".into());
    }
    let (k, at) = (s.k, s.at);
    let crosses = (0..faces.faces()).any(|f| points(faces, f).any(|p| s.side(p) > FUZZ) && points(faces, f).any(|p| s.side(p) < -FUZZ));
    let mut snapped = 0.0;
    let mut work = faces.clone();
    let plane = Plane { point: s.across(&[0.0; 3], at), normal: s.across(&[0.0; 3], 1.0) };
    if crosses {
        let r = slice_as(faces, &plane, Some(&SliceOptions { mode: Some(SliceOptionsMode::Split), ..Default::default() }), what, name)?;
        work = r.faces;
        snapped += r.snapped;
    }
    let (exact, more) = snap_onto(&work, s, what)?;
    snapped += more as f64;
    let (mut kept, mut in_plane, mut dropped) = (vec![], vec![], 0);
    for f in 0..exact.faces() {
        if points(&exact, f).any(|p| s.side(p) < -FUZZ) {
            dropped += 1;
        } else if points(&exact, f).all(|p| s.side(p) == 0.0) {
            in_plane.push(f);
            dropped += 1;
        } else {
            kept.push(f);
        }
    }
    if kept.is_empty() {
        return refuse(format!("{name} has nothing on the {} side of {}; keep the {} side, or move the plane", side_text(s, None), plane_text(s), side_text(s, Some(-s.sgn))));
    }
    let loose = loose_in_plane(&exact, &in_plane, &kept);
    let names = face_names(faces, &exact, &kept, s);
    let kept = some_faces(&exact, &kept);
    let half = triangles_of(&kept);
    if others + 2.0 * half > max_shape_triangles() {
        let whose = if others != 0.0 { "the design" } else { "it" };
        return Err(over_budget(what, &format!("making {name} whole would leave {whose} with {}", triangles_text(others + 2.0 * half)), None, None).into());
    }
    let mut notes = vec![];
    if loose > 0 {
        let were = if loose == 1 { "wasn't a cap and was" } else { "weren't a cap and were" };
        notes.push(format!("{} in the plane at {} {were} dropped", plural(loose, "face"), plane_text(s)));
    }
    let marks = was.map(|was| SeamMarks { before: seam_corners(was, s), now: seam_corners(&exact, s) });
    let lit = seam_normals(&kept, s, marks.as_ref());
    // An edge lying in the plane with kept faces on both its sides (a wall pulled from a face that touches the plane at
    // one corner): the mirror would put two more faces on it, and the halves would touch there along a line only. The
    // cut refuses the same shape ("four faces would meet along the line").
    let mut in_plane_uses: JsMap<(PosKey, PosKey), (Vec3, Vec3, u32)> = JsMap::new();
    for (a, b) in lit.shape.pos.view().tris().flat_map(|t| edges_of(&t)).filter(|(a, b)| s.on(a) && s.on(b)) {
        in_plane_uses.get_or_set(pair_key(&a, &b), || (a, b, 0)).2 += 1;
    }
    if let Some((a, b, _)) = in_plane_uses.values().find(|u| u.2 >= 2) {
        return refuse(format!(
            "{name}'s two halves would touch only along the edge from {} to {}, which lies in the plane {}: four faces would meet along it; change {name} there so that its faces cross the plane or stop short of it",
            metres3(a),
            metres3(b),
            plane_text(s)
        ));
    }
    let opened = open_edges(&lit);
    let in_seam = |e: &Segment| s.on(&e.a) && s.on(&e.b);
    // The half meant to close at the plane: an open edge lying within REACH_FT of it, not on it, would leave the mirror
    // slit (a corner past SNAP_FT is not snapped).
    let near = |p: &Vec3| (p[k] - at).abs() <= REACH_FT;
    let stray: Vec<&Segment> = opened.iter().filter(|e| !in_seam(e) && near(&e.a) && near(&e.b)).collect();
    if let Some(first) = stray.first() {
        let mut corner = first.a;
        for p in stray.iter().flat_map(|e| [e.a, e.b]) {
            if p[k] != at && (corner[k] == at || (p[k] - at).abs() < (corner[k] - at).abs()) {
                corner = p;
            }
        }
        let head = format!(
            "{name} would be left open at {}: the corner at {} is {} from the plane, too far to snap onto it, and the mirror can't close the half's open edge there",
            plane_text(s),
            metres3(&corner),
            metric(corner[k] - at)
        );
        let mut fault = None;
        let builds = hints && {
            let mut c = Columns::of(faces);
            c.pos = c.pos.map(|p| if pos_key(p) == pos_key(&corner) { s.across(&corner, at) } else { *p });
            let tries = [c.finish(Some(faces))];
            let mut build = |fs: &Arc<Mesh>| match symmetrize_with(fs, s, what, name, others, false, was) {
                Ok(r) => {
                    let f = faults_by_face(&r.faces);
                    [f.open, f.t_junctions, f.slivers, f.degenerate, f.lit_behind, f.odd_edges, f.repeated].iter().all(|n| *n == 0.0)
                }
                Err(e) => {
                    if !refused(&e) {
                        fault.get_or_insert(e);
                    }
                    false
                }
            };
            builds_hint(&tries, &mut build, &mut 1).is_some()
        };
        return match fault {
            Some(e) => Err(e),
            None => refuse(if builds { format!("{head}; move it onto the plane") } else { head }),
        };
    }
    let other = mirror(&lit, &s.axis, Some(at))?;
    let mut b = MeshBuilder::new((lit.corners_len() + other.corners_len()) / 3, (lit.faces() + other.faces()) as usize);
    b.copy_faces(&lit, 0..lit.faces());
    b.copy_faces(&other, 0..other.faces());
    let out = match names {
        None => b.finish(None),
        Some(names) => {
            let mut c = b.columns();
            c.groups = Groups::by_name(names.iter().map(|n| Some(n.kept)).chain(names.iter().map(|n| Some(n.mirrored))));
            c.finish(None)
        }
    };
    // The cut and the snap judged their thin triangles by faces that still had their far side: judged again by the faces the
    // mirror gives them, those of the part as given apart.
    if snapped > 0.0 || crosses {
        let pos = out.shape.pos.view();
        let given: Vec<Tri> = faces.shape.pos.view().tris().map(|t| t.map(|p| *p)).filter(thin3).collect();
        let was = |t: &Tri| given.iter().any(|g| same_places(g, t));
        let bad = first_fault(&out, &|t, _| {
            let t = pos.tri(t).map(|p| *p);
            !tri_collapsed(&t) && !was(&t) && !was(&t.map(|p| s.reflect(&p)))
        });
        if let Some(t) = bad {
            return Err(sliver_near(&pos.tri(t).map(|p| *p), faces, &plane, what));
        }
    }
    // The guard: open only where the kept half was open off the plane (an open part stays open there, both sides).
    let mut allowed = HashSet::new();
    for e in opened.iter().filter(|e| !in_seam(e)) {
        allowed.insert(pair_key(&e.a, &e.b));
        allowed.insert(pair_key(&s.reflect(&e.a), &s.reflect(&e.b)));
    }
    if let Some(e) = open_edges(&out).iter().find(|e| !allowed.contains(&pair_key(&e.a, &e.b))) {
        return refuse(format!("the result would be open along the edge from {} to {}, where the half it keeps is closed; this is a fault in the tool, not in {name}", at3(&e.a), at3(&e.b)));
    }
    let seam: HashSet<PosKey> = lit.shape.pos.view().iter().filter(|p| s.on(p)).map(pos_key).collect();
    Ok(Symmetrized { faces: out, dropped: f64::from(dropped), seam_points: seam.len() as f64, snapped, notes })
}

/// The words for a part's live symmetry, as the app's switch shows them: "x = 0 m, +x kept" (the plane in meters to the
/// centimetre, then the side kept). The tools give the same in feet (tools' liveSymmetryFeet).
pub fn live_symmetry_text(sym: &SymmetrySpec) -> Result<String, SohError> {
    let s = checked(sym, "liveSymmetryText")?;
    Ok(format!("{}, {} kept", plane_text(&s), side_text(&s, None)))
}

/// True when every corner of `faces` has its mirror across `sym`'s plane within `tolFt` of a corner of `faces`:
/// the part is symmetric about the plane, to that distance. `tolFt` is texture/symmetry.ts's MATE_FT (1e-3 ft) unless
/// given, the distance core's chart mirroring already matches corners at. Faces with no corners are symmetric.
pub fn is_mirrored(faces: &Arc<Mesh>, sym: &SymmetrySpec, tol_ft: Option<f64>) -> Result<bool, SohError> {
    let s = checked(sym, "isMirrored")?;
    if s.twin.is_some() {
        return Err(SohError::new("isMirrored: the symmetry is a plane only; leave twin out"));
    }
    let tol = tol_ft.unwrap_or(MATE_FT);
    if !(tol.is_finite() && tol >= 0.0) {
        return Err(SohError::new(format!("isMirrored: the tolerance must be feet from 0, got {}", quoted(Some(&Value::Num(tol))))));
    }
    let mut seen = HashSet::new();
    let pts: Vec<&Vec3> = faces.shape.pos.view().iter().filter(|p| seen.insert(pos_key(p))).collect();
    // A grid of cells `tol` across (at least a hair, so a tolerance of 0 still hashes), searched one cell round.
    let size = js_max(tol, 1e-9);
    let cell = |p: &Vec3| p.map(|x| (x / size).floor() as i64);
    let mut grid: HashMap<[i64; 3], Vec<&Vec3>> = HashMap::new();
    for p in &pts {
        grid.entry(cell(p)).or_default().push(p);
    }
    let round = [-1, 0, 1];
    Ok(pts.iter().all(|p| {
        let m = s.reflect(p);
        let c = cell(&m);
        let close = |q: &&Vec3| {
            let d = sub(q, &m);
            d[0] * d[0] + d[1] * d[1] + d[2] * d[2] <= tol * tol
        };
        round.iter().any(|x| round.iter().any(|y| round.iter().any(|z| grid.get(&[c[0] + x, c[1] + y, c[2] + z]).is_some_and(|l| l.iter().any(close)))))
    }))
}

// ------------------------------------------------------------------ live symmetry: edits whose mirrored half follows

/// Some faces of a mesh.
type Faces<'a> = (&'a Mesh, &'a [u32]);

fn every(m: &Mesh) -> Vec<u32> {
    (0..m.faces()).collect()
}

/// A face as the file holds it: its type, attributes and edges, and each corner's place, normal, UV and trailer.
type Bytes<'a> = (u8, &'a [u8], &'a [[u8; 48]], Vec<([u64; 6], [u32; 2], &'a [u8])>);

fn face_bytes(m: &Mesh, f: u32) -> Bytes<'_> {
    let (pos, nrm) = (m.shape.pos.view(), m.nrm.view());
    let corner = |c: u32| {
        let (p, n, uv) = (pos.at(c), nrm.at(c), m.uv.at(c));
        ([p[0], p[1], p[2], n[0], n[1], n[2]].map(f64::to_bits), uv.map(|x| (x as f32).to_bits()), m.trailer(c))
    };
    (m.kind(f), m.attr(f), m.face_edges(f), m.corners(f).map(corner).collect())
}

/// Whether two lists hold the same faces to the byte, in any order.
fn same_bytes_of(a: Faces<'_>, b: Faces<'_>) -> bool {
    if a.1.len() != b.1.len() {
        return false;
    }
    if std::ptr::eq(a.0, b.0) && a.1 == b.1 {
        return true;
    }
    same_count(a.1.iter().map(|f| face_bytes(a.0, *f)), b.1.iter().map(|f| face_bytes(b.0, *f)))
}

/// Whether two lists as long as each other hold the same keys as often.
fn same_count<K: std::hash::Hash + Eq>(a: impl Iterator<Item = K>, b: impl Iterator<Item = K>) -> bool {
    let mut left: HashMap<K, i32> = HashMap::new();
    a.for_each(|k| *left.entry(k).or_default() += 1);
    b.into_iter().all(|k| left.get_mut(&k).is_some_and(|n| {
        *n -= 1;
        *n >= 0
    }))
}

/// `faces` in groups by side of the plane. The kept group: faces with a corner beyond FUZZ on the kept side (a face
/// crossing the plane is one). The far group: the rest, so a face lying in the plane is far, since the rebuild drops it.
/// kept_only, far_only and crossing split them finer, a face lying in the plane in none of the three.
#[derive(Default)]
struct Halves {
    kept: Vec<u32>,
    far: Vec<u32>,
    kept_only: Vec<u32>,
    far_only: Vec<u32>,
    crossing: Vec<u32>,
}

fn halves_of(m: &Mesh, s: &Symmetry) -> Halves {
    let mut h = Halves::default();
    for f in 0..m.faces() {
        let on_kept = points(m, f).any(|p| s.side(p) > FUZZ);
        let on_far = points(m, f).any(|p| s.side(p) < -FUZZ);
        if on_kept { &mut h.kept } else { &mut h.far }.push(f);
        match (on_kept, on_far) {
            (true, true) => h.crossing.push(f),
            (true, false) => h.kept_only.push(f),
            (false, true) => h.far_only.push(f),
            _ => {}
        }
    }
    h
}

/// A place to a micrometer, as a key.
fn micro(p: &Vec3) -> PosKey {
    pos_key(&p.map(|c| js_round(c * 1e6) / 1e6))
}

/// Where an edit that symmetry would undo made its change, when all of it is at the seam: the first corner that differs
/// between `old` and `now` (a corner held by one list and not the other, or, when only paint or the like changed, a
/// corner of a face that differs), when none of them lies beyond SNAP_FT on the far side, and whether every one of
/// them lies in the plane (a change to faces lying in it, which the rebuild drops). Null when some lie beyond SNAP_FT
/// on the far side, so the edit was on the far half.
fn change_near_plane(old: &Mesh, now: &Mesh, s: &Symmetry) -> Option<(Vec3, bool)> {
    let corners = |m: &Mesh| {
        let mut l: JsMap<PosKey, Vec3> = JsMap::new();
        for p in m.shape.pos.view().iter() {
            l.set(micro(p), *p);
        }
        l
    };
    let (a, b) = (corners(old), corners(now));
    let only = |x: &JsMap<PosKey, Vec3>, y: &JsMap<PosKey, Vec3>| x.iter().filter(|(k, _)| !y.has(k)).map(|(_, p)| *p).collect::<Vec<_>>();
    let mut moved = only(&a, &b);
    moved.extend(only(&b, &a));
    if moved.is_empty() {
        let mut count: HashMap<Sig<'_>, i32> = HashMap::new();
        (0..old.faces()).for_each(|f| *count.entry(face_sig(old, f, None, true)).or_default() += 1);
        for f in 0..now.faces() {
            match count.get_mut(&face_sig(now, f, None, true)) {
                Some(c) if *c > 0 => *c -= 1,
                _ => moved.extend(points(now, f)),
            }
        }
    }
    if moved.is_empty() || moved.iter().any(|p| s.side(p) < -SNAP_FT) {
        return None;
    }
    Some((moved[0], moved.iter().all(|p| s.on(p))))
}

/// What a face holds: its type, its attribute bytes (paint, texture and the rest), and each corner's place (to a
/// micrometer) with its UV and trailer bytes (glow), each once and sorted, so a mirrored copy (winding reversed) and a
/// quad cut the other way give the same.
type Sig<'a> = (u8, &'a [u8], Vec<(PosKey, [u64; 2], &'a [u8])>);

/// With `s`, the face reflected across its plane first; with `uv` false, UVs left out. Normals are left out: the rebuild
/// sets them on the seam itself.
fn face_sig<'a>(m: &'a Mesh, f: u32, s: Option<&Symmetry>, uv: bool) -> Sig<'a> {
    let pos = m.shape.pos.view();
    let corner = |c: u32| {
        let p = pos.at(c);
        let uv = if uv { m.uv.at(c).map(|x| (x + 0.0).to_bits()) } else { [0; 2] };
        (micro(&s.map_or(*p, |s| s.reflect(p))), uv, m.trailer(c))
    };
    let mut corners: Vec<_> = m.corners(f).map(corner).collect();
    corners.sort_unstable();
    corners.dedup();
    (m.kind(f), m.attr(f), corners)
}

/// Whether `a` (reflected across `s` when given) and `b` hold the same faces, as face_sig counts them, in any order.
fn same_faces(a: Faces<'_>, b: Faces<'_>, s: Option<&Symmetry>, uv: bool) -> bool {
    a.1.len() == b.1.len() && same_count(a.1.iter().map(|f| face_sig(a.0, *f, s, uv)), b.1.iter().map(|f| face_sig(b.0, *f, None, uv)))
}

/// How many of `old` have no face of `now` holding the same (face_sig: place, paint, UVs and glow), so the count is what a
/// rebuild replaced or repainted, not what it only re-wrote in another order or winding.
fn replaced_count(old: Faces<'_>, now: Faces<'_>, uv: bool) -> usize {
    let mut have: HashMap<Sig<'_>, i32> = HashMap::new();
    now.1.iter().for_each(|f| *have.entry(face_sig(now.0, *f, None, uv)).or_default() += 1);
    let mut left = |f: &&u32| match have.get_mut(&face_sig(old.0, **f, None, uv)) {
        Some(c) if *c > 0 => {
            *c -= 1;
            false
        }
        _ => true,
    };
    old.1.iter().filter(|f| left(f)).count()
}

/// Whether `made`, a part made whole, has a corner on the kept side, well off the plane, where `old` has none near: then it
/// isn't `old` made whole. For what is on that side in `old` made whole comes from the split and the snap, which put new
/// corners on the plane only and move others by the weld (FUZZ) at most; the mirror adds the other side.
fn has_new_point(old: &Mesh, made: &Mesh, s: &Symmetry) -> bool {
    /// How far off the plane a corner is looked at, and the cells the places are held in: far above SNAP_FT and FUZZ.
    const OFF_FT: f64 = 0.1;
    const CELL_FT: f64 = 0.01;
    let cells = |p: &Vec3, by: f64| p.map(|x| ((x + by) / CELL_FT).floor() as i64);
    let held: HashSet<[i64; 3]> = old.shape.pos.view().iter().filter(|p| s.side(p) > OFF_FT / 2.0).map(|p| cells(p, 0.0)).collect();
    let mut seen = HashSet::new();
    made.shape.pos.view().iter().filter(|p| s.side(p) > OFF_FT && seen.insert(pos_key(p))).any(|p| {
        let (lo, hi) = (cells(p, -CELL_FT / 4.0), cells(p, CELL_FT / 4.0));
        !(lo[0]..=hi[0]).any(|x| (lo[1]..=hi[1]).any(|y| (lo[2]..=hi[2]).any(|z| held.contains(&[x, y, z]))))
    })
}

/// The rebuild's refusal when the edits left a linked part that can't be split along its plane without a sliver (a
/// twist that carried center-line corners a few millimeters off it, a trim on a slightly skew plane), where the part
/// as it was could be made whole. `head` says what happened; `advice` is what to change when no other value was built.
fn seam_sliver(head: String, advice: String) -> Stop {
    Caught::SeamSliver { said: SohError::new(format!("{head}; {advice}")), head, advice }.into()
}

/// A part to keep symmetric while edits run, with the plane and side (and any numbered twin) as for symmetrizePart.
#[derive(Clone)]
pub struct SymmetryLink {
    pub part: PartId,
    /// Without its twin.
    pub s: Symmetry,
    pub twin: Option<PartId>,
}

/// Another run of the wrapped edits to try when the rebuild is refused for a seam sliver, and the words that name it.
#[derive(Clone)]
pub struct OtherEdits {
    pub edits: Vec<Edit>,
    /// What the refusal says when this one builds: "a twist of 40° builds".
    pub text: String,
}

/// The most other runs tried for one refusal: each is the whole list of edits and the rebuild again.
///.
const MAX_OTHER_TRIES: usize = 4;

const WHAT: &str = "can't edit with symmetry";

/// `inner` run, and then each linked part rebuilt so its mirrored half follows the half the edits changed, all as one
/// step (inTurn), so the change covers both. For each link, in order: without a `twin`, the part's faces become
/// symmetrizeFaces of the faces the edits left (its kept side mirrored over the far one); with a numbered `twin`, that
/// part's faces become the mirror of the edited part's, and the part must lie on one side of the plane. Edits whose
/// work the rebuild would undo are refused (never dropped without a word): when the part changed but its rebuild is the
/// rebuild of the part as it was, or, a quicker test first, when its kept group (faces with a corner beyond FUZZ on the
/// kept side) is the same in any order and the rest isn't; for a twin link, a change to the twin alone is refused the
/// same way. Far-half changes made alongside kept-half changes are rebuilt over. A far half that didn't match the kept
/// half mirrored before the edits, face by face with paint and glow, is rebuilt and the notes say so; one whose UVs
/// alone differed gets its own note, since UVs always come from the kept half. The notes are `inner`'s, then one line
/// for each link. Refused, changing nothing: a part linked twice, a twin
/// that is the part itself or 'new' (the twin must exist before the edits), a part the edits deleted, and a link that
/// symmetrizePart would refuse. Throws SohError when the links aren't a list of { part, axis?, at?, keep?, twin? }.
///
/// With `opts.seamBack` (the caller's word that the edits are deforms only: twist, bend, taper), before a part is made
/// whole, its seam corners (those lying on the plane before the edits) that the edits moved off it by no more than
/// SEAM_BACK_FT are put back on it (seamBack), and the notes say how many and the farthest; a move back
/// that would turn a face over or leave a sliver is refused (SeamSliverRefusal, naming the corner).
///
/// A part the edits left unable to be split along its plane without a sliver, where it could be before them, is refused
/// for what the edits did (SeamSliverRefusal: nobody gave a plane to move). Unless the edits are deforms, it says to try
/// `opts.change` (the caller's words for the edit's own value, "try another width") or to turn live symmetry off for the
/// edit, as the plane is live symmetry's and the edit alone may build. `others` are other runs of the edits the
/// caller offers (the same list with another angle, say), each with the words that name it: the first of them, at most
/// MAX_OTHER_TRIES, that builds is named in the refusal; when none does, no value is named. They are run here and not
/// through buildsHint, since each is a whole list of edits whose own refusals may try hints of their own; the cap keeps
/// the cost bounded.
#[derive(Clone)]
pub struct WithSymmetry {
    pub links: Vec<SymmetryLink>,
    pub edits: Vec<Edit>,
    pub others: Vec<OtherEdits>,
    pub seam_back: bool,
    pub change: Option<String>,
}

impl Op for WithSymmetry {
    fn label(&self) -> String {
        "Edit with symmetry".to_owned()
    }

    fn moves_whole(&self) -> MovedWhole {
        moved_whole_by(&self.edits)
    }

    fn on_net(&self) -> OnNet<'_> {
        OnNet::Each { edits: &self.edits, alike: &self.links }
    }

    fn run<'a>(&'a self, before: &'a State, cx: &mut Cx) -> Result<Made<'a>, SohError> {
        let e = match self.run_with(before, &self.edits, cx) {
            Ok(made) => return Ok(made),
            Err(e) => e,
        };
        let Stop::Caught(c) = e else { return Err(e.into()) };
        let Caught::SeamSliver { said, head, .. } = *c else { return Err(Stop::Caught(c).into()) };
        for o in self.others.iter().take(MAX_OTHER_TRIES) {
            match self.run_with(before, &o.edits, cx) {
                Ok(_) => return Err(SohError::new(format!("{head}; {}", o.text))),
                Err(x) if refused(&x) => {}
                Err(x) => return Err(x.into()),
            }
        }
        Err(said)
    }
}

/// The op an edit a caller gave names.
fn op_of(e: &Value) -> Option<&str> {
    match e {
        Value::Obj(m) => match m.get("op") {
            Some(Value::Str(s)) => Some(s),
            _ => None,
        },
        _ => None,
    }
}

fn args_of(e: &Value) -> Option<&Vec<Value>> {
    match e {
        Value::Obj(m) => match m.get("args") {
            Some(Value::List(l)) => Some(l),
            _ => None,
        },
        _ => None,
    }
}

/// What a withSymmetry list of one edit should try first when its rebuild is refused for a sliver at the seam: another
/// value of the edit's width, distance or thickness (its options' own); None for a longer list or none of them.
fn seam_change(edits: &[Value]) -> Option<String> {
    let [edit] = edits else { return None };
    let Value::Obj(opts) = args_of(edit)?.last()? else { return None };
    ["width", "distance", "thickness"].iter().find(|k| matches!(opts.get(k), Some(Value::Num(_)))).map(|k| format!("try another {k}"))
}

/// Other runs of a withSymmetry list to try when its rebuild is refused for a sliver at the seam: when the list holds
/// exactly one deformPart with a twist or a bend, the same list with twice, half, three times and a quarter of its
/// angle (to 0.1 degree), each with the words that name it. None for any other list, or for an angle that edit refuses.
fn other_angles(edits: &[Value], budget: &mut Budget) -> Result<Vec<OtherEdits>, SohError> {
    let mut at = edits.iter().enumerate().filter(|(_, e)| op_of(e) == Some("deformPart"));
    let (Some((i, e)), None) = (at.next(), at.next()) else { return Ok(vec![]) };
    let Some(Value::Obj(spec)) = args_of(e).and_then(|a| a.get(1)) else { return Ok(vec![]) };
    let angle = |word: &str| match spec.get(word) {
        Some(Value::Obj(b)) => match b.get("angleDeg") {
            Some(Value::Num(n)) => Some((b.clone(), *n)),
            _ => None,
        },
        _ => None,
    };
    let Some((word, (body, deg))) = ["twist", "bend"].iter().find_map(|w| Some((*w, angle(w)?))) else { return Ok(vec![]) };
    let mut out: Vec<OtherEdits> = vec![];
    for f in [2.0, 0.5, 3.0, 0.25] {
        let other = js_round(deg * f * 10.0) / 10.0;
        let text = format!("a {word} of {}° builds", to_js_string(other));
        if !other.is_finite() || other == 0.0 || other == deg || out.iter().any(|o| o.text == text) {
            continue;
        }
        let mut list = edits.to_vec();
        if let Value::Obj(edit) = &mut list[i] {
            let (mut spec, mut body) = (spec.clone(), body.clone());
            body.insert("angleDeg".into(), Value::Num(other));
            spec.insert(word.into(), Value::Obj(body));
            let mut args = args_of(e).cloned().unwrap_or_default();
            args.truncate(3);
            args[1] = Value::Obj(spec);
            edit.insert("args".into(), Value::List(args));
        }
        match read_list(list, budget) {
            Ok(edits) => out.push(OtherEdits { edits, text }),
            Err(e) if e.kind == "SohError" => {}
            Err(e) => return Err(e),
        }
    }
    Ok(out)
}

/// The edits a wrapper was given, `refusals` its words for none and for one nested.
fn edits_of(v: Option<Value>, op: &str, refusals: [&str; 2]) -> Result<Vec<Value>, SohError> {
    let edits = match v {
        Some(Value::List(l)) if !l.is_empty() => l,
        _ => return Err(SohError::new(refusals[0])),
    };
    if edits.iter().any(|e| op_of(e) == Some(op)) { Err(SohError::new(refusals[1])) } else { Ok(edits) }
}

fn read_links(v: Option<Value>) -> Result<Vec<SymmetryLink>, SohError> {
    let refuse = |text: String| Err(SohError::new(format!("{WHAT}: {text}")));
    let links = match v {
        Some(Value::List(l)) if !l.is_empty() => l,
        _ => return refuse("the links must be a list of { part, axis?, at?, keep?, twin? }, at least one".into()),
    };
    let mut used: HashMap<PartId, bool> = HashMap::new();
    let mut out = vec![];
    for (i, l) in links.iter().enumerate() {
        let at = format!("link {}", i + 1);
        let Value::Obj(o) = l else { return refuse(format!("{at} must be {{ part, axis?, at?, keep?, twin? }}, got {}", quoted(Some(l)))) };
        check_names(o, &["part", "axis", "at", "keep", "twin"], "a link", &format!("{WHAT}: {at}"), &[], None)?;
        let Some(part) = o.get("part").and_then(part_id) else { return refuse(format!("{at}'s part must be a part id, a whole number from 0 to 65535, got {}", quoted(o.get("part")))) };
        let mut s = read_symmetry(o, &format!("{WHAT}: {at}"))?;
        let twin = match s.twin.take() {
            Some(Twin::New) => return refuse(format!("{at}'s twin: 'new' can't be used here; the twin must exist before the edits, so give its part id")),
            Some(Twin::Part(id)) if id == part => return refuse(format!("the twin must be a part other than part {part} itself; give another part")),
            Some(Twin::Part(id)) => Some(id),
            None => None,
        };
        for id in std::iter::once(part).chain(twin) {
            // Whether it is a link's part, else its twin.
            match used.insert(id, id == part) {
                Some(true) if id == part => return refuse(format!("part {id} is linked twice; give each part one link")),
                Some(_) => return refuse(format!("part {id} is in two links; give each part one link")),
                None => {}
            }
        }
        out.push(SymmetryLink { part, s, twin });
    }
    Ok(out)
}

fn editable(p: &Part) -> Option<&Arc<Mesh>> {
    if matches!(p.ty, HULL | MESH | WINDOW) { own_mesh(p) } else { None }
}

/// The rebuild of the linked parts so far.
struct Rebuild<'a> {
    was: &'a Arc<Design>,
    now: &'a Arc<Design>,
    /// The design's triangles, kept up to date as each link is rebuilt, so each is counted against the rest.
    total: f64,
    notes: Vec<String>,
    warnings: Vec<NoteWarning>,
    steps: Vec<(PartId, Arc<Mesh>)>,
}

impl WithSymmetry {
    /// The op of the arguments a caller gave, its inner edits checked under the same budget.
    pub fn read(a: &mut Args, budget: &mut Budget) -> Result<WithSymmetry, SohError> {
        let links = a.value(0)?;
        let given = edits_of(a.value(1)?, "withSymmetry", ["can't edit with symmetry: the edits must be a list of edits, at least one", "symmetry edits don't nest; list every link in one"])?;
        // Seam corners are put back on the plane only after deforms (a twist, bend or taper): a move, turn or scale of the
        // part keeps its corners in their slots too, but would stretch the faces at the seam instead.
        let seam_back = given.iter().all(|e| op_of(e) == Some("deformPart"));
        let change = seam_change(&given);
        let edits = read_list(given.clone(), budget)?;
        let others = other_angles(&given, budget)?;
        Ok(WithSymmetry { links: read_links(links)?, edits, others, seam_back, change })
    }

    fn run_with<'a>(&'a self, before: &'a State, edits: &[Edit], cx: &mut Cx) -> Result<Made<'a>, Stop> {
        let (inner, motions) = cx.keeping_alike(&self.links, |cx| cx.inside_wrapper(|cx| run_list(edits, before, cx)))?;
        let now = inner.state.design();
        // A body whose tools did both halves is whole already, and its motions are told for both.
        let links: Vec<SymmetryLink> = self.links.iter().filter(|l| l.twin.is_some() || !both_halves(edits, &inner.state, l.part)).cloned().collect();
        let mut r = Rebuild { was: before.design(), now, total: crate::js::jsnum::js_sum(now.parts.iter().filter_map(|p| own_mesh(p)).map(|m| triangles_of(m))), notes: vec![], warnings: vec![], steps: vec![] };
        for l in &links {
            match l.twin {
                None => self.make_whole(l, &mut r)?,
                Some(twin) => make_twin(l, twin, &mut r)?,
            }
        }
        let steps = r.steps.into_iter().map(|(id, faces)| -> Step<'_> { Box::new(move |d| replace_geometry(d, id, &faces, &ReplaceGeometryOpts::default())) });
        let InTurnResult { design, mut change } = in_turn(now, steps)?;
        change.notes.extend(r.notes);
        change.warnings.extend(r.warnings);
        let motions = wrapper_motions(&Wrap::Symmetry(&links), before.design(), &design, motions)?;
        let told = merge_changes(&inner.told, &change);
        // The edits' own records stand (a whole-part move among them carries its live symmetry).
        Ok(Made::new(design, told).after_edits(inner.state.companion().clone()).accounting_for(inner.removed_here).moving(motions).mirrored_at(symmetry_planes(&links)))
    }

    /// A linked part without a twin: its kept half mirrored over the far one.
    fn make_whole(&self, l: &SymmetryLink, r: &mut Rebuild<'_>) -> Result<(), Stop> {
        let (s, part) = (&l.s, l.part);
        let p = r.part(part, "the link")?;
        let head = format!("{WHAT} (part {part})");
        let name = format!("part {part}");
        let (kept, far) = (side_text(s, None), side_text(s, Some(-s.sgn)));
        let far_only = |old: &Mesh| -> Stop {
            let text = match change_near_plane(old, p, s) {
                // Paint on a face lying in the plane, say: there is nothing to move, the face itself goes.
                Some((at, true)) => format!(
                    "the change at {} in part {part} is to faces lying in the plane {}, which symmetry drops when it makes the part whole, so it would be lost; change faces off the plane",
                    metres3(&at),
                    plane_text(s)
                ),
                Some((at, false)) => format!("the change at {} in part {part} is within {} of {}, so symmetry would undo it; move it further from the plane", metres3(&at), snap_text(), plane_text(s)),
                None => format!(
                    "this changes only the {far} half of part {part}, which symmetry rebuilds from the {kept} half; edit the {kept} half, or keep '{}'",
                    if s.keep { "negative" } else { "positive" }
                ),
            };
            SohError::new(format!("{WHAT}: {text}")).into()
        };
        let old = r.was.parts.held(part).and_then(|p| editable(p));
        let halves = old.map(|m| halves_of(m, s));
        // The quick test: the kept group the same (in any order) and the far group not.
        let now_halves = halves_of(p, s);
        if let (Some(old), Some(b)) = (old, &halves) {
            if same_bytes_of((old, &b.kept), (p, &now_halves.kept)) && !same_bytes_of((old, &b.far), (p, &now_halves.far)) {
                return Err(far_only(old));
            }
        }
        // Seam corners the edits moved a little off the plane go back on it (SEAM_BACK_FT), as Blender's Mirror
        // modifier with Clipping holds them there.
        let back = match old.filter(|_| self.seam_back) {
            None => None,
            Some(old) => Some(seam_back(old, p, s, &head, &|q, away, why| {
                seam_sliver(
                    format!("{head}: the edits moved the seam corner at {} {} off the plane {}, and putting it back on the plane would {why}", metres3(q), metric(away), plane_text(s)),
                    format!("change the edits so that the seam corners of part {part} move less"),
                )
            })?),
        };
        let made = match symmetrize_with(back.as_ref().map_or(p, |b| &b.faces), s, &head, &name, r.total - triangles_of(p), true, old) {
            Ok(made) => made,
            Err(e) => {
                let (corner, away) = match &e {
                    Stop::Caught(c) => match &**c {
                        Caught::Sliver { corner, away_ft, .. } => (*corner, *away_ft),
                        _ => return Err(e),
                    },
                    _ => return Err(e),
                };
                let Some(old) = old else { return Err(e) };
                // Only when the part as it was could be made whole: then the edits made the sliver, not the plane.
                match symmetrize_with(old, s, &head, &name, 0.0, true, Some(old)) {
                    Ok(_) => {}
                    Err(x) if refused(&x) => return Err(e),
                    Err(x) => return Err(x),
                }
                // Edits other than deforms: the plane is live symmetry's, so what to try is the edit's own value or no symmetry.
                let corners = format!("change the edits so that the corners of part {part} near the plane stay on it or end further from it");
                return Err(seam_sliver(
                    format!(
                        "{head}: after these edits, making part {part} whole again would leave a sliver, a triangle too thin to keep, near the corner at {}, which is {} from the plane {}",
                        metres3(&corner),
                        metric(away),
                        plane_text(s)
                    ),
                    if self.seam_back { corners } else { format!("{}, or turn live symmetry off for this edit", self.change.as_ref().unwrap_or(&corners)) },
                ));
            }
        };
        // The test by effect: the edits changed the part, but its rebuild is the rebuild of the part as it was, so
        // whatever they did is lost to the rebuild (a far-half pull whose walls lie in the plane, say).
        // Making the old part whole is as much work again, so the usual edit, which put a point where there was none, is
        // told by that first.
        if let Some(old) = old.filter(|old| !has_new_point(old, &made.faces, s) && !same_bytes_of((old, &every(old)), (p, &every(p)))) {
            match symmetrize_with(old, s, &head, &name, 0.0, true, Some(old)) {
                Ok(x) if same_bytes_of((&x.faces, &every(&x.faces)), (&made.faces, &every(&made.faces))) => return Err(far_only(old)),
                Ok(_) => {}
                // The part as it was can't be made whole (open at the plane, say), so there is nothing to compare with.
                Err(e) if refused(&e) => {}
                Err(e) => return Err(e),
            }
        }
        // The far half as it was against the kept half mirrored, face by face with paint and glow, then UVs too; faces
        // crossing the plane against their own mirror images. UVs alone get their own note: a box's faces carry UVs
        // laid out the same way round on each side, so the far side's are rarely the kept side's mirrored.
        if let (Some(old), Some(b)) = (old, &halves) {
            if !(same_faces((old, &b.kept_only), (old, &b.far_only), Some(s), false) && same_faces((old, &b.crossing), (old, &b.crossing), Some(s), false)) {
                let note = format!("part {part}'s {far} half didn't match its {kept} half before this edit; it was rebuilt from the {kept} half");
                r.notes.push(note.clone());
                r.warnings.push(NoteWarning { note, short: format!("Part {part} rebuilt from its {kept} half"), parts: None });
            }
        }
        let far_now = halves_of(&made.faces, s).far_only;
        // The count leaves out UVs; faces whose only difference was their UVs are given as their own number.
        let count = |uv: bool| replaced_count((p, &now_halves.far_only), (&made.faces, &far_now), uv);
        let replaced = count(false);
        let uv_only = count(true) - replaced;
        if old.is_some() && uv_only > 0 {
            r.notes.push(format!("textures on part {part}'s {far} half now show mirrored, as on the {kept} half ({} had only their UVs changed)", plural(uv_only, "face")));
        }
        let faces = if replaced == 1 { "face" } else { "faces" };
        r.notes.push(format!("part {part}: the {far} half rebuilt from the {kept} half ({} faces), {replaced} far-half {faces} replaced", far_now.len()));
        if let Some(b) = back.filter(|b| b.count > 0) {
            let were = if b.count == 1 { "it was" } else { "they were" };
            r.notes.push(format!("part {part}: the edits moved {} off the plane {}, the farthest by {}; {were} put back on it", plural(b.count, "seam corner"), plane_text(s), metric(b.farthest)));
        }
        if made.snapped > 0.0 {
            r.notes.push(format!("part {part}: {} moved onto the plane (each was within {} of it)", plural(made.snapped as usize, "corner"), snap_text()));
        }
        r.notes.extend(made.notes);
        r.total += triangles_of(&made.faces) - triangles_of(p);
        r.steps.push((part, made.faces));
        Ok(())
    }
}

impl<'a> Rebuild<'a> {
    fn part(&self, id: PartId, role: &str) -> Result<&'a Arc<Mesh>, SohError> {
        let Some(p) = self.now.parts.held(id) else {
            return Err(SohError::new(match self.was.parts.held(id) {
                Some(_) => format!("{WHAT}: the edits removed part {id}, which symmetry was to rebuild"),
                None => format!("{WHAT}: there is no part {id} in this design for {role}"),
            }));
        };
        editable(p).ok_or_else(|| SohError::new(format!("{WHAT}: {} isn't a Hull or Mesh part; only a Hull or Mesh part can be kept symmetric", describe_part(p))))
    }
}

/// A linked part's twin: the mirror image of the part.
fn make_twin(l: &SymmetryLink, twin: PartId, r: &mut Rebuild<'_>) -> Result<(), Stop> {
    let (s, part) = (&l.s, l.part);
    let refuse = |text: String| -> Result<(), Stop> { Err(SohError::new(format!("{WHAT}: {text}")).into()) };
    let p = r.part(part, "the link")?;
    let t = r.part(twin, &format!("the twin of part {part}"))?;
    if let Some(at) = crossing_of(p, s) {
        return refuse(format!("part {part} crosses {} at {}; a twin needs a part on one side, so leave out twin to make it whole", plane_text(s), at3(&at)));
    }
    let old = |id: PartId| r.was.parts.held(id).and_then(|p| editable(p));
    if let (Some(a), Some(b)) = (old(part), old(twin)) {
        if same_bytes_of((a, &every(a)), (p, &every(p))) && !same_bytes_of((b, &every(b)), (t, &every(t))) {
            return refuse(format!("this changes only part {twin}, the twin of part {part}, which symmetry rebuilds as the mirror image of part {part}; edit part {part}"));
        }
        let same = |uv: bool| same_faces((a, &every(a)), (b, &every(b)), Some(s), uv);
        if !same(false) {
            let note = format!("part {twin} didn't match the mirror image of part {part} before this edit; it was rebuilt from part {part}");
            r.notes.push(note.clone());
            r.warnings.push(NoteWarning { note, short: format!("Part {twin} rebuilt from part {part}"), parts: None });
        } else if !same(true) {
            r.notes.push(format!("part {twin} had UVs of its own, not part {part}'s mirrored; they were rebuilt from part {part}"));
        }
    }
    let after = r.total - triangles_of(t) + triangles_of(p);
    if after > max_shape_triangles() {
        return Err(over_budget(&format!("{WHAT} (part {part})"), &format!("the twin would leave the design with {}", triangles_text(after)), None, None).into());
    }
    let mirrored = mirror(p, &s.axis, Some(s.at))?;
    let replaced = replaced_count((t, &every(t)), (&mirrored, &every(&mirrored)), true);
    r.notes.push(format!("part {twin}: rebuilt as the mirror image of part {part} across {} ({} faces), {replaced} faces replaced", plane_text(s), mirrored.faces()));
    r.total = after;
    r.steps.push((twin, mirrored));
    Ok(())
}

/// Runs edits on one linked copy, then carries each group's changed member to the others (api/index.ts linkedCommand,
/// companion/links.rs carry_linked).
///
/// With no group it makes several edits one: what lies or stands on the parts they move follows once, after all of them, and a part that one of them
/// moves itself doesn't follow another as well. Parts turned each about its own origin come so. (The TypeScript core refuses an empty list.)
#[derive(Clone)]
pub struct WithLinked {
    pub groups: Vec<LinkGroup>,
    pub edits: Vec<Edit>,
}

impl Op for WithLinked {
    fn label(&self) -> String {
        "Edit linked copies".to_owned()
    }

    fn moves_whole(&self) -> MovedWhole {
        moved_whole_by(&self.edits)
    }

    fn on_net(&self) -> OnNet<'_> {
        OnNet::Each { edits: &self.edits, alike: &[] }
    }

    fn run<'a>(&'a self, before: &'a State, cx: &mut Cx) -> Result<Made<'a>, SohError> {
        let (inner, motions) = cx.inside_wrapper(|cx| run_list(&self.edits, before, cx))?;
        let mut design = inner.state.design().clone();
        let mut told = inner.told;
        let carry = carry_linked(before.design(), &design, &self.groups, &moved_whole_by(&self.edits))?;
        if !carry.replace.is_empty() {
            let steps = carry.replace.into_iter().map(|x| -> Step<'_> { Box::new(move |d| replace_geometry(d, x.id, &x.faces, &ReplaceGeometryOpts::default())) });
            let done = in_turn(&design, steps)?;
            let total = design_triangle_count(&done.design)?;
            if total > max_shape_triangles() {
                let n = |x: f64| to_locale_en_us(x, 0, 3);
                return Err(SohError::new(format!(
                    "can't edit linked copies: with every linked copy changed the design would hold {} triangles, past Drydock's safety limit of {} (ten times what the game can hold); unlink some copies, or make a smaller change",
                    n(total),
                    n(max_shape_triangles())
                )));
            }
            design = done.design;
            told = merge_changes(&told, &ChangeEvent { notes: carry.notes, ..done.change });
        }
        let motions = wrapper_motions(&Wrap::Linked(&self.groups), before.design(), &design, motions)?;
        Ok(Made::new(design, told).after_edits(inner.state.companion().clone()).accounting_for(inner.removed_here).moving(motions))
    }
}

impl WithLinked {
    /// The op of the arguments a caller gave, its inner edits checked under the same budget.
    pub fn read(a: &mut Args, budget: &mut Budget) -> Result<WithLinked, SohError> {
        let refuse = |text: String| Err(SohError::new(format!("can't edit linked copies: {text}")));
        let given = match a.value(0)? {
            Some(Value::List(l)) => l,
            _ => return refuse("the groups must be a list of linked groups".into()),
        };
        let mut groups = vec![];
        for (i, g) in given.iter().enumerate() {
            if let Some(why) = link_group_problem(g) {
                return refuse(format!("group {}: {why}", i + 1));
            }
            groups.extend(read_link_group(g));
        }
        let mut seen = HashSet::new();
        if !groups.iter().flat_map(|g| &g.parts).all(|p| seen.insert(p.id)) {
            return refuse("a part is in two groups".into());
        }
        let edits = edits_of(a.value(1)?, "withLinked", ["can't edit linked copies: the edits must be a list of edits, at least one", "linked copy edits don't nest; list every group in one"])?;
        Ok(WithLinked { groups, edits: read_list(edits, budget)? })
    }
}

// ------------------------------------------------------------------ how a wrapper moved the points (api/index.ts)

/// Moves of points chained: a later move from where an earlier one ended carries that point on (the first such, of several).
fn chained(a: &[[Vec3; 2]], b: &[[Vec3; 2]]) -> Vec<[Vec3; 2]> {
    let near = |p: &Vec3, q: &Vec3| (0..3).all(|k| (p[k] - q[k]).abs() <= 1e-9);
    // The moves by the cell they end in. One that is carried on is put in its new cell too and left in its old one: what a
    // cell gives is tested by where the move ends now.
    let cell = |x: f64| (x / 1e-6).floor() as i64;
    let key = |c: [i64; 3]| c.iter().fold(0u64, |h, x| h.rotate_left(21).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ *x as u64);
    let mut ends: QuickMap<u64, Vec<u32>> = QuickMap::default();
    let mut out = a.to_vec();
    out.iter().enumerate().for_each(|(i, m)| ends.entry(key(m[1].map(cell))).or_default().push(i as u32));
    for m in b {
        // Twice the reach, for the rounding: nearly always one cell.
        let (lo, hi) = (m[0].map(|x| cell(x - 2e-9)), m[0].map(|x| cell(x + 2e-9)));
        let mut first: Option<u32> = None;
        for x in lo[0]..=hi[0] {
            for y in lo[1]..=hi[1] {
                for z in lo[2]..=hi[2] {
                    let here = ends.get(&key([x, y, z])).into_iter().flatten().copied().filter(|i| near(&out[*i as usize][1], &m[0]));
                    first = here.chain(first).min();
                }
            }
        }
        let i = first.unwrap_or(out.len() as u32);
        match out.get_mut(i as usize) {
            Some(on) => on[1] = m[1],
            None => out.push(*m),
        }
        ends.entry(key(m[1].map(cell))).or_default().push(i);
    }
    out
}

/// The mirror plane of each part (and twin) the links name.
fn symmetry_planes(links: &[SymmetryLink]) -> JsMap<u32, PinPlane> {
    let mut out = JsMap::new();
    for l in links {
        for id in std::iter::once(l.part).chain(l.twin) {
            out.set(u32::from(id.0), PinPlane { k: l.s.k as f64, at: l.s.at });
        }
    }
    out
}

enum Wrap<'a> {
    Symmetry(&'a [SymmetryLink]),
    Linked(&'a [LinkGroup]),
}

/// A wrapper's motions: its inner edits' (each part's chained; a part with a matrix and a move, or two matrices, is read
/// again), with withSymmetry's mirrored half (each moved point's mirror image moved to its moved point's mirror image,
/// on the part or its twin), and the surface read again for every other part the wrapper changed (a linked copy).
fn wrapper_motions(wrap: &Wrap<'_>, before: &Arc<Design>, after: &Arc<Design>, inner: Vec<HullMotion>) -> Result<Vec<HullMotion>, SohError> {
    let mut out: JsMap<PartId, HullMotion> = JsMap::new();
    for m in &inner {
        let part = m.part();
        let next = match (out.get(&part), m) {
            (None, m) => m.clone(),
            (Some(HullMotion::Moved { points: a, .. }), HullMotion::Moved { points: b, .. }) => HullMotion::Moved { part, points: chained(a, b) },
            _ => HullMotion::Reseat { part, points: None },
        };
        out.set(part, next);
    }
    match wrap {
        Wrap::Symmetry(links) => {
            for l in *links {
                let Some(HullMotion::Moved { points, .. }) = out.get(&l.part) else { continue };
                let off = points.iter().filter(|x| (x[0][l.s.k] - l.s.at).abs() > FUZZ).map(|x| x.map(|p| l.s.reflect(&p)));
                let part = l.twin.unwrap_or(l.part);
                let mut all = match out.get(&part) {
                    Some(HullMotion::Moved { points, .. }) => points.clone(),
                    _ => vec![],
                };
                all.extend(off);
                out.set(part, HullMotion::Moved { part, points: all });
            }
        }
        // The other members take the edited member's shape through their placements: each moved point taken there.
        Wrap::Linked(groups) => {
            for g in *groups {
                let moved = g.parts.iter().find_map(|x| match out.get(&x.id) {
                    Some(HullMotion::Moved { points, .. }) => Some((x, points.clone())),
                    _ => None,
                });
                let Some((src, moved)) = moved else { continue };
                for x in &g.parts {
                    if x.id != src.id && !out.has(&x.id) {
                        let rel = multiply(&x.matrix, &invert_affine(&src.matrix)?);
                        out.set(x.id, HullMotion::Moved { part: x.id, points: moved.iter().map(|m| m.map(|p| apply_point(&rel, &p))).collect() });
                    }
                }
            }
        }
    }
    // Every other part the wrapper changed (a linked copy given the edited member's new shape): each point by its place
    // when its faces are the same in number and shape, else the surface read again.
    let known = out.len();
    let mut all = motions_with_reseats(before, after, out.into_entries().map(|(_, m)| m).collect());
    for m in &mut all[known..] {
        *m = motion_by_points(&HullMotion::ByPlace { part: m.part(), reversed: false }, before, after);
    }
    if let Some(points) = wrapper_points(wrap, &inner)? {
        for m in &mut all {
            if let HullMotion::Reseat { part, points: p } = m {
                // Empty when every point merged lies on the half made again: its pins are still looked at, so one nothing
                // shows is named.
                *p = points.get(part).cloned().flatten();
            }
        }
    }
    Ok(all)
}

/// Where a wrapper's merges took the points of each part, for the UV pins on them; null when its inner edits hold no
/// merge. Several edits of a part are chained: a point goes on with each later one, and a point a later one names goes
/// from there too, so one place may have several (a corner that split). withSymmetry's far half goes as the kept one
/// mirrored, whatever the merge did there, with what ends within SNAP_FT of the plane on it, as the rebuild puts it; a
/// point of the plane, or less than SNAP_FT past it, goes both ways. withLinked's other members go as the member whose
/// shape they take. A part whose points can't be followed all the way (a bevel among its edits) has null.
fn wrapper_points(wrap: &Wrap<'_>, inner: &[HullMotion]) -> Result<Option<HashMap<PartId, Option<Vec<[Vec3; 2]>>>>, SohError> {
    if !inner.iter().any(|m| matches!(m, HullMotion::Reseat { points: Some(p), .. } if !p.is_empty())) {
        return Ok(None);
    }
    let mut out: HashMap<PartId, Option<Vec<[Vec3; 2]>>> = HashMap::new();
    for m in inner {
        let own = match m {
            HullMotion::Moved { points, .. } => Some(points),
            HullMotion::Reseat { points, .. } => points.as_ref(),
            _ => None,
        };
        let next = match (out.remove(&m.part()), own) {
            (None, own) => own.cloned(),
            (Some(Some(was)), Some(own)) => {
                let on = moved_map(&own.iter().map(|[from, to]| Moved { from: *from, to: *to }).collect::<Vec<_>>());
                Some(was.iter().map(|[a, b]| [*a, on(b).unwrap_or(*b)]).chain(own.iter().copied()).collect())
            }
            _ => None,
        };
        out.insert(m.part(), next);
    }
    match wrap {
        Wrap::Symmetry(links) => {
            for l in *links {
                let s = &l.s;
                let Some(Some(p)) = out.get(&l.part) else { continue };
                let mirrored = |x: &[Vec3; 2]| x.map(|p| s.reflect(&p));
                if let Some(twin) = l.twin {
                    let p = p.iter().map(mirrored).collect();
                    out.insert(twin, Some(p));
                    continue;
                }
                let onto = |q: &Vec3| if (q[s.k] - s.at).abs() <= SNAP_FT { s.across(q, s.at) } else { *q };
                let kept: Vec<[Vec3; 2]> = p.iter().filter(|x| s.side(&x[0]) > -SNAP_FT).map(|[a, b]| [*a, onto(b)]).collect();
                let mut all = kept.clone();
                all.extend(kept.iter().map(mirrored));
                // A point just past the plane has no mirror image of its own: where it went, both halves' corners came from it.
                all.extend(kept.iter().filter(|x| s.side(&x[0]) < -FUZZ).map(|[a, b]| [*a, s.reflect(b)]));
                out.insert(l.part, Some(all));
            }
        }
        Wrap::Linked(groups) => {
            for g in *groups {
                let Some(src) = g.parts.iter().find(|x| out.contains_key(&x.id)) else { continue };
                let p = out[&src.id].clone();
                for x in g.parts.iter().filter(|x| x.id != src.id) {
                    let rel = multiply(&x.matrix, &invert_affine(&src.matrix)?);
                    out.insert(x.id, p.as_ref().map(|p| p.iter().map(|m| m.map(|q| apply_point(&rel, &q))).collect()));
                }
            }
        }
    }
    Ok(Some(out))
}

#[cfg(test)]
mod chain_tests {
    use super::*;

    #[test]
    fn a_later_move_goes_on_from_the_first_that_ended_there() {
        // Each place 1e-9 of a cell's edge or on it, several ending in one, and moves that go on twice.
        let at = |i: u32, off: f64| [f64::from(i % 7) * 1e-6 + off, f64::from(i % 5), -f64::from(i % 3) * 0.1];
        let a: Vec<[Vec3; 2]> = (0..200).map(|i| [[f64::from(i); 3], at(i, 4e-10)]).collect();
        let b: Vec<[Vec3; 2]> = (0..300).map(|i| [at(i * 11, if i % 2 == 0 { -4e-10 } else { 1.2e-9 }), at(i * 13 + 1, 0.0)]).collect();
        let near = |p: &Vec3, q: &Vec3| (0..3).all(|k| (p[k] - q[k]).abs() <= 1e-9);
        let mut out = a.clone();
        for m in &b {
            match out.iter_mut().find(|x| near(&x[1], &m[0])) {
                Some(on) => on[1] = m[1],
                None => out.push(*m),
            }
        }
        assert!(out.len() < 500);
        assert_eq!(chained(&a, &b), out);
    }
}

#[cfg(test)]
mod seam_tests {
    use super::*;
    use crate::build::hull::elements::MeshElements;
    use crate::build::hull::kernel::{Corner, Poly, faces_from_corners};
    use crate::build::hull::select::EdgeRef;
    use crate::build::hull::shade::{MarkHow, mark_edges};
    use crate::geometry::normals::{SmoothNormalsOpts, smooth_normals};

    #[test]
    fn a_sharp_keel_stays_sharp_when_the_part_is_made_whole_after_an_edit() {
        let told = |e: SohError| -> Arc<Mesh> { panic!("{}", e.message) };
        let corner = |x: f64, y: f64| Corner { pos: [x, y, -0.2 * x.abs()], uv: [x, y], normal: [0.0, 0.0, 1.0], extra: vec![0] };
        let side = |x: f64| Poly { corners: vec![corner(x, 0.0), corner(x + 1.0, 0.0), corner(x + 1.0, 1.0), corner(x, 1.0)], attr: vec![0] };
        let roof = smooth_normals(&faces_from_corners(&[side(-1.0), side(0.0)], "test").unwrap_or_else(told), &SmoothNormalsOpts::default()).unwrap_or_else(told);
        let keel = MeshElements::Edges { edges: vec![EdgeRef::AB { a: [0.0; 3], b: [0.0, 1.0, 0.0] }] };
        let sharp = mark_edges(&roof, &keel, MarkHow::Sharp, "test").map(|r| r.0).unwrap_or_else(told);
        let s = Symmetry { axis: Axis::X, k: 0, at: 0.0, keep: true, sgn: 1.0, twin: None };
        // Every corner at the keel leans to its own side when it is sharp, and stands upright when it is smooth.
        for (now, was, lean) in [(&sharp, &roof, true), (&sharp, &sharp, true), (&roof, &sharp, false)] {
            let whole = symmetrize_with(now, &s, "test", "the part", 0.0, true, Some(was)).unwrap_or_else(|e| panic!("{}", SohError::from(e).message)).faces;
            let leans: Vec<bool> = whole.shape.pos.view().iter().zip(whole.nrm.view().iter()).filter(|x| x.0[0] == 0.0).map(|x| x.1[0].abs() > 0.1).collect();
            assert!(!leans.is_empty() && leans.iter().all(|l| *l == lean));
        }
    }
}
