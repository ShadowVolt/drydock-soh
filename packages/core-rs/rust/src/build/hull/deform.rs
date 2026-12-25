// SPDX-License-Identifier: MIT
//! Deformers for a whole part over a range along an axis: taper, twist and bend. Nothing here is ported from the game,
//! which has no deformers. The forms are Barr's ("Global and local deformations of solid primitives", SIGGRAPH 1984),
//! limited to a range as Blender's Simple Deform limits them: before `from` nothing moves; between `from` and `to` the
//! deformation grows; past `to` a taper keeps its final scale, a twist its full turn, and a bend carries the part
//! rigidly on the arc's end frame. Units are feet.
//!
//! The method. Each point is taken into a frame on the axis: s along it (from `through`), and two coordinates across it
//! ((e1, e2) for taper and twist, as extrude names a world axis's; toward the bend and square to both for a bend). The
//! deformation is a closed form in that frame, and so is its Jacobian, by which each corner's normal is carried: a normal
//! goes by the inverse transpose, here the cofactor matrix (the same direction while the determinant is positive), and
//! is made unit. A hard edge's two normals are carried apart and stay apart; a smooth one's stay together. Where the
//! growth has a kink (a linear ease at `from` and `to`, and a bend at both ends always), a corner on the range end takes
//! the one-sided Jacobian from the side its face lies on.

// `!(a > b)` is as the original has it: true for a NaN.
#![allow(clippy::neg_cmp_op_on_partial_ord, clippy::doc_lazy_continuation)]

use crate::build::hull::frames::point_text as at;
use crate::build::hull::hints::{builds_hint, suggestion};
use crate::build::hull::kernel::{HullMesh, SNAP_FT, Tri, TriGrid, closest_on_tri, edge_uses, face_faults, meeting_points, mesh_faces, plane_axes, segment_distance, snap_text, to_mesh, triangles_meet};
use crate::build::hull::push_pull::{FT_TO_M, metres};
use crate::build::hull::slice::given_back;
use crate::build::hull::thin::{faults_by_face, first_fault};
use crate::checks::triangle_budget::{max_shape_triangles, over_budget, triangle_count, triangles as triangles_text};
use crate::companion::Axis;
use crate::format::errors::SohError;
use crate::geometry::normals::{Welder, fallback_min_dot};
use crate::geometry::rasterise::{FUZZ, fuzzy_eq, tri_collapsed, tri_normal};
use crate::geometry::voids::{COLLINEAR_TOL_FT, open_edges};
use crate::given::AxisOrDirection;
use crate::js::jsmath::{atan2, cos, sin};
use crate::js::jsnum::{js_max, js_min, js_round, js_sign, parse_js_number, to_fixed, to_js_string};
use crate::js::map::JsMap;
use crate::mesh::{Columns, Mesh, MeshBuilder};
use crate::model::args::FromValue;
use crate::model::names::{by_fields, check_names};
use crate::planned::Makers;
use crate::vec3::{Segment, Vec2, Vec3, add, cross, dot, length as len, scale, sub};
use crate::wire::Value;
use std::cell::{Cell, RefCell};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// What a deformer does. A Vec2 taper scale is for a world axis only: the two scales across it, x→(y, z), y→(z, x), z→(x, y).
#[derive(Clone)]
pub enum DeformSpec {
    Taper { taper: DeformSpecTaper },
    Twist { twist: DeformSpecTwist },
    Bend { bend: DeformSpecBend },
}

#[derive(Clone)]
pub struct DeformSpecTaper {
    pub scale: DeformSpecTaperScale,
}

/// One scale for both ways across the axis, or one each.
#[derive(Clone)]
pub enum DeformSpecTaperScale {
    Number(f64),
    Pair(Vec2),
}

#[derive(Clone)]
pub struct DeformSpecTwist {
    pub angle_deg: f64,
}

#[derive(Clone)]
pub struct DeformSpecBend {
    pub angle_deg: f64,
    pub toward: Vec3,
}

/// Where a deformer acts: places `from` to `to` along the unit `axis` measured from `through` (default the origin).
/// `ease` (taper and twist only): how the deformation grows over the range, 'linear' (the default) or 'smooth'
/// (3w² - 2w³).
#[derive(Clone)]
pub struct DeformRange {
    pub axis: AxisOrDirection,
    pub through: Option<Vec3>,
    pub from: f64,
    pub to: f64,
    pub ease: Option<DeformRangeEase>,
}

named! {
    /// How a taper or twist grows over its range.
    pub enum DeformRangeEase {
        Linear = "linear",
        Smooth = "smooth",
    }
}

/// What a deformer made: the faces; how many moved quads became two triangles; how many corner normals more than 89 degrees from their triangle took its own normal; the edges too coarse for the turn.
#[derive(Clone)]
pub struct Deformed {
    pub faces: Arc<Mesh>,
    pub bent_quads: f64,
    pub normals_pulled: f64,
    pub coarse: Vec<DeformedCoarse>,
}

#[derive(Clone)]
pub struct DeformedCoarse {
    pub at: Vec3,
    pub turn_deg: f64,
}

/// The most a twist or bend may turn along one edge before the edge is listed as coarse (the notes report it; nothing is
/// refused): 20 degrees, the step the smooth bridge rails keep under..
const COARSE_DEG: f64 = 20.0;

/// How many steps a side the grid has on which a straight triangle is compared with where the deformation takes the same
/// points of its triangle as given (how far it strays). 4: 15 points, the corners, the edges' quarter points and three
/// inside..
const CHORD_GRID: u32 = 4;

/// The fewest pieces a segment (or a side of a patch) where the part given already met is cut into before its points are
/// carried by the deformation, so the carried place follows the curve it becomes; a segment turning more is cut so each
/// piece turns at most COARSE_DEG / 4..
const PLACE_PIECES: u32 = 8;

/// How much of a bend's `toward` must lie across its axis, as a share of its length, for it to name a direction: under
/// this it runs along the axis and is refused. 1e-9 (a share), rounding's room on a direction given in feet.
///.
const TOWARD_ACROSS: f64 = 1e-9;

/// The shares of the way from the part as given to the deformation asked for that a refusal tries, in order, for a value
/// to name (a scale nearer 1, a smaller angle): each is built first (buildsHint), and only one that builds is named.
///.
const HINT_SHARES: [f64; 5] = [0.9, 0.75, 0.5, 0.25, 0.1];

/// How many times longer than the shortest stretch the bend's reach allows a refusal tries the asked angle over, in
/// order, each built first (buildsHint)..
const STRETCH_TRIES: [f64; 5] = [1.05, 1.15, 1.3, 1.6, 2.0];

/// cos and sin of `deg` degrees, exact (0 and ±1) at whole multiples of 90.
fn cos_sin(deg: f64) -> [f64; 2] {
    let quarters = deg / 90.0;
    if quarters.fract() == 0.0 {
        let q = ((quarters % 4.0) + 4.0) % 4.0;
        return [[1.0, 0.0], [0.0, 1.0], [-1.0, 0.0], [0.0, -1.0]][q as usize];
    }
    let r = (deg * std::f64::consts::PI) / 180.0;
    [cos(r), sin(r)]
}

/// With no -0.
fn z0(v: Vec3) -> Vec3 {
    v.map(|x| x + 0.0)
}

/// A number to three places.
fn rounded(x: f64) -> f64 {
    parse_js_number(&to_fixed(x, 3)) + 0.0
}

fn num(x: f64) -> String {
    to_js_string(rounded(x))
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Taper,
    Twist,
    Bend,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Taper => "taper",
            Kind::Twist => "twist",
            Kind::Bend => "bend",
        }
    }
}

/// The settings checked, and the frame and closed form they make.
struct Plan {
    kind: Kind,
    /// The frame: along, then the two across (for a bend, toward the bend and square to both).
    f: [Vec3; 3],
    o: Vec3,
    from: f64,
    to: f64,
    smooth: bool,
    /// Taper: the scales across.
    k: [f64; 2],
    /// Twist and bend: the angle, degrees (a bend's made positive, its frame turned to suit).
    deg: f64,
    /// Bend: the radius.
    r: f64,
}

/// The refusals of a deformer and its range that a caller's value and one already read can both meet.
struct Refusals<'a>(&'a str);

impl Refusals<'_> {
    fn say<T>(&self, text: &str) -> Result<T, SohError> {
        Err(SohError::new(format!("{}: {text}", self.0)))
    }

    fn ends<T>(&self) -> Result<T, SohError> {
        self.say("the range's from and to must be numbers (feet along the axis)")
    }

    fn span(&self, from: f64, to: f64) -> Result<(), SohError> {
        if from < to { Ok(()) } else { self.say(&format!("the range runs from {} to {}; give a from below its to", num(from), num(to))) }
    }

    fn through<T>(&self) -> Result<T, SohError> {
        self.say("through must be a point [x, y, z]")
    }

    fn axis<T>(&self) -> Result<T, SohError> {
        self.say("the axis must be 'x', 'y', 'z' or a direction [x, y, z] that isn't zero")
    }

    fn scale<T>(&self) -> Result<T, SohError> {
        self.say("a taper's scale is a number, or two [across1, across2] on a world axis")
    }

    fn angle<T>(&self, kind: Kind) -> Result<T, SohError> {
        self.say(&format!("a {}'s angleDeg must be a number (degrees)", kind.name()))
    }

    fn turn(&self, d: f64) -> Result<(), SohError> {
        if d.abs() > 360.0 { self.say(&format!("a bend of {}° is more than a full turn; bend less", num(d))) } else { Ok(()) }
    }

    fn toward<T>(&self) -> Result<T, SohError> {
        self.say("a bend's toward must be a direction [x, y, z] that isn't zero")
    }

    fn one<T>(&self) -> Result<T, SohError> {
        self.say("give one deformer: { taper }, { twist } or { bend }")
    }
}

fn finite(v: Option<&Value>) -> Option<f64> {
    match v {
        Some(Value::Num(n)) if n.is_finite() => Some(*n),
        _ => None,
    }
}

fn numbers<const N: usize>(v: Option<&Value>) -> Option<[f64; N]> {
    let Some(Value::List(l)) = v else { return None };
    let l: Vec<f64> = l.iter().map(|x| finite(Some(x))).collect::<Option<_>>()?;
    l.try_into().ok()
}

