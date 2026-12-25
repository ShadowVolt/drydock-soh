// SPDX-License-Identifier: MIT
//! Surface plates, part 1 (build/hull/plate-patch.ts): where a plate sits on its host. A plate's outline is drawn in a
//! frame's (u, v) and projected along -(u × v) onto the host's skin; so is its top's outline, the same outline inset by the
//! chamfer. Each host triangle facing the projection is clipped to each outline in the frame's 2D, and each piece is lifted
//! back onto its triangle. The two outlines share one list of ring parameters (outline edge, fraction), gathered from both
//! outlines' crossings of the host's edges, so the outline ring on the skin and the inset ring have the same points, and
//! each step of either ring lies within one host triangle. plates.rs builds the plate's closed shell from this patch.
//!
//! The host is never changed, so the plate's rings give way: in the frame's 2D, a ring corner within SNAP_FT of a host
//! corner or edge moves onto it, and a host corner within SNAP_FT of a ring edge becomes a point of the ring, which then
//! bends through it; each move of more than FUZZ is counted (`Patch::moved`). Two crossings of one ring under SNAP_FT apart
//! (where the host's own triangles are narrow) are kept as two points: the step between them lies within one host triangle,
//! and no single point could stand for both without moving the ring further than SNAP_FT. What is still refused: a crossing
//! so shallow that it would leave a sliver. Every point is computed once, by what made it (a host corner, a crossing of a
//! host edge, a point of an outline), so pieces on two sides of a host edge hold the same numbers there.

#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::build::hull::arrange::{ekey, EdgeKey};
use crate::build::hull::frames::{on_frame, point_text, Frame};
use crate::build::hull::kernel::{bary_corner, check_closed_solid, edge_uses, inside2, lerp_corner, snap_text, Corner, HullMesh, SNAP_FT};
use crate::build::hull::profiles::{js_text, metres, offset_profile, profile_of, read_finite, read_profile, ProfileSpec, ProfileSpecRoundedRect};
use crate::build::hull::refusal::{Caught, Stop};
use crate::build::shapes::{cross2, MIN_EDGE_FT};
use crate::format::errors::SohError;
use crate::geometry::rasterise::FUZZ;
use crate::given::OneOrFour;
use crate::js::jsmath::{self, hypot2};
use crate::js::jsnum::{js_max, js_min, to_fixed, to_js_string};
use crate::js::map::JsMap;
use crate::mesh::{Mesh, MeshBuilder};
use crate::model::args::FromValue;
use crate::model::names::{by_fields, check_names};
use crate::planned::Makers;
use crate::vec3::{cross, dot, length, sub, unit_div_or_x, Vec2, Vec3};
use crate::wire::Value;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::f64::consts::PI;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// A raised plate on a host's skin. `outline` is in the frame's (u, v) and is projected along -(u × v) onto the host. `lift` is the plate's height above the skin, `sink` how deep its base goes below it (`lift` when left out). A `plate` (when left out) has walls rising at `chamfer_deg` (45 when left out, up to 90 for upright walls) to a top inset by lift / tan(chamferDeg); a `block` has upright walls to lift - chamfer and a top chamfer of `chamfer` (lift / 4 when left out), so its top is inset by `chamfer`. Feet and degrees.
#[derive(Clone)]
pub struct PlateSpec {
    pub outline: ProfileSpec,
    pub frame: Frame,
    pub lift: f64,
    pub sink: Option<f64>,
    pub chamfer_deg: Option<f64>,
    pub chamfer: Option<f64>,
    pub kind: Option<PlateKind>,
}

named! {
    /// Whether a raised plate's walls slope or stand upright.
    pub enum PlateKind {
        Plate = "plate",
        Block = "block",
    }
}

/// A plate's sizes with the defaults filled in, in feet: how far the top is inset from the outline.
#[derive(Clone)]
pub struct PlateSizes {
    pub kind: PlateKind,
    pub lift: f64,
    pub sink: f64,
    /// For a plate, lift / tan(chamferDeg); for a block, its top chamfer.
    pub inset: f64,
    /// A block's top chamfer, 0 for a plate.
    pub chamfer: f64,
    pub chamfer_deg: f64,
}

/// Where a plate meets its host. `params` is one list of (outline edge, fraction), sorted; `outline[k]` and `inset[k]` are where param k falls on the outline or the inset outline on the skin, with the host's interpolated normal there. Every param is a corner of the pieces it touches, so the rings and the pieces share points, and a ring step from param k to k + 1 lies within one host triangle. A step on one ring may have no length (params k and k + 1 give the same point on that ring, where the other ring meets a host edge within MATCH_FT of that point), never on both rings at once, so the wall there is a triangle.
pub struct Patch {
    /// The host under the outline.
    pub skin: Vec<PatchSkin>,
    /// The host under the inset (top) outline.
    pub inset_skin: Vec<PatchSkin>,
    pub params: Vec<PatchParam>,
    pub outline: Vec<PatchRing>,
    pub inset: Vec<PatchRing>,
    /// The ring points moved (by under SNAP_FT, more than FUZZ) onto a host corner or edge, for the edit's notes.
    pub moved: f64,
}

/// A piece within host triangle `tri` (an index into the host's `tris`), corners counter-clockwise seen from outside with the host's UV, normal and trailer there.
#[derive(Clone)]
pub struct PatchSkin {
    pub tri: u32,
    pub corners: Vec<Corner>,
}

#[derive(Clone)]
pub struct PatchParam {
    pub edge: u32,
    pub t: f64,
}

#[derive(Clone)]
pub struct PatchRing {
    pub pos: Vec3,
    pub normal: Vec3,
}

/// How far from unit length, or from square, a frame's axes may be..
const AXIS_TOL: f64 = 1e-9;
/// How far past a host triangle's edge (in its weights) a point may lie and still count as in it..
const IN_TRI: f64 = 1e-9;
/// The sine of the shallowest crossing of a host edge that is always kept (about 5.7 degrees); see `wedges`..
const SHALLOW_SIN: f64 = 0.1;
/// How close two params, or a placed ring point and its neighbor, may come before they are made one: a step shorter than this beside a long one leaves a sliver once the pieces are cut into triangles..
pub const MATCH_FT: f64 = 5.0 * SNAP_FT;
/// How far past a silhouette edge the probe for a surface behind it goes, in feet..
const PROBE_FT: f64 = 10.0 * FUZZ;
/// Metres per foot, for lengths shown in messages..
const FT_TO_M: f64 = 0.3048;

fn no(what: &str, text: String) -> SohError {
    SohError::new(format!("{what}: {text}"))
}

fn finite(what: &str, label: &str, x: f64) -> Result<f64, SohError> {
    read_finite(what, label, Some(&Value::Num(x))).map(|x| x + 0.0)
}

fn read_vec3(what: &str, label: &str, v: Option<&Value>) -> Result<Vec3, SohError> {
    let label = format!("the frame's {label}");
    match v {
        Some(Value::List(l)) if l.len() == 3 => {
            let mut out = [0.0; 3];
            for (o, x) in out.iter_mut().zip(l) {
                *o = read_finite(what, &label, Some(x))? + 0.0;
            }
            Ok(out)
        }
        _ => Err(no(what, format!("{label} must be [x, y, z]"))),
    }
}

