// SPDX-License-Identifier: MIT
//! The record of a body: a Hull or Mesh part that remembers the points, lines and areas it was shaped with. It is one of the kinds of `drawings`
//! (drawings.rs), so copies, moves, pastes, links and undo take it along as they do a form. What it means is in build/body: net.rs reads it with its
//! neighbors, skin.rs makes the faces of it.
//!
//! - **Ids** count up from `next`, one row for points, lines, areas and steps together, and none is given twice.
//! - **Everything is in the body's own frame.** A part that is moved, scaled or mirrored whole changes `frame` alone.
//! - **An area's ring** goes round counterclockwise, seen from outside. A mirrored frame turns that over, which `net::placed` sees to.
//! - **Handles and inner points are ways, not places:** each from its end of the line, or from where the rules alone put it. So they go along when a point is
//!   moved, and nothing has to be done to them.
//! - **What is false or left to the rules isn't written:** `corner`, `straight`, `hard`, `turned`, `handles`, `held`, `steps` and `inner` are there only when they
//!   say something.
//! - **The print** says what its faces were when they were made (`Print`), for a build whose rules make others of the same net.

use super::given::{flag, list, num, nums, num_list, obj, one_of, rest, str_value, word, Out};
use super::links::placement;
use super::types::{Axis, Extra};
use crate::build::body::net::Net;
use crate::build::shapes::WedgeSlope;
use crate::format::errors::SohError;
use crate::js::json::Map;
use crate::model::args::{is_int, FromValue};
use crate::model::mat4::Mat4;
use crate::vec3::Vec3;
use crate::wire::Value;
use std::sync::Arc;

/// More areas than this is no body.
pub const MOST_AREAS: usize = 20_000;
/// The most steps a line may be told to have.
pub const MOST_STEPS: u16 = 64;
/// A cutter may have been cut itself, and so on, but no deeper than this.
const DEEPEST: usize = 4;

#[derive(Clone, PartialEq, Debug)]
pub struct BodyDrawing {
    /// From its own frame to the ship.
    pub frame: Mat4,
    pub points: Vec<BodyPoint>,
    pub lines: Vec<BodyLine>,
    pub areas: Vec<BodyArea>,
    /// New Lines Are Straight.
    pub plain_lines: bool,
    /// What was done to it afterward, played again after each change (build/hull/steps.rs, build/body/cutters.rs).
    pub steps: Vec<BodyStep>,
    /// The next id.
    pub next: u32,
    /// By what its faces are known.
    pub print: Print,
    pub extra: Extra,
    /// Never stored. Of a body with its frame worked into it (`net::placed`): the frame it had. Its curves are still made as in that frame, so that one
    /// scaled unevenly keeps its shape when it is changed later.
    pub shaped: Option<Mat4>,
    /// Optional parametric primitive recipe (Add shapes). Omitted from JSON when None.
    pub primitive: Option<BodyPrimitive>,
}

named! {
    /// The kind of an Add primitive kept parametrically on a `BodyDrawing`.
    pub enum PrimitiveKind {
        Box = "box",
        Wedge = "wedge",
        Cylinder = "cylinder",
        Cone = "cone",
        Sphere = "sphere",
        Capsule = "capsule",
        Torus = "torus",
    }
}

/// Parametric recipe of an Added primitive stored on `BodyDrawing`.
#[derive(Clone, PartialEq, Debug)]
pub struct BodyPrimitive {
    pub kind: PrimitiveKind,
    pub size_ft: Option<Vec3>,
    pub radius_ft: Option<f64>,
    pub height_ft: Option<f64>,
    pub ring_radius_ft: Option<f64>,
    pub tube_radius_ft: Option<f64>,
    pub sides: Option<u32>,
    pub axis: Option<Axis>,
    pub slope: Option<WedgeSlope>,
}