fn given(v: Option<&Value>) -> Option<&Value> {
    v.filter(|v| **v != Value::Undef)
}

/// The deformer's names, and those of the values in it.
fn check_deformer_names(deform: &Value, what: &str) -> Result<(), SohError> {
    let deform = &*by_fields(deform);
    let Value::Obj(d) = deform else { return Ok(()) };
    check_names(d, &["taper", "twist", "bend"], "the deformer", what, &[], None)?;
    for (k, names) in [("taper", &["scale"][..]), ("twist", &["angleDeg"]), ("bend", &["angleDeg", "toward"])] {
        match given(d.get(k)).map(by_fields).as_deref() {
            None => {}
            Some(Value::Obj(body)) => check_names(body, names, k, what, &[], None)?,
            Some(_) => return Refusals(what).say(&format!("{k} must be an object of names and values")),
        }
    }
    Ok(())
}

fn range_object<'v>(range: &'v Value, what: &str) -> Result<&'v crate::js::json::Map, SohError> {
    let Value::Obj(r) = range else { return Refusals(what).say("give a range: { axis, from, to }") };
    check_names(r, &["axis", "through", "from", "to", "ease"], "the range", what, &[], None)?;
    Ok(r)
}

fn read_range(r: &crate::js::json::Map, what: &str) -> Result<DeformRange, SohError> {
    let no = Refusals(what);
    let (Some(from), Some(to)) = (finite(r.get("from")), finite(r.get("to"))) else { return no.ends() };
    no.span(from, to)?;
    let through = match given(r.get("through")) {
        None => None,
        v => match numbers(v) {
            None => return no.through(),
            p => p,
        },
    };
    let ease = match given(r.get("ease")) {
        None => None,
        Some(v) => match if let Value::Str(s) = v { DeformRangeEase::from_name(s) } else { None } {
            None => return no.say("ease is 'linear' or 'smooth'"),
            e => e,
        },
    };
    let axis = match r.get("axis") {
        Some(Value::Str(s)) if s == "x" => AxisOrDirection::Axis(Axis::X),
        Some(Value::Str(s)) if s == "y" => AxisOrDirection::Axis(Axis::Y),
        Some(Value::Str(s)) if s == "z" => AxisOrDirection::Axis(Axis::Z),
        v => match numbers::<3>(v).filter(|a| len(a) > 0.0) {
            Some(a) => AxisOrDirection::Direction(a),
            None => return no.axis(),
        },
    };
    Ok(DeformRange { axis, through, from, to, ease })
}

/// `world`: whether the range runs along a world axis, where it is known.
fn read_spec(deform: &Value, world: bool, what: &str) -> Result<DeformSpec, SohError> {
    let no = Refusals(what);
    let deform = &*by_fields(deform);
    let Value::Obj(d) = deform else { return no.one() };
    if d.len() != 1 {
        return no.one();
    }
    let field = |body: &str, name: &str| match d.get(body) {
        Some(Value::Obj(b)) => b.get(name),
        _ => None,
    };
    if d.get("taper").is_some() {
        let s = field("taper", "scale");
        let scale = match (finite(s), numbers(s)) {
            (Some(n), _) => DeformSpecTaperScale::Number(n),
            (_, Some(two)) => DeformSpecTaperScale::Pair(two),
            _ => return no.scale(),
        };
        check_scale(&scale, world, what)?;
        return Ok(DeformSpec::Taper { taper: DeformSpecTaper { scale } });
    }
    if d.get("twist").is_some() {
        let Some(angle_deg) = finite(field("twist", "angleDeg")) else { return no.angle(Kind::Twist) };
        return Ok(DeformSpec::Twist { twist: DeformSpecTwist { angle_deg } });
    }
    let Some(angle_deg) = finite(field("bend", "angleDeg")) else { return no.angle(Kind::Bend) };
    no.turn(angle_deg)?;
    let Some(toward) = numbers::<3>(field("bend", "toward")).filter(|t| len(t) > 0.0) else { return no.toward() };
    Ok(DeformSpec::Bend { bend: DeformSpecBend { angle_deg, toward } })
}

fn check_scale(scale: &DeformSpecTaperScale, world: bool, what: &str) -> Result<Vec2, SohError> {
    let no = Refusals(what);
    let ks = match scale {
        DeformSpecTaperScale::Number(s) => [*s, *s],
        DeformSpecTaperScale::Pair(s) => *s,
    };
    if ks.iter().any(|k| !k.is_finite()) {
        return no.scale();
    }
    if matches!(scale, DeformSpecTaperScale::Pair(_)) && !world {
        return no.say("a taper with two scales needs a world axis ('x', 'y' or 'z'); give one scale for a direction");
    }
    match ks.iter().find(|k| !(**k > 0.0)) {
        None => Ok(ks),
        Some(0.0) => no.say("a taper to 0 squashes the part flat; use a scale above 0"),
        Some(low) => no.say(&format!("a taper to {} turns the part inside out; use a scale above 0", num(*low))),
    }
}

/// A deformer and its range as an op's caller gave them, checked as deform_faces does before it reads any face, in the
/// same order.
pub fn read_deform(deform: &Value, range: &Value, what: &str) -> Result<(DeformSpec, DeformRange), SohError> {
    let range = by_fields(range);
    let r = range_object(&range, what)?;
    check_deformer_names(deform, what)?;
    let range = read_range(r, what)?;
    let deform = read_spec(deform, matches!(range.axis, AxisOrDirection::Axis(_)), what)?;
    plan_of(&deform, &range, what)?;
    Ok((deform, range))
}

/// Checks a deformer and its range as deformFaces does before it reads any face (names, values, a bend's toward), refusing as it would.
pub fn check_deform(deform: &Value, range: &Value, what: &str) -> Result<(), SohError> {
    read_deform(deform, range, what).map(|_| ())
}

impl FromValue for DeformSpec {
    /// Alone, with the argument's place for the edit's name: an op that has the range too calls read_deform.
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        check_deformer_names(v, place)?;
        read_spec(v, true, place)
    }
}

impl FromValue for DeformRange {
    /// Alone, as DeformSpec's.
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        read_range(range_object(&by_fields(v), place)?, place)
    }
}

/// Refuses settings that can't deform, before any face is looked at; returns the plan.
fn plan_of(deform: &DeformSpec, range: &DeformRange, what: &str) -> Result<Plan, SohError> {
    let no = Refusals(what);
    if !range.from.is_finite() || !range.to.is_finite() {
        return no.ends();
    }
    let (from, to) = (range.from + 0.0, range.to + 0.0);
    no.span(from, to)?;
    if range.through.is_some_and(|p| p.iter().any(|x| !x.is_finite())) {
        return no.through();
    }
    let (f, world) = match &range.axis {
        AxisOrDirection::Axis(Axis::X) => ([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], true),
        AxisOrDirection::Axis(Axis::Y) => ([[0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]], true),
        AxisOrDirection::Axis(Axis::Z) => ([[0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]], true),
        AxisOrDirection::Direction(axis) => {
            if axis.iter().any(|x| !x.is_finite()) || !(len(axis) > 0.0) {
                return no.axis();
            }
            let a = scale(axis, 1.0 / len(axis));
            let [e1, e2] = plane_axes(&a);
            ([a, e1, e2], false)
        }
    };
    let o = range.through.map_or([0.0; 3], z0);
    let mut plan = Plan { kind: Kind::Taper, f, o, from, to, smooth: range.ease == Some(DeformRangeEase::Smooth), k: [1.0, 1.0], deg: 0.0, r: f64::INFINITY };
    match deform {
        DeformSpec::Taper { taper } => plan.k = check_scale(&taper.scale, world, what)?,
        DeformSpec::Twist { twist } => {
            if !twist.angle_deg.is_finite() {
                return no.angle(Kind::Twist);
            }
            plan.kind = Kind::Twist;
            plan.deg = twist.angle_deg + 0.0;
        }
        DeformSpec::Bend { bend: DeformSpecBend { angle_deg: d, toward } } => {
            if !d.is_finite() {
                return no.angle(Kind::Bend);
            }
            no.turn(*d)?;
            if toward.iter().any(|x| !x.is_finite()) || !(len(toward) > 0.0) {
                return no.toward();
            }
            if plan.smooth {
                return no.say("a bend has the same curvature all along its range and takes no ease; leave ease out");
            }
            let a = f[0];
            let across = sub(toward, &scale(&a, dot(toward, &a)));
            if !(len(&across) > TOWARD_ACROSS * len(toward)) {
                return no.say("the bend's toward runs along its axis; give a direction across it");
            }
            let mut t = scale(&across, 1.0 / len(&across));
            if *d < 0.0 {
                t = scale(&t, -1.0);
            }
            plan.kind = Kind::Bend;
            plan.f = [a, z0(t), z0(cross(&a, &t))];
            plan.deg = d.abs();
            if plan.deg > 0.0 {
                plan.r = (to - from) / ((plan.deg * std::f64::consts::PI) / 180.0);
            }
        }
    }
    Ok(plan)
}

/// Which piece of the map a place is in: before the range, in it, or past it.
#[derive(Clone, Copy, PartialEq)]
enum Piece {
    Before,
    In,
    After,
}

impl Plan {
    /// Whether it moves nothing.
    fn still(&self) -> bool {
        if self.kind == Kind::Taper { self.k == [1.0, 1.0] } else { self.deg == 0.0 }
    }

    /// A place within FUZZ of a range end is that end: a section built there may come out a rounding step either side.
    fn snap(&self, s: f64) -> f64 {
        if (s - self.from).abs() <= FUZZ {
            self.from
        } else if (s - self.to).abs() <= FUZZ {
            self.to
        } else {
            s
        }
    }

    /// A point in the plan's frame: s along, then across.
    fn local(&self, x: &Vec3) -> Vec3 {
        let d = sub(x, &self.o);
        [dot(&d, &self.f[0]), dot(&d, &self.f[1]), dot(&d, &self.f[2])]
    }

    /// Its place along the axis, at a range end within FUZZ.
    fn along(&self, x: &Vec3) -> f64 {
        self.snap(self.local(x)[0])
    }