/// `place` begins the refusal: "can't add plates to part 5".
impl FromValue for PlateSpec {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        let v = &*by_fields(v);
        let Value::Obj(o) = v else { return Err(no(place, "a plate is { outline, frame, lift, ... }".into())) };
        check_names(o, &["outline", "frame", "lift", "sink", "chamferDeg", "chamfer", "kind"], "the plate", place, &[], None)?;
        let given = |k: &str| o.get(k).filter(|v| **v != Value::Undef);
        let kind = match given("kind") {
            None | Some(Value::Null) => None,
            Some(Value::Str(s)) if PlateKind::from_name(s).is_some() => PlateKind::from_name(s),
            v => return Err(no(place, format!("the plate's kind must be 'plate' or 'block', got {}", js_text(v)))),
        };
        let number = |k: &str, label: &str| given(k).map(|v| read_finite(place, label, Some(v))).transpose();
        let lift = read_finite(place, "the lift", o.get("lift"))?;
        check_lift(lift, place)?;
        let sink = number("sink", "the sink")?;
        check_sink(sink.unwrap_or(lift), place)?;
        // The one that isn't this kind's is refused for being there, whatever it holds.
        let block = kind == Some(PlateKind::Block);
        if given(if block { "chamferDeg" } else { "chamfer" }).is_some() {
            return Err(wrong_chamfer(block, place));
        }
        let (chamfer_deg, chamfer) = (number("chamferDeg", "chamferDeg")?, number("chamfer", "the chamfer")?);
        let f = o.get("frame").map(by_fields);
        let Some(Value::Obj(f)) = f.as_deref() else { return Err(no(place, "the plate needs a frame { origin, u, v }".into())) };
        check_names(f, &["origin", "u", "v"], "the frame", place, &[], None)?;
        let frame = Frame { origin: read_vec3(place, "origin", f.get("origin"))?, u: read_vec3(place, "u", f.get("u"))?, v: read_vec3(place, "v", f.get("v"))? };
        let outline = read_profile(given("outline"), place)?;
        Ok(PlateSpec { outline, frame, lift, sink, chamfer_deg, chamfer, kind })
    }
}

fn check_lift(lift: f64, what: &str) -> Result<(), SohError> {
    if lift > 0.0 { Ok(()) } else { Err(no(what, format!("the lift must be above 0, got {}", to_js_string(lift)))) }
}

fn check_sink(sink: f64, what: &str) -> Result<(), SohError> {
    if sink > 0.0 { Ok(()) } else { Err(no(what, format!("the sink must be above 0, got {}", to_js_string(sink)))) }
}

fn wrong_chamfer(block: bool, what: &str) -> SohError {
    let text = if block { "a block takes chamfer, not chamferDeg (its walls stand upright)" } else { "a plate takes chamferDeg, not chamfer (chamfer is a block's)" };
    no(what, text.into())
}

/// The checked frame, -0 made 0: u and v unit and square to each other.
fn check_frame(what: &str, f: &Frame) -> Result<Frame, SohError> {
    let clean = |label: &str, p: &Vec3| -> Result<Vec3, SohError> {
        let label = format!("the frame's {label}");
        Ok([finite(what, &label, p[0])?, finite(what, &label, p[1])?, finite(what, &label, p[2])?])
    };
    let frame = Frame { origin: clean("origin", &f.origin)?, u: clean("u", &f.u)?, v: clean("v", &f.v)? };
    if (length(&frame.u) - 1.0).abs() > AXIS_TOL || (length(&frame.v) - 1.0).abs() > AXIS_TOL || dot(&frame.u, &frame.v).abs() > AXIS_TOL {
        return Err(no(what, "the frame's u and v must be unit length and square to each other".into()));
    }
    Ok(frame)
}

/// The sizes of `plate` with its defaults (sink = lift, 45 degrees, a block's chamfer lift / 4), checked.
pub fn plate_sizes(plate: &PlateSpec, what: &str) -> Result<PlateSizes, SohError> {
    let kind = plate.kind.unwrap_or(PlateKind::Plate);
    let lift = finite(what, "the lift", plate.lift)?;
    check_lift(lift, what)?;
    let sink = plate.sink.map_or(Ok(lift), |x| finite(what, "the sink", x))?;
    check_sink(sink, what)?;
    if kind == PlateKind::Plate {
        if plate.chamfer.is_some() {
            return Err(wrong_chamfer(false, what));
        }
        let deg = plate.chamfer_deg.map_or(Ok(45.0), |x| finite(what, "chamferDeg", x))?;
        if !(deg > 0.0 && deg <= 90.0) {
            return Err(no(what, format!("chamferDeg must be above 0 and at most 90, got {}", to_js_string(deg))));
        }
        // 45 and 90 exactly, so the common cases don't carry tan's rounding.
        let inset = if deg == 45.0 { lift } else if deg == 90.0 { 0.0 } else { lift / jsmath::tan((deg * PI) / 180.0) };
        return Ok(PlateSizes { kind, lift, sink, inset, chamfer: 0.0, chamfer_deg: deg });
    }
    if plate.chamfer_deg.is_some() {
        return Err(wrong_chamfer(true, what));
    }
    let chamfer = plate.chamfer.map_or(Ok(lift / 4.0), |x| finite(what, "the chamfer", x))?;
    if !(chamfer >= 0.0 && chamfer < lift) {
        return Err(no(what, format!("the chamfer must be at least 0 and under the lift ({} ft), got {}", to_js_string(lift), to_js_string(chamfer))));
    }
    Ok(PlateSizes { kind, lift, sink, inset: chamfer, chamfer, chamfer_deg: 45.0 })
}

// ------------------------------------------------------------------ the inset outline

/// What to change for a top that won't fit, by the plate's kind.
fn less_inset(sizes: &PlateSizes) -> &'static str {
    if sizes.kind == PlateKind::Block { "chamfer" } else { "a steeper chamferDeg" }
}

/// "use a smaller lift or chamfer" (a block), or chamferDeg (a plate).
fn smaller(sizes: &PlateSizes) -> String {
    format!("use a smaller lift or {}", less_inset(sizes))
}

/// Refuses an arc only just larger than the inset (its inset steps would be under SNAP_FT), naming the corner radius.
fn tight_corners(radii: &[f64; 4], seg: f64, sizes: &PlateSizes, what: &str) -> Result<(), SohError> {
    if !(seg >= 1.0) {
        return Ok(());
    }
    let d = sizes.inset;
    // An arc of `seg` chords insets to chords 2 r sin(h) - 2 d tan(h) long (h a quarter turn over 2 seg, the half
    // turn at each chord's ends; a lone chord turns h / 2 from each side); they must be at least SNAP_FT for the
    // ring to keep them.
    let h = PI / (4.0 * seg);
    let need = (SNAP_FT / 2.0 + d * jsmath::tan(if seg > 1.0 { h } else { h / 2.0 })) / jsmath::sin(h);
    let tight = radii.iter().copied().filter(|x| *x > d && *x < need).fold(f64::INFINITY, js_min);
    if tight == f64::INFINITY {
        return Ok(());
    }
    let up = metres((need * FT_TO_M * 1000.0 - 1e-9).ceil() / 1000.0 / FT_TO_M);
    Err(no(
        what,
        format!(
            "the plate's top can't keep its rounded corners: the outline's corners are rounded by {}, only just more than the {} inset. Use a corner radius of at least {up} (or at most {}, for a sharp top corner), or a smaller lift or {}.",
            metres(tight),
            metres(d),
            metres(d),
            less_inset(sizes)
        ),
    ))
}

/// A point by its numbers, to find that very point; -0 is 0.
fn key2(p: &Vec2) -> [u64; 2] {
    p.map(|x| (x + 0.0).to_bits())
}