const PRIMITIVE_KINDS: [(&str, PrimitiveKind); 7] = [
    ("box", PrimitiveKind::Box),
    ("wedge", PrimitiveKind::Wedge),
    ("cylinder", PrimitiveKind::Cylinder),
    ("cone", PrimitiveKind::Cone),
    ("sphere", PrimitiveKind::Sphere),
    ("capsule", PrimitiveKind::Capsule),
    ("torus", PrimitiveKind::Torus),
];
const PRIMITIVE_AXES: [(&str, Axis); 3] = [("x", Axis::X), ("y", Axis::Y), ("z", Axis::Z)];
const WEDGE_SLOPES: [(&str, WedgeSlope); 4] = [
    ("x+", WedgeSlope::PosX),
    ("x-", WedgeSlope::NegX),
    ("y+", WedgeSlope::PosY),
    ("y-", WedgeSlope::NegY),
];

/// Reads a `BodyPrimitive` from companion or API JSON.
pub fn read_primitive(v: &Value, place: &str) -> Result<BodyPrimitive, SohError> {
    let m = obj(v).ok_or_else(|| SohError::new(format!("{place}: primitive must be an object")))?;
    let kind = one_of(m.get("kind"), &PRIMITIVE_KINDS)
        .ok_or_else(|| SohError::new(format!("{place}: primitive kind must be box, wedge, cylinder, cone, sphere, capsule, or torus")))?;
    let opt_num = |k: &str| match m.get(k) {
        None | Some(Value::Null | Value::Undef) => Ok(None),
        Some(x) => num(Some(x)).map(Some).ok_or_else(|| SohError::new(format!("{place}: {k} must be a finite number"))),
    };
    let size_ft = match m.get("sizeFt") {
        None | Some(Value::Null | Value::Undef) => None,
        Some(x) => Some(nums::<3>(Some(x)).ok_or_else(|| SohError::new(format!("{place}: sizeFt must be [x, y, z]")))?),
    };
    let sides = match m.get("sides") {
        None | Some(Value::Null | Value::Undef) => None,
        Some(x) => Some(is_int(Some(x), 3.0, 64.0).map(|n| n as u32).ok_or_else(|| SohError::new(format!("{place}: sides must be a whole number from 3 to 64")))?),
    };
    let axis = match m.get("axis") {
        None | Some(Value::Null | Value::Undef) => None,
        Some(x) => Some(one_of(Some(x), &PRIMITIVE_AXES).ok_or_else(|| SohError::new(format!("{place}: axis must be 'x', 'y', or 'z'")))?),
    };
    let slope = match m.get("slope") {
        None | Some(Value::Null | Value::Undef) => None,
        Some(x) => Some(one_of(Some(x), &WEDGE_SLOPES).ok_or_else(|| SohError::new(format!("{place}: slope must be 'x+', 'x-', 'y+', or 'y-'")))?),
    };
    Ok(BodyPrimitive {
        kind,
        size_ft,
        radius_ft: opt_num("radiusFt")?,
        height_ft: opt_num("heightFt")?,
        ring_radius_ft: opt_num("ringRadiusFt")?,
        tube_radius_ft: opt_num("tubeRadiusFt")?,
        sides,
        axis,
        slope,
    })
}

/// Writes a `BodyPrimitive` to companion or API JSON.
pub fn write_primitive(p: &BodyPrimitive) -> Value {
    Out::new()
        .put("kind", word(p.kind, &PRIMITIVE_KINDS))
        .maybe("sizeFt", p.size_ft.as_ref().map(|s| num_list(s)))
        .maybe("radiusFt", p.radius_ft.map(Value::Num))
        .maybe("heightFt", p.height_ft.map(Value::Num))
        .maybe("ringRadiusFt", p.ring_radius_ft.map(Value::Num))
        .maybe("tubeRadiusFt", p.tube_radius_ft.map(Value::Num))
        .maybe("sides", p.sides.map(whole))
        .maybe("axis", p.axis.map(|a| word(a, &PRIMITIVE_AXES)))
        .maybe("slope", p.slope.map(|s| word(s, &WEDGE_SLOPES)))
        .done()
}