    /// A frame point back in the design.
    fn world(&self, q: &Vec3) -> Vec3 {
        let ([a, b, c], o) = (&self.f, &self.o);
        z0([0, 1, 2].map(|k| o[k] + a[k] * q[0] + b[k] * q[1] + c[k] * q[2]))
    }

    /// A frame direction back in the design.
    fn world_dir(&self, q: &Vec3) -> Vec3 {
        let [a, b, c] = &self.f;
        [0, 1, 2].map(|k| a[k] * q[0] + b[k] * q[1] + c[k] * q[2])
    }

    /// The piece of a place; at an end, the side `side` (-1 or 1) picks.
    fn piece_of(&self, s: f64, side: f64) -> Piece {
        if s < self.from || (s == self.from && side <= 0.0) {
            Piece::Before
        } else if s > self.to || (s == self.to && side >= 0.0) {
            Piece::After
        } else {
            Piece::In
        }
    }

    /// The piece of a place, the ends outside.
    fn piece_at(&self, s: f64) -> Piece {
        if s <= self.from {
            Piece::Before
        } else if s < self.to {
            Piece::In
        } else {
            Piece::After
        }
    }

    /// The eased share of the range at s and its derivative along s.
    fn eased(&self, s: f64, piece: Piece) -> [f64; 2] {
        match piece {
            Piece::Before => [0.0, 0.0],
            Piece::After => [1.0, 0.0],
            Piece::In => {
                let l = self.to - self.from;
                let w = (s - self.from) / l;
                if self.smooth { [w * w * (3.0 - 2.0 * w), (6.0 * w * (1.0 - w)) / l] } else { [w, 1.0 / l] }
            }
        }
    }

    /// How far the bend has turned at s, degrees.
    fn phi(&self, s: f64, piece: Piece) -> f64 {
        if piece == Piece::In { (self.deg * (s - self.from)) / (self.to - self.from) } else { self.deg }
    }

    /// The map at frame point q (piece by place, the inside taken at the ends): the moved frame point.
    fn map_local(&self, q: &Vec3) -> Vec3 {
        let [s, u, v] = *q;
        let piece = self.piece_at(s);
        if piece == Piece::Before {
            return *q;
        }
        let [e, _] = self.eased(s, piece);
        match self.kind {
            Kind::Taper => [s, (1.0 + (self.k[0] - 1.0) * e) * u, (1.0 + (self.k[1] - 1.0) * e) * v],
            Kind::Twist => {
                let [c, sn] = cos_sin(self.deg * e);
                [s, u * c - v * sn, u * sn + v * c]
            }
            Kind::Bend => {
                // u is toward the bend, v square to it. The arc's center is R toward the bend from the axis at `from`.
                let [c, sn] = cos_sin(self.phi(s, piece));
                let r = self.r - u;
                let past = if piece == Piece::After { s - self.to } else { 0.0 };
                [self.from + r * sn + past * c, self.r - r * c + past * sn, v]
            }
        }
    }

    /// Where a point of the part given goes, as the corners go.
    fn map(&self, g: &Vec3) -> Vec3 {
        let l = self.local(g);
        let s = self.snap(l[0]);
        if s <= self.from { *g } else { self.world(&self.map_local(&[s, l[1], l[2]])) }
    }

    /// The Jacobian's columns (∂/∂s, ∂/∂u, ∂/∂v) in the frame at q, on the piece `piece`.
    fn jacobian(&self, q: &Vec3, piece: Piece) -> [Vec3; 3] {
        let [s, u, v] = *q;
        if piece == Piece::Before {
            return [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        }
        let [e, de] = self.eased(s, piece);
        match self.kind {
            Kind::Taper => {
                let fu = 1.0 + (self.k[0] - 1.0) * e;
                let fv = 1.0 + (self.k[1] - 1.0) * e;
                [[1.0, (self.k[0] - 1.0) * de * u, (self.k[1] - 1.0) * de * v], [0.0, fu, 0.0], [0.0, 0.0, fv]]
            }
            Kind::Twist => {
                let [c, sn] = cos_sin(self.deg * e);
                let dphi = ((self.deg * std::f64::consts::PI) / 180.0) * de;
                [[1.0, -(u * sn + v * c) * dphi, (u * c - v * sn) * dphi], [0.0, c, sn], [0.0, -sn, c]]
            }
            Kind::Bend => {
                let [c, sn] = cos_sin(self.phi(s, piece));
                let k = if piece == Piece::In { (self.r - u) / self.r } else { 1.0 };
                [[k * c, k * sn, 0.0], [-sn, c, 0.0], [0.0, 0.0, 1.0]]
            }
        }
    }

    /// The turn of a twist or bend at s, degrees (0 for a taper).
    fn turn_at(&self, s: f64) -> f64 {
        if self.kind == Kind::Taper { 0.0 } else { self.deg * self.eased(s, self.piece_at(s))[0] }
    }
}

/// A triangle's middle.
fn center(t: &Tri) -> Vec3 {
    z0([0, 1, 2].map(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0))
}

/// A mesh's stored triangles, each with its face.
fn tris_of(m: &Mesh) -> impl Iterator<Item = (u32, Tri)> + '_ {
    let pos = m.shape.pos.view();
    (0..m.faces()).flat_map(move |f| m.tris(f).map(move |t| (f, pos.tri(t).map(|p| *p))))
}

/// Where the first new triangle with no area (`collapsed`), or else thinner than the sliver line and at fault, lies (its center).
fn fault_at(out: &Arc<Mesh>, given: &[bool], collapsed: bool) -> Option<Vec3> {
    if collapsed {
        return tris_of(out).find(|(f, t)| !given[*f as usize] && tri_collapsed(t)).map(|(_, t)| center(&t));
    }
    let pos = out.shape.pos.view();
    let at = |t: u32| pos.tri(t).map(|p| *p);
    first_fault(out, &|t, f| !given[f as usize] && !tri_collapsed(&at(t))).map(|t| center(&at(t)))
}

/// The least distance between two triangles that don't meet: corner to triangle and edge to edge.
pub(super) fn tri_distance(a: &Tri, b: &Tri) -> f64 {
    let mut d = f64::INFINITY;
    for k in 0..3 {
        d = js_min(js_min(d, len(&sub(&closest_on_tri(&a[k], b), &a[k]))), len(&sub(&closest_on_tri(&b[k], a), &b[k])));
        for l in 0..3 {
            d = js_min(d, segment_distance(&a[k], &a[(k + 1) % 3], &b[l], &b[(l + 1) % 3]).d);
        }
    }
    d
}

/// A length in meters, rounded up to the places metres() shows it with, so the length named is the length built.
fn shown_up(ft: f64) -> f64 {
    let m = ft * FT_TO_M;
    let step = if m >= 0.1 {
        0.01
    } else if m >= 0.01 {
        0.001
    } else {
        0.0001
    };
    parse_js_number(&to_fixed((m / step).ceil() * step, 4)) / FT_TO_M
}

/// `faces` (one part) tapered, twisted or bent over `range` (see DeformSpec, DeformRange). With s a point's place along
/// the axis and w = clamp((s - from) / (to - from), 0, 1), eased by 3w² - 2w³ when 'smooth':
/// - taper scales the across part by 1 + (scale - 1) w;
/// - twist turns it about the axis by angleDeg w (exact at whole multiples of 90 degrees);
/// - bend bends the stretch from `from` to `to` into a circular arc of angleDeg toward `toward` (made square to the
///   axis; a negative angle bends away from it), radius R = (to - from) / θ, the axis line keeping its length; a point y
///   toward the bend sits at radius R - y, and past `to` the part is carried rigidly on the arc's end frame.
/// A corner's place s within FUZZ of `from` or `to` is taken as that end, so a section built on a range end counts as on
/// it whatever the rounding of a turned axis or an offset `through`. Before `from` nothing moves, and faces whose corners
/// all lie at or before `from` come back as the same objects. Each moved corner's normal is carried by the inverse
/// transpose of the map's Jacobian there (one-sided at a range end, from the side of the corner's face centroid) and made
/// unit; one more than 89 degrees (FALLBACK_MIN_DOT) from its new triangle takes that triangle's own normal, as
/// geometry/normals.ts does, and is counted (normalsPulled). Moved quads still flat and convex stay quads (mesh_faces,
/// is_good_quad); the others become two triangles (bentQuads). Edges whose ends turn more than COARSE_DEG apart are listed
/// (coarse).
/// Refuses, before building: a range with from not below to; a taper scale of 0 or below; a bend over 360 degrees; a
/// `toward` along the axis; a bend whose radius isn't larger than the part reaches toward its inside within the range
/// (naming a smaller angle and the asked angle over a longer stretch, each built first); past MAX_SHAPE_TRIANGLES.
/// After building: a corner whose Jacobian's determinant is 0 or below; the part running into itself: two of its points
/// landing on one place (a bend closing on itself), two triangles that share no point and meet anywhere but where their
/// faces met in the part given (carried by the deformation, within SNAP_FT plus how far each strays from it), for a bend
/// also the pieces of a triangle turning past COARSE_DEG cut to turn at most that and placed by the bend (tested against
/// what reaches outside the range, the only things a bend can run them into), or two that share no point brought under
/// SNAP_FT apart from at least that; any faceFaults count the part given had at 0 (a taper can thin a triangle under the
/// sliver line), and a closed shell of the part turned inside out: the sign of the volume it holds changed from the part
/// given, each shell (the faces joined edge to edge) judged on its own, those open or holding no volume left out; the
/// place is named unless every shell judged turned. Those last name a scale nearer 1 or a smaller angle only when it
/// was built first (HINT_SHARES, buildsHint), under the same checks.
pub fn deform_faces(faces: &Arc<Mesh>, deform: &DeformSpec, range: &DeformRange, what: &str) -> Result<Deformed, SohError> {
    run(faces, deform, range, what, true)
}

/// Advice for a refusal: its words, and the value they name as data.
struct Advice {
    text: String,
    suggest: Option<Value>,
}

