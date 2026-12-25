// SPDX-License-Identifier: MIT
//! The questions the tools ask beside `ask.partTable` (packages/tools/src/questions.ts), each in place of a loop over
//! parts or faces there: what a script's edits become when they are followed, what differs between two designs for the
//! note on hand edits, a part's shape, and how much a design weighs.

use super::draw::OnAsk;
use super::{ops, On};
use crate::api::live_mirror::{self, MirroredOn, MirroredPart, ScriptSoFar, Step};
use crate::api::plain_in::{wrong, Res};
use crate::api::plain_out::{plain, Plain};
use crate::build::hull::elements::{topology, MeshElements};
use crate::build::hull::live_plane::live_plane_for;
use crate::build::hull::symmetry::{is_mirrored, SymmetrySpec};
use crate::companion::hidden_faces::faces_of_elements;
use crate::companion::types::{Axis, LiveSymmetry};
use crate::format::binary::Bytes;
use crate::format::design::DesignHead;
use crate::format::geometry::written_len;
use crate::format::header::{head_rest, Header, Stored};
use crate::format::parts::{Part, PartBody, PartId};
use crate::format::props::{decode_props, DesignProps};
use crate::format::view::object;
use crate::mesh::MeshBuilder;
use crate::mesh::Mesh;
use crate::model::args::FromValue;
use crate::model::change::{parts_between, PartChange};
use crate::model::bodies::in_ship;
use crate::model::commands::{faces_of, find_part};
use crate::ops::Ops;
use crate::render::own_image::sketch_path;
use crate::render::scene::{preview_state, solid_faces, DoorsShown};
use crate::vec3::{Bounds, Vec3};
use crate::wire::{SohError, Value};
use std::collections::HashSet;
use std::sync::Arc;

pub fn register(ops: &mut Ops) {
    ops!(ops,
        "tools.step" => step,
        "tools.between" => between,
        "tools.shape" => shape,
        "tools.symmetryPlane" => symmetry_plane,
        "tools.facePoints" => face_points,
        "tools.sketches" => sketches,
        "tools.triangles" => triangles,
        "tools.weight" => weight,
    );
}

/// A script's edits since it last read the design, `done` and then `more`. With `now`, the state `done` leaves before the
/// rebuild, `done` is what an earlier call made of them (`picked`) and `mirrored` what it said.
pub struct StepAsk {
    pub on: On,
    pub done: Vec<Value>,
    pub more: Vec<Value>,
    pub mirrored: Vec<MirroredOn>,
    pub now: Option<On>,
}
pub struct BetweenAsk {
    pub before: On,
    pub after: On,
}
/// The parts that differ, and the design's own fields.
pub struct Between {
    pub added: Vec<PartId>,
    pub removed: Vec<PartId>,
    pub changed: Vec<PartId>,
    /// Those of `changed` whose own faces have other corners. A door's, gear's, lift's or turret's never count.
    pub reshaped: Vec<PartId>,
    /// The fields of the design other than its parts, by the names of the api's `Design`; `props` for what `pre` and `tail`
    /// hold but the hull volume, which a save settles there.
    pub head: Vec<String>,
}
pub struct PartAsk {
    pub on: On,
    pub part: PartId,
}
/// A part's faces, in the state it is in.
pub struct Shape {
    pub faces: u32,
    pub triangles: u32,
    pub box_: Option<Bounds>,
}
pub struct PlaneAsk {
    pub on: On,
    pub part: PartId,
    pub axis: String,
}
/// Where live symmetry would go on a part, and whether its halves match there.
pub struct PlaneOut {
    pub plane: LiveSymmetry,
    pub mirrored: bool,
}
pub struct ElementsAsk {
    pub on: On,
    pub part: PartId,
    pub elements: Value,
}
pub struct SketchOf {
    pub part: PartId,
    pub path: String,
}
plain! {
    StepAsk { on, done, more, mirrored, now }
    BetweenAsk { before, after }
    Between { added, removed, changed, reshaped, head }
    PartAsk { on, part }
    Shape { faces, triangles, box_ }
    PlaneAsk { on, part, axis }
    ElementsAsk { on, part, elements }
    SketchOf { part, path }
}
impl Plain for PlaneOut {
    fn out(&self) -> Value {
        let word = |w: &str| Value::Str(w.to_owned());
        let axis = match self.plane.axis {
            Axis::X => "x",
            Axis::Y => "y",
            Axis::Z => "z",
        };
        let keep = if self.plane.keep_positive { "positive" } else { "negative" };
        object([("plane", object([("axis", word(axis)), ("at", self.plane.at.out()), ("keep", word(keep))])), ("mirrored", self.mirrored.out())])
    }
    fn read(_: &Value) -> Res<PlaneOut> {
        wrong("anything Rust reads")
    }
}