/// The top's outline: `outline` (the points of `spec`) inset by sizes.inset, one point for each of the outline's. A rounded corner (roundedRect) whose radius is at most the inset has no arc left once inset, so it insets to a sharp corner: every point of its arc goes to that one corner, where the straight sides either side, inset, meet. The ring then has steps of no length there, which plate_patch keeps as one point. Refuses a top that would vanish, and an arc only just larger than the inset.
fn inset_outline(spec: &ProfileSpec, outline: &[Vec2], sizes: &PlateSizes, what: &str) -> Result<Vec<Vec2>, SohError> {
    let d = sizes.inset;
    let inset = |line: &[Vec2]| {
        offset_profile(line, -d).map_err(|e| {
            let said = e.message.as_str();
            let why = said.strip_prefix("offsetProfile: the profile is ").map_or(said.to_owned(), |x| format!("the outline is {x}"));
            let why = why.strip_suffix(". Inset by less.").unwrap_or(&why);
            no(what, format!("the plate's top would vanish: {why}. Use a smaller lift or {}.", less_inset(sizes)))
        })
    };
    let ProfileSpec::RoundedRect { rounded_rect: rr } = spec else { return inset(outline) };
    let (a, b) = (rr.width / 2.0, rr.height / 2.0);
    let radii = match rr.radius {
        OneOrFour::One(x) => [x; 4],
        OneOrFour::Four(r) => r,
    };
    // An arc only just larger than the inset would vanish, or leave the top's corners under SNAP_FT apart.
    tight_corners(&radii, rr.segments.unwrap_or(4.0), sizes, what)?;
    let is_sharp = |c: usize| radii[c] > 0.0 && radii[c] <= d;
    if !(0..4).any(is_sharp) {
        return inset(outline);
    }
    // The outline with those corners sharp, inset; each outline point then takes its own point's inset, or, on a sharp
    // corner's arc, that corner's.
    let r = [0, 1, 2, 3].map(|c| if is_sharp(c) { 0.0 } else { radii[c] });
    let sharp_line = profile_of(&ProfileSpec::RoundedRect { rounded_rect: ProfileSpecRoundedRect { radius: OneOrFour::Four(r), ..rr.clone() } }, what)?;
    let sharp_inset = inset(&sharp_line)?;
    let index: HashMap<[u64; 2], usize> = sharp_line.iter().enumerate().map(|(i, p)| (key2(p), i)).collect();
    let mut out = vec![];
    for p in outline {
        let mut i = index.get(&key2(p));
        for c in (0..4).filter(|c| is_sharp(*c)) {
            if i.is_some() {
                break;
            }
            let [sx, sy] = [[1.0, 1.0], [-1.0, 1.0], [-1.0, -1.0], [1.0, -1.0]][c];
            let rc = radii[c];
            let (cx, cy) = (sx * (a - rc), sy * (b - rc));
            if (p[0] - cx) * sx >= -1e-12 && (p[1] - cy) * sy >= -1e-12 && (hypot2(p[0] - cx, p[1] - cy) - rc).abs() <= 1e-9 {
                i = index.get(&key2(&[sx * a, sy * b]));
            }
        }
        // Not expected (every point of a roundedRect is on a side or an arc); the plain inset then refuses as before.
        let Some(i) = i else { return inset(outline) };
        out.push(sharp_inset[*i]);
    }
    Ok(out)
}

// ------------------------------------------------------------------ the patch

/// A host triangle facing the projection: corners counter-clockwise seen from outside, in 2D and as corners.
struct Cand {
    tri: u32,
    ids: [u32; 3],
    q: [Vec2; 3],
    c: [Corner; 3],
    /// Twice its 2D area, above 0.
    a2: f64,
}

/// What made a point of a ring. Within one ring, two points with one key are one point.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Key {
    /// A host corner.
    Host(u32),
    /// A corner of the outline.
    Corner(u32),
    /// Where an edge of the outline crosses a host edge.
    Cross(u32, EdgeKey),
    /// Placed for one of the params.
    Placed(u32),
}

/// Where a point of a ring lies: on a host corner, on a host edge (its corner ids, lower first, and the fraction from the lower), or inside one host triangle.
#[derive(Clone, Copy)]
enum On {
    Host(u32),
    Edge(EdgeKey, f64),
    Free,
}

#[derive(Clone, Copy)]
struct Node {
    key: Key,
    p2: Vec2,
    on: On,
}

/// An event on a ring's edge: a corner of the outline (both rings), or a node of one ring.
#[derive(Clone, Copy)]
struct Ev {
    edge: usize,
    t: f64,
    o: Option<Node>,
    i: Option<Node>,
}

/// Which ring: the outline's, or the inset's (the plate's top edge).
#[derive(Clone, Copy, PartialEq)]
enum Tag {
    O,
    I,
}

impl Tag {
    fn name(self) -> &'static str {
        if self == Tag::O { "the outline" } else { "the plate's top edge" }
    }

    fn fix(self) -> &'static str {
        if self == Tag::O { "move the outline about 6 mm" } else { "move the outline about 6 mm, or change the chamfer" }
    }

    fn event(self, edge: usize, t: f64, node: Node) -> Ev {
        if self == Tag::O { Ev { edge, t, o: Some(node), i: None } } else { Ev { edge, t, o: None, i: Some(node) } }
    }
}

/// A ring's points on each host edge, with their fractions along it.
type OnEdge = HashMap<EdgeKey, Vec<(f64, Node)>>;

fn lerp2(a: &Vec2, b: &Vec2, t: f64) -> Vec2 {
    [a[0] * (1.0 - t) + b[0] * t, a[1] * (1.0 - t) + b[1] * t]
}

fn dist2(a: &Vec2, b: &Vec2) -> f64 {
    hypot2(a[0] - b[0], a[1] - b[1])
}

fn lerp3(a: &Vec3, b: &Vec3, s: f64) -> Vec3 {
    [0, 1, 2].map(|k| a[k] * (1.0 - s) + b[k] * s)
}

/// The distance from p to segment a-b and the fraction along it of the closest point.
fn seg_dist(p: &Vec2, a: &Vec2, b: &Vec2) -> (f64, f64) {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l2 = dx * dx + dy * dy;
    let t = if l2 > 0.0 { ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2 } else { 0.0 };
    let t = crate::vec3::clamp01(t);
    (dist2(p, &[a[0] + t * dx, a[1] + t * dy]), t)
}

/// The refusal for points `a` and `b` of the outline, or of its inset top edge (`top`), `gap` feet apart, before the host is looked at: no move of the outline changes that, so "move the outline" is never said for it.
fn close_points(what: &str, a: usize, b: usize, gap: f64, top: bool, sizes: &PlateSizes) -> Stop {
    let apart = format!("{} mm apart, under the {} two points of a plate's edge need between them", to_fixed(gap * FT_TO_M * 1000.0, 1), snap_text());
    let (head, advice) = if top {
        (format!("{what}: the plate's top edge is the outline inset by {}, and its points {a} and {b} are {apart}", metres(sizes.inset)), "use a smaller chamfer, or an outline with larger or fewer-stepped corners")
    } else {
        (format!("{what}: the outline's own points {a} and {b} are {apart}"), "space the outline's points further apart")
    };
    Caught::CloseOutline { said: SohError::new(format!("{head}; {advice}")), head, advice: advice.to_owned(), a: a as u32, b: b as u32, top }.into()
}

/// The faces of a mesh as tri faces, for the closed-solid check.
fn mesh_tri_faces(m: &HullMesh) -> Arc<Mesh> {
    let mut b = MeshBuilder::new(m.tris.len(), m.tris.len());
    for t in &m.tris {
        for (v, c) in t.v.iter().zip(&t.c) {
            b.corner(m.pos[*v as usize], c.normal, c.uv, &c.extra);
        }
        b.face(1, &t.attr, &[], None);
    }
    b.finish(None)
}

/// Refuses a host that isn't a closed solid (check_closed_solid). An edit with many plates asks once, not once a plate.
pub fn check_host_closed(host: &HullMesh, what: &str) -> Result<(), SohError> {
    check_closed_solid(what, &mesh_tri_faces(host), "the host")
}

/// The host as the projection sees it: its facing triangles under the outline, their edges and corners.
struct Seen<'a> {
    what: &'a str,
    frame: Frame,
    nrm: Vec3,
    pos: &'a [Vec3],
    cands: Vec<Cand>,
    /// Each edge's candidates, in the order met.
    edges: JsMap<EdgeKey, Vec<u32>>,
    corners: JsMap<u32, Vec2>,
    hidden: RefCell<HashMap<u32, bool>>,
}

