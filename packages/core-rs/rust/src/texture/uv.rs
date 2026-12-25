// SPDX-License-Identifier: MIT
//! UV edits: autoUV, the default layout (charts.rs), and exact hand control (setUVs; transformUV is in uv_edits.rs), as
//! texture/uv.ts has them. UVs are written as the file stores them (f32), so a saved design reloads to the same UVs; faces
//! an edit doesn't touch stay as they are. UV 1.0 is one repeat of the slot's texture; tile_ft is the feet one repeat
//! covers.
//!
//! **A selection from a caller** is read by `read_selection(value, what)`, `what` being the op's own beginning of a refusal
//! ("can't lay out UVs"), and then looked up in the design by `resolve_selection`.
//! **New UVs for some faces of a mesh** go in by `with_new_uvs`, which keeps the faces' hints.

#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::companion::surface::{next_texture_id, surface_of};
use crate::companion::{Axis, Companion, Depth, SurfaceEntry, SurfaceTexture, Text, TexturePlace, TextureSource};
use crate::format::clamp::{clamp_notes, FaceOf};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::geometry::decode_face_attr;
use crate::format::header::{shown_slot, with_header, Slot, LIBRARY_TEXTURE_COUNT, PALETTE_SIZE};
use crate::format::parts::{Part, PartBody, PartId, StateId};
use crate::given::{plural, AxisOrDirection, FacesOrAll, MeshFace, StateOrAll};
use crate::js::jsmath::{cos, hypot3};
use crate::js::jsnum::{js_max, js_min, to_fixed, to_int32, to_js_string};
use crate::js::map::JsMap;
use crate::knowledge::textures::{library_texture_id, library_texture_name, texture_library};
use crate::mesh::{Mesh, MeshBuilder};
use crate::model::args::{field, is_int, FromValue};
use crate::model::body_common::describe_part;
use crate::model::change::ChangeEvent;
use crate::model::commands::{write_mesh_faces, FaceRef, MeshFaces};
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::state_parts::decode_state_meshes;
use crate::planned::Makers;
use crate::texture::charts::{degenerate, face_geom, layout_charts, layout_wrapped, FaceGeom, LayoutChartsGiven};
use crate::texture::image::rng;
use crate::texture::image_size::{aspect_of, image_size_of, texel_shape};
use crate::texture::mesh2d::{local_at, stretch_of};
use crate::texture::make_room::TakenOff;
use crate::texture::slots::image_gone;
use crate::texture::surface_state::{with_entry, with_slots_and_uvs};
use crate::texture::wrap::{WrapOptions, NOTED_STRETCH};
use crate::vec3::{distance, dot, scale, sub, Bounds, Vec2, Vec3};
use crate::wire::Value;
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::f64::consts::PI;
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.add("autoUV", |a, _| {
        let opts = a.typed(1, "opts")?;
        Ok(Arc::new(AutoUV { sel: given_selection(a.value(0)?), opts }))
    });
    makers.add("setUVs", |a, _| {
        let ref_ = read_face_ref(&a.typed::<Value>(0, "face")?, SET)?;
        Ok(Arc::new(SetUVs { ref_, uvs: a.typed(1, "uvs")? }))
    });
}

const LAY_OUT: &str = "can't lay out UVs";
const SET: &str = "can't set UVs";

/// An overlay lies this close (feet) to a larger face of its part, or of a part it touches, facing the same way.
pub const OVERLAY_GAP_FT: f64 = 0.15;

/// ...and at least this far off it.
pub const OVERLAY_MIN_GAP_FT: f64 = 0.001;

/// Faces count as facing the same way within this many degrees.
const PARALLEL_DEG: f64 = 2.0;

/// The default crease angle, in degrees: neighbors closer than this share a chart.
pub const DEFAULT_CREASE_DEG: f64 = 30.0;

/// Faces to lay out: part `part`'s, all of them or those listed (by index in the part's mesh, or in each state's for a door, landing gear, lift or turret.
#[derive(Clone)]
pub struct UvSelection {
    pub part: PartId,
    pub faces: FacesOrAll,
    pub state: Option<StateOrAll>,
    pub include: Option<UvSelectionInclude>,
    /// Why what the caller gave is no selection, for `resolve_selection` to say in its turn: after what it finds wrong with
    /// those before it, and in the edit's own words. None in every selection made here.
    pub fault: Option<&'static str>,
}

const NO_LIST: &str = "the faces must be a list of { part, faces?, state?, include? }";

/// An edit's faces, each one that isn't a selection kept with why.
pub fn given_selection(v: Option<Value>) -> Vec<UvSelection> {
    let bad = |why| UvSelection { part: PartId(0), faces: FacesOrAll::All, state: None, include: None, fault: Some(why) };
    match v {
        Some(Value::List(l)) => l.iter().map(|s| selection_of(s).unwrap_or_else(bad)).collect(),
        _ => vec![bad(NO_LIST)],
    }
}

named! {
    /// Faces to lay out: part `part`'s, all of them or those listed (by index in the part's mesh, or in each state's for a door, landing gear, lift or turret.
    pub enum UvSelectionInclude {
        Default = "default",
        All = "all",
    }
}

/// One mesh's faces in a selection: those picked, and those skipped.
#[derive(Clone)]
pub struct MeshSelection {
    pub part: PartId,
    pub state: Option<StateId>,
    pub faces: Arc<Mesh>,
    pub picked: Vec<u32>,
    pub geoms: JsMap<u32, FaceGeom>,
    pub skipped: Vec<Skipped>,
}

/// A face left alone, and why.
#[derive(Clone)]
pub struct Skipped {
    pub ref_: FaceRef,
    pub why: String,
}

/// The faces a selection leaves out, for the note of an edit that lays out the rest: how many, and why. None when it has them all.
pub(crate) fn left_note(meshes: &[MeshSelection]) -> Option<String> {
    let mut why: Vec<&str> = meshes.iter().flat_map(|m| &m.skipped).map(|s| &*s.why).collect();
    let n = why.len();
    let mut seen = HashSet::new();
    why.retain(|w| seen.insert(*w));
    (n > 0).then(|| format!("{} left as {}: {}.", plural(n as f64, "face", "faces"), if n == 1 { "it was" } else { "they were" }, why.join("; ")))
}

#[derive(Clone)]
pub struct FacesBehindItem {
    pub part: PartId,
    pub face: MeshFace,
}

/// Options for autoUV.
#[derive(Clone, Default)]
pub struct AutoUvOptions {
    pub tile_ft: f64,
    pub slot: Option<u8>,
    pub crease_deg: Option<f64>,
    /// 'library:`<name>`' (a TEX_LIBRARY name such as MetalPlateSquares, or an id): put the faces on a palette slot holding that library texture, which stores no image and so costs no design memory.
    pub material: Option<String>,
    /// Give each chart a seeded UV offset (true: seed 0; a whole number: that seed), so repeats don't line up chart to chart.
    pub stagger: Option<AutoUvOptionsStagger>,
    /// With stagger, also turn each chart a seeded number of quarter turns: for tiles that look right either way round.
    pub rotatable: Option<bool>,
    /// 'charts' (the default), or 'wrap': for lofted and swept shapes (hulls, fuselages, pipes), each part's faces mapped round its axis as one skin: across the texture is the position round the section, along it the length along the ...
    pub projection: Option<AutoUvOptionsProjection>,
    /// Wrap: the axis along the shape, 'x', 'y', 'z' or a direction; found when not given.
    pub axis: Option<AxisOrDirection>,
    /// Wrap: which way from the axis the seam lies, a side or a direction; underneath by default (aft, for an upright shape).
    pub seam: Option<AutoUvOptionsSeam>,
    /// Wrap: repeats round the section, at least 1 and whole by default (nearest true scale), so the seam matches too.
    pub repeats: Option<f64>,
    /// Wrap: split at hard creases across the axis, each length taking its own count of repeats, so a step or a taper squeezes the texture less.
    pub even_density: Option<bool>,
    /// Wrap: let the texture shrink along the shape as it does round it, so panels keep their shape as a section narrows (a nose's get smaller) instead of being squeezed; lengths are then the surface's, not the axis'.
    pub keep_shape: Option<bool>,
}