/// What a refusal looks for another value with.
struct Asked<'a> {
    faces: &'a Arc<Mesh>,
    deform: &'a DeformSpec,
    range: &'a DeformRange,
    what: &'a str,
    p: &'a Plan,
    /// Whether a refusal names another value: not in a try of one.
    hints: bool,
}

impl Asked<'_> {
    /// The first of `tries` that builds.
    fn first<T: Clone>(&self, tries: &[T], with: &dyn Fn(&T) -> (DeformSpec, DeformRange)) -> Result<Option<T>, SohError> {
        let mut fault = None;
        let mut most = tries.len();
        let found = builds_hint(
            tries,
            &mut |t| {
                let (d, r) = with(t);
                match run(self.faces, &d, &r, self.what, false) {
                    Ok(_) => true,
                    Err(e) => {
                        if e.kind != "SohError" {
                            fault.get_or_insert(e);
                        }
                        false
                    }
                }
            },
            &mut most,
        );
        fault.map_or(Ok(found), Err)
    }

    /// The asked angle, signed as given (twist and bend).
    fn angle(&self) -> f64 {
        match self.deform {
            DeformSpec::Taper { .. } => 0.0,
            DeformSpec::Twist { twist } => twist.angle_deg + 0.0,
            DeformSpec::Bend { bend } => bend.angle_deg + 0.0,
        }
    }

    fn with_angle(&self, angle_deg: f64) -> DeformSpec {
        match self.deform {
            DeformSpec::Bend { bend } => DeformSpec::Bend { bend: DeformSpecBend { angle_deg, toward: bend.toward } },
            _ => DeformSpec::Twist { twist: DeformSpecTwist { angle_deg } },
        }
    }

    /// The first of `angles` that builds.
    fn first_angle(&self, angles: &[f64]) -> Result<Option<f64>, SohError> {
        self.first(angles, &|d| (self.with_angle(*d), self.range.clone()))
    }

    /// A deformer's value as a suggestion: at ['deform', 'taper', 'scale'], ['deform', 'bend', 'angleDeg'].
    fn suggest(&self, field: &str, value: Value) -> Option<Value> {
        Some(suggestion("deformPart", &["deform", self.p.kind.name(), field], value))
    }

    /// Advice for a fault the deformation made: a scale nearer 1 or a smaller angle that builds, with that value as data,
    /// else only that none tried did.
    fn nearer(&self) -> Result<Advice, SohError> {
        let p = self.p;
        let none = Advice { text: if p.kind == Kind::Taper { "no scale nearer 1 that was tried builds" } else { "no smaller angle that was tried builds" }.into(), suggest: None };
        if !self.hints {
            return Ok(none);
        }
        if let DeformSpec::Taper { taper } = self.deform {
            let two = matches!(taper.scale, DeformSpecTaperScale::Pair(_));
            let mut tries: Vec<Vec2> = vec![];
            for f in HINT_SHARES {
                let k = p.k.map(|k| rounded(1.0 + (k - 1.0) * f));
                if k[0] > 0.0 && k[1] > 0.0 && k != [1.0, 1.0] && !tries.contains(&k) && k != p.k {
                    tries.push(k);
                }
            }
            let with = |k: &Vec2| (DeformSpec::Taper { taper: DeformSpecTaper { scale: if two { DeformSpecTaperScale::Pair(*k) } else { DeformSpecTaperScale::Number(k[0]) } } }, self.range.clone());
            let Some(k) = self.first(&tries, &with)? else { return Ok(none) };
            let (text, value) = if two { (format!("[{}, {}]", num(k[0]), num(k[1])), Value::List(k.map(|k| Value::Num(rounded(k))).to_vec())) } else { (num(k[0]), Value::Num(rounded(k[0]))) };
            return Ok(Advice { text: format!("a taper to {text} builds"), suggest: self.suggest("scale", value) });
        }
        let mut tries: Vec<f64> = vec![];
        for f in HINT_SHARES {
            let d = rounded(self.angle() * f);
            if d != 0.0 && d != self.angle() && !tries.contains(&d) {
                tries.push(d);
            }
        }
        Ok(match self.first_angle(&tries)? {
            None => none,
            Some(d) => Advice { text: format!("a {} of {}° builds", p.kind.name(), num(d)), suggest: self.suggest("angleDeg", Value::Num(rounded(d))) },
        })
    }

    /// The refusal of a fault the deformation made, with advice.
    fn fault(&self, text: &str) -> SohError {
        match self.nearer() {
            Ok(n) => SohError { suggest: n.suggest, ..SohError::new(format!("{}: {text}; {}", self.what, n.text)) },
            Err(e) => e,
        }
    }

    fn runs_in(&self, x: &Vec3) -> SohError {
        SohError::new(format!("{}: the {} makes the part run into itself at {}", self.what, self.p.kind.name(), at(x)))
    }

    /// The refusal of a bend whose radius isn't larger than the part reaches toward its inside.
    fn too_tight(&self, reach: f64, place: &Vec3) -> Result<SohError, SohError> {
        let p = self.p;
        let l = p.to - p.from;
        let why = format!("{}: the bend's radius is {} but the part reaches {} toward the inside of the bend at {}", self.what, metres(p.r, None), metres(reach, None), at(place));
        let (mut angle, mut stretch) = (None, None);
        let once = |list: Vec<f64>, keep: &dyn Fn(f64) -> bool| {
            let mut out: Vec<f64> = vec![];
            for x in list {
                if keep(x) && !out.contains(&x) {
                    out.push(x);
                }
            }
            out
        };
        if self.hints {
            // The reach test passes for an angle under L / reach (radians): the whole degrees below it, stepping down.
            let most = ((l / reach) * 180.0) / std::f64::consts::PI;
            let top = most.ceil() - 1.0;
            let sign = if self.angle() < 0.0 { -1.0 } else { 1.0 };
            let tries = if top >= 1.0 {
                vec![top, top - 1.0, top - 2.0, top - 5.0, js_round(top * 0.75), js_round(top / 2.0), js_round(top / 4.0), 1.0]
            } else {
                vec![rounded(most * 0.9), rounded(most / 2.0)]
            };
            let angles: Vec<f64> = once(tries, &|d| d > 0.0 && d < most).into_iter().map(|d| sign * d).collect();
            angle = self.first_angle(&angles)?;
            // The asked angle over a stretch long enough that its radius clears the reach, rounded up to a shown length.
            let least = ((p.deg * std::f64::consts::PI) / 180.0) * reach;
            let lengths = once(STRETCH_TRIES.map(|k| shown_up(k * least)).to_vec(), &|x| x > l);
            stretch = self.first(&lengths, &|x| (self.deform.clone(), DeformRange { to: p.from + x, ..self.range.clone() }))?;
        }
        let over = |stretch: f64| format!("{}° over {} of the axis", num(self.angle()), metres(stretch, None));
        // The angle is carried as data where one builds, else the stretch as the range's `to`.
        let suggest = match (angle, stretch) {
            (Some(a), _) => self.suggest("angleDeg", Value::Num(rounded(a))),
            (None, Some(s)) => Some(suggestion("deformPart", &["range", "to"], Value::Num(p.from + s))),
            _ => None,
        };
        let advice = match (angle, stretch) {
            (Some(a), Some(s)) => format!("a bend of {}° builds, and so does {}", num(a), over(s)),
            (Some(a), None) => format!("a bend of {}° builds", num(a)),
            (None, Some(s)) => format!("a bend of {} builds", over(s)),
            (None, None) => "bend less, or over a longer stretch".into(),
        };
        Ok(SohError { suggest, ..SohError::new(format!("{why}; {advice}")) })
    }
}