impl FromValue for BodyPrimitive {
    fn from_value(v: &Value, place: &str) -> Result<BodyPrimitive, SohError> {
        read_primitive(v, place)
    }
}

/// How many numbers a print has.
pub const PRINT: usize = 11;

/// What the faces of a body were when Drydock last made them (build/body/print.rs). The rules by which a net is made into faces change from build to build, and a part that
/// still has its print was changed by nobody, whatever faces the rules of today make of it.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Print {
    /// It has none: a cutter, a body that a caller gave, or one saved before there were any.
    #[default]
    None,
    /// Never stored. Its faces were made in this step, and get their print when the step is done (`make::printed`).
    Made,
    /// Never stored. The same where a cut was made in the faces it had, which may be of other rules.
    Cut,
    Of([f64; PRINT]),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct BodyPoint {
    pub id: u32,
    pub at: Vec3,
    /// No line runs on through it.
    pub corner: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct BodyLine {
    pub id: u32,
    /// Its points. No two lines have the same two.
    pub ends: [u32; 2],
    /// Else curved.
    pub straight: bool,
    /// Else soft. A line with one area beside it, on an open rim, counts as hard whatever is said here (`Net::is_hard`).
    pub hard: bool,
    /// Set by hand: the way from each end to its handle. None for what the rules say.
    pub handles: Option<[Vec3; 2]>,
    /// The handles are a tool's, which kept the curve that the line had when something was cut or joined beside it. Nobody set them, so they go when the line is pulled
    /// (`draft::let_go`).
    pub held: bool,
    /// How many steps it is divided into. None for as many as its bend asks for.
    pub steps: Option<u16>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct BodyArea {
    pub id: u32,
    /// Its points, counterclockwise from outside.
    pub ring: Vec<u32>,
    /// How far the patch's four inner points are from where the rules put them, each beside a corner, in the order of `Net::corners`. What a cut kept of the
    /// patch it parted.
    pub inner: Option<[Vec3; 4]>,
    /// Its two triangles part the other way, where it is one step each way and not level.
    pub turned: bool,
}

/// What was done to a body: `{ op, args }` in its own frame, as a form's step is (drawings.rs `FormStep`).
#[derive(Clone, PartialEq, Debug)]
pub struct BodyStep {
    pub id: u32,
    pub op: String,
    pub args: Vec<Value>,
    /// The body it was cut with, open to change: its frame leads to the frame of the body that was cut. The cutter in `args` is null then.
    pub cutter: Option<Arc<BodyDrawing>>,
    pub extra: Extra,
}

impl BodyLine {
    /// Whether somebody set its handles, or a shape came with them.
    pub fn has_own(&self) -> bool {
        self.handles.is_some() && !self.held
    }
}

impl BodyDrawing {
    /// One with nothing in it yet, in the ship's own frame.
    pub fn empty() -> BodyDrawing {
        BodyDrawing { frame: crate::model::mat4::identity(), points: vec![], lines: vec![], areas: vec![], plain_lines: false, steps: vec![], next: 1, print: Print::None, extra: None, shaped: None, primitive: None }
    }

    /// An id that nothing has had.
    pub fn new_id(&mut self) -> u32 {
        self.next += 1;
        self.next - 1
    }
}

/// Why a body can't be stored, or None. The same that `Net::of` refuses, in the same words.
pub(super) fn body_problem(b: &BodyDrawing) -> Option<String> {
    Net::of(b).err().map(|e| e.message)
}

// ------------------------------------------------------------------ the text

const KEYS: [&str; 10] = ["kind", "frame", "points", "lines", "areas", "plainLines", "steps", "next", "print", "primitive"];

/// An id: a whole number from 1.
fn id(v: Option<&Value>) -> Option<u32> {
    is_int(v, 1.0, f64::from(u32::MAX)).map(|x| x as u32)
}

fn ids(v: Option<&Value>) -> Option<Vec<u32>> {
    list(v)?.iter().map(|x| id(Some(x))).collect()
}

/// A word that is left out where it is false.
fn said(v: Option<&Value>) -> Option<bool> {
    match v {
        None | Some(Value::Undef) => Some(false),
        v => flag(v),
    }
}

/// `N` ways, or none.
fn ways<const N: usize>(v: Option<&Value>) -> Option<Option<[Vec3; N]>> {
    match v {
        None | Some(Value::Undef | Value::Null) => Some(None),
        v => list(v)?.iter().map(|p| nums::<3>(Some(p))).collect::<Option<Vec<_>>>()?.try_into().ok().map(Some),
    }
}

/// A body but for its steps.
pub(super) fn read_shape(m: &Map) -> Result<BodyDrawing, String> {
    const POINT: &str = "a point is { id, at: [x, y, z], corner? }";
    const LINE: &str = "a line is { id, ends: [point, point], straight?, hard?, handles?, held?, steps? }";
    const AREA: &str = "an area is { id, ring: [point, ...], inner?, turned? }";
    let each = |k: &str| list(m.get(k)).ok_or_else(|| format!("a body's {k} must be a list"));
    let point = |v: &Value| {
        let m = obj(v)?;
        Some(BodyPoint { id: id(m.get("id"))?, at: nums(m.get("at"))?, corner: said(m.get("corner"))? })
    };
    let line = |v: &Value| {
        let m = obj(v)?;
        let steps = match m.get("steps") {
            None | Some(Value::Undef | Value::Null) => None,
            v => Some(is_int(v, 1.0, f64::from(MOST_STEPS))? as u16),
        };
        Some(BodyLine { id: id(m.get("id"))?, ends: ids(m.get("ends"))?.try_into().ok()?, straight: said(m.get("straight"))?, hard: said(m.get("hard"))?, handles: ways(m.get("handles"))?, held: said(m.get("held"))?, steps })
    };
    let area = |v: &Value| {
        let m = obj(v)?;
        Some(BodyArea { id: id(m.get("id"))?, ring: ids(m.get("ring"))?, inner: ways(m.get("inner"))?, turned: said(m.get("turned"))? })
    };
    if each("areas")?.len() > MOST_AREAS {
        return Err(format!("a body has at most {MOST_AREAS} areas"));
    }
    let b = BodyDrawing {
        frame: placement(m.get("frame")).ok_or("a body's frame must be 16 finite numbers, a 4x4 matrix row by row ending 0, 0, 0, 1, that does not flatten")?,
        points: each("points")?.iter().map(point).collect::<Option<_>>().ok_or(POINT)?,
        lines: each("lines")?.iter().map(line).collect::<Option<_>>().ok_or(LINE)?,
        areas: each("areas")?.iter().map(area).collect::<Option<_>>().ok_or(AREA)?,
        plain_lines: said(m.get("plainLines")).ok_or("a body's plainLines must be true or false")?,
        steps: vec![],
        next: id(m.get("next")).ok_or("a body's next must be the next id, a whole number from 1")?,
        print: nums(m.get("print")).map_or(Print::None, Print::Of),
        extra: rest(m, &KEYS),
        shaped: None,
        primitive: match m.get("primitive") {
            None | Some(Value::Undef | Value::Null) => None,
            Some(v) => Some(read_primitive(v, "a body's primitive").map_err(|e| e.message)?),
        },
    };
    body_problem(&b).map_or(Ok(b), Err)
}

/// A whole body, as the file has it.
pub(crate) fn read_body(m: &Map) -> Result<BodyDrawing, String> {
    read_deep(m, 0)
}

fn read_deep(m: &Map, deep: usize) -> Result<BodyDrawing, String> {
    const STEP: &str = "a body's step is { id, op, args, cutter? }";
    let step = |v: &Value| {
        let m = obj(v).ok_or(STEP)?;
        let Some(Value::Str(op)) = m.get("op") else { return Err(STEP.to_owned()) };
        let cutter = match m.get("cutter") {
            None | Some(Value::Undef | Value::Null) => None,
            Some(_) if deep == DEEPEST => return Err("its cutters were cut themselves too many times over".to_owned()),
            Some(v) => Some(Arc::new(read_deep(obj(v).ok_or(STEP)?, deep + 1).map_err(|why| format!("a cutter it keeps: {why}"))?)),
        };
        Ok(BodyStep { id: id(m.get("id")).ok_or(STEP)?, op: op.clone(), args: list(m.get("args")).ok_or(STEP)?.to_vec(), cutter, extra: rest(m, &["id", "op", "args", "cutter"]) })
    };
    let steps = match m.get("steps") {
        None | Some(Value::Undef) => vec![],
        v => list(v).ok_or("a body's steps must be a list")?.iter().map(step).collect::<Result<_, _>>()?,
    };
    let b = BodyDrawing { steps, ..read_shape(m)? };
    if b.steps.is_empty() { Ok(b) } else { body_problem(&b).map_or(Ok(b), Err) }
}

fn whole(x: u32) -> Value {
    Value::Num(f64::from(x))
}

pub(crate) fn write_body(b: &BodyDrawing) -> Value {
    let yes = |on: bool| on.then_some(Value::Bool(true));
    let all = |l: &[Vec3]| Value::List(l.iter().map(|p| num_list(p)).collect());
    let numbers = |l: &[u32]| Value::List(l.iter().map(|x| whole(*x)).collect());
    let point = |p: &BodyPoint| Out::new().put("id", whole(p.id)).put("at", num_list(&p.at)).maybe("corner", yes(p.corner)).done();
    let line = |l: &BodyLine| {
        let o = Out::new().put("id", whole(l.id)).put("ends", numbers(&l.ends)).maybe("straight", yes(l.straight)).maybe("hard", yes(l.hard));
        o.maybe("handles", l.handles.as_ref().map(|h| all(h))).maybe("held", yes(l.held && l.handles.is_some())).maybe("steps", l.steps.map(|n| whole(u32::from(n)))).done()
    };
    let area = |a: &BodyArea| Out::new().put("id", whole(a.id)).put("ring", numbers(&a.ring)).maybe("inner", a.inner.as_ref().map(|i| all(i))).maybe("turned", yes(a.turned)).done();
    let step = |s: &BodyStep| {
        let o = Out::over(&s.extra).put("id", whole(s.id)).put("op", str_value(&s.op)).put("args", Value::List(s.args.clone()));
        o.maybe("cutter", s.cutter.as_ref().map(|c| write_body(c))).done()
    };
    Out::over(&b.extra)
        .put("kind", str_value("body"))
        .put("frame", num_list(&b.frame))
        .put("points", Value::List(b.points.iter().map(point).collect()))
        .put("lines", Value::List(b.lines.iter().map(line).collect()))
        .put("areas", Value::List(b.areas.iter().map(area).collect()))
        .put("plainLines", Value::Bool(b.plain_lines))
        .put("steps", Value::List(b.steps.iter().map(step).collect()))
        .put("next", whole(b.next))
        .maybe("print", if let Print::Of(l) = &b.print { Some(num_list(l)) } else { None })
        .maybe("primitive", b.primitive.as_ref().map(write_primitive))
        .done()
}

/// A body as a caller has it (the api's `BodyShape`). A whole drawing passes too: its steps and its print are left out, as those are the core's alone.
impl FromValue for BodyDrawing {
    fn from_value(v: &Value, place: &str) -> Result<BodyDrawing, SohError> {
        let read = obj(v).ok_or_else(|| "it must be an object: { frame, points, lines, areas, plainLines, next }".to_owned()).and_then(read_shape);
        read.map(|b| BodyDrawing { print: Print::None, ..b }).map_err(|why| SohError::new(format!("{place}: {why}")))
    }
}