/// Options for autoUV.
#[derive(Clone, Copy)]
pub enum AutoUvOptionsStagger {
    Flag(bool),
    Number(f64),
}

named! {
    /// Options for autoUV.
    pub enum AutoUvOptionsProjection {
        Charts = "charts",
        Wrap = "wrap",
    }
}

/// Options for autoUV.
#[derive(Clone, Copy)]
pub enum AutoUvOptionsSeam {
    SeamSide(SeamSide),
    Point(Vec3),
}

named! {
    /// The sides a wrap's seam may go: the ship's (front is +y, right +x, top +z).
    pub enum SeamSide {
        Front = "front",
        Back = "back",
        Left = "left",
        Right = "right",
        Top = "top",
        Bottom = "bottom",
    }
}

#[derive(Clone)]
pub struct FaceStretchResult {
    pub stretch: f64,
    pub ft: f64,
}

// ------------------------------------------------------------------ what a caller gave

/// The faces a caller chose. `what` begins each refusal ("can't lay out UVs"). What needs the design (whether the part
/// is there, and its faces and states) `resolve_selection` checks.
pub fn read_selection(v: &Value, what: &str) -> Result<Vec<UvSelection>, SohError> {
    let Value::List(l) = v else { return Err(SohError::new(format!("{what}: the faces must be a list of {{ part, faces?, state?, include? }}"))) };
    l.iter().enumerate().map(|(n, s)| UvSelection::from_value(s, &format!("{what}: selection {n}"))).collect()
}

impl FromValue for UvSelection {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        selection_of(v).map_err(|why| SohError::new(format!("{place}{why}")))
    }
}

/// One selection as a caller gave it, or what to say of it after its place.
fn selection_of(v: &Value) -> Result<UvSelection, &'static str> {
    let s = match v {
        Value::Obj(m) => m,
        // Any other object has no part.
        Value::List(_) | Value::Bytes(_) => return Err(": part must be a part id"),
        _ => return Err(" must be { part, faces?, state?, include? }"),
    };
    let Some(part) = is_int(field(s, "part"), 0.0, 65535.0) else { return Err(": part must be a part id") };
    let or_default = |k: &str| field(s, k).filter(|v| **v != Value::Null);
    let faces = match or_default("faces") {
        None => FacesOrAll::All,
        Some(Value::Str(s)) if s == "all" => FacesOrAll::All,
        Some(Value::List(l)) => {
            let all: Option<Vec<u32>> = l.iter().map(|i| is_int(Some(i), 0.0, f64::from(u32::MAX)).map(|i| i as u32)).collect();
            let Some(all) = all else { return Err(": faces must be 'all' or a list of face numbers") };
            FacesOrAll::These(all)
        }
        Some(_) => return Err(": faces must be 'all' or a list of face numbers"),
    };
    let include = match or_default("include") {
        None => None,
        Some(Value::Str(s)) if UvSelectionInclude::from_name(s).is_some() => UvSelectionInclude::from_name(s),
        Some(_) => return Err(": include must be 'default' or 'all'"),
    };
    let state = match or_default("state") {
        None => None,
        Some(Value::Str(s)) if s == "all" => Some(StateOrAll::All),
        v => match is_int(v, 0.0, 255.0) {
            Some(x) => Some(StateOrAll::One(StateId(x as u8))),
            None => return Err(": a state is a whole number from 0 to 255, or 'all'"),
        },
    };
    Ok(UvSelection { part: PartId(part as u16), faces, state, include, fault: None })
}

/// One face a caller named.
fn read_face_ref(v: &Value, what: &str) -> Result<FaceRef, SohError> {
    let at = |k, most| if let Value::Obj(m) = v { is_int(field(m, k), 0.0, most) } else { None };
    let (Some(part), Some(face)) = (at("part", 65535.0), at("face", f64::from(u32::MAX))) else {
        return Err(SohError::new(format!("{what}: the face must be {{ part, state?, face }}")));
    };
    let state = match v {
        Value::Obj(m) => field(m, "state").filter(|v| **v != Value::Null),
        _ => None,
    };
    if state.is_some() && is_int(state, 0.0, 255.0).is_none() {
        return Err(SohError::new(format!("{what}: selection 0: a state is a whole number from 0 to 255, or 'all'")));
    }
    Ok(FaceRef { part: PartId(part as u16), state: is_int(state, 0.0, 255.0).map(|x| StateId(x as u8)), face: face as u32 })
}

const AXES: [(&str, Vec3); 3] = [("x", [1.0, 0.0, 0.0]), ("y", [0.0, 1.0, 0.0]), ("z", [0.0, 0.0, 1.0])];

impl SeamSide {
    fn direction(self) -> Vec3 {
        match self {
            SeamSide::Front => [0.0, 1.0, 0.0],
            SeamSide::Back => [0.0, -1.0, 0.0],
            SeamSide::Left => [-1.0, 0.0, 0.0],
            SeamSide::Right => [1.0, 0.0, 0.0],
            SeamSide::Top => [0.0, 0.0, 1.0],
            SeamSide::Bottom => [0.0, 0.0, -1.0],
        }
    }
}

/// Three finite numbers that point somewhere.
fn direction(v: &Value) -> Option<Vec3> {
    let Value::List(l) = v else { return None };
    let [Value::Num(x), Value::Num(y), Value::Num(z)] = l[..] else { return None };
    points_somewhere([x, y, z])
}

fn points_somewhere(v: Vec3) -> Option<Vec3> {
    (v.iter().all(|x| x.is_finite()) && hypot3(v[0], v[1], v[2]) > 1e-9).then_some(v)
}

/// An axis given by name or direction, or null.
pub fn axis_direction(v: &Value) -> Option<Vec3> {
    match v {
        Value::Str(s) => AXES.iter().find(|a| a.0 == s).map(|a| a.1),
        v => direction(v),
    }
}

/// The direction of an axis or a direction; None for one that points nowhere.
pub(crate) fn direction_of(a: &AxisOrDirection) -> Option<Vec3> {
    match a {
        AxisOrDirection::Axis(Axis::X) => Some(AXES[0].1),
        AxisOrDirection::Axis(Axis::Y) => Some(AXES[1].1),
        AxisOrDirection::Axis(Axis::Z) => Some(AXES[2].1),
        AxisOrDirection::Direction(v) => points_somewhere(*v),
    }
}