/// deform_faces; `hints` false for a try of another value, whose refusals name none.
fn run(faces: &Arc<Mesh>, deform: &DeformSpec, range: &DeformRange, what: &str, hints: bool) -> Result<Deformed, SohError> {
    let p = &plan_of(deform, range, what)?;
    let count = f64::from(triangle_count(faces));
    if count > max_shape_triangles() {
        return Err(over_budget(what, &format!("the part has {}", triangles_text(count)), None, None));
    }
    if p.still() {
        return Ok(Deformed { faces: faces.clone(), bent_quads: 0.0, normals_pulled: 0.0, coarse: vec![] });
    }
    let word = p.kind.name();
    let asked = Asked { faces, deform, range, what, p, hints };

    let mut m = to_mesh(faces);
    let q: Vec<Vec3> = m
        .pos
        .iter()
        .map(|x| {
            let l = p.local(x);
            [p.snap(l[0]), l[1], l[2]]
        })
        .collect();
    let q_of = |v: u32| &q[v as usize];
    // A face moves when any corner lies past `from`.
    let mut moved = vec![false; faces.faces() as usize];
    for t in &m.tris {
        if t.v.iter().any(|i| q_of(*i)[0] > p.from) {
            moved[t.face as usize] = true;
        }
    }
    let raw = faces.shape.pos.view();
    let center_s: Vec<f64> = (0..faces.faces())
        .map(|f| {
            let cs = faces.corners(f);
            let n = cs.len() as f64;
            if moved[f as usize] { raw.iter_of(cs).fold(0.0, |s, x| s + p.along(x)) / n } else { 0.0 }
        })
        .collect();

    if p.kind == Kind::Bend {
        // How far the part reaches toward the bend's inside within the range: its corners there, and where its edges cross
        // the range's ends.
        let mut reach = f64::NEG_INFINITY;
        let mut place = [0.0; 3];
        let mut take = |y: f64, x: Vec3| {
            if y > reach {
                reach = y;
                place = x;
            }
        };
        for t in m.tris.iter().filter(|t| moved[t.face as usize]) {
            for k in 0..3 {
                let (a, b) = (t.v[k], t.v[(k + 1) % 3]);
                let (qa, qb) = (q_of(a), q_of(b));
                let (pa, pb) = (&m.pos[a as usize], &m.pos[b as usize]);
                if qa[0] >= p.from && qa[0] <= p.to {
                    take(qa[1], *pa);
                }
                for end in [p.from, p.to] {
                    if (qa[0] - end) * (qb[0] - end) < 0.0 {
                        let w = (end - qa[0]) / (qb[0] - qa[0]);
                        take(qa[1] + w * (qb[1] - qa[1]), [0, 1, 2].map(|k| pa[k] + w * (pb[k] - pa[k])));
                    }
                }
            }
        }
        if reach >= p.r {
            return Err(asked.too_tight(reach, &place)?);
        }
    }

    // Move the points, then list the faces' edges (not a quad's diagonal) a moved face uses that turn too far.
    let uses = edge_uses(&m);
    let pos: Vec<Vec3> = m.pos.iter().zip(&q).map(|(x, q)| if q[0] <= p.from { *x } else { p.world(&p.map_local(q)) }).collect();
    let mut coarse: Vec<DeformedCoarse> = vec![];
    for (&(a, b), users) in uses.iter() {
        if !users.iter().any(|i| moved[m.tris[*i as usize].face as usize]) || (users.len() == 2 && m.tris[users[0] as usize].quad_of == Some(users[1])) {
            continue;
        }
        let turn = (p.turn_at(q_of(a)[0]) - p.turn_at(q_of(b)[0])).abs();
        if turn > COARSE_DEG {
            let (x, y) = (&pos[a as usize], &pos[b as usize]);
            coarse.push(DeformedCoarse { at: z0([0, 1, 2].map(|k| (x[k] + y[k]) / 2.0)), turn_deg: turn });
        }
    }
    // Then carry each moved corner's normal.
    for t in m.tris.iter_mut().filter(|t| moved[t.face as usize]) {
        let cs = center_s[t.face as usize];
        for (v, c) in t.v.iter().zip(&mut t.c) {
            let qk = &q[*v as usize];
            // The face's side of the corner; a face lying on the range end (within FUZZ) takes none.
            let piece = p.piece_of(qk[0], if (cs - qk[0]).abs() <= FUZZ { 0.0 } else { js_sign(cs - qk[0]) });
            if piece == Piece::Before {
                continue;
            }
            let [c0, c1, c2] = p.jacobian(qk, piece);
            let a = cross(&c1, &c2);
            if !(dot(&c0, &a) > 0.0) {
                return Err(asked.runs_in(&pos[*v as usize]));
            }
            let nl = [0, 1, 2].map(|k| dot(&c.normal, &p.f[k]));
            let b = cross(&c2, &c0);
            let d = cross(&c0, &c1);
            let n = p.world_dir(&[0, 1, 2].map(|k| nl[0] * a[k] + nl[1] * b[k] + nl[2] * d[k]));
            let l = len(&n);
            if l > 0.0 {
                c.normal = z0([n[0] / l, n[1] / l, n[2] / l]);
            }
        }
    }
    let given0 = std::mem::replace(&mut m.pos, pos);

    let out = match mesh_faces(&m, Some(faces), Some("meshFaces")) {
        Ok(out) => out,
        Err(e) => {
            let Some(body) = e.message.strip_prefix("meshFaces: ").filter(|_| e.kind == "SohError") else { return Err(e) };
            // The kernel's words are for a hand edit ("move those corners apart"); here the deformation made the fault.
            let body = body.rfind(';').filter(|i| body[i + 1..].starts_with(' ')).map_or(body, |i| &body[..i]);
            return Err(asked.fault(&match body.strip_prefix("it would have ") {
                Some(fault) => format!("the {word} leaves {fault}"),
                None => format!("{body} after the {word}"),
            }));
        }
    };

    // Quads that bent, and normals more than 89 degrees from their triangle, which take its own.
    let given = given_back(&m, faces, &out);
    let moved_quads = (0..faces.faces()).filter(|f| moved[*f as usize] && faces.kind(*f) == 2).count();
    let kept_quads = (0..out.faces()).filter(|f| !given[*f as usize] && out.kind(*f) == 2).count();
    let mut pulled: Vec<(u32, Vec3)> = vec![];
    {
        let (pos, nrm, least) = (out.shape.pos.view(), out.nrm.view(), fallback_min_dot());
        for t in (0..out.faces()).filter(|f| !given[*f as usize]).flat_map(|f| out.tris(f)) {
            let tri = pos.tri(t).map(|p| *p);
            if tri_collapsed(&tri) {
                continue;
            }
            let n = z0(tri_normal(&tri));
            pulled.extend((3 * t..3 * t + 3).filter(|c| !(dot(nrm.at(*c), &n) >= least)).map(|c| (c, n)));
        }
    }
    let normals_pulled = pulled.len() as f64;
    let out = if pulled.is_empty() {
        out
    } else {
        let mut c = Columns::of(&out);
        c.nrm = c.nrm.set(pulled);
        c.finish(Some(&out))
    };

    // Each point's faces, ascending.
    let mut faces_at: Vec<Vec<u32>> = vec![vec![]; m.pos.len()];
    for t in &m.tris {
        for i in t.v {
            let l = &mut faces_at[i as usize];
            if l.last() != Some(&t.face) {
                l.push(t.face);
            }
        }
    }
    // Two points of the part landing on one place: the part closes on itself (a bend of a full turn brings its end cap
    // onto its start); refused after the fault scan, which names a collapse better. Two corners of one face landing
    // together are that face collapsing instead, which mesh_faces and the fault scan name. The points are welded in the
    // mesh's order, so with none landing together a point's id is its index.
    let mut weld = Welder::new();
    let mut closes: Option<Vec3> = None;
    for (i, x) in m.pos.iter().enumerate() {
        let j = weld.id(x) as usize;
        if j != i && closes.is_none() && !faces_at[i].iter().any(|f| faces_at[j].contains(f)) {
            closes = Some(*x);
        }
    }

    let scan = Scan::new(p, &m, &given0, &out, &given, faces_at, &mut weld, uses.iter().map(|(e, _)| *e));
    // A refusal names the first fault in this order: a meeting, a fault the part didn't have, closing on itself, a near
    // contact. A try of another value (hints false) is only asked whether it builds, so it takes the cheap checks first
    // and scans for meetings only when they pass: a value that fails them costs no scan.
    let meetings = || scan.meetings().map_err(|x| asked.runs_in(&x));
    let shells = Shells { m: &m, given0: &given0, faces, uses: uses.iter().map(|(e, l)| (*e, &l[..])).collect() };
    let near;
    if hints {
        near = meetings()?;
        sound(&asked, &shells, &out, &given)?;
        if let Some(x) = closes {
            return Err(asked.runs_in(&x));
        }
    } else {
        sound(&asked, &shells, &out, &given)?;
        if let Some(x) = closes {
            return Err(asked.runs_in(&x));
        }
        near = meetings()?;
    }
    if let Some(x) = near {
        return Err(asked.runs_in(&x));
    }
    Ok(Deformed { faces: out, bent_quads: moved_quads as f64 - kept_quads as f64, normals_pulled, coarse })
}

/// Where two faces of the part given met (two of their triangles sharing no point, meeting), carried by the
/// deformation: each meeting's segment, or the patch two triangles in one plane share, cut into pieces and mapped.
#[derive(Default)]
struct Place {
    segs: Vec<[Vec3; 2]>,
    tris: Vec<Tri>,
}

/// A triangle of the result, or a piece of one cut, for a bend's check between corners.
struct Piece3 {
    t: Tri,
    g: Tri,
    i: usize,
    cut: bool,
    /// How far it strays, once worked out.
    e: Cell<Option<f64>>,
    /// Its place in the order the pieces are made in (triangle, then piece): a refusal names the first.
    key: u64,
    /// Whether it can be hit: in the grid.
    out: bool,
}

/// More than the most pieces one triangle is cut into: (360 / COARSE_DEG)², 324.
const KEY: u64 = 1024;

/// A face of the part given, or a triangle of the result that lies on none.
type FaceKey = (bool, u32);

/// The scans for the part running into itself: two triangles, one of them moved, that share no point and meet, or that
/// the deformation brought under SNAP_FT apart from at least that (a near contact neither shared nor clear), unless an
/// edge joins them (the sides of a taper's small end stay a small face apart).
struct Scan<'a> {
    p: &'a Plan,
    /// The part's points as given.
    given0: &'a [Vec3],
    /// The result's triangles, whether each is new, and its points' ids.
    tris: Vec<Tri>,
    is_new: Vec<bool>,
    ids: Vec<[u32; 3]>,
    /// The points an edge joins each point to.
    joined: Vec<Vec<u32>>,
    faces_at: Vec<Vec<u32>>,
    /// Each face's triangles as given.
    in_face: Vec<Vec<Tri>>,
    strayed: Vec<Cell<Option<f64>>>,
    places: RefCell<HashMap<(FaceKey, FaceKey), Rc<Place>>>,
    near0: RefCell<HashMap<(u32, u32), bool>>,
}

fn shares(x: &Tri, y: &Tri) -> bool {
    x.iter().any(|a| y.iter().any(|b| fuzzy_eq(a, b)))
}

/// The point of `t` at weights (1 - a - b, a, b) on its corners.
fn bary(t: &Tri, a: f64, b: f64) -> Vec3 {
    let c = 1.0 - a - b;
    [0, 1, 2].map(|k| t[0][k] * c + t[1][k] * a + t[2][k] * b)
}

fn box_of(t: &Tri, pad: f64) -> [Vec3; 2] {
    [[0, 1, 2].map(|k| js_min(js_min(t[0][k], t[1][k]), t[2][k]) - pad), [0, 1, 2].map(|k| js_max(js_max(t[0][k], t[1][k]), t[2][k]) + pad)]
}

fn boxes_meet([lo, hi]: &[Vec3; 2], b: &[Vec3; 2]) -> bool {
    (0..3).all(|k| lo[k] <= b[1][k] && hi[k] >= b[0][k])
}

fn away(x: &Vec3, pl: &Place) -> f64 {
    let mut d = f64::INFINITY;
    for [a, b] in &pl.segs {
        d = js_min(d, segment_distance(x, x, a, b).d);
    }
    for t in pl.tris.iter().filter(|t| !tri_collapsed(t)) {
        d = js_min(d, len(&sub(&closest_on_tri(x, t), x)));
    }
    d
}