impl Seen<'_> {
    fn no(&self, text: String) -> SohError {
        no(self.what, text)
    }

    /// A 2D point's place on the frame, for a message.
    fn text2(&self, p: &Vec2) -> String {
        point_text(&on_frame(&self.frame, p))
    }

    fn corner2(&self, id: u32) -> &Vec2 {
        self.corners.get(&id).expect("a corner under the outline")
    }

    fn point_in(&self, c: &Cand, p: &Vec2) -> Vec3 {
        [cross2(&c.q[1], &c.q[2], p) / c.a2, cross2(&c.q[2], &c.q[0], p) / c.a2, cross2(&c.q[0], &c.q[1], p) / c.a2]
    }

    /// Where 2D point p falls on candidate c's plane, projected along -(u × v) from the frame.
    fn lift(&self, c: &Cand, p: &Vec2) -> Vec3 {
        let f = on_frame(&self.frame, p);
        let p0 = &c.c[0].pos;
        let n = cross(&sub(&c.c[1].pos, p0), &sub(&c.c[2].pos, p0));
        let h = dot(&sub(&f, p0), &n) / dot(&self.nrm, &n);
        [0, 1, 2].map(|k| f[k] - self.nrm[k] * h + 0.0)
    }

    fn holders<'b>(&'b self, p: &'b Vec2) -> impl Iterator<Item = usize> + 'b {
        self.cands.iter().enumerate().filter(|(_, c)| self.point_in(c, p).iter().all(|w| *w >= -IN_TRI)).map(|x| x.0)
    }

    fn height(&self, p3: &Vec3) -> f64 {
        dot(&sub(p3, &self.frame.origin), &self.nrm)
    }

    /// Whether a point of the host at 2D point p and height h (along u × v) is hidden: another facing triangle holds p more than SNAP_FT nearer the frame. The patch works on the nearest layer along the projection only; a layer wholly hidden behind it (a pod under the body's top) is never snapped to, crossed or clipped.
    fn hidden_at(&self, p: &Vec2, h: f64) -> bool {
        self.holders(p).any(|ci| self.height(&self.lift(&self.cands[ci], p)) > h + SNAP_FT)
    }

    fn corner_hidden(&self, id: u32, p2: &Vec2) -> bool {
        if let Some(x) = self.hidden.borrow().get(&id) {
            return *x;
        }
        let x = self.hidden_at(p2, self.height(&self.pos[id as usize]));
        self.hidden.borrow_mut().insert(id, x);
        x
    }

    fn edge2(&self, e: &EdgeKey, s: f64) -> Vec2 {
        lerp2(self.corner2(e.0), self.corner2(e.1), s)
    }

    fn edge3(&self, e: &EdgeKey, s: f64) -> Vec3 {
        lerp3(&self.pos[e.0 as usize], &self.pos[e.1 as usize], s)
    }

    /// Whether the place `s` along a host edge is hidden, at 2D point `p`.
    fn edge_hidden(&self, p: &Vec2, e: &EdgeKey, s: f64) -> bool {
        self.hidden_at(p, self.height(&self.edge3(e, s)))
    }

    /// The host edges a node lies on.
    fn edges_on(&self, x: &Node) -> Vec<EdgeKey> {
        match x.on {
            On::Edge(e, _) => vec![e],
            On::Host(id) => self.edges.keys().copied().filter(|e| e.0 == id || e.1 == id).collect(),
            On::Free => vec![],
        }
    }

    /// The host edge both nodes lie on.
    fn common_edge(&self, a: &Node, b: &Node) -> Option<EdgeKey> {
        let bs = self.edges_on(b);
        self.edges_on(a).into_iter().find(|k| bs.contains(k))
    }
}

/// Node x's fraction along host edge `e` (a host corner at its end, 0 or 1).
fn along_edge(x: &Node, e: &EdgeKey) -> f64 {
    match x.on {
        On::Edge(_, s) => s,
        On::Host(id) if e.0 == id => 0.0,
        _ => 1.0,
    }
}

/// The host triangles facing the projection whose 2D box meets the outline's, and which of all its triangles face it.
fn seen_of<'a>(host: &'a HullMesh, frame: Frame, outline: &[Vec2], what: &'a str) -> (Seen<'a>, Vec<bool>) {
    let nrm = cross(&frame.u, &frame.v);
    let to2 = |p: &Vec3| {
        let d = sub(p, &frame.origin);
        [dot(&d, &frame.u) + 0.0, dot(&d, &frame.v) + 0.0]
    };
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for p in outline {
        lo = [js_min(lo[0], p[0]), js_min(lo[1], p[1])];
        hi = [js_max(hi[0], p[0]), js_max(hi[1], p[1])];
    }
    let pad = 2.0 * SNAP_FT;
    let mut facing = Vec::with_capacity(host.tris.len());
    let mut cands: Vec<Cand> = vec![];
    for (ti, t) in host.tris.iter().enumerate() {
        // Stored clockwise seen from outside: corners 0, 2, 1 run counter-clockwise.
        let order = [0, 2, 1];
        let ids = order.map(|k| t.v[k]);
        let p = ids.map(|i| host.pos[i as usize]);
        let n = cross(&sub(&p[1], &p[0]), &sub(&p[2], &p[0]));
        let f = length(&n) > 0.0 && dot(&n, &nrm) > 1e-9 * length(&n);
        facing.push(f);
        if !f {
            continue;
        }
        let q = p.map(|p| to2(&p));
        let beside = |k: usize| js_max(js_max(q[0][k], q[1][k]), q[2][k]) < lo[k] - pad || js_min(js_min(q[0][k], q[1][k]), q[2][k]) > hi[k] + pad;
        let a2 = cross2(&q[0], &q[1], &q[2]);
        if beside(0) || beside(1) || !(a2 > 0.0) {
            continue;
        }
        let c = [0, 1, 2].map(|x| Corner { pos: p[x], ..t.c[order[x]].clone() });
        cands.push(Cand { tri: ti as u32, ids, q, c, a2 });
    }
    let mut edges: JsMap<EdgeKey, Vec<u32>> = JsMap::new();
    let mut corners = JsMap::new();
    for (ci, c) in cands.iter().enumerate() {
        for k in 0..3 {
            corners.set(c.ids[k], c.q[k]);
            edges.get_or_set(ekey(c.ids[k], c.ids[(k + 1) % 3]), Vec::new).push(ci as u32);
        }
    }
    (Seen { what, frame, nrm, pos: &host.pos, cands, edges, corners, hidden: RefCell::default() }, facing)
}

/// One ring as moved, its events (its corners, one per edge at t = 0, its points on host corners and its crossings of host edges) and its points on each host edge.
struct RingEvents {
    ring: Vec<Vec2>,
    evs: Vec<Ev>,
    on_edge: OnEdge,
    moved: f64,
}