impl AutoUvOptions {
    /// The numbers and the options that go together, in the order the refusals come in.
    fn check(&self) -> Result<(), SohError> {
        let refuse = |why: String| Err(SohError::new(format!("{LAY_OUT}: {why}")));
        if !(self.tile_ft.is_finite() && self.tile_ft > 0.0) {
            return refuse("tileFt must be a number of feet above 0 (the feet one repeat of the texture covers)".to_owned());
        }
        if self.slot.is_some_and(|s| s as usize >= PALETTE_SIZE) {
            return refuse(format!("slot must be a palette slot, 0 to {}", PALETTE_SIZE - 1));
        }
        if self.crease_deg.is_some_and(|c| !(0.0..=180.0).contains(&c)) {
            return refuse("creaseDeg must be from 0 to 180 degrees".to_owned());
        }
        if matches!(self.stagger, Some(AutoUvOptionsStagger::Number(n)) if n.fract() != 0.0) {
            return refuse("stagger must be true, false or a whole-number seed".to_owned());
        }
        if self.projection != Some(AutoUvOptionsProjection::Wrap) {
            let only = [("axis", self.axis.is_some()), ("seam", self.seam.is_some()), ("repeats", self.repeats.is_some()), ("evenDensity", self.even_density.is_some()), ("keepShape", self.keep_shape.is_some())];
            if let Some((k, _)) = only.iter().find(|k| k.1) {
                return refuse(format!("{k} is only for projection: 'wrap'"));
            }
        }
        if self.axis.is_some_and(|a| direction_of(&a).is_none()) {
            return refuse("axis must be 'x', 'y', 'z' or a direction [x, y, z]".to_owned());
        }
        if self.seam.is_some_and(|s| s.direction().is_none()) {
            let sides: Vec<&str> = SeamSide::ALL.iter().map(|s| s.name()).collect();
            return refuse(format!("seam must be one of {}, or a direction [x, y, z]", sides.join(", ")));
        }
        if self.repeats.is_some_and(|r| !(r.is_finite() && r > 0.0)) {
            return refuse("repeats must be a number above 0 (the repeats round the section)".to_owned());
        }
        Ok(())
    }
}

impl AutoUvOptionsSeam {
    fn direction(self) -> Option<Vec3> {
        match self {
            AutoUvOptionsSeam::SeamSide(s) => Some(s.direction()),
            AutoUvOptionsSeam::Point(v) => points_somewhere(v),
        }
    }
}

impl FromValue for AutoUvOptions {
    fn from_value(v: &Value, _: &str) -> Result<Self, SohError> {
        let Value::Obj(m) = v else {
            return Err(SohError::new(format!("{LAY_OUT}: the options must be {{ tileFt, slot?, creaseDeg?, material?, stagger?, rotatable?, projection?, axis?, seam?, repeats?, evenDensity?, keepShape? }}")));
        };
        // A value of the wrong kind becomes one of the right kind that `check` refuses, so the refusals keep their order.
        let number = |k: &str| field(m, k).map(|v| if let Value::Num(x) = v { *x } else { f64::NAN });
        let flag = |k: &str| match field(m, k) {
            None => Ok(None),
            Some(Value::Bool(b)) => Ok(Some(*b)),
            Some(_) => Err(SohError::new(format!("{LAY_OUT}: {k} must be true or false"))),
        };
        let mut o = AutoUvOptions {
            tile_ft: number("tileFt").unwrap_or(f64::NAN),
            slot: field(m, "slot").map(|v| is_int(Some(v), 0.0, 254.0).map_or(255, |x| x as u8)),
            crease_deg: number("creaseDeg").filter(|_| m.get("creaseDeg") != Some(&Value::Null)),
            stagger: match field(m, "stagger") {
                None | Some(Value::Null) => None,
                Some(Value::Bool(b)) => Some(AutoUvOptionsStagger::Flag(*b)),
                Some(Value::Num(x)) => Some(AutoUvOptionsStagger::Number(*x)),
                Some(_) => Some(AutoUvOptionsStagger::Number(f64::NAN)),
            },
            ..AutoUvOptions::default()
        };
        // Those four first; the ones for a wrap only aren't there yet.
        o.check()?;
        o.rotatable = flag("rotatable")?;
        o.projection = match field(m, "projection") {
            None => None,
            Some(Value::Str(s)) if AutoUvOptionsProjection::from_name(s).is_some() => AutoUvOptionsProjection::from_name(s),
            Some(_) => return Err(SohError::new(format!("{LAY_OUT}: projection must be 'charts' or 'wrap'"))),
        };
        if o.projection != Some(AutoUvOptionsProjection::Wrap) {
            if let Some(k) = ["axis", "seam", "repeats", "evenDensity", "keepShape"].iter().find(|k| field(m, k).is_some()) {
                return Err(SohError::new(format!("{LAY_OUT}: {k} is only for projection: 'wrap'")));
            }
        }
        const NOWHERE: Vec3 = [0.0; 3];
        o.axis = field(m, "axis").map(|v| AxisOrDirection::Direction(axis_direction(v).unwrap_or(NOWHERE)));
        o.seam = field(m, "seam").map(|v| match v {
            Value::Str(s) => SeamSide::from_name(s).map_or(AutoUvOptionsSeam::Point(NOWHERE), AutoUvOptionsSeam::SeamSide),
            v => AutoUvOptionsSeam::Point(direction(v).unwrap_or(NOWHERE)),
        });
        o.repeats = number("repeats");
        o.check()?;
        (o.even_density, o.keep_shape) = (flag("evenDensity")?, flag("keepShape")?);
        o.material = match field(m, "material") {
            None => None,
            Some(Value::Str(s)) => Some(s.clone()),
            Some(_) => Some(String::new()),
        };
        Ok(o)
    }
}

// ------------------------------------------------------------------ overlays

/// A part's meshes: its own faces, or each state's. None for a part with none (a path).
fn meshes_of(p: &Part) -> Result<Option<Vec<(Option<StateId>, Arc<Mesh>)>>, SohError> {
    Ok(match &p.body {
        PartBody::List { mesh, .. } | PartBody::Quad { mesh, .. } => Some(vec![(None, mesh.clone())]),
        PartBody::State(_) => decode_state_meshes(p)?.map(|b| b.meshes.iter().map(|m| (Some(m.state), m.mesh.clone())).collect()),
        PartBody::Path(_) => None,
    })
}

/// The mesh a part shows now: its own, or its current state's.
fn shown_mesh(p: &Part) -> Result<Option<&Arc<Mesh>>, SohError> {
    Ok(match &p.body {
        PartBody::List { mesh, .. } | PartBody::Quad { mesh, .. } => Some(mesh),
        PartBody::State(_) => decode_state_meshes(p)?.and_then(|b| b.meshes.iter().find(|m| m.state == b.current)).map(|m| &m.mesh),
        PartBody::Path(_) => None,
    })
}

/// The box round one face's corners; None for a face with none, or with one that isn't finite.
fn box_of_face(m: &Mesh, f: u32) -> Option<Bounds> {
    let b = crate::vec3::box_of(m.shape.pos.view().iter_of(m.corners(f)))?;
    b.min.iter().chain(&b.max).all(|x| x.is_finite()).then_some(b)
}

/// Whether point `p`, put onto a face's plane, lies inside one of its triangles.
fn on_face(p: &Vec3, (m, f): FaceOf<'_>, n: &Vec3) -> bool {
    for [a, b, c] in m.shape.pos.view().tris_of(m.tris(f)) {
        let q = sub(p, &scale(n, dot(&sub(p, a), n)));
        let (v0, v1, v2) = (sub(c, a), sub(b, a), sub(&q, a));
        let (d00, d01, d11, d20, d21) = (dot(&v0, &v0), dot(&v0, &v1), dot(&v1, &v1), dot(&v2, &v0), dot(&v2, &v1));
        let den = d00 * d11 - d01 * d01;
        if !(den > 0.0) {
            continue;
        }
        let (s, w) = ((d11 * d20 - d01 * d21) / den, (d00 * d21 - d01 * d20) / den);
        if s >= -1e-6 && w >= -1e-6 && s + w <= 1.0 + 1e-6 {
            return true;
        }
    }
    false
}