impl<'a> Scan<'a> {
    fn new(p: &'a Plan, m: &HullMesh, given0: &'a [Vec3], out: &Mesh, given: &[bool], faces_at: Vec<Vec<u32>>, weld: &mut Welder, edges: impl Iterator<Item = (u32, u32)>) -> Scan<'a> {
        let (mut tris, mut is_new, mut ids) = (vec![], vec![], vec![]);
        for (f, t) in tris_of(out) {
            ids.push(t.map(|x| weld.id(&x)));
            tris.push(t);
            is_new.push(!given[f as usize]);
        }
        let mut joined: Vec<Vec<u32>> = vec![vec![]; given0.len()];
        for (a, b) in edges {
            joined[a as usize].push(b);
            joined[b as usize].push(a);
        }
        // The faces of the part given that a triangle's corners all lie on, and their triangles as given. By face, not by
        // triangle, since a quad's diagonal may fall differently once it moves.
        let mut in_face: Vec<Vec<Tri>> = vec![vec![]; given.len().max(m.tris.iter().map(|t| t.face as usize + 1).max().unwrap_or(0))];
        for t in &m.tris {
            in_face[t.face as usize].push(t.v.map(|v| given0[v as usize]));
        }
        let strayed = vec![Cell::new(None); tris.len()];
        Scan { p, given0, tris, is_new, ids, joined, faces_at, in_face, strayed, places: RefCell::default(), near0: RefCell::default() }
    }

    /// Triangle i as it was given.
    fn was(&self, i: usize) -> Tri {
        std::array::from_fn(|k| self.given0.get(self.ids[i][k] as usize).copied().unwrap_or(self.tris[i][k]))
    }

    fn on_face(&self, v: u32, f: u32) -> bool {
        self.faces_at.get(v as usize).is_some_and(|l| l.contains(&f))
    }

    fn face_of(&self, i: usize) -> Option<u32> {
        let ids = &self.ids[i];
        self.faces_at.get(ids[0] as usize)?.iter().copied().find(|f| ids.iter().all(|a| self.on_face(*a, *f)))
    }

    /// How far a straight triangle strays from where the deformation takes the same point of its triangle as given: the
    /// most, over a grid of CHORD_GRID steps a side, between a point of the triangle and the map of the point at the same
    /// weights on the given one.
    fn strays(&self, t: &Tri, g: &Tri) -> f64 {
        let n = f64::from(CHORD_GRID);
        let mut e = 0.0;
        for a in 0..=CHORD_GRID {
            for b in 0..=CHORD_GRID - a {
                let (a, b) = (f64::from(a) / n, f64::from(b) / n);
                e = js_max(e, len(&sub(&bary(t, a, b), &self.p.map(&bary(g, a, b)))));
            }
        }
        e
    }

    fn stray_of(&self, i: usize) -> f64 {
        self.strayed[i].get().unwrap_or_else(|| {
            let e = if self.is_new[i] { self.strays(&self.tris[i], &self.was(i)) } else { 0.0 };
            self.strayed[i].set(Some(e));
            e
        })
    }

    fn carry_seg(&self, a: &Vec3, b: &Vec3, pl: &mut Place) {
        let turn = (self.p.turn_at(self.p.along(a)) - self.p.turn_at(self.p.along(b))).abs();
        let n = js_max(f64::from(PLACE_PIECES), (turn / (COARSE_DEG / 4.0)).ceil());
        let mut prev = self.p.map(a);
        for k in 1..=n as u32 {
            let x = self.p.map(&add(a, &scale(&sub(b, a), f64::from(k) / n)));
            pl.segs.push([prev, x]);
            prev = x;
        }
    }

    fn place_of(&self, xs: &[Tri], ys: &[Tri]) -> Place {
        let mut place = Place::default();
        for (x, y) in xs.iter().flat_map(|x| ys.iter().map(move |y| (x, y))) {
            if shares(x, y) {
                continue;
            }
            let mut pts: Vec<Vec3> = vec![];
            for v in meeting_points(x, y) {
                if !pts.iter().any(|w| fuzzy_eq(&v, w)) {
                    pts.push(v);
                }
            }
            if pts.is_empty() {
                continue;
            }
            if pts.len() <= 2 {
                self.carry_seg(&pts[0], &pts[pts.len() - 1], &mut place);
                continue;
            }
            // In one plane: the patch, as a fan about its center round the points in turn, edges and all.
            let c = scale(&pts.iter().fold([0.0; 3], |s, v| add(&s, v)), 1.0 / pts.len() as f64);
            let n = tri_normal(x);
            let u0 = pts.iter().map(|v| sub(v, &c)).reduce(|best, v| if len(&v) > len(&best) { v } else { best }).unwrap_or([0.0; 3]);
            let long = len(&u0);
            let u = scale(&u0, 1.0 / if long > 0.0 { long } else { 1.0 });
            let w = cross(&n, &u);
            let angle = |a: &Vec3| atan2(dot(&sub(a, &c), &w), dot(&sub(a, &c), &u));
            pts.sort_by(|a, b| (angle(a) - angle(b)).partial_cmp(&0.0).unwrap_or(Ordering::Equal));
            for k in 0..pts.len() {
                let (a, b) = (&pts[k], &pts[(k + 1) % pts.len()]);
                self.carry_seg(a, b, &mut place);
                self.carry_seg(&c, a, &mut place);
                let g = [c, *a, *b];
                if tri_collapsed(&g) {
                    continue;
                }
                let at = |s: u32, t: u32| self.p.map(&bary(&g, f64::from(s) / f64::from(PLACE_PIECES), f64::from(t) / f64::from(PLACE_PIECES)));
                for i in 0..PLACE_PIECES {
                    for j in 0..PLACE_PIECES - i {
                        place.tris.push([at(i, j), at(i + 1, j), at(i, j + 1)]);
                        if i + j < PLACE_PIECES - 1 {
                            place.tris.push([at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)]);
                        }
                    }
                }
            }
        }
        place
    }

    fn place_for(&self, i: usize, j: usize) -> Rc<Place> {
        let key = |i: usize| -> FaceKey { self.face_of(i).map_or((false, i as u32), |f| (true, f)) };
        let given = |i: usize, k: FaceKey| if k.0 { self.in_face[k.1 as usize].clone() } else { vec![self.was(i)] };
        let (a, b) = (key(i), key(j));
        let both = (a.min(b), a.max(b));
        if let Some(r) = self.places.borrow().get(&both) {
            return r.clone();
        }
        let r = Rc::new(self.place_of(&given(i, a), &given(j, b)));
        self.places.borrow_mut().insert(both, r.clone());
        r
    }

    /// Whether triangles t and u (of output triangles i and j, straying ei and ej) meet only where the part given already
    /// met: every point of their meeting lies within SNAP_FT, plus how far the two stray, of where the faces of i and j
    /// met in the part given, carried by the deformation. Shells crossing in the input keep their contact; a face that
    /// comes round into a face it met elsewhere (a bend curling back through a crossbar in its stub) is a new meeting.
    fn met_there(&self, i: usize, j: usize, t: &Tri, u: &Tri, stray: &dyn Fn() -> f64) -> bool {
        let pl = self.place_for(i, j);
        if pl.segs.is_empty() && pl.tris.is_empty() {
            return false;
        }
        let tol = stray();
        meeting_points(t, u).iter().all(|x| away(x, &pl) <= tol)
    }

    /// Whether the faces of triangles i and j lay under SNAP_FT apart in the part given: two of their triangles, sharing no
    /// point, that did. (Near contacts are judged by face pair; meetings by place, above.)
    fn had_near(&self, i: usize, j: usize) -> bool {
        let close = |x: &Tri, y: &Tri| triangles_meet(x, y) || tri_distance(x, y) < SNAP_FT;
        let (Some(a), Some(b)) = (self.face_of(i), self.face_of(j)) else { return close(&self.was(i), &self.was(j)) };
        *self.near0.borrow_mut().entry((a.min(b), a.max(b))).or_insert_with(|| self.in_face[a as usize].iter().any(|x| self.in_face[b as usize].iter().any(|y| !shares(x, y) && close(x, y))))
    }

    fn next_to(&self, i: usize, j: usize) -> bool {
        self.ids[i].iter().any(|a| self.joined.get(*a as usize).is_some_and(|l| self.ids[j].iter().any(|b| l.contains(b))))
    }

    /// Err with the place of a meeting; else the first near contact, refused after the fault scan (a taper's pinched end is
    /// better named as the sliver it makes).
    fn meetings(&self) -> Result<Option<Vec3>, Vec3> {
        let grid = TriGrid::new(&self.tris);
        let mut near = None;
        for (i, t) in self.tris.iter().enumerate().filter(|(i, _)| self.is_new[*i]) {
            let [lo, hi] = box_of(t, SNAP_FT);
            for j in grid.near(&lo, &hi) {
                let j = j as usize;
                if j == i || (self.is_new[j] && j < i) || self.ids[i].iter().any(|x| self.ids[j].contains(x)) {
                    continue;
                }
                let u = &self.tris[j];
                if shares(t, u) {
                    continue;
                }
                // A meeting where the part already met (shells crossing in the input) is not one the deformation made.
                if triangles_meet(t, u) && !self.met_there(i, j, t, u, &|| SNAP_FT + self.stray_of(i) + self.stray_of(j)) {
                    return Err(center(t));
                }
                if near.is_none() && tri_distance(t, u) < SNAP_FT && !self.next_to(i, j) && !self.had_near(i, j) {
                    near = Some(center(t));
                }
            }
        }
        if self.p.kind == Kind::Bend {
            self.sweep()?;
        }
        Ok(near)
    }

    /// A bend can carry the part round into itself between its corners: a one-quad side bent 340 degrees is one chord
    /// from the stub to the curled end, and the chords cross nothing while the bend sweeps the end back through the stub.
    /// (A twist or taper can't: each turns or scales every slice across the axis on its own, one to one, so only the
    /// chords can meet, and the scan above sees them.) So the triangles turned more than COARSE_DEG across are cut into a
    /// grid of pieces each turned at most that, their points put where the bend takes them, and the pieces scanned: two
    /// meeting that touched nowhere in the part given, nor where its faces met, are refused (Err with the place).
    ///
    /// What a piece can hit. Within the range the bend puts the slice at each place along the axis on a half-plane of
    /// its own through the bend's axis (the line R toward the bend from the axis at `from`), turned by that place's
    /// share of the angle, and the reach test keeps every point there off that line. So two points within the range
    /// land together only if they started together, and a piece or triangle lying wholly within the range (turning at
    /// most COARSE_DEG) stays in the wedge between its first and last half-planes: two of them at different turns can't
    /// meet, and two at the same turn are the bend's own one-to-one picture of the part given, whose chords the scan
    /// above has judged. What the bend can run the part into is the rest: whatever reaches before `from` (the straight
    /// stub) or past `to` (the rigid tail, carried whole), and a face left in place on the plane of `from` that reaches
    /// the bend's axis or past it, where the reach test, which looks at moved faces, has not looked. At a full turn the
    /// half-planes of `from` and `to` are one, so there a piece touching either end counts with them. Only pairs with
    /// one of those are tested, found through a grid of those alone, so the work grows with the pieces near the stub
    /// and the tail, not with the pieces.
    fn sweep(&self) -> Result<(), Vec3> {
        let p = self.p;
        let n = self.tris.len();
        let (mut gs, mut s_at, mut cuts) = (Vec::with_capacity(n), Vec::with_capacity(n), Vec::with_capacity(n));
        for i in 0..n {
            let g = self.was(i);
            let s = g.map(|x| p.along(&x));
            let turns = s.map(|x| p.turn_at(x));
            let turn = js_max(js_max(turns[0], turns[1]), turns[2]) - js_min(js_min(turns[0], turns[1]), turns[2]);
            cuts.push(if self.is_new[i] && turn > COARSE_DEG { (turn / COARSE_DEG).ceil() as usize } else { 0 });
            gs.push(g);
            s_at.push(s);
        }
        if cuts.iter().all(|n| *n == 0) {
            return Ok(());
        }
        let full = p.deg >= 360.0;
        let outside = |s: f64| if full { s <= p.from + FUZZ || s >= p.to - FUZZ } else { s < p.from - FUZZ || s > p.to + FUZZ };
        let straddles = |i: usize| s_at[i].iter().any(|s| outside(*s));
        let whole = |i: usize, out: bool| Piece3 { t: self.tris[i], g: gs[i], i, cut: false, e: Cell::new(None), key: i as u64 * KEY, out };
        // The pieces of cut triangle i, in order; with `within`, only those that can be hit themselves or whose box meets it.
        let pieces_of = |i: usize, within: Option<&[Vec3; 2]>| -> Vec<Piece3> {
            let (n, g, s) = (cuts[i], &gs[i], &s_at[i]);
            let w = n + 1;
            let nf = n as f64;
            let mut was = vec![[0.0; 3]; w * w];
            let mut now = vec![[0.0; 3]; w * w];
            let mut all = [[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]];
            for a in 0..=n {
                for b in 0..=n - a {
                    let x = bary(g, a as f64 / nf, b as f64 / nf);
                    let y = p.map(&x);
                    was[a * w + b] = x;
                    now[a * w + b] = y;
                    for c in 0..3 {
                        if y[c] < all[0][c] {
                            all[0][c] = y[c];
                        }
                        if y[c] > all[1][c] {
                            all[1][c] = y[c];
                        }
                    }
                }
            }
            let straddles = straddles(i);
            let mut list = vec![];
            if within.is_some_and(|b| !straddles && !boxes_meet(&all, b)) {
                return list;
            }
            let s_p = |[a, b]: [usize; 2]| s[0] + ((s[1] - s[0]) * a as f64 + (s[2] - s[0]) * b as f64) / nf;
            let mut key = i as u64 * KEY;
            let mut put = |at: [[usize; 2]; 3]| {
                let mine = key;
                key += 1;
                let t = at.map(|[a, b]| now[a * w + b]);
                let out = straddles && at.iter().any(|x| outside(s_p(*x)));
                if within.is_some_and(|b| !out && !boxes_meet(&box_of(&t, 0.0), b)) {
                    return;
                }
                list.push(Piece3 { t, g: at.map(|[a, b]| was[a * w + b]), i, cut: true, e: Cell::new(None), key: mine, out });
            };
            for a in 0..n {
                for b in 0..n - a {
                    put([[a, b], [a + 1, b], [a, b + 1]]);
                    if a + b < n - 1 {
                        put([[a + 1, b], [a + 1, b + 1], [a, b + 1]]);
                    }
                }
            }
            list
        };
        // What can be hit: the triangles reaching outside the range, those left in place on the plane of `from` that aren't
        // wholly on the range's side of the bend's axis, and the cut pieces reaching outside.
        let mut hit: Vec<Piece3> = vec![];
        for i in 0..n {
            if cuts[i] == 0 {
                if straddles(i) || (!self.is_new[i] && !gs[i].iter().all(|x| p.local(x)[1] < p.r)) {
                    hit.push(whole(i, true));
                }
            } else if straddles(i) {
                hit.extend(pieces_of(i, None).into_iter().filter(|x| x.out));
            }
        }
        if hit.is_empty() {
            return Ok(());
        }
        let mut all = [[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]];
        for x in &hit {
            let [l, h] = box_of(&x.t, 0.0);
            for c in 0..3 {
                all[0][c] = js_min(all[0][c], l[c]);
                all[1][c] = js_max(all[1][c], h[c]);
            }
        }
        let lowest = hit.iter().filter(|x| x.cut).map(|x| x.key).min().unwrap_or(u64::MAX);
        let grid = TriGrid::new(&hit.iter().map(|x| x.t).collect::<Vec<_>>());
        let e_of = |x: &Piece3| {
            x.e.get().unwrap_or_else(|| {
                let e = if x.cut { self.strays(&x.t, &x.g) } else { self.stray_of(x.i) };
                x.e.set(Some(e));
                e
            })
        };
        // The first piece, in the order they are made, with a meeting to refuse (each pair is laid to its earlier cut piece).
        let mut first = u64::MAX;
        let mut first_at = None;
        let mut look = |x: &Piece3, first: &mut u64| {
            let [lo, hi] = box_of(&x.t, 0.0);
            for b in grid.near(&lo, &hi) {
                let b = &hit[b as usize];
                let (mut a, mut c) = (x, b);
                if x.cut && b.cut {
                    // Both in the grid: the pair comes up from each side; taken from the earlier.
                    if x.key == b.key || (x.out && b.key < x.key) {
                        continue;
                    }
                    if b.key < x.key {
                        (a, c) = (b, x);
                    }
                } else if b.cut {
                    (a, c) = (b, x);
                } else if !x.cut {
                    continue;
                }
                if a.key >= *first || shares(&a.t, &c.t) || !triangles_meet(&a.t, &c.t) {
                    continue;
                }
                // Pieces that touched in the part given (neighbors, or shells crossing there) meet where they met.
                if triangles_meet(&a.g, &c.g) || (a.i != c.i && self.met_there(a.i, c.i, &a.t, &c.t, &|| SNAP_FT + e_of(a) + e_of(c))) {
                    continue;
                }
                *first = a.key;
                first_at = Some(center(&a.t));
            }
        };
        for i in 0..n {
            // Nothing later can come first: the pieces from here on come after it, and so does every cut piece in the grid.
            if first <= i as u64 * KEY && first <= lowest {
                break;
            }
            if cuts[i] > 0 {
                pieces_of(i, Some(&all)).iter().for_each(|x| look(x, &mut first));
            } else if lowest < u64::MAX && !straddles(i) && boxes_meet(&box_of(&self.tris[i], 0.0), &all) {
                // A triangle within the range, not cut: only a cut piece reaching outside can hit it.
                look(&whole(i, false), &mut first);
            }
        }
        first_at.map_or(Ok(()), Err)
    }
}