/// The nodes and events of one ring. The plate is a shell of its own and the host is never changed, so the ring is what gives way: a ring corner within SNAP_FT of a host corner moves onto it, else one within SNAP_FT of a host edge moves onto that edge; then a host corner within SNAP_FT of a ring edge becomes a point of the ring there (the ring bends through it). Each move of more than FUZZ is counted.
fn ring_events(s: &Seen<'_>, given: &[Vec2], tag: Tag, sizes: &PlateSizes) -> Result<RingEvents, Stop> {
    let n = given.len();
    let (name, fix) = (tag.name(), tag.fix());
    let mut ring = given.to_vec();
    let mut moved = 0.0;
    let mut vertex_host: Vec<Option<u32>> = vec![None; n];
    let mut vertex_edge: Vec<Option<(EdgeKey, f64)>> = vec![None; n];
    let mut host_on: HashMap<u32, usize> = HashMap::new();
    let mut evs: Vec<Ev> = vec![];
    let mut on_edge: OnEdge = HashMap::new();
    // A run of equal corners (a rounded corner inset to a sharp one, inset_outline) is one point: rep[j] is the run's
    // first corner, which alone is snapped and becomes a node; the others share that node.
    let mut rep: Vec<usize> = (0..n).collect();
    for j in 1..n {
        if given[j] == given[j - 1] {
            rep[j] = rep[j - 1];
        }
    }
    for j in (1..n).rev() {
        if rep[j] == 0 || given[j] != given[0] {
            break;
        }
        let was = rep[j];
        rep[j..].iter_mut().take_while(|r| **r == was).for_each(|r| *r = 0);
    }
    let firsts: Vec<usize> = (0..n).filter(|j| rep[*j] == *j).collect();
    let pairs = || firsts.iter().enumerate().flat_map(|(x, j)| firsts[..x].iter().map(move |k| (*j, *k)));
    // The ring's own spacing, before the host moves anything: two of its points under SNAP_FT apart stay that close
    // wherever the outline is put.
    for (j, k) in pairs() {
        let gap = dist2(&given[j], &given[k]);
        if gap < SNAP_FT {
            return Err(close_points(s.what, k, j, gap, tag == Tag::I, sizes));
        }
    }
    // Ring corners onto host corners, else onto host edges.
    for &j in &firsts {
        let p = ring[j];
        let mut near = (SNAP_FT, None);
        for (id, h) in s.corners.iter() {
            let d = dist2(&p, h);
            if d < near.0 && !s.corner_hidden(*id, h) {
                near = (d, Some(*id));
            }
        }
        if let (d, Some(id)) = near {
            vertex_host[j] = Some(id);
            ring[j] = *s.corner2(id);
            if d > FUZZ {
                moved += 1.0;
            }
            continue;
        }
        let mut edge = (SNAP_FT, None);
        for e in s.edges.keys() {
            let (d, t) = seg_dist(&p, s.corner2(e.0), s.corner2(e.1));
            if d < edge.0 && !s.edge_hidden(&s.edge2(e, t), e, t) {
                edge = (d, Some((*e, t)));
            }
        }
        if let (d, Some((e, t))) = edge {
            vertex_edge[j] = Some((e, t));
            ring[j] = s.edge2(&e, t);
            if d > FUZZ {
                moved += 1.0;
            }
        }
    }
    for j in 0..n {
        let r = rep[j];
        (ring[j], vertex_host[j], vertex_edge[j]) = (ring[r], vertex_host[r], vertex_edge[r]);
    }
    if let Some((j, _)) = pairs().find(|(j, k)| dist2(&ring[*j], &ring[*k]) < SNAP_FT) {
        return Err(s.no(format!("{name} has two corners under {} apart on the host at {}; {fix}", snap_text(), s.text2(&ring[j]))).into());
    }
    // Host corners near ring edges: points of the ring.
    let taken: HashSet<u32> = vertex_host.iter().flatten().copied().collect();
    for (id, h) in s.corners.iter() {
        if taken.contains(id) || s.corner_hidden(*id, h) {
            continue;
        }
        let mut best = (SNAP_FT, 0.0, None);
        for j in 0..n {
            if rep[(j + 1) % n] == rep[j] {
                continue;
            }
            let (d, t) = seg_dist(h, &ring[j], &ring[(j + 1) % n]);
            if d < best.0 {
                best = (d, t, Some(j));
            }
        }
        let (d, t, Some(j)) = best else { continue };
        if !(t > 0.0 && t < 1.0) {
            return Err(s.no(format!("{name} has a corner {} from a corner of the host at {}; {fix}", metres(d), point_text(&s.pos[*id as usize]))).into());
        }
        if d > FUZZ {
            moved += 1.0;
        }
        host_on.insert(*id, j);
        evs.push(tag.event(j, t, Node { key: Key::Host(*id), p2: *h, on: On::Host(*id) }));
    }
    let mut node_of: Vec<Node> = Vec::with_capacity(n);
    for j in 0..n {
        let node = if rep[j] != j {
            node_of[rep[j]]
        } else if let Some(id) = vertex_host[j] {
            Node { key: Key::Host(id), p2: *s.corner2(id), on: On::Host(id) }
        } else {
            let on = vertex_edge[j].map_or(On::Free, |(e, t)| On::Edge(e, t));
            let node = Node { key: Key::Corner(j as u32), p2: ring[j], on };
            if let On::Edge(e, t) = on {
                on_edge.entry(e).or_default().push((t, node));
            }
            node
        };
        node_of.push(node);
        evs.push(tag.event(j, 0.0, node));
    }
    // Crossings of ring edges with host edges.
    for j in 0..n {
        let j1 = (j + 1) % n;
        let (p0, p1) = (&ring[j], &ring[j1]);
        for e in s.edges.keys() {
            let (a, b) = (s.corner2(e.0), s.corner2(e.1));
            let on = |id: u32| host_on.get(&id) == Some(&j) || vertex_host[j] == Some(id) || vertex_host[j1] == Some(id);
            let ends_on = |x: usize| vertex_edge[x].is_some_and(|v| v.0 == *e);
            // Sharing a point, they meet there and nowhere else; sharing two, the ring runs along the edge between them.
            if on(e.0) || on(e.1) || ends_on(j) || ends_on(j1) {
                continue;
            }
            let (o1, o2) = (cross2(a, b, p0), cross2(a, b, p1));
            if !((o1 > 0.0 && o2 < 0.0) || (o1 < 0.0 && o2 > 0.0)) {
                continue;
            }
            let (o3, o4) = (cross2(p0, p1, a), cross2(p0, p1, b));
            if !((o3 > 0.0 && o4 < 0.0) || (o3 < 0.0 && o4 > 0.0)) {
                continue;
            }
            let (t, along) = (o1 / (o1 - o2), o3 / (o3 - o4));
            let p2 = lerp2(p0, p1, t);
            // A crossing of an edge hidden behind the nearest layer is no crossing of the skin.
            if s.edge_hidden(&p2, e, along) {
                continue;
            }
            let node = Node { key: Key::Cross(j as u32, *e), p2, on: On::Edge(*e, along) };
            on_edge.entry(*e).or_default().push((along, node));
            evs.push(tag.event(j, t, node));
        }
    }
    Ok(RingEvents { ring, evs, on_edge, moved })
}

/// A host edge's points in order along it.
fn sorted_on(on_edge: &OnEdge, e: &EdgeKey) -> Vec<(f64, Node)> {
    let mut l = on_edge.get(e).cloned().unwrap_or_default();
    l.sort_by(|a, b| a.0.total_cmp(&b.0));
    l
}

/// Refuses a silhouette edge (one side facing the projection, the other not) inside the outline: the outline leaves the surface there, onto nothing (off the host) or onto another surface behind it.
fn check_silhouettes(s: &Seen<'_>, host: &HullMesh, facing: &[bool], ro: &RingEvents) -> Result<(), SohError> {
    let uses = edge_uses(host);
    for (e, of) in s.edges.iter() {
        if uses.get(e).is_none_or(|tris| tris.iter().all(|t| facing[*t as usize])) {
            continue;
        }
        let owner = &s.cands[of[0] as usize];
        let ss: Vec<f64> = std::iter::once(0.0).chain(sorted_on(&ro.on_edge, e).iter().map(|x| x.0)).chain([1.0]).collect();
        let (a, b) = (s.corner2(e.0), s.corner2(e.1));
        for w in ss.windows(2) {
            let sm = (w[0] + w[1]) / 2.0;
            let m = lerp2(a, b, sm);
            // A silhouette hidden behind the nearest layer: the nearest layer doesn't change here.
            if !inside2(&m, &ro.ring) || s.edge_hidden(&m, e, sm) {
                continue;
            }
            // Step off the edge away from its own triangle.
            let third = (0..3).find(|x| owner.ids[*x] != e.0 && owner.ids[*x] != e.1).map_or(m, |x| owner.q[x]);
            let d = [b[1] - a[1], a[0] - b[0]];
            let dl = hypot2(d[0], d[1]);
            let side = if (third[0] - m[0]) * d[0] + (third[1] - m[1]) * d[1] > 0.0 { -1.0 } else { 1.0 };
            let probe = [m[0] + (side * PROBE_FT * d[0]) / dl, m[1] + (side * PROBE_FT * d[1]) / dl];
            let m3 = point_text(&s.edge3(e, sm));
            let behind = s.holders(&probe).find(|ci| !of.contains(&(*ci as u32)));
            return Err(s.no(match behind {
                Some(ci) => format!("the outline covers two surfaces of the host at {m3} and {}; move it so it lies over one surface only", point_text(&s.lift(&s.cands[ci], &probe))),
                None => format!("the outline goes off the host at {m3}; move it so it lies wholly over the host"),
            }));
        }
    }
    Ok(())
}