/// A face that may lie under an overlay.
struct Cand {
    mesh: u32,
    face: u32,
    g: FaceGeom,
}

/// Faces that may lie under an overlay, gridded so each face is tried only against those near it.
pub struct FaceIndex {
    meshes: Vec<(PartId, Arc<Mesh>)>,
    cands: Vec<Cand>,
    grid: HashMap<u64, Vec<u32>>,
    /// Candidates too big to grid, tried against every face.
    big: Vec<u32>,
    cell: f64,
}

/// A cell's key: one number; far-off cells may share one, which only adds faces to try.
fn cell_key(x: f64, y: f64, z: f64) -> u64 {
    (((x + 65536.0) * 131072.0 + y + 65536.0) * 131072.0 + z + 65536.0).to_bits()
}

impl FaceIndex {
    fn new(meshes: Vec<(PartId, Arc<Mesh>)>) -> FaceIndex {
        let mut cands = Vec::with_capacity(meshes.iter().map(|m| m.1.faces() as usize).sum());
        for (k, (_, m)) in meshes.iter().enumerate() {
            cands.extend((0..m.faces()).map(|face| Cand { mesh: k as u32, face, g: face_geom((m, face)) }));
        }
        let boxes: Vec<Option<Bounds>> = cands.iter().map(|c| box_of_face(&meshes[c.mesh as usize].1, c.face)).collect();
        let mut extent = 0.0;
        let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for b in boxes.iter().flatten() {
            for k in 0..3 {
                lo[k] = js_min(lo[k], b.min[k]);
                hi[k] = js_max(hi[k], b.max[k]);
            }
        }
        for k in 0..3 {
            if hi[k] > lo[k] {
                extent = js_max(extent, hi[k] - lo[k]);
            }
        }
        let cell = js_max(1.0, extent / 64.0);
        let mut grid: HashMap<u64, Vec<u32>> = HashMap::new();
        let mut big = vec![];
        for (k, b) in boxes.iter().enumerate() {
            let Some(b) = b else { continue };
            let l = b.min.map(|x| ((x - OVERLAY_GAP_FT) / cell).floor());
            let h = b.max.map(|x| ((x + OVERLAY_GAP_FT) / cell).floor());
            if (h[0] - l[0] + 1.0) * (h[1] - l[1] + 1.0) * (h[2] - l[2] + 1.0) > 4096.0 {
                big.push(k as u32);
                continue;
            }
            let steps = |i: usize| (0..=(h[i] - l[i]) as u32).map(move |n| l[i] + f64::from(n));
            for x in steps(0) {
                for y in steps(1) {
                    for z in steps(2) {
                        grid.entry(cell_key(x, y, z)).or_default().push(k as u32);
                    }
                }
            }
        }
        // The largest first in each cell: a face is under another only when that one is larger, so a search that goes
        // largest first stops at the first that isn't larger than the face. A face with no area counts as the least.
        let size = |k: u32| Some(cands[k as usize].g.area).filter(|a| *a > 0.0).unwrap_or(f64::NEG_INFINITY);
        let larger = |a: &u32, b: &u32| size(*b).partial_cmp(&size(*a)).unwrap_or(Ordering::Equal).then(a.cmp(b));
        grid.values_mut().for_each(|l| l.sort_unstable_by(larger));
        big.sort_unstable_by(larger);
        FaceIndex { meshes, cands, grid, big, cell }
    }

    /// The candidates in the cell of a point.
    fn near(&self, c: &Vec3) -> &[u32] {
        self.grid.get(&cell_key((c[0] / self.cell).floor(), (c[1] / self.cell).floor(), (c[2] / self.cell).floor())).map_or(&[], Vec::as_slice)
    }

    fn face_of(&self, h: &Cand) -> FaceOf<'_> {
        (&self.meshes[h.mesh as usize].1, h.face)
    }

    /// Whether a candidate near a face's center (geometry `g`) lies under it, the candidates of part `except` left out:
    /// larger, facing the same way, OVERLAY_MIN_GAP_FT to OVERLAY_GAP_FT off its plane, with the center over it.
    fn under_any(&self, g: &FaceGeom, itself: FaceOf<'_>, cos_par: f64, except: Option<PartId>) -> bool {
        // Each list runs the largest first: the rest, none larger than the face, can't lie under it.
        [self.near(&g.centroid), &self.big].iter().any(|list| {
            let larger = list.iter().map(|k| &self.cands[*k as usize]).take_while(|h| h.g.area > g.area);
            larger.into_iter().any(|h| self.is_under(h, g, itself, cos_par, except))
        })
    }

    fn is_under(&self, h: &Cand, g: &FaceGeom, itself: FaceOf<'_>, cos_par: f64, except: Option<PartId>) -> bool {
        let f = self.face_of(h);
        if Some(self.meshes[h.mesh as usize].0) == except || (std::ptr::eq(f.0, itself.0) && f.1 == itself.1) {
            return false;
        }
        let (c, n, m) = (&g.centroid, &h.g.normal, &h.g.centroid);
        if !(h.g.area > g.area) || dot(n, &g.normal) < cos_par {
            return false;
        }
        let gap = ((c[0] - m[0]) * n[0] + (c[1] - m[1]) * n[1] + (c[2] - m[2]) * n[2]).abs();
        if gap > OVERLAY_GAP_FT || gap < OVERLAY_MIN_GAP_FT {
            return false;
        }
        on_face(c, f, n)
    }
}

fn cos_parallel() -> f64 {
    cos((PARALLEL_DEG * PI) / 180.0)
}

/// Every part's shown faces of `d`, gridded, kept on its part list: every selection of whole parts tests its faces
/// against it, and building it takes most of a whole-part call's time.
fn shown_index_of(d: &Design) -> Result<&FaceIndex, SohError> {
    let kept = &d.parts.memo().shown_faces;
    if let Some(ix) = kept.get() {
        return Ok(ix);
    }
    let mut meshes = vec![];
    for p in d.parts.iter() {
        if let Some(m) = shown_mesh(p)? {
            meshes.push((p.id, m.clone()));
        }
    }
    Ok(kept.get_or_init(|| FaceIndex::new(meshes)))
}

/// For each face (of part `part`), whether another face lies behind it within `max_gap_ft`: facing the same way (within 2
/// degrees), at least OVERLAY_MIN_GAP_FT back along the normal, with the face's center over it. Any part's shown faces
/// count, the face's own part included.
pub fn faces_behind(d: &Arc<Design>, items: &[FacesBehindItem], max_gap_ft: f64) -> Result<Vec<bool>, SohError> {
    let ix = shown_index_of(d)?;
    let cos_par = cos_parallel();
    let behind = |face: FaceOf<'_>| {
        let g = face_geom(face);
        if !(g.area > 0.0) {
            return false;
        }
        ix.near(&g.centroid).iter().chain(&ix.big).any(|k| {
            let h = &ix.cands[*k as usize];
            let f = ix.face_of(h);
            if (std::ptr::eq(f.0, face.0) && f.1 == face.1) || dot(&h.g.normal, &g.normal) < cos_par {
                return false;
            }
            let gap = dot(&sub(&g.centroid, &h.g.centroid), &h.g.normal);
            gap >= OVERLAY_MIN_GAP_FT && gap <= max_gap_ft && on_face(&g.centroid, f, &h.g.normal)
        })
    };
    Ok(items.iter().map(|i| behind((&i.face.mesh, i.face.face))).collect())
}