fn step(a: StepAsk) -> Result<Step, SohError> {
    let (d, c) = (a.on.0.design(), a.on.0.companion());
    let mirrored = a.mirrored.iter().map(|m| (m.part, if m.all { MirroredPart::All } else { MirroredPart::Some })).collect();
    let mut edits = a.done.clone();
    edits.extend(a.more);
    let script = a.now.as_ref().map(|now| ScriptSoFar { done: &a.done, mirrored: &mirrored, now: now.0.design() });
    live_mirror::step(d, c, edits, script.as_ref())
}

// ------------------------------------------------------------------ what differs

fn own_mesh(p: &Part) -> Option<&Arc<Mesh>> {
    if let PartBody::List { mesh, .. } | PartBody::Quad { mesh, .. } = &p.body { Some(mesh) } else { None }
}

fn reshaped(a: &Part, b: &Part) -> bool {
    let c = PartChange::between(a, b);
    (own_mesh(a).is_some() || own_mesh(b).is_some()) && (c.shape || c.normals || c.uvs)
}

fn same_image(a: &Option<Stored>, b: &Option<Stored>) -> bool {
    let of = |i: &Option<Stored>| i.as_ref().map(|i| (i.marker, i.png.rev));
    of(a) == of(b)
}

fn same_slots(a: &Header, b: &Header) -> bool {
    a.slots.iter().zip(&b.slots).all(|(s, t)| s.tex_lib_id == t.tex_lib_id && s.name == t.name && same_image(&s.image, &t.image))
}

/// The properties with the hull volume at 0; None for an old layout, whose bytes are compared as they are.
fn unsettled(h: &DesignHead) -> Option<DesignProps> {
    let mut p = decode_props(h).ok().flatten()?;
    match &mut p {
        DesignProps::Spacecraft(pre, _) => pre.hull_volume = 0,
        DesignProps::Building(pre, _) => pre.hull_volume = 0,
    }
    Some(p)
}

fn same_props(a: &DesignHead, b: &DesignHead) -> bool {
    let same = |x: &Bytes, y: &Bytes| Arc::ptr_eq(x, y) || x == y;
    (same(&a.pre, &b.pre) && same(&a.tail, &b.tail)) || unsettled(a).is_some_and(|x| unsettled(b) == Some(x))
}

fn between(a: BetweenAsk) -> Result<Between, SohError> {
    let (x, y) = (a.before.0.design(), a.after.0.design());
    let ids = parts_between(x, y);
    let turned = |id: &&PartId| x.parts.held(**id).zip(y.parts.held(**id)).is_some_and(|(p, q)| reshaped(p, q));
    let reshaped = ids.changed.iter().filter(turned).copied().collect();
    let mut head = vec![];
    if !Arc::ptr_eq(&x.head, &y.head) {
        let (h, k) = (&x.head, &y.head);
        let (g, l) = (&h.header, &k.header);
        let palette = Arc::ptr_eq(g, l) || same_slots(g, l);
        let rest = palette && same_image(&g.thumb, &l.thumb) && (g.ver_state, g.extra64, &g.description, &g.positions) == (l.ver_state, l.extra64, &l.description, &l.positions);
        let fields = [
            ("designType", h.design_type == k.design_type),
            ("id", h.id == k.id),
            ("name", h.name == k.name),
            ("archId", h.arch_id == k.arch_id),
            ("archName", h.arch_name == k.arch_name),
            ("verState", g.ver_state == l.ver_state),
            ("headRest", rest),
            ("palette", palette),
            ("typeVersion", h.type_version == k.type_version),
            ("props", same_props(h, k)),
        ];
        head = fields.iter().filter(|(_, same)| !same).map(|(name, _)| (*name).to_owned()).collect();
    }
    Ok(Between { added: ids.added, removed: ids.removed, changed: ids.changed, reshaped, head })
}

// ------------------------------------------------------------------ a part