/// One list of params from both rings' events: an outline event and an inset event closer than MATCH_FT on either ring are one param.
fn merge_events(ro: &RingEvents, ri: &RingEvents) -> Vec<Ev> {
    let n = ro.ring.len();
    let mut by_edge: Vec<Vec<Ev>> = vec![vec![]; n];
    for ev in ro.evs.iter().chain(&ri.evs).filter(|ev| ev.t > 0.0) {
        by_edge[ev.edge].push(*ev);
    }
    let on = |ring: &[Vec2], ev: &Ev| lerp2(&ring[ev.edge], &ring[(ev.edge + 1) % n], ev.t);
    let mut merged: Vec<Ev> = vec![];
    for (j, mut evs) in by_edge.into_iter().enumerate() {
        // The two corner events (one per ring, both at t = 0) are one param.
        let corner = |r: &RingEvents| r.evs.iter().find(|x| x.edge == j && x.t == 0.0).copied();
        merged.push(Ev { edge: j, t: 0.0, o: corner(ro).and_then(|x| x.o), i: corner(ri).and_then(|x| x.i) });
        evs.sort_by(|a, b| a.t.total_cmp(&b.t));
        for ev in evs {
            let last = merged.last_mut().expect("the corner's param");
            let close = dist2(&on(&ro.ring, last), &on(&ro.ring, &ev)) < MATCH_FT || dist2(&on(&ri.ring, last), &on(&ri.ring, &ev)) < MATCH_FT;
            if close && last.t > 0.0 && !(last.o.is_some() && ev.o.is_some()) && !(last.i.is_some() && ev.i.is_some()) {
                if ev.o.is_some() {
                    last.o = ev.o;
                    last.t = ev.t;
                }
                if ev.i.is_some() {
                    last.i = ev.i;
                }
            } else {
                merged.push(ev);
            }
        }
    }
    merged
}

/// One ring's nodes, one per param: its own node where the ring has one there, else a point placed on the ring's path between its own nodes either side (on the host edge itself where both lie on one). A placed point within MATCH_FT of the ring's next or last point is that point (the ring's step there has no length); two own nodes too close for the game to keep an edge between them are refused.
fn ring_nodes(s: &Seen<'_>, merged: &[Ev], tag: Tag, on_edge: &mut OnEdge) -> Result<Vec<Node>, SohError> {
    let p = merged.len();
    let given: Vec<Option<Node>> = merged.iter().map(|m| if tag == Tag::O { m.o } else { m.i }).collect();
    let mut own: Vec<bool> = given.iter().map(Option::is_some).collect();
    let mut out: Vec<Node> = Vec::with_capacity(p);
    for k in 0..p {
        if let Some(nd) = given[k] {
            out.push(nd);
            continue;
        }
        // Every corner of the outline is a node of both rings, and param 0 is one.
        let a = (0..k).rev().find(|a| own[*a]).expect("an own node before");
        let b = (1..=p).map(|x| (k + x) % p).find(|b| own[*b]).expect("an own node after");
        let ta = merged[a].t;
        let tb = if merged[b].t == 0.0 { 1.0 } else { merged[b].t };
        let f = (merged[k].t - ta) / (tb - ta);
        let (na, nb) = (out[a], given[b].expect("an own node"));
        let key = Key::Placed(k as u32);
        out.push(match s.common_edge(&na, &nb) {
            Some(e) => {
                let sv = along_edge(&na, &e) * (1.0 - f) + along_edge(&nb, &e) * f;
                let node = Node { key, p2: s.edge2(&e, sv), on: On::Edge(e, sv) };
                on_edge.entry(e).or_default().push((sv, node));
                node
            }
            None => Node { key, p2: lerp2(&na.p2, &nb.p2, f), on: On::Free },
        });
    }
    let mut take_off = |drop: &Node| {
        if let On::Edge(e, _) = drop.on {
            if let Some(l) = on_edge.get_mut(&e) {
                if let Some(x) = l.iter().position(|y| y.1.key == drop.key) {
                    l.remove(x);
                }
            }
        }
    };
    for k in 0..p {
        let b = (k + 1) % p;
        if out[k].key == out[b].key {
            continue;
        }
        let d = dist2(&out[k].p2, &out[b].p2);
        // Two own points (crossings of host edges, host corners, outline corners) closer than SNAP_FT are kept as they
        // are: they lie where the host's triangles are narrow (two crossings of a wedge's edges, its apex more than
        // SNAP_FT off the ring, else the ring would bend through the apex), and the step between them lies within that
        // triangle. One point standing for both would be the apex, moving the ring by more than SNAP_FT; any other point
        // would leave a step across two triangles.
        let both = own[k] && own[b];
        if d >= if both { MIN_EDGE_FT } else { MATCH_FT } {
            continue;
        }
        if both {
            let q = &out[b];
            let p3 = match q.on {
                On::Host(id) => s.pos[id as usize],
                On::Edge(e, t) => s.edge3(&e, t),
                On::Free => on_frame(&s.frame, &q.p2),
            };
            return Err(s.no(format!(
                "{} crosses the host's edges twice within {} at {}, where the host's triangles are narrow; move the outline a few centimeters so it crosses them further apart",
                tag.name(),
                metres(d),
                point_text(&p3)
            )));
        }
        // A placed point gives way to an own one (and is then that one); between two placed points, the later to the
        // earlier.
        if own[b] {
            let drop = out[k];
            for x in (0..=k).rev() {
                if out[x].key != drop.key {
                    break;
                }
                out[x] = out[b];
                own[x] = true;
            }
            take_off(&drop);
        } else {
            let drop = out[b];
            out[b] = out[k];
            own[b] = own[k];
            take_off(&drop);
        }
    }
    Ok(out)
}

/// One ring placed: each step's candidate (None for a step of no length), the one each point is lifted onto, and each point's position.
struct Placed {
    nodes: Vec<Node>,
    step_tri: Vec<Option<usize>>,
    node_tri: Vec<usize>,
    pos_of: HashMap<Key, Vec3>,
    ring_pos: Vec<Vec3>,
}

fn position(s: &Seen<'_>, pos_of: &mut HashMap<Key, Vec3>, nd: &Node, ci: usize) -> Vec3 {
    *pos_of.entry(nd.key).or_insert_with(|| match nd.on {
        On::Host(id) => s.pos[id as usize],
        On::Edge(e, t) => s.edge3(&e, t),
        On::Free => s.lift(&s.cands[ci], &nd.p2),
    })
}