/// A face that shows a surface effect (a light: FTL, life support, maneuver, power plant, sensor, shield, transporter,
/// weapon or capacitor, AuScFace::SURFACE_EFFECT 1-30; frames in s_EffectLibrary, OpenShoresMain@5972fc2
/// src/lib/graphics/augleffects.cpp:439-653). EFF_None (0) and EFF_Hull (31), which the designer sets on hull faces for the
/// FTL glow, show no effect: those faces are hull.
fn is_effect_face(m: &Mesh, f: u32) -> Result<bool, SohError> {
    Ok(decode_face_attr(m.attr(f))?.surface_effect.is_some_and(|e| (1..=30).contains(&e)))
}

/// Every UV 0: a flat-color face (paint only).
fn zero_uv(m: &Mesh, f: u32) -> bool {
    m.corners(f).all(|c| m.uv.at(c) == [0.0, 0.0])
}

/// The faces `sel` names, mesh by mesh, with those to leave alone and why: faces with no area always; for a whole part
/// (unless include is 'all'), flat-color, effect and overlay faces. Refuses a selection the design can't answer, naming
/// what's wrong.
pub fn resolve_selection(d: &Arc<Design>, sel: &[UvSelection], what: &str) -> Result<Vec<MeshSelection>, SohError> {
    struct Chosen {
        faces: Arc<Mesh>,
        picked: Vec<u32>,
        forced: HashSet<u32>,
    }
    let mut by_mesh: JsMap<(PartId, Option<StateId>), Chosen> = JsMap::new();
    for (n, s) in sel.iter().enumerate() {
        let refuse = |why: String| Err(SohError::new(format!("{what}: selection {n}: {why}")));
        if let Some(why) = s.fault {
            return Err(SohError::new(if why == NO_LIST { format!("{what}: {why}") } else { format!("{what}: selection {n}{why}") }));
        }
        let Some(p) = d.parts.held(s.part) else { return refuse(format!("there is no part {}", s.part)) };
        let Some(meshes) = meshes_of(p)? else { return refuse(format!("{} has no faces to texture", describe_part(p))) };
        let state = match s.state {
            Some(StateOrAll::One(state)) => Some(state),
            _ => None,
        };
        if state.is_some() && !matches!(p.body, PartBody::State(_)) {
            return refuse(format!("{} has no states (only doors, landing gear, lifts and turrets do)", describe_part(p)));
        }
        let chosen: Vec<_> = meshes.iter().filter(|m| state.is_none() || m.0 == state).collect();
        if chosen.is_empty() {
            let states: Vec<String> = meshes.iter().filter_map(|m| m.0).map(|s| s.to_string()).collect();
            return refuse(format!("{} has no state {}; its states are {}", describe_part(p), state.map_or_else(|| "all".to_owned(), |s| s.to_string()), states.join(", ")));
        }
        if let FacesOrAll::These(faces) = &s.faces {
            let most = chosen.iter().map(|m| m.1.faces()).max().unwrap_or(0);
            if let Some(i) = faces.iter().find(|i| **i >= most) {
                return refuse(format!("face {i} doesn't exist ({} has {most} faces, numbered from 0)", describe_part(p)));
            }
        }
        for (state, m) in chosen {
            let ms = by_mesh.get_or_set((p.id, *state), || Chosen { faces: m.clone(), picked: vec![], forced: HashSet::new() });
            let from = ms.picked.len();
            match &s.faces {
                FacesOrAll::All => ms.picked.extend(0..m.faces()),
                FacesOrAll::These(faces) => ms.picked.extend(faces.iter().filter(|i| **i < m.faces())),
            }
            // Faces named by index, or a whole part with include 'all', are laid out whatever they are.
            if s.faces != FacesOrAll::All || s.include == Some(UvSelectionInclude::All) {
                ms.forced.extend(&ms.picked[from..]);
            }
        }
    }
    let mut out = vec![];
    for ((part, state), ms) in by_mesh.into_entries() {
        let m = &ms.faces;
        let mut picked = ms.picked;
        picked.sort_unstable();
        picked.dedup();
        // In the order the original works them out: those the search for overlays looks at come first.
        let mut geoms: JsMap<u32, FaceGeom> = JsMap::new();
        let mut over: HashSet<u32> = HashSet::new();
        if picked.iter().any(|i| !ms.forced.contains(i)) {
            let shown = shown_index_of(d)?;
            // Whether the shown index holds this mesh's own faces: a part of faces of its own that no other part shares an
            // id with. Then anything it holds under a face counts, with no index of the part's own.
            let in_shown = state.is_none() && d.parts.iter().filter(|p| p.id == part).count() == 1;
            let own = (!in_shown).then(|| FaceIndex::new(vec![(part, m.clone())]));
            if own.is_some() {
                for i in 0..m.faces() {
                    geoms.set(i, face_geom((m, i)));
                }
            }
            let cos_par = cos_parallel();
            for i in picked.iter().filter(|i| !ms.forced.contains(i)) {
                if zero_uv(m, *i) || is_effect_face(m, *i)? {
                    continue;
                }
                let g = face_geom((m, *i));
                geoms.set(*i, g);
                if g.area > 0.0
                    && match &own {
                        Some(own) => own.under_any(&g, (m, *i), cos_par, None) || shown.under_any(&g, (m, *i), cos_par, Some(part)),
                        None => shown.under_any(&g, (m, *i), cos_par, None),
                    }
                {
                    over.insert(*i);
                }
            }
        }
        let (mut keep, mut skipped) = (vec![], vec![]);
        for i in picked {
            geoms.set(i, face_geom((m, i)));
            let free = !ms.forced.contains(&i);
            let why = if let Some(bad) = degenerate((m, i), &face_geom((m, i))) {
                bad
            } else if free && zero_uv(m, i) {
                "zero UVs: a flat-color face (include: \"all\" lays it out)".to_owned()
            } else if free && is_effect_face(m, i)? {
                "an effect face: it has a surface effect (include: \"all\" lays it out)".to_owned()
            } else if free && over.contains(&i) {
                format!("an overlay: it lies within {} ft of a larger face facing the same way (include: \"all\" lays it out)", to_js_string(OVERLAY_GAP_FT))
            } else {
                keep.push(i);
                continue;
            };
            skipped.push(Skipped { ref_: FaceRef { part, state, face: i }, why });
        }
        out.push(MeshSelection { part, state, faces: ms.faces, picked: keep, geoms, skipped });
    }
    Ok(out)
}

// ------------------------------------------------------------------ new UVs

/// `m` with new UVs for some faces, by ascending face: one a corner, in the order of their triangles, rounded to f32 as the
/// file stores them; and, when given, those faces on another slot. Their hints stay.
pub fn with_new_uvs(m: &Arc<Mesh>, new: &[(u32, Vec<Vec2>)], slot: Option<u8>) -> Result<Arc<Mesh>, SohError> {
    with_slots_and_uvs(m, &new.iter().map(|(f, uvs)| (*f, (slot, Some(&uvs[..])))).collect())
}