fn shape(a: PartAsk) -> Result<Shape, SohError> {
    let d = a.on.0.design();
    let m = in_ship(find_part(d, a.part)?, &faces_of(d, a.part, None)?);
    let mut box_: Option<Bounds> = None;
    for p in m.shape.pos.view().iter() {
        let b = box_.get_or_insert(Bounds { min: *p, max: *p });
        for k in 0..3 {
            if p[k] < b.min[k] {
                b.min[k] = p[k];
            }
            if p[k] > b.max[k] {
                b.max[k] = p[k];
            }
        }
    }
    Ok(Shape { faces: m.faces(), triangles: (m.corners_len() / 3) as u32, box_ })
}

fn no_faces() -> Arc<Mesh> {
    MeshBuilder::new(0, 0).finish(None)
}

fn symmetry_plane(a: PlaneAsk) -> Result<PlaneOut, SohError> {
    let axis = match a.axis.as_str() {
        "x" => Axis::X,
        "y" => Axis::Y,
        "z" => Axis::Z,
        _ => return wrong("'x', 'y' or 'z'"),
    };
    let Some(p) = a.on.0.design().parts.held(a.part) else { return Err(SohError::new(format!("shownFaces: there is no part {} in this design", a.part))) };
    let faces = solid_faces(p, preview_state(), true, &DoorsShown::new())?.unwrap_or_else(no_faces);
    let s = live_plane_for(&faces, &axis);
    let mirrored = is_mirrored(&faces, &SymmetrySpec { axis: Some(s.axis), at: Some(s.at), keep: Some(s.keep), twin: None }, None)?;
    Ok(PlaneOut { plane: LiveSymmetry { axis: s.axis, at: s.at, keep_positive: s.keep }, mirrored })
}

/// The corners of each face the elements reach, a list a face; None for a part that isn't there.
fn face_points(a: ElementsAsk) -> Result<Option<Vec<Vec<Vec3>>>, SohError> {
    const WHAT: &str = "facesOfElements";
    let Some(p) = a.on.0.design().parts.held(a.part) else { return Ok(None) };
    let mesh = own_mesh(p).cloned().unwrap_or_else(no_faces);
    let faces = faces_of_elements(&mesh, &MeshElements::from_value(&a.elements, WHAT)?, WHAT)?;
    let t = topology(&mesh);
    Ok(Some(faces.iter().map(|f| t.faces[*f as usize].iter().map(|i| t.points[*i as usize]).collect()).collect()))
}

// ------------------------------------------------------------------ a design

/// The Sketch parts that name an image, in file order, an id once.
fn sketches(a: OnAsk) -> Result<Vec<SketchOf>, SohError> {
    let d = a.on.0.design();
    let mut seen = HashSet::new();
    Ok(d.parts.iter().filter(|p| seen.insert(p.id)).filter_map(|p| Some(SketchOf { part: p.id, path: sketch_path(d, p.id)? })).collect())
}

/// How many bytes the TypeScript core keeps as a part's `suffix`, and as its `body`.
fn body_bytes(p: &Part) -> (usize, usize) {
    match &p.body {
        PartBody::List { suffix, .. } | PartBody::Quad { suffix, .. } => (suffix.len(), 0),
        PartBody::State(s) => (0, 2 + s.meshes.iter().map(|m| 1 + written_len(&m.mesh, false)).sum::<usize>() + s.rest.len()),
        PartBody::Path(b) => (0, b.len()),
    }
}

/// SIZEOF_AUSCTRI: what a script's limit counts a triangle kept as bytes at.
const BYTES_PER_TRIANGLE: usize = 288;

/// A design's triangles as a script's limit counts them: its parts' faces, and the bodies of the rest at 288 bytes each.
fn triangles(a: OnAsk) -> Result<f64, SohError> {
    let of = |p: &Arc<Part>| own_mesh(p).map_or(0, |m| m.corners_len() / 3) + body_bytes(p).1.div_ceil(BYTES_PER_TRIANGLE);
    Ok(a.on.0.design().parts.iter().map(of).sum::<usize>() as f64)
}

/// About how many bytes a design takes in the TypeScript core's form, which a script's limit on designs is counted in.
fn weight(a: OnAsk) -> Result<f64, SohError> {
    let d = a.on.0.design();
    let of = |p: &Arc<Part>| {
        let (suffix, body) = body_bytes(p);
        512 + suffix + body + own_mesh(p).map_or(0, |m| m.faces() as usize * 3072)
    };
    let head = head_rest(&d.head.header).len() + d.head.pre.len() + d.head.tail.len();
    Ok((head + d.parts.iter().map(of).sum::<usize>()) as f64)
}