fn place(s: &Seen<'_>, merged: &[Ev], tag: Tag, on_edge: &mut OnEdge) -> Result<Placed, SohError> {
    let nodes = ring_nodes(s, merged, tag, on_edge)?;
    let p = nodes.len();
    let mut step_tri: Vec<Option<usize>> = Vec::with_capacity(p);
    for k in 0..p {
        let (na, nb) = (&nodes[k], &nodes[(k + 1) % p]);
        if na.key == nb.key {
            step_tri.push(None);
            continue;
        }
        let (a, b) = (&na.p2, &nb.p2);
        let m = lerp2(a, b, 0.5);
        // Only the nearest layer at m: where it changes under the outline, a silhouette edge inside it was refused before.
        let hs: Vec<(usize, f64)> = s.holders(&m).map(|ci| (ci, s.height(&s.lift(&s.cands[ci], &m)))).collect();
        if hs.is_empty() {
            return Err(s.no(format!("the outline goes off the host at {}; move it so it lies wholly over the host", s.text2(&m))));
        }
        let top = hs.iter().fold(f64::NEG_INFINITY, |t, x| js_max(t, x.1));
        let front: Vec<usize> = hs.iter().filter(|x| x.1 >= top - SNAP_FT).map(|x| x.0).collect();
        // The triangle the step's middle lies deepest in; a step along a host edge goes to the triangle on the ring's
        // inside (its left).
        let left = |ci: &usize| {
            let q = &s.cands[*ci].q;
            cross2(a, b, &[(q[0][0] + q[1][0] + q[2][0]) / 3.0, (q[0][1] + q[1][1] + q[2][1]) / 3.0]) > 0.0
        };
        let only_left = s.common_edge(na, nb).is_some() && front.iter().any(left);
        let mut best: Option<(usize, f64)> = None;
        for ci in front.into_iter().filter(|ci| !only_left || left(ci)) {
            let w = s.point_in(&s.cands[ci], &m);
            let w = js_min(js_min(w[0], w[1]), w[2]);
            if best.is_none_or(|b| w > b.1) {
                best = Some((ci, w));
            }
        }
        step_tri.push(best.map(|b| b.0));
    }
    // The triangle each placed point (inside one triangle) is lifted onto: that of a step from or to it.
    let mut tri_of: HashMap<Key, usize> = HashMap::new();
    for (k, ci) in step_tri.iter().enumerate() {
        if let Some(ci) = ci {
            tri_of.entry(nodes[k].key).or_insert(*ci);
            tri_of.entry(nodes[(k + 1) % p].key).or_insert(*ci);
        }
    }
    let node_tri: Vec<usize> = nodes.iter().map(|nd| tri_of.get(&nd.key).copied().unwrap_or(0)).collect();
    let mut pos_of = HashMap::new();
    let ring_pos = nodes.iter().zip(&node_tri).map(|(nd, ci)| position(s, &mut pos_of, nd, *ci)).collect();
    Ok(Placed { nodes, step_tri, node_tri, pos_of, ring_pos })
}

/// The corner of candidate ci at node nd: the host's UV, normal and trailer there, the node's own position.
fn corner_at(s: &Seen<'_>, ci: usize, nd: &Node, p3: &Vec3) -> Corner {
    let c = &s.cands[ci];
    let at = |id: u32| &c.c[c.ids.iter().position(|x| *x == id).expect("a corner of the triangle")];
    let r = match nd.on {
        On::Host(id) => at(id).clone(),
        On::Edge(e, t) => lerp_corner(at(e.0), at(e.1), t),
        On::Free => bary_corner(&c.c, &s.point_in(c, &nd.p2)),
    };
    Corner { pos: *p3, ..r }
}

/// The host's normal at a ring point: its own triangle's there for a point inside one, else the mean over every triangle the point lies in.
fn ring_normal(s: &Seen<'_>, pl: &Placed, k: usize) -> Vec3 {
    let nd = &pl.nodes[k];
    let holds = |c: &Cand| match nd.on {
        On::Host(id) => c.ids.contains(&id),
        On::Edge(e, _) => c.ids.contains(&e.0) && c.ids.contains(&e.1),
        On::Free => false,
    };
    let owners: Vec<usize> = if let On::Free = nd.on { vec![pl.node_tri[k]] } else { (0..s.cands.len()).filter(|x| holds(&s.cands[*x])).collect() };
    let ns: Vec<Vec3> = owners.into_iter().map(|ci| corner_at(s, ci, nd, &pl.ring_pos[k]).normal).collect();
    if let [n] = ns.as_slice() {
        return *n;
    }
    unit_div_or_x(&ns.iter().fold([0.0; 3], |s, v| [s[0] + v[0], s[1] + v[1], s[2] + v[2]]))
}

/// The pieces of each candidate within a ring, traced from its directed boundary segments.
fn pieces(s: &Seen<'_>, pl: &mut Placed, on_edge: &OnEdge) -> Result<Vec<PatchSkin>, SohError> {
    let p = pl.nodes.len();
    // The ring as its points run, bends through host corners included.
    let ring: Vec<Vec2> = (0..p).filter(|k| pl.nodes[*k].key != pl.nodes[(k + 1) % p].key).map(|k| pl.nodes[k].p2).collect();
    let mut segs: Vec<Vec<[Node; 2]>> = vec![vec![]; s.cands.len()];
    let mut steps: HashSet<[Key; 2]> = HashSet::new();
    for k in 0..p {
        let Some(ci) = pl.step_tri[k] else { continue };
        let (a, b) = (pl.nodes[k], pl.nodes[(k + 1) % p]);
        segs[ci].push([a, b]);
        steps.insert([a.key, b.key]);
        steps.insert([b.key, a.key]);
    }
    let host_node = |id: u32| Node { key: Key::Host(id), p2: *s.corner2(id), on: On::Host(id) };
    // A point on a host edge in 3D.
    let on3 = |nd: &Node| match nd.on {
        On::Edge(e, t) => s.edge3(&e, t),
        On::Host(id) => s.pos[id as usize],
        On::Free => on_frame(&s.frame, &nd.p2),
    };
    for (ci, c) in s.cands.iter().enumerate() {
        for k in 0..3 {
            let (a, b) = (c.ids[k], c.ids[(k + 1) % 3]);
            let mut chain: Vec<Node> = sorted_on(on_edge, &ekey(a, b)).into_iter().map(|x| x.1).collect();
            if a > b {
                chain.reverse();
            }
            chain.insert(0, host_node(a));
            chain.push(host_node(b));
            for w in chain.windows(2) {
                // A stretch of the ring along this edge is the ring's step, given to the triangle on its inside.
                if steps.contains(&[w[0].key, w[1].key]) {
                    continue;
                }
                let mid2 = lerp2(&w[0].p2, &w[1].p2, 0.5);
                if !inside2(&mid2, &ring) || s.hidden_at(&mid2, s.height(&lerp3(&on3(&w[0]), &on3(&w[1]), 0.5))) {
                    continue;
                }
                segs[ci].push([w[0], w[1]]);
            }
        }
    }
    let lost = |p: &Vec2| s.no(format!("couldn't trace the skin under the outline near {}; move the outline a little", s.text2(p)));
    let mut out = vec![];
    // The candidates are in the order of their triangles.
    for (ci, list) in segs.iter().enumerate() {
        let mut used = vec![false; list.len()];
        let mut from: HashMap<Key, Vec<usize>> = HashMap::new();
        for (i, seg) in list.iter().enumerate() {
            from.entry(seg[0].key).or_default().push(i);
        }
        for start in 0..list.len() {
            if used[start] {
                continue;
            }
            let mut ring: Vec<Node> = vec![];
            let mut cur = start;
            loop {
                if ring.len() > list.len() {
                    return Err(lost(&list[start][0].p2));
                }
                used[cur] = true;
                let [a, b] = &list[cur];
                ring.push(*a);
                // The most left turn: the smallest clockwise angle from the way back.
                let back = jsmath::atan2(a.p2[1] - b.p2[1], a.p2[0] - b.p2[0]);
                let mut next: Option<(usize, f64)> = None;
                for &i in from.get(&b.key).into_iter().flatten().filter(|i| !used[**i] || **i == start) {
                    let [ta, tb] = &list[i];
                    let mut cw = back - jsmath::atan2(tb.p2[1] - ta.p2[1], tb.p2[0] - ta.p2[0]);
                    while cw <= 0.0 {
                        cw += 2.0 * PI;
                    }
                    while cw > 2.0 * PI {
                        cw -= 2.0 * PI;
                    }
                    if next.is_none_or(|n| cw < n.1) {
                        next = Some((i, cw));
                    }
                }
                let Some((next, _)) = next else { return Err(lost(&b.p2)) };
                if next == start {
                    break;
                }
                cur = next;
            }
            if ring.len() < 3 {
                continue;
            }
            // Start at the corner that turns least (the first of equals): a ring point on a straight run, where there is
            // one, so a four-cornered piece with a point on one side is split from that point (faces_from_corners splits a
            // quad from corner 0) and not into a triangle with no width.
            let m = ring.len();
            let mut first = 0;
            let mut flattest = f64::INFINITY;
            for k in 0..m {
                let (a, b, c) = (&ring[(k + m - 1) % m].p2, &ring[k].p2, &ring[(k + 1) % m].p2);
                let turn = jsmath::atan2(cross2(a, b, c), (b[0] - a[0]) * (c[0] - b[0]) + (b[1] - a[1]) * (c[1] - b[1])).abs();
                if turn < flattest - 1e-12 {
                    flattest = turn;
                    first = k;
                }
            }
            ring.rotate_left(first);
            let corners = ring.iter().map(|nd| corner_at(s, ci, nd, &position(s, &mut pl.pos_of, nd, ci))).collect();
            out.push(PatchSkin { tri: s.cands[ci].tri, corners });
        }
    }
    Ok(out)
}