/// `f` with new UVs (one per triangle corner, rounded to f32 as the file stores them) and, when given, a new slot.
pub fn with_uvs((m, f): FaceOf<'_>, uvs: &[[Vec2; 3]], slot: Option<u8>) -> Result<MeshFace, SohError> {
    let mut b = MeshBuilder::new(m.tris(f).len(), 1);
    b.copy_face(m, f);
    Ok(MeshFace { mesh: with_new_uvs(&b.finish(None), &[(0, uvs.concat())], slot)?, face: 0 })
}

/// The slot that, holding no image, shows the hull material's plating whatever its library id (SCTEXI_Material).
const MATERIAL_SLOT: usize = 1;

fn has_image(s: &Slot) -> bool {
    s.image.as_ref().is_some_and(|i| !i.png.bytes.is_empty())
}

/// The palette slot for library texture `id`, as the planner's replaceSlots rule has it: one other than slot 1 already
/// holding it (no image), else `named` (not slot 1, and used by no face outside the selection: `used` counts each slot's
/// other faces), else a free one. With none, refused for want of room, listing the slots that could be named.
fn library_slot(palette: &[Slot], pins: &[u8], id: u16, named: Option<u8>, used: &[u32; 256]) -> Result<usize, SohError> {
    let refuse = |why: String| Err(SohError::new(format!("{LAY_OUT}: {why}")));
    let name = library_texture_name(id);
    if let Some(named) = named {
        let named = named as usize;
        if named == MATERIAL_SLOT {
            return refuse("slot 1 can't hold a library texture: with no image it shows the hull material's plating, whatever its id; name another slot".to_owned());
        }
        let n = used[named];
        if n > 0 {
            return refuse(format!("slot {named}, which {n} {} outside the selection use, can't be set to library texture {name}; name a slot no other face uses", if n == 1 { "face" } else { "faces" }));
        }
        return Ok(named);
    }
    if let Some(have) = palette.iter().enumerate().position(|(i, s)| i != MATERIAL_SLOT && !has_image(s) && s.tex_lib_id == id) {
        return Ok(have);
    }
    // Slot 0, where new faces land, last; one with an image is let go first (make_room.rs).
    let idle = |i: &usize| *i != MATERIAL_SLOT && used[*i] == 0 && !has_image(&palette[*i]) && !pins.contains(&(*i as u8));
    if let Some(free) = (0..palette.len()).filter(idle).min_by_key(|i| (palette[*i].tex_lib_id < LIBRARY_TEXTURE_COUNT, *i == 0, *i)) {
        return Ok(free);
    }
    let held = |s: &Slot| {
        if has_image(s) {
            format!("an image ({})", s.name.as_ref().map_or_else(|| "unnamed".to_owned(), |n| String::from_utf16_lossy(n)))
        } else if s.tex_lib_id < LIBRARY_TEXTURE_COUNT {
            format!("library texture {}", library_texture_name(s.tex_lib_id))
        } else {
            "nothing".to_owned()
        }
    };
    let cands: Vec<String> = palette.iter().enumerate().filter(|(i, _)| *i != MATERIAL_SLOT && used[*i] == 0).map(|(i, s)| format!("slot {i} ({})", held(s))).collect();
    let list = if cands.is_empty() { "every slot but 1 is used by faces outside the selection".to_owned() } else { format!("slots no face outside the selection uses: {}", cands.join(", ")) };
    refuse(format!("no slot other than 1 holds library texture {name}, and none is free for it. Nothing was changed. {}{}", list[..1].to_uppercase(), &list[1..])).map_err(|e: SohError| e.for_room(1))
}

/// A 32-bit hash of whole numbers, for per-chart seeds.
fn mix_seed(xs: &[f64]) -> f64 {
    let mut h: u32 = 0x811c_9dc5;
    for x in xs {
        h = (h ^ to_int32(*x) as u32).wrapping_mul(0x0100_0193);
        h ^= h >> 15;
    }
    f64::from(h)
}

/// autoUV(faces, { tileFt, slot?, creaseDeg?, material?, stagger?, rotatable?, projection?, axis?, seam?, repeats?,
/// evenDensity?, keepShape? }): lays out the faces' UVs so one repeat is `tileFt` feet wide, and as high as the shape of
/// the image each face will show makes it (set the slot's image first: a slot's own or library texture's size is read).
/// Faces are split into charts across shared edges within `creaseDeg` (30° by default) and unfolded so panel lines
/// continue, what doesn't unroll exactly relaxed so that no edge inside a chart breaks; each flat chart is framed on the
/// ship's nearest axis (v up a wall, forward along a deck), or on its longest straight edge when that runs within 10° of
/// it; cylinders and revolved shapes are mapped round their axis (a shape builder's, or found where the normals fit one
/// within 5°) a whole number of repeats round, with the seam on the underside or the sharpest crease; a pointed cone is
/// unrolled about its tip, and a pipe too thin for a whole repeat along its length, at true scale: each breaks along a
/// seam of its own. The layout doesn't depend on the order of the faces or their corners, nor on rounding, and a mirrored
/// part's is mirrored; a part that is its own mirror image, left to right, breaks alike on both sides where that costs no
/// more breaks. `projection: 'wrap'` maps a hull as one skin instead: see AutoUvOptions. Each face keeps its slot unless
/// `slot` or `material` is given. `material: 'library:<name>'` puts the faces on a slot holding that library texture (one
/// other than slot 1 that already does, else the `slot` named, which is set to it; with neither it is refused, listing the
/// candidates): no image, so no design memory. `stagger` moves each chart by a seeded offset (and, when `rotatable`, a
/// seeded number of quarter turns, or half turns on an image that isn't square), the whole chart together, so the edges
/// inside it still match; the same seed gives the same layout.
#[derive(Clone)]
pub struct AutoUV {
    pub sel: Vec<UvSelection>,
    pub opts: AutoUvOptions,
}

impl AutoUV {
    /// The library texture to use, by its id.
    fn library(&self) -> Result<Option<u16>, SohError> {
        let Some(material) = &self.opts.material else { return Ok(None) };
        let Some(name) = material.get(..8).filter(|s| s.eq_ignore_ascii_case("library:")).map(|_| &material[8..]) else {
            return Err(SohError::new(format!("{LAY_OUT}: material must be 'library:<name>', a texture library name such as 'library:MetalPlateSquares'")));
        };
        library_texture_id(material).map(Some).ok_or_else(|| {
            SohError::new(format!("{LAY_OUT}: there is no library texture '{name}' (a TEX_LIBRARY name, as in TEXTURE_LIBRARY, or an id 0 to {})", LIBRARY_TEXTURE_COUNT - 1))
        })
    }