/// A shell's triangles, and the sign of the volume it holds as given, or 0 for a shell left out of the inside-out check.
struct Shell {
    tris: Vec<u32>,
    sign: f64,
}

/// The part's shells: its triangles joined through the edges exactly two of them use (so two shells sharing an edge or
/// a corner stay two), and through the two sides of a T-junction (edges one triangle each uses, lying on one line and
/// overlapping, as open_edges pairs them), a face's triangles kept together, in the order of each shell's first
/// triangle (pooled pieces last). Pieces still open after that are pooled into one, judged as a shell when the pool
/// closes (open_edges): a closed part never escapes the check by falling apart. A pool still open is peeled: the faces
/// carrying its open edges are taken off, again until what is left closes or nothing is, and what is left is split
/// and judged the same way, so a closed shell joined to an open sheet (through an edge they share, or one side of a
/// T-junction) is still judged. `sign` is 0 for one holding no volume, by which is meant less than its area times
/// FUZZ / 2 (a sheet stored facing both ways: two sides under the weld's FUZZ apart), which has no side to turn to. Open
/// pieces, which have no inside, are not listed.
struct Shells<'a> {
    m: &'a HullMesh,
    given0: &'a [Vec3],
    faces: &'a Arc<Mesh>,
    uses: Vec<((u32, u32), &'a [u32])>,
}

/// An edge as a line: where it starts, its unit direction and its length.
struct Line {
    a: Vec3,
    u: Vec3,
    long: f64,
}

impl Line {
    /// None for one no longer than the tolerance.
    fn of(e: &Segment) -> Option<Line> {
        let d = sub(&e.b, &e.a);
        let long = len(&d);
        (long > COLLINEAR_TOL_FT).then(|| Line { a: e.a, u: scale(&d, 1.0 / long), long })
    }

    fn off(&self, q: &Vec3) -> f64 {
        let w = sub(q, &self.a);
        len(&sub(&w, &scale(&self.u, dot(&w, &self.u))))
    }

    /// Whether g lies along it, the two overlapping by more than the tolerance.
    fn overlaps(&self, g: &Segment) -> bool {
        if self.off(&g.a) > COLLINEAR_TOL_FT || self.off(&g.b) > COLLINEAR_TOL_FT {
            return false;
        }
        let s = dot(&sub(&g.a, &self.a), &self.u);
        let t = dot(&sub(&g.b, &self.a), &self.u);
        js_min(self.long, js_max(s, t)) - js_max(0.0, js_min(s, t)) > COLLINEAR_TOL_FT
    }
}

fn find(parent: &mut [u32], mut x: u32) -> u32 {
    while parent[x as usize] != x {
        parent[x as usize] = parent[parent[x as usize] as usize];
        x = parent[x as usize];
    }
    x
}