/// The patch of `plate` on `host`, a closed solid (check_host_closed, left out when the caller says it has asked: `host_closed`, false when left out), on the host's nearest layer along the projection: a layer wholly hidden behind it is ignored. Refuses, naming the place: an outline under which the nearest layer changes (over a nacelle's edge and the body behind it, or a step), an outline going off the host, a top that would vanish or reach past its outline, and a ring meeting a host edge too shallowly to keep without a sliver. Ring points within SNAP_FT of a host corner or edge are moved onto it and counted in `moved`.
pub fn plate_patch(host: &HullMesh, plate: &PlateSpec, what: &str, host_closed: Option<bool>) -> Result<Patch, Stop> {
    let sizes = plate_sizes(plate, what)?;
    let frame = check_frame(what, &plate.frame)?;
    let outline = profile_of(&plate.outline, what)?;
    let n = outline.len();
    // The outline's own spacing first: an inset can't mend it, and its refusal would name the wrong thing.
    for j in 0..n {
        for k in 0..j {
            let gap = dist2(&outline[j], &outline[k]);
            if gap > 0.0 && gap < SNAP_FT {
                return Err(close_points(what, k, j, gap, false, &sizes));
            }
        }
    }
    let inset = if sizes.inset > 0.0 {
        let inset = inset_outline(&plate.outline, &outline, &sizes, what)?;
        if inset.len() != n {
            return Err(no(what, format!("the plate's top would vanish: its outline loses corners when inset by {}; {}", metres(sizes.inset), smaller(&sizes))).into());
        }
        if let Some(j) = inset.iter().position(|p| !inside2(p, &outline)) {
            return Err(no(what, format!("the plate's top would reach past its outline at {} (outline point {j}); {}, or round that corner", point_text(&on_frame(&frame, &inset[j])), smaller(&sizes))).into());
        }
        inset
    } else {
        outline.clone()
    };
    if !host_closed.unwrap_or(false) {
        check_host_closed(host, what)?;
    }

    let (s, facing) = seen_of(host, frame, &outline, what);
    if s.cands.is_empty() {
        return Err(s.no(format!("the outline goes off the host at {}; move it over the host", s.text2(&outline[0]))).into());
    }
    let mut ro = ring_events(&s, &outline, Tag::O, &sizes)?;
    let mut ri = ring_events(&s, &inset, Tag::I, &sizes)?;
    check_silhouettes(&s, host, &facing, &ro)?;
    let merged = merge_events(&ro, &ri);
    let mut po = place(&s, &merged, Tag::O, &mut ro.on_edge)?;
    let mut pi = place(&s, &merged, Tag::I, &mut ri.on_edge)?;
    wedges(&s, &po, &ro.on_edge)?;
    wedges(&s, &pi, &ri.on_edge)?;

    let skin = pieces(&s, &mut po, &ro.on_edge)?;
    let inset_skin = pieces(&s, &mut pi, &ri.on_edge)?;
    let ring = |pl: &Placed| (0..merged.len()).map(|k| PatchRing { pos: pl.ring_pos[k], normal: ring_normal(&s, pl, k) }).collect();
    Ok(Patch { skin, inset_skin, params: merged.iter().map(|m| PatchParam { edge: m.edge as u32, t: m.t }).collect(), outline: ring(&po), inset: ring(&pi), moved: ro.moved + ri.moved })
}

/// Refuses a ring meeting a host edge at too shallow an angle to keep: where the ring passes through a point on a host edge or a host corner, each wedge between the ring and a host edge there, under about 5.7 degrees (SHALLOW_SIN), must be at least SNAP_FT wide out to the nearer next point on either, or the pieces there would hold a sliver. A stretch of the ring along the host edge itself makes no wedge.
fn wedges(s: &Seen<'_>, r: &Placed, on_edge: &OnEdge) -> Result<(), SohError> {
    let on_key = |x: &Node, e: &EdgeKey| match x.on {
        On::Edge(k, _) => k == *e,
        On::Host(id) => id == e.0 || id == e.1,
        On::Free => false,
    };
    let p = r.nodes.len();
    // The points along a host edge from its lower end, ends included.
    let chain = |e: &EdgeKey| -> Vec<(Option<Key>, Vec2)> {
        let mut c = vec![(None, *s.corner2(e.0))];
        c.extend(sorted_on(on_edge, e).iter().map(|x| (Some(x.1.key), x.1.p2)));
        c.push((None, *s.corner2(e.1)));
        c
    };
    for (k, nd) in r.nodes.iter().enumerate() {
        // Host rays from this point: along its edge both ways, or along each edge from its corner.
        let mut rays: Vec<(EdgeKey, Vec2)> = vec![];
        match nd.on {
            On::Free => continue,
            On::Edge(e, _) => {
                let c = chain(&e);
                if let Some(i) = c.iter().position(|x| x.0 == Some(nd.key)) {
                    rays.push((e, c[i - 1].1));
                    rays.push((e, c[i + 1].1));
                }
            }
            On::Host(id) => {
                for e in s.edges.keys().filter(|e| e.0 == id || e.1 == id) {
                    let c = chain(e);
                    rays.push((*e, c[if e.0 == id { 1 } else { c.len() - 2 }].1));
                }
            }
        }
        for back in [false, true] {
            let next = |m: usize| if back { (m + p - 1) % p } else { (m + 1) % p };
            let mut m = next(k);
            while r.nodes[m].key == nd.key && m != k {
                m = next(m);
            }
            let nb = &r.nodes[m];
            if nb.key == nd.key {
                continue;
            }
            let rv = [nb.p2[0] - nd.p2[0], nb.p2[1] - nd.p2[1]];
            let gr = hypot2(rv[0], rv[1]);
            for (e, to) in &rays {
                if on_key(nb, e) {
                    continue;
                }
                let hv = [to[0] - nd.p2[0], to[1] - nd.p2[1]];
                let gh = hypot2(hv[0], hv[1]);
                if !(gh > 0.0) || rv[0] * hv[0] + rv[1] * hv[1] <= 0.0 {
                    continue;
                }
                let sin = (rv[0] * hv[1] - rv[1] * hv[0]).abs() / (gr * gh);
                if sin < SHALLOW_SIN && js_min(gr, gh) * sin < SNAP_FT {
                    let deg = (jsmath::asin(sin) * 180.0) / PI;
                    return Err(s.no(format!(
                        "the outline meets an edge of the host at only {} degrees at {}, which would leave a sliver; turn or move the outline so it crosses more squarely",
                        to_fixed(deg, 1),
                        point_text(&r.ring_pos[k])
                    )));
                }
            }
        }
    }
    Ok(())
}