    /// The slot that holds library texture `lib` for these faces, and the design with it set there when it wasn't.
    fn with_library(&self, d: &Arc<Design>, pins: &[u8], meshes: &[MeshSelection], lib: u16) -> Result<(u8, Arc<Design>), SohError> {
        // The faces about to move don't hold their old slots.
        let moving: HashSet<(PartId, *const Mesh, u32)> = meshes.iter().flat_map(|m| m.picked.iter().map(|i| (m.part, Arc::as_ptr(&m.faces), *i))).collect();
        let mut used = [0u32; 256];
        let mut undecoded: Vec<String> = vec![];
        for p in d.parts.iter() {
            // A malformed body: whatever the decoder refused, the part's faces can't be read.
            let ms = meshes_of(p).unwrap_or(None);
            if ms.is_none() && matches!(p.body, PartBody::State(_)) {
                undecoded.push(p.id.to_string());
            }
            for (_, m) in ms.into_iter().flatten() {
                for f in 0..m.faces() {
                    if !moving.contains(&(p.id, Arc::as_ptr(&m), f)) {
                        used[shown_slot(decode_face_attr(m.attr(f))?.tex_index) as usize] += 1;
                    }
                }
            }
        }
        if !undecoded.is_empty() {
            let one = undecoded.len() == 1;
            return Err(SohError::new(format!(
                "{LAY_OUT}: the state meshes of {} {} don't decode, so the slots their faces use can't be known and kept. Nothing was changed. Suggestions: repair or remove {}.",
                if one { "part" } else { "parts" },
                undecoded.join(", "),
                if one { "that part" } else { "those parts" }
            )));
        }
        let h = &d.head.header;
        let s = library_slot(&h.slots, pins, lib, self.opts.slot, &used)?;
        let cur = &h.slots[s];
        if cur.tex_lib_id == lib && cur.image.is_none() && cur.name.is_none() {
            return Ok((s as u8, d.clone()));
        }
        let mut h = (**h).clone();
        h.slots[s] = Slot { tex_lib_id: lib, image: None, name: None };
        Ok((s as u8, with_header(d, h)?))
    }
}

/// The texture list after a library texture went into a slot: the textures on the slot lose their place and keep their
/// source, as list_carried and applyTexture's whole-slot take do; the library texture is listed there (the list's own entry
/// for it, else a new one). A list derived from the .SoH needs nothing.
fn list_library(c: Arc<Companion>, slot: u8, lib: u16) -> Arc<Companion> {
    let Some(surface) = &c.surface else { return c };
    let slot = u16::from(slot);
    let mut textures: Vec<SurfaceTexture> = (*surface.textures).clone();
    for t in &mut textures {
        if t.place.is_some_and(|p| p.slot == slot) {
            t.place = None;
        }
    }
    let place = Some(TexturePlace { slot, rect: None });
    if let Some(t) = textures.iter_mut().find(|t| t.source == TextureSource::Library(lib)) {
        t.place = place;
    } else {
        textures.push(SurfaceTexture {
            id: next_texture_id(surface, c.unused.as_ref().and_then(|u| u.surface.as_deref())),
            name: Text::from(texture_library()[lib as usize].name.as_str()),
            source: TextureSource::Library(lib),
            depth: Depth::Auto,
            dither: false,
            repeats: true,
            place,
            crop: None,
            source_hash: None,
            pictures: None,
            from: None,
            trim: None,
            game: None,
            no_source: false,
            extra: None,
        });
    }
    let surface = SurfaceEntry { textures: Arc::new(textures), ..(**surface).clone() };
    Arc::new(Companion { surface: Some(Arc::new(surface)), ..(*c).clone() })
}

/// Faces laid out: each picked face's UVs, a corner each, and the charts, by their place among the picked.
struct Laid {
    uvs: Vec<Option<Vec<Vec2>>>,
    charts: Vec<Vec<u32>>,
    notes: Vec<String>,
}

impl Op for AutoUV {
    fn label(&self) -> String {
        "Lay out UVs".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let (d, o) = (before.design(), &self.opts);
        o.check()?;
        let crease = o.crease_deg.unwrap_or(DEFAULT_CREASE_DEG);
        let wrap = o.projection == Some(AutoUvOptionsProjection::Wrap);
        let seed = match o.stagger {
            None | Some(AutoUvOptionsStagger::Flag(false)) => None,
            Some(AutoUvOptionsStagger::Flag(true)) => Some(0.0),
            Some(AutoUvOptionsStagger::Number(n)) => Some(n),
        };
        let lib = self.library()?;
        let rotatable = o.rotatable.unwrap_or_else(|| lib.is_some_and(|l| texture_library()[l as usize].rotatable));
        let meshes = resolve_selection(d, &self.sel, LAY_OUT)?;
        let (slot, base) = match lib {
            Some(lib) => self.with_library(d, &surface_of(d, before.companion())?.pins, &meshes, lib).map(|(s, base)| (Some(s), base))?,
            None => (o.slot, d.clone()),
        };
        let mut writes: Vec<MeshFaces> = vec![];
        let mut notes: Vec<String> = vec![];
        // A slot named for it may hold a picture, which stays with its texture.
        let taken = slot.filter(|s| lib.is_some() && !Arc::ptr_eq(&base, d) && has_image(&d.head.header.slots[usize::from(*s)]));
        let kept = taken.map(|s| image_gone(LAY_OUT, d, before.companion(), &surface_of(d, before.companion())?, s, None)).transpose()?;
        notes.extend(kept.iter().flat_map(TakenOff::notes));
        let kept = kept.map(|k| k.entry);
        for m in &meshes {
            if m.picked.is_empty() {
                continue;
            }
            let items: Vec<LayoutChartsGiven> = m.picked.iter().map(|f| LayoutChartsGiven { face: MeshFace { mesh: m.faces.clone(), face: *f } }).collect();
            // The shape of the image each face will show: a repeat's height follows it. Faces on images of other shapes are
            // laid out again for theirs, each keeping the faces it is for, so every texture runs on over its own.
            let mut sizes: [Option<Vec2>; 256] = [None; 256];
            let mut shapes: Vec<Vec2> = Vec::with_capacity(m.picked.len());
            for i in &m.picked {
                let s = match slot {
                    Some(s) => s,
                    None => shown_slot(decode_face_attr(m.faces.attr(*i))?.tex_index),
                };
                let kept = &mut sizes[s as usize];
                if kept.is_none() {
                    *kept = Some(image_size_of(&base, s)?);
                }
                shapes.extend(*kept);
            }
            let rises: Vec<f64> = shapes.iter().map(aspect_of).collect();
            let lay_for = |rise: f64| -> Result<Laid, String> {
                let n = items.len() as u32;
                if !wrap {
                    let mut c = layout_charts(&items, o.tile_ft, crease, Some(rise));
                    return Ok(Laid { uvs: (0..n).map(|k| c.layout.delete(&k).map(|t| t.concat())).collect(), charts: c.charts, notes: vec![] });
                }
                let w = WrapOptions {
                    tile_ft: o.tile_ft,
                    crease_deg: crease,
                    axis: o.axis.and_then(|a| direction_of(&a)),
                    seam: o.seam.and_then(AutoUvOptionsSeam::direction),
                    repeats: o.repeats,
                    even_density: o.even_density.filter(|b| *b),
                    keep_shape: o.keep_shape.filter(|b| *b),
                };
                let mut w = layout_wrapped(&items, &w, Some(rise))?;
                Ok(Laid { uvs: (0..n).map(|k| w.layout.delete(&k).map(|t| t.concat())).collect(), charts: w.charts, notes: w.notes })
            };
            let name = format!("part {}{}", m.part, m.state.map_or_else(String::new, |s| format!(" state {s}")));
            let mut laid = lay_for(rises[0]).map_err(|why| {
                SohError::new(format!("{LAY_OUT}: {name} can't be wrapped round an axis: {why}. Nothing was changed. Suggestions: name its axis, select only the faces of one tube with faces, or leave projection out."))
            })?;
            let mut others: Vec<f64> = vec![];
            for x in &rises {
                if *x != rises[0] && !others.contains(x) {
                    others.push(*x);
                }
            }
            for rise in others {
                if let Ok(mut other) = lay_for(rise) {
                    for (k, x) in rises.iter().enumerate() {
                        if *x == rise {
                            laid.uvs[k] = other.uvs[k].take();
                        }
                    }
                }
            }
            notes.extend(laid.notes.iter().map(|n| format!("{name}: {n}")));
            let mut smeared: Vec<(u32, FaceStretchResult)> = vec![];
            for (k, i) in m.picked.iter().enumerate() {
                let Some(uvs) = &laid.uvs[k] else { continue };
                let shape = texel_shape(&shapes[k]);
                let tris: Vec<[Vec2; 3]> = uvs.as_chunks::<3>().0.iter().map(|t| [0, 1, 2].map(|c| [t[c][0] * shape[0], t[c][1] * shape[1]])).collect();
                let s = face_stretch((&m.faces, *i), &face_geom((&m.faces, *i)), &tris);
                if s.stretch > NOTED_STRETCH {
                    smeared.push((*i, s));
                }
            }
            smeared.sort_by(|a, b| b.1.stretch.partial_cmp(&a.1.stretch).unwrap_or(Ordering::Equal).then(a.0.cmp(&b.0)));
            if !smeared.is_empty() {
                let first: Vec<String> = smeared.iter().take(3).map(|(i, s)| format!("face {i} by {} over {} ft", to_fixed(s.stretch, 1), to_fixed(s.ft, 1))).collect();
                notes.push(format!(
                    "{name}: {} {} stretched more than {}: {}{}",
                    smeared.len(),
                    if smeared.len() == 1 { "face is" } else { "faces are" },
                    to_js_string(NOTED_STRETCH),
                    first.join(", "),
                    if smeared.len() > 3 { ", ..." } else { "" }
                ));
            }
            if let Some(seed) = seed {
                for (c, chart) in laid.charts.iter().enumerate() {
                    let mut r = rng(mix_seed(&[seed, f64::from(m.part.0), m.state.map_or(-1.0, |s| f64::from(s.0)), c as f64]));
                    let (du, dv) = (r(), r());
                    let turns = if rotatable { (r() * 4.0).floor() as u32 } else { 0 };
                    for k in chart {
                        let Some(uvs) = &mut laid.uvs[*k as usize] else { continue };
                        // A quarter turn lays a wide image's width up the face: on one that isn't square, half turns only.
                        let n = if rises[*k as usize] == 1.0 { turns } else { turns & 2 };
                        for uv in uvs {
                            let [mut x, mut y] = *uv;
                            for _ in 0..n {
                                (x, y) = (-y, x);
                            }
                            *uv = [x + du, y + dv];
                        }
                    }
                }
            }
            let new: Vec<(u32, Vec<Vec2>)> = m.picked.iter().zip(laid.uvs).filter_map(|(i, uvs)| Some((*i, uvs?))).collect();
            writes.push(MeshFaces { part: m.part, state: m.state, faces: with_new_uvs(&m.faces, &new, slot)? });
        }
        let res = write_mesh_faces(&base, &writes)?;
        let picked = meshes.iter().filter(|m| !m.picked.is_empty());
        notes.extend(clamp_notes(&base.head.header.slots, writes.iter().zip(picked).flat_map(|(w, m)| m.picked.iter().map(|i| (&*w.faces, *i))))?);
        if Arc::ptr_eq(&base, d) {
            return Ok(Made::new(res.design, res.change.with_notes(notes)));
        }
        // Setting the slot is a design change; the parts whose faces were laid out are named with it.
        let told = ChangeEvent::design(res.change.ids.unwrap_or_default()).with_notes(notes);
        let written = slot.zip(lib);
        Ok(Made::new(res.design, told).recording(move |c, _| Ok(if let Some((slot, lib)) = written { list_library(kept.map_or_else(|| c.clone(), |e| with_entry(&c, &e)), slot, lib) } else { c })))
    }
}