fn join(parent: &mut [u32], a: u32, b: u32) {
    let (x, y) = (find(parent, a), find(parent, b));
    if x != y {
        parent[x.max(y) as usize] = x.min(y);
    }
}

impl Shells<'_> {
    fn volume_of(&self, ts: &[u32], ps: &[Vec3]) -> f64 {
        let o = &ps[self.m.tris[ts[0] as usize].v[0] as usize];
        let mut v = 0.0;
        for i in ts {
            let [a, b, c] = self.m.tris[*i as usize].v.map(|v| sub(&ps[v as usize], o));
            v -= dot(&a, &cross(&b, &c));
        }
        v / 6.0
    }

    /// The pieces of the triangles `ts` (ascending), counting only the edges they use among themselves.
    fn pieces(&self, ts: &[u32]) -> Vec<Vec<u32>> {
        let mut has = vec![false; self.m.tris.len()];
        let mut parent: Vec<u32> = (0..self.m.tris.len() as u32).collect();
        let mut first_of: HashMap<u32, u32> = HashMap::new();
        for i in ts {
            has[*i as usize] = true;
            let k = *first_of.entry(self.m.tris[*i as usize].face).or_insert(*i);
            if k != *i {
                join(&mut parent, k, *i);
            }
        }
        let mut single: Vec<(Segment, u32)> = vec![];
        for ((a, b), all) in &self.uses {
            let mut users = all.iter().copied().filter(|u| has[*u as usize]);
            match (users.next(), users.next(), users.next()) {
                (Some(x), Some(y), None) => join(&mut parent, x, y),
                (Some(x), None, _) => single.push((Segment { a: self.given0[*a as usize], b: self.given0[*b as usize] }, x)),
                _ => {}
            }
        }
        // The sides of a T-junction: one edge's ends on the other's line, the two overlapping by more than the tolerance.
        for (i, (e, t)) in single.iter().enumerate() {
            let Some(line) = Line::of(e) else { continue };
            for (f, u) in &single[i + 1..] {
                if find(&mut parent, *t) != find(&mut parent, *u) && line.overlaps(f) {
                    join(&mut parent, *t, *u);
                }
            }
        }
        let mut lists: JsMap<u32, Vec<u32>> = JsMap::new();
        for i in ts {
            lists.get_or_set(find(&mut parent, *i), Vec::new).push(*i);
        }
        lists.into_entries().map(|(_, l)| l).collect()
    }

    /// The faces of triangles `ts`, each once, in their order.
    fn face_ids(&self, ts: &[u32]) -> Vec<u32> {
        let mut seen = HashSet::new();
        ts.iter().map(|i| self.m.tris[*i as usize].face).filter(|f| seen.insert(*f)).collect()
    }

    fn open_of(&self, ts: &[u32]) -> Vec<Segment> {
        let ids = self.face_ids(ts);
        if ids.len() == self.faces.faces() as usize && ids.iter().enumerate().all(|(i, f)| i as u32 == *f) {
            return open_edges(self.faces);
        }
        let mut b = MeshBuilder::new(ts.len(), ids.len());
        for f in ids {
            b.copy_face(self.faces, f);
        }
        open_edges(&b.finish(None))
    }

    fn judge(&self, ts: Vec<u32>) -> Shell {
        let v = self.volume_of(&ts, self.given0);
        let mut area = 0.0;
        for i in &ts {
            let [a, b, c] = self.m.tris[*i as usize].v.map(|v| self.given0[v as usize]);
            area += len(&cross(&sub(&b, &a), &sub(&c, &a))) / 2.0;
        }
        Shell { tris: ts, sign: if v.abs() > (area * FUZZ) / 2.0 { js_sign(v) } else { 0.0 } }
    }

    /// The faces of `ts` to peel off for its open edges `open` (open_edges gives each as a triangle stores it). First
    /// those with a free edge, an open edge no other stored edge of `ts` lies along (by more than the pairing
    /// tolerance): a sheet hung on a shell. Taking off every face with an open edge would take a shell's side too when
    /// the sheet's edge is one side of a T-junction on it, as the side's edge across the T-junction is then open.
    /// Only when no edge is free, every face with an open edge.
    fn to_peel(&self, ts: &[u32], open: &[Segment]) -> HashSet<u32> {
        let pos = self.faces.shape.pos.view();
        let mut edges: Vec<(Segment, u32)> = vec![];
        for f in self.face_ids(ts) {
            for t in self.faces.tris(f) {
                let t = pos.tri(t);
                edges.extend((0..3).map(|k| (Segment { a: *t[k], b: *t[(k + 1) % 3] }, f)));
            }
        }
        let same = |e: &Segment, g: &Segment| (fuzzy_eq(&e.a, &g.a) && fuzzy_eq(&e.b, &g.b)) || (fuzzy_eq(&e.a, &g.b) && fuzzy_eq(&e.b, &g.a));
        let grid = TriGrid::new(&edges.iter().map(|(g, _)| [g.a, g.b, g.b]).collect::<Vec<_>>());
        let near = |e: &Segment| grid.near(&[0, 1, 2].map(|k| js_min(e.a[k], e.b[k]) - COLLINEAR_TOL_FT), &[0, 1, 2].map(|k| js_max(e.a[k], e.b[k]) + COLLINEAR_TOL_FT));
        let free = |e: &Segment| Line::of(e).is_some_and(|line| !near(e).iter().any(|g| !same(e, &edges[*g as usize].0) && line.overlaps(&edges[*g as usize].0)));
        let carrying = |some: &mut dyn Iterator<Item = &Segment>| {
            let mut hit = HashSet::new();
            for e in some {
                hit.extend(near(e).iter().map(|g| &edges[*g as usize]).filter(|(g, _)| same(e, g)).map(|(_, f)| *f));
            }
            hit
        };
        let loose = carrying(&mut open.iter().filter(|e| free(e)));
        if loose.is_empty() { carrying(&mut open.iter()) } else { loose }
    }

    /// The shells of triangles `ts`. Each call's `ts` is smaller than the last's open pool (the pool closes, or peeling
    /// takes at least one face off).
    fn take(&self, ts: &[u32], found: &mut Vec<Shell>) {
        let mut open: Vec<u32> = vec![];
        for piece in self.pieces(ts) {
            if self.open_of(&piece).is_empty() {
                found.push(self.judge(piece));
            } else {
                open.extend(piece);
            }
        }
        if open.is_empty() {
            return;
        }
        open.sort_unstable();
        let mut peeled = false;
        loop {
            let edges = self.open_of(&open);
            if edges.is_empty() {
                break;
            }
            let off = self.to_peel(&open, &edges);
            if off.is_empty() {
                return;
            }
            open.retain(|i| !off.contains(&self.m.tris[*i as usize].face));
            peeled = true;
            if open.is_empty() {
                return;
            }
        }
        if peeled {
            self.take(&open, found);
        } else {
            found.push(self.judge(open));
        }
    }
}

/// No fault the part didn't have: face_faults' counts that were 0 stay 0. A taper can thin a triangle under the sliver
/// line, a bend fold one flat; a thin one counts where it is at fault by the flat face it lies in (hull/thin.rs). A closed shell stays the way out it was given: a box with no inner sections bent past
/// 180 degrees has its sides' chords cross over and comes out inside out, with nothing touching.
fn sound(asked: &Asked<'_>, shells: &Shells<'_>, out: &Arc<Mesh>, given: &[bool]) -> Result<(), SohError> {
    let word = asked.p.kind.name();
    let before = face_faults(shells.faces);
    let mut after = face_faults(out);
    if (before.slivers == 0.0 && after.slivers > 0.0) || (before.lit_behind == 0.0 && after.lit_behind > 0.0) {
        after = faults_by_face(out);
    }
    let thin = format!("a triangle thinner than the {} sliver line", snap_text());
    let first = |l: &[Vec3], i: usize| l.get(i).copied().unwrap_or_default();
    let point = || first(&after.points, 0);
    type Where<'a> = &'a dyn Fn() -> Vec3;
    let kinds: [(f64, f64, &str, Where<'_>); 7] = [
        (before.degenerate, after.degenerate, "a triangle with no area", &|| fault_at(out, given, true).unwrap_or_else(point)),
        (before.slivers, after.slivers, &thin, &|| fault_at(out, given, false).unwrap_or_else(point)),
        (before.lit_behind, after.lit_behind, "a corner lit from behind", &point),
        (before.t_junctions, after.t_junctions, "a corner on another face's edge", &point),
        (before.open, after.open, "an open edge", &point),
        (before.odd_edges, after.odd_edges, "an edge on more than two faces", &|| first(&after.odd_points, 0)),
        (before.repeated, after.repeated, "a triangle stored twice", &|| first(&after.odd_points, after.odd_edges as usize)),
    ];
    for (was, is, text, place) in kinds {
        if was == 0.0 && is > 0.0 {
            return Err(asked.fault(&format!("the {word} leaves {text} at {}", at(&place()))));
        }
    }
    // Shell by shell, each against its own sign as given: added up, a small shell turned inside out hides behind a
    // larger one that is not (a one-quad fin beside a finely lofted body), and a hollow's inner shell, wound inwards
    // on purpose, must stay as it is.
    let mut judged = vec![];
    shells.take(&(0..shells.m.tris.len() as u32).collect::<Vec<_>>(), &mut judged);
    judged.retain(|s| s.sign != 0.0);
    let pos = &shells.m.pos;
    let turned: Vec<&Shell> = judged.iter().filter(|s| js_sign(shells.volume_of(&s.tris, pos)) != s.sign).collect();
    let Some(one) = turned.first() else { return Ok(()) };
    if turned.len() == judged.len() {
        return Err(asked.fault(&format!("the {word} turns the part inside out")));
    }
    let mut seen = HashSet::new();
    let sum = one.tris.iter().flat_map(|i| shells.m.tris[*i as usize].v).filter(|v| seen.insert(*v)).fold([0.0; 3], |s, v| add(&s, &pos[v as usize]));
    let mid = scale(&sum, 1.0 / seen.len() as f64);
    Err(asked.fault(&format!("the {word} turns a shell of the part inside out at {}", at(&z0(mid)))))
}