/// The most any of a face's triangles is stretched (larger scale over smaller, less 1; Infinity when flattened), and that
/// triangle's longest side in feet.
pub fn face_stretch((m, f): FaceOf<'_>, g: &FaceGeom, uvs: &[[Vec2; 3]]) -> FaceStretchResult {
    let (mut stretch, mut ft) = (0.0, 0.0);
    for (t, uv) in m.shape.pos.view().tris_of(m.tris(f)).zip(uvs) {
        let Some(l) = local_at(t, &g.normal) else { continue };
        let s = stretch_of(&l, uv).abs() - 1.0;
        if s > stretch {
            stretch = s;
            ft = (0..3).fold(f64::NEG_INFINITY, |most, c| js_max(most, distance(t[(c + 1) % 3], t[c])));
        }
    }
    FaceStretchResult { stretch, ft }
}

/// setUVs(face, uvs): sets one face's UVs exactly: one [u, v] per triangle corner, in `tris` order (3 per triangle). For a
/// door, landing gear, lift or turret, `face.state` names the state (its current one when left out).
#[derive(Clone)]
pub struct SetUVs {
    pub ref_: FaceRef,
    /// As the caller gave them: how many there must be, only the face says.
    pub uvs: Value,
}

impl Op for SetUVs {
    fn label(&self) -> String {
        "Set UVs".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let (d, r) = (before.design(), self.ref_);
        let refuse = |why: String| SohError::new(format!("{SET}: {why}"));
        let p = d.parts.held(r.part).ok_or_else(|| refuse(format!("there is no part {}", r.part)))?;
        let state = match r.state {
            None => if let PartBody::State(_) = p.body { decode_state_meshes(p)?.map(|b| b.current) } else { None },
            s => s,
        };
        let sel = UvSelection { part: r.part, faces: FacesOrAll::These(vec![r.face]), state: state.map(StateOrAll::One), include: None, fault: None };
        let ms = resolve_selection(d, &[sel], SET)?;
        let Some(m) = ms.into_iter().next().filter(|m| r.face < m.faces.faces()) else {
            return Err(refuse(format!("face {} doesn't exist in {}{}", r.face, describe_part(p), state.map_or_else(String::new, |s| format!(" state {s}")))));
        };
        let tris = m.faces.tris(r.face).len();
        let given = if let Value::List(l) = &self.uvs { Some(l) } else { None };
        let Some(uvs) = given.filter(|l| l.len() == tris * 3) else {
            return Err(refuse(format!(
                "face {} of part {} has {tris} triangle{}, so it takes {} UVs (one per triangle corner, in tris order); got {}",
                r.face,
                r.part,
                if tris == 1 { "" } else { "s" },
                tris * 3,
                given.map_or_else(|| "none".to_owned(), |l| l.len().to_string())
            )));
        };
        let uvs = uvs.iter().enumerate().map(|(i, uv)| match uv {
            Value::List(l) => match l[..] {
                [Value::Num(u), Value::Num(v)] if u.is_finite() && v.is_finite() => Ok([u, v]),
                _ => Err(refuse(format!("UV {i} must be [u, v], two finite numbers"))),
            },
            _ => Err(refuse(format!("UV {i} must be [u, v], two finite numbers"))),
        });
        let faces = with_new_uvs(&m.faces, &[(r.face, uvs.collect::<Result<_, _>>()?)], None)?;
        let res = write_mesh_faces(d, &[MeshFaces { part: m.part, state: m.state, faces: faces.clone() }])?;
        let notes = clamp_notes(&d.head.header.slots, [(&*faces, r.face)].into_iter())?;
        Ok(Made::new(res.design, res.change.with_notes(notes)))
    }
}
