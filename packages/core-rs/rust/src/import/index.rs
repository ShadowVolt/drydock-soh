// SPDX-License-Identifier: MIT
//! Mesh import: an OBJ, STL or glTF/GLB model made into Hull parts (or Mesh parts, when asked), with a preview of what it
//! costs of the game's memory. The game's own importers (STL and 3DS) make one Mesh part with the file's normals and, for
//! STL, no UVs; a Mesh has no silhouette, so the model can be walked through (OpenShoresMain@5972fc2
//! src/lib/designer/commands/spacecraft/import-export/ddscimportstl.cpp:80-101, OpenShoresMain@5972fc2
//! src/lib/data/designs/auscparts.cpp:3892-3920, 9750-9753). Here, in order:
//! - the file's units become feet, and a Y-up file is turned Z-up, (x, y, z) to (x, -z, y), a rotation about x;
//! - the file's counter-clockwise winding becomes the game's clockwise one by swapping two corners, as the game's readers do
//!   (STL `AuScFaceTri tri(v1,v3,v2)`, OpenShoresMain@5972fc2 src/lib/math/auscface.cpp:6951, 7025);
//! - the triangles go through `clean_faces`: degenerate ones are dropped by the game's own test at the final scale;
//! - each shell's faces are made to wind one way (`orient`), since the game takes a face's front from its winding and draws
//!   one side only (OpenShoresMain@5972fc2 src/lib/designer/core/audesignerview.cpp:3299-3301);
//! - normals come from `smooth_normals`, or with `normals: 'file'` from the file where it gives them, negated where they
//!   point against their face and with any face turned; corners the file gives none are smoothed;
//! - UVs are kept where the file has them, and are 0 elsewhere;
//! - with `glow`, glTF's COLOR_0 becomes each corner's glow (AuScPoint::m_Glow, OpenShoresMain@5972fc2
//!   src/lib/math/auscface.h:398-404), encoded from linear to sRGB: the game adds the glow as it is stored to the lit color
//!   (OpenShoresMain@5972fc2 src/lib/graphics/resources/shaders/Sc.v.glsl:70) and does no color management;
//! - the triangles become one part, or one per connected piece with `splitComponents`.
//!
//! Every face is a tri face with the default attributes unless `materials` sends its material to a slot or
//! `materialAttributes` gives it a self-illumination or opacity. An OBJ's quads and polygons stay whole to the user: their
//! triangles are one group (build/hull/FACES.md), which the file the game reads doesn't have. A polygon of five corners or more
//! that bends by more than FACE_FLAT_FT is split where it bends.

// A comparison is written as the original has it: a NaN goes where it went.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::boundary::room_left;
use crate::build::clean::clean_faces;
use crate::build::hull::fold::FACE_FLAT_FT;
use crate::build::new_part::{new_part, NewPartOptions, PartGeometry};
use crate::checks::data::{HULL_SIZE_LIMIT_FT, MAX_MEMORY_BYTES};
use crate::checks::memory::{built_silhouette_bytes, estimate_memory_usage, part_memory_usage, TRI_FACE_BYTES};
use crate::checks::triangle_budget::{finalize_refuses_from, triangles, SAFETY_MEMORY_BYTES};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::geometry::{encode_face_attr, FaceAttr};
use crate::format::header::PALETTE_SIZE;
use crate::format::part_types::{HULL, MESH};
use crate::format::parts::{Part, PartBody, PartId};
use crate::geometry::normals::{smooth_normals, SmoothNormalsOpts, Welder, SMOOTH_CREASE_DEG};
use crate::geometry::rasterise::tri_collapsed;
use crate::given::TypeOrName;
use crate::import::gltf::{parse_glb, parse_gltf};
use crate::import::obj::parse_obj;
use crate::import::raw::{MeshWants, RawMesh, TriangleLimit, MAX_TRIANGLES};
use crate::import::stl::parse_stl;
use crate::js::json::Map;
use crate::js::jsmath::{hypot3, pow};
use crate::js::jsnum::{fround, js_max, js_min, js_sum, to_exponential, to_js_string, to_locale_en_us};
use crate::js::map::JsMap;
use crate::mesh::{Columns, Groups, Mesh, MeshBuilder};
use crate::model::args::{js_text, quoted, units_of, FromValue};
use crate::model::change::ChangeEvent;
use crate::model::commands::glow_trailer;
use crate::model::edit::{Cx, Made, Op, State};
use crate::planned::Makers;
use crate::rev::Rev;
use crate::vec3::{clamp01, cross, dot, sub, unit_div_hypot, Vec3};
use crate::wire::Value;
use std::collections::HashSet;
use std::sync::{Arc, LazyLock, Mutex, OnceLock, PoisonError};

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.add("importMesh", |a, _| {
        let (data, opts) = (a.value(0)?, a.value(1)?);
        let opts = ImportOptions::from_value(opts.as_ref().unwrap_or(&Value::Undef), "opts")?;
        let Some(Value::Bytes(data)) = data else { return no("the data must be the model file's bytes (a Uint8Array)") };
        Ok(Arc::new(ImportMesh::new(&data, opts)?))
    });
}

/// The largest file read: 64 MB, the api's MAX_BYTES (api/plain.ts), the most bytes an edit's arguments may carry, so an import edit could never take more.
pub const MAX_FILE_BYTES: f64 = 64.0 * 1024.0 * 1024.0;

named! {
    /// The file formats read.
    pub enum MeshFormat {
        Obj = "obj",
        Stl = "stl",
        Gltf = "gltf",
        Glb = "glb",
    }
}

/// How a model file is imported.
#[derive(Clone)]
pub struct ImportOptions {
    /// The file's format.
    pub format: MeshFormat,
    /// Feet per file unit: 3.28083989501312 (FEET_PER_METER) for metres, 1 for feet, 1/12 for inches.
    pub units_to_feet: f64,
    /// The file's up axis: 'y' (glTF's, and Blender's OBJ export by default) is turned to the game's z.
    pub up_axis: ImportOptionsUpAxis,
    /// 'hull' makes Hull parts, which block walking; 'mesh' makes Mesh parts, which don't (as the game's import).
    pub target: ImportOptionsTarget,
    /// One part per connected piece (pieces that share no corner) instead of one part.
    pub split_components: Option<bool>,
    /// The crease angle for smoothNormals, 0 to 180 degrees.
    pub crease_deg: Option<f64>,
    /// 'keep' (the default): each shell keeps the winding most of its area has, as the file wrote it, and only faces wound against it are turned, so a room box wound to be seen from inside stays so. 'outward': a closed shell is also ...
    pub orient: Option<ImportOptionsOrient>,
    /// Material name to palette slot, 0 to 14: the faces of each listed material show that slot.
    pub materials: Option<JsMap<String, f64>>,
    /// Material name to the face attributes its faces take, each 0 to 1.
    pub material_attributes: Option<JsMap<String, MaterialAttributes>>,
    /// The group every part made is put in (a room's name puts Mesh parts in its light.
    pub group: Option<String>,
    /// 'smooth' (the default): normals from smoothNormals at `creaseDeg`. 'file': the file's own normals where it gives them (OBJ vn, glTF NORMAL), flipped with any face that is turned; corners without one are smoothed.
    pub normals: Option<ImportOptionsNormals>,
    /// glTF's vertex color 0 (COLOR_0) becomes each corner's glow, added to its lit color (alpha ignored).
    pub glow: Option<bool>,
    /// A point in feet added to every corner after the unit and up-axis change, so the file's origin lands there (File › Import puts it on the 3D cursor).
    pub offset: Option<Vec3>,
}

named! {
    /// How a model file is imported.
    pub enum ImportOptionsUpAxis {
        Y = "y",
        Z = "z",
    }
}

named! {
    /// How a model file is imported.
    pub enum ImportOptionsTarget {
        Hull = "hull",
        Mesh = "mesh",
    }
}

named! {
    /// How a model file is imported.
    pub enum ImportOptionsOrient {
        Keep = "keep",
        Outward = "outward",
        File = "file",
    }
}

/// The face attributes a material's faces take (ImportOptions.materialAttributes).
#[derive(Clone, Default)]
pub struct MaterialAttributes {
    /// 0 (lit by the room and suns, the default) to 1 (the texture as it is).
    pub self_illumination: Option<f64>,
    /// 0 (invisible) to 1 (opaque, the default).
    pub opacity: Option<f64>,
}

named! {
    /// How a model file is imported.
    pub enum ImportOptionsNormals {
        Smooth = "smooth",
        File = "file",
    }
}

/// What an import makes, and what it costs.
#[derive(Clone)]
pub struct ImportReport {
    /// Triangle faces made.
    pub triangles: f64,
    /// Those as the user has them: a polygon of the file, or a flat side of one that bends, is one, and so is a triangle alone.
    pub faces: f64,
    /// The file's polygons split because they bend.
    pub bent: f64,
    /// Degenerate triangles dropped (the game's test, at the final scale).
    pub dropped: f64,
    /// Triangles wound against the rest of their shell (with orient 'outward', also a closed shell's outside) and turned round; 0 with orient 'file'.
    pub flipped_to_cw: f64,
    /// Parts made.
    pub parts: f64,
    /// The bytes the new parts add to the game's memory figure (checks/memory.ts), hull silhouettes included.
    pub bytes_estimate: f64,
    /// The 120,000,000-byte limit less the design's memory with the parts added: below 0 is over it.
    pub budget_left_after: f64,
    /// Set when the design comes out over the 120,000,000-byte limit: what Finalize will make of it.
    pub warning: Option<String>,
    /// The materials the faces made carry, in the order the file first gives each (listed in `materials` or not).
    pub materials_used: Vec<String>,
    /// With `glow`, the corners whose color had a channel below 0, made 0 (glow can only brighten). 0 without.
    pub glow_clamped_corners: f64,
    /// With `normals: 'file'`, the file's corner normals that pointed against their face (its facing comes from the winding) and were negated to face it.
    pub file_normals_flipped: f64,
}

fn no<T>(why: &str) -> Result<T, SohError> {
    Err(SohError::new(format!("can't import: {why}")))
}

fn num(x: f64) -> String {
    to_locale_en_us(x, 0, 3)
}

const OPTION_KEYS: [&str; 13] = ["format", "unitsToFeet", "upAxis", "target", "splitComponents", "creaseDeg", "orient", "materials", "materialAttributes", "group", "normals", "glow", "offset"];

impl FromValue for ImportOptions {
    /// Refuses in the import's own words whatever the place is called.
    fn from_value(v: &Value, _: &str) -> Result<Self, SohError> {
        let Value::Obj(o) = v else {
            return no("the options must be { format, unitsToFeet, upAxis, target, splitComponents?, creaseDeg?, orient?, materials?, materialAttributes?, group?, normals?, glow?, offset? }");
        };
        if let Some((k, _)) = o.iter().find(|(k, v)| **v != Value::Undef && !OPTION_KEYS.iter().any(|n| **k == **n)) {
            return no(&format!("there is no option {}; the options are {}", quoted(Some(&Value::Str(k.to_string()))), OPTION_KEYS.join(", ")));
        }
        let given = |k: &str| o.get(k).filter(|v| !matches!(v, Value::Null | Value::Undef));
        let name = |k: &str| if let Some(Value::Str(s)) = o.get(k) { s.as_str() } else { "" };
        let json = |k: &str| quoted(o.get(k));
        let truth = |k: &str| match given(k) {
            None => Ok(None),
            Some(Value::Bool(b)) => Ok(Some(*b)),
            Some(_) => no(&format!("{k} must be true or false")),
        };
        let Some(format) = MeshFormat::from_name(name("format")) else {
            return no(&format!("format must be {}, not {}", MeshFormat::ALL.iter().map(|f| format!("'{}'", f.name())).collect::<Vec<_>>().join(", "), json("format")));
        };
        let units_to_feet = match o.get("unitsToFeet") {
            Some(Value::Num(x)) if x.is_finite() && *x > 0.0 => *x,
            _ => return no(&format!("unitsToFeet must be a number above 0 (feet per file unit: 3.28083989501312 for meters), not {}", json("unitsToFeet"))),
        };
        let Some(up_axis) = ImportOptionsUpAxis::from_name(name("upAxis")) else { return no(&format!("upAxis must be 'y' or 'z', not {}", json("upAxis"))) };
        let Some(target) = ImportOptionsTarget::from_name(name("target")) else { return no(&format!("target must be 'hull' or 'mesh', not {}", json("target"))) };
        let split_components = truth("splitComponents")?;
        let crease_deg = match given("creaseDeg") {
            None => None,
            Some(Value::Num(x)) if (0.0..=180.0).contains(x) => Some(*x),
            Some(_) => return no(&format!("the crease angle creaseDeg must be 0 to 180 degrees, not {}", json("creaseDeg"))),
        };
        let orient = ImportOptionsOrient::from_name(name("orient"));
        if orient.is_none() && given("orient").is_some() {
            return no(&format!("orient must be 'keep', 'outward' or 'file', not {}", json("orient")));
        }
        let stl = format == MeshFormat::Stl;
        let materials = match given("materials") {
            None => None,
            Some(Value::Obj(m)) if stl && !m.is_empty() => return no("an STL file has no materials to map to slots"),
            Some(Value::Obj(m)) => Some(slots_of(m)?),
            Some(_) => return no("materials must be an object of material names and palette slots, as { trim: 2 }"),
        };
        let material_attributes = match given("materialAttributes") {
            None => None,
            Some(Value::Obj(m)) if stl && !m.is_empty() => return no("an STL file has no materials to give attributes to"),
            Some(Value::Obj(m)) => Some(attributes_of(m)?),
            Some(_) => return no("materialAttributes must be an object of material names and attributes, as { screen: { selfIllumination: 1 } }"),
        };
        let group = match given("group") {
            None => None,
            Some(v) => match units_of(v) {
                Some(u) => Some(String::from_utf16_lossy(&u)),
                None => return no(&format!("group must be a group name (text), not {}", json("group"))),
            },
        };
        let normals = ImportOptionsNormals::from_name(name("normals"));
        if normals.is_none() && given("normals").is_some() {
            return no(&format!("normals must be 'smooth' or 'file', not {}", json("normals")));
        }
        if normals == Some(ImportOptionsNormals::File) && stl {
            return no("normals 'file' keeps a file's corner normals, and an STL file has only one normal a facet; import it with 'smooth'");
        }
        let glow = truth("glow")?;
        if glow == Some(true) && !matches!(format, MeshFormat::Gltf | MeshFormat::Glb) {
            return no(&format!("glow reads glTF's vertex colors (COLOR_0); an {} file carries none this reads", format.name().to_uppercase()));
        }
        let offset = match given("offset") {
            None => None,
            Some(v) => {
                let three = if let Value::List(l) = v { if let [Value::Num(x), Value::Num(y), Value::Num(z)] = l[..] { Some([x, y, z]) } else { None } } else { None };
                let Some(three) = three.filter(|q| q.iter().all(|x| x.is_finite())) else {
                    let got = if let Value::List(l) = v { format!("[{}]", l.iter().map(|x| js_text(Some(x))).collect::<Vec<_>>().join(", ")) } else { json("offset") };
                    return no(&format!("offset must be a point [x, y, z] in feet, three finite numbers, not {got}"));
                };
                Some(three)
            }
        };
        Ok(ImportOptions { format, units_to_feet, up_axis, target, split_components, crease_deg, orient, materials, material_attributes, group, normals, glow, offset })
    }
}

/// A design has 15 palette slots, 0 to 14 (OpenShoresMain@5972fc2 src/lib/graphics/auglsl.h:44-59; AuScTriRender::m_TexIndex,
/// OpenShoresMain@5972fc2 src/lib/math/auscface.h:1168).
fn slots_of(m: &Map) -> Result<JsMap<String, f64>, SohError> {
    let mut out = JsMap::new();
    let mut wrong = vec![];
    for (k, v) in m.iter() {
        match v {
            Value::Num(x) if x.trunc() == *x && *x >= 0.0 && *x < f64::from(PALETTE_SIZE as u32) => {
                out.set(k.to_string(), *x);
            }
            _ => wrong.push(format!("material {} goes to slot {}", quoted(Some(&Value::Str(k.to_string()))), quoted(Some(v)))),
        }
    }
    if wrong.is_empty() {
        return Ok(out);
    }
    no(&format!("{}, and a design has no such slot: it has {PALETTE_SIZE} palette slots, 0 to {}. Nothing was read or made.", wrong.join(", "), PALETTE_SIZE - 1))
}

fn attributes_of(m: &Map) -> Result<JsMap<String, MaterialAttributes>, SohError> {
    let mut out = JsMap::new();
    for (k, a) in m.iter() {
        let name = quoted(Some(&Value::Str(k.to_string())));
        let Value::Obj(a) = a else { return no(&format!("material {name}'s attributes must be an object, as {{ selfIllumination: 1 }} or {{ opacity: 0.99 }}")) };
        let mut set = MaterialAttributes::default();
        for (field, v) in a.iter() {
            let field = field.to_string();
            let to = match field.as_str() {
                "selfIllumination" => &mut set.self_illumination,
                "opacity" => &mut set.opacity,
                _ => return no(&format!("material {name}: {} isn't an attribute this sets; it sets selfIllumination and opacity", quoted(Some(&Value::Str(field))))),
            };
            match v {
                Value::Undef => {}
                Value::Num(x) if (0.0..=1.0).contains(x) => *to = Some(*x),
                _ => return no(&format!("material {name}: {field} must be 0 to 1, not {}", quoted(Some(v)))),
            }
        }
        out.set(k.to_string(), set);
    }
    Ok(out)
}

/// The file parsed, by its format, refused past MAX_FILE_BYTES before anything is read, and past `limit` triangles (counted
/// cheaply) before any is built. The normals and colors are read only when they are used.
fn parse(data: &[u8], o: &ImportOptions, limit: &TriangleLimit<'_>) -> Result<RawMesh, SohError> {
    if data.len() as f64 > MAX_FILE_BYTES {
        return no(&format!("the file is {} bytes, past the {} (64 MB) read", num(data.len() as f64), num(MAX_FILE_BYTES)));
    }
    let wants = MeshWants { normals: o.normals == Some(ImportOptionsNormals::File), colors: o.glow == Some(true), flat: Some(FACE_FLAT_FT / o.units_to_feet) };
    match o.format {
        MeshFormat::Obj => parse_obj(data, Some(limit), wants),
        MeshFormat::Stl => parse_stl(data, Some(limit)),
        MeshFormat::Gltf => parse_gltf(data, Some(limit), wants),
        MeshFormat::Glb => parse_glb(data, Some(limit), wants),
    }
}

/// What building an import takes of the module's memory at its height, in bytes a triangle, what was read of the file among
/// it. Measured 2026-12-22 at 1,000,000 triangles, in the smoothing: 623 for a sheet whose triangles share their corners, 932
/// where none do.
const BUILD_BYTES: f64 = 1000.0;

/// The triangles a file may hold when `left` bytes remain under Drydock's safety limit: what fits at TRI_FACE_BYTES each, the
/// fewest a triangle face takes (OpenShoresMain@1c4a45c src/lib/math/auscface.cpp:2818-2823, 2120-2123); and with `memory`,
/// the bytes the module still has, what fits in those at BUILD_BYTES each, as a request past them ends the instance and the
/// undo history with it. Counted before any face is built.
fn budget_limit(left: f64, whose: &'static str, memory: Option<f64>) -> TriangleLimit<'static> {
    let room = js_max(0.0, left);
    let by_design = js_min(MAX_TRIANGLES, (room / TRI_FACE_BYTES).floor());
    let by_memory = memory.map_or(f64::INFINITY, |m| (js_max(0.0, m) / BUILD_BYTES).floor());
    TriangleLimit {
        max: js_min(by_design, by_memory),
        refuse: Box::new(move |count, at_least| {
            let least = if at_least { "at least " } else { "" };
            if count <= by_design {
                return SohError::new(format!(
                    "can't import: the file holds {least}{}, and Drydock has the memory to build about {} in one import here. Nothing was built. Reduce the model's triangles first (decimate it), or import it in pieces.",
                    triangles(count),
                    num(by_memory)
                ));
            }
            SohError::new(format!(
                "can't import: the file holds {least}{}, and at {} bytes a triangle face at the least they come to {least}{} bytes, more than the {} {whose} has left under Drydock's safety limit for one import, {} bytes (ten times the game's limit). Nothing was built. Reduce the model's triangles first (decimate it), or import it in pieces.",
                triangles(count),
                to_js_string(TRI_FACE_BYTES),
                num(count * TRI_FACE_BYTES),
                num(room),
                num(SAFETY_MEMORY_BYTES)
            ))
        }),
    }
}

// ------------------------------------------------------------------ the faces

/// The faces an import makes, design-independent: a mesh for each part, in the file's order, and the counts.
struct Prepared {
    parts: Vec<Arc<Mesh>>,
    triangles: f64,
    faces: f64,
    bent: f64,
    dropped: f64,
    flipped_to_cw: f64,
    materials_used: Vec<String>,
    glow_clamped_corners: f64,
    file_normals_flipped: f64,
}

/// A linear channel, 0 to 1, encoded to sRGB by the standard transfer function (IEC 61966-2-1). 0 and 1 stay exact; a value
/// that is not a number reads as 0.
fn linear_to_srgb(c: f64) -> f64 {
    if !(c > 0.0) {
        0.0
    } else if c >= 1.0 {
        1.0
    } else if c <= 0.0031308 {
        12.92 * c
    } else {
        1.055 * pow(c, 1.0 / 2.4) - 0.055
    }
}

/// Each of the file's materials' attribute block: its slot, and its attributes, defaults left out (compared as the f32 the
/// file stores, as the game compares its floats, OpenShoresMain@5972fc2 src/lib/math/auscface.cpp:1117, 1123).
fn material_attrs(raw: &RawMesh, opts: &ImportOptions) -> Vec<Vec<u8>> {
    raw.materials
        .iter()
        .map(|name| {
            let slot = opts.materials.as_ref().and_then(|m| m.get(name)).map_or(0, |s| *s as u8);
            let more = opts.material_attributes.as_ref().and_then(|m| m.get(name)).cloned().unwrap_or_default();
            let unless = |x: Option<f64>, default: f32| x.map(|x| x as f32).filter(|x| *x != default);
            encode_face_attr(&FaceAttr { tex_index: (slot != 0).then_some(slot), opacity: unless(more.opacity, 1.0), self_illumination: unless(more.self_illumination, 0.0), ..FaceAttr::default() })
        })
        .collect()
}

/// Corner bits (1, 2, 4) with the second and third swapped, as a, b, c is stored a, c, b.
fn swap_bits(h: u8) -> u8 {
    h & 1 | (h & 2) << 1 | (h & 4) >> 1
}

/// What was parsed is let go of as soon as the faces are built, and those as soon as they are cleaned: each copy of a model
/// is about 200 bytes a triangle, and the smoothing after them needs the room (BUILD_BYTES).
fn prepare(mut raw: RawMesh, opts: &ImportOptions) -> Result<Prepared, SohError> {
    let k = opts.units_to_feet;
    let y_up = opts.up_axis == ImportOptionsUpAxis::Y;
    // +0 turns -0 into 0, so a coordinate on an axis keeps the bytes of 0.
    let turned = |[x, y, z]: Vec3| if y_up { [x + 0.0, -z + 0.0, y + 0.0] } else { [x + 0.0, y + 0.0, z + 0.0] };
    let file_normals = raw.normal.as_ref().filter(|_| opts.normals == Some(ImportOptionsNormals::File));
    let colors = raw.color.as_ref().filter(|_| opts.glow == Some(true));
    let attrs = material_attrs(&raw, opts);
    let count = raw.count();
    let mut b = MeshBuilder::new(count, count);
    // Per face made, which of its corners, in the stored order, have a file normal (bits 1, 2, 4), and its corners whose glow
    // was clamped up from below 0. Empty when not asked for.
    let mut has_normal: Vec<u8> = Vec::with_capacity(if file_normals.is_some() { count } else { 0 });
    let mut clamped: Vec<u8> = Vec::with_capacity(if colors.is_some() { count } else { 0 });
    for (t, corners) in raw.pos.iter().enumerate() {
        let mut pos = [[0.0; 3]; 3];
        for (p, q) in pos.iter_mut().zip(corners) {
            *p = turned(q.map(|x| x * k));
            if !p.iter().all(|x| x.is_finite()) {
                return no(&format!("a corner at ({}) is too far out to scale by {}", q.map(to_js_string).join(", "), to_js_string(k)));
            }
        }
        let normals = file_normals.map_or([[0.0; 3]; 3], |l| l[t].map(turned));
        if file_normals.is_some() {
            has_normal.push(swap_bits((0..3).filter(|i| normals[*i] != [0.0; 3]).map(|i| 1 << i).sum()));
        }
        if let Some(l) = colors {
            clamped.push(l[t].iter().filter(|c| c.iter().any(|x| *x < 0.0)).count() as u8);
        }
        // The file's a, b, c (counter-clockwise) is the game's a, c, b (clockwise).
        for i in [0, 2, 1] {
            // Clamped to 0..1, then encoded from glTF's linear values to the sRGB ones the game draws with.
            let glow = match colors {
                Some(l) => {
                    let [r, g, b] = l[t][i].map(|x| linear_to_srgb(clamp01(x)));
                    glow_trailer(r, g, b)?
                }
                None => None,
            };
            let uv = raw.uv.as_ref().map_or([0.0; 2], |l| l[t][i].map(fround));
            b.corner(pos[i], normals[i], uv, glow.as_deref().unwrap_or(&[0]));
        }
        b.face(1, usize::try_from(raw.material[t]).map_or(&[0], |m| &attrs[m][..]), &[], None);
    }
    let with_colors = colors.is_some();
    let with_normals = file_normals.is_some();
    (raw.pos, raw.uv, raw.normal, raw.color) = (vec![], None, None, None);
    let made = b.finish(None);
    let cleaned = clean_faces(&made);
    if cleaned.faces.faces() == 0 {
        return no(&format!("all {} are degenerate at the final scale (two corners within 1e-5 ft, or in a line), so there is nothing to make", triangles(count as f64)));
    }
    // Which faces clean_faces kept: each here is one triangle, kept whole or dropped by the game's test, in order.
    let kept: Vec<usize> = made.shape.pos.view().tris().enumerate().filter(|(_, t)| !tri_collapsed(&t.map(|p| *p))).map(|(i, _)| i).collect();
    drop(made);
    let mut used = vec![false; raw.materials.len()];
    kept.iter().filter_map(|i| usize::try_from(raw.material[*i]).ok()).for_each(|m| used[m] = true);
    let materials_used = raw.materials.iter().zip(&used).filter(|(_, u)| **u).map(|(m, _)| m.clone()).collect();
    let glow_clamped_corners = if with_colors { js_sum(kept.iter().map(|i| f64::from(clamped[*i]))) } else { 0.0 };
    // The faces' column, as `Groups` has it. It is put on once the faces are turned, not carried through what is built until
    // then, which would keep count of every group.
    let of = whole_polygons(&std::mem::take(&mut raw.goes_on), &kept);
    let clean = cleaned.faces;
    let (ids, places) = {
        let mut welder = Welder::new();
        let ids: Vec<[u32; 3]> = clean.shape.pos.view().tris().map(|t| t.map(|p| welder.id(p))).collect();
        (ids, welder.count())
    };
    let flip = orient_faces(&clean, &ids, &of, opts.orient.unwrap_or(ImportOptionsOrient::Keep))?;
    let flipped = flip.iter().filter(|f| **f).count();
    let oriented = if flipped == 0 { clean.clone() } else { turn_round(&clean, &flip, with_normals) };
    drop(clean);
    let faces = if of.is_empty() { oriented.faces() as usize } else { of.iter().enumerate().filter(|(f, low)| *f == **low as usize).count() };
    let oriented = if of.is_empty() { oriented } else { Columns { groups: Some(Arc::new(Groups { of: of.into() })), ..Columns::of(&oriented) }.finish(Some(&oriented)) };
    let crease = SmoothNormalsOpts { crease_deg: Some(opts.crease_deg.unwrap_or(SMOOTH_CREASE_DEG)), ..SmoothNormalsOpts::default() };
    let smooth = if with_normals {
        // Each face's corners with a file normal, their bits swapped with the corners when the face was turned.
        let own: Vec<u8> = kept.iter().zip(&flip).map(|(i, f)| if *f { swap_bits(has_normal[*i]) } else { has_normal[*i] }).collect();
        if own.iter().all(|h| *h == 7) {
            oriented
        } else {
            let smoothed = smooth_normals(&oriented, &crease)?;
            let nrm = oriented.nrm.view();
            let from_file = own.iter().enumerate().flat_map(|(j, h)| (0..3).filter(move |k| h & 1 << k != 0).map(move |k| j as u32 * 3 + k));
            let nrm = smoothed.nrm.set(from_file.map(|c| (c, *nrm.at(c))));
            Columns { nrm, ..Columns::of(&smoothed) }.finish(Some(&oriented))
        }
    } else {
        smooth_normals(&oriented, &crease)?
    };
    let triangles = f64::from(smooth.faces());
    let mut parts = if opts.split_components == Some(true) { pieces(&smooth, &ids, places) } else { vec![smooth] };
    // The offset last: the welding, the degenerate test, the turning and the smoothing all saw the same corners with it as
    // without, so only the positions differ.
    if let Some(off) = opts.offset.filter(|o| *o != [0.0; 3]) {
        for m in &mut parts {
            let pos = m.shape.pos.map(|p| std::array::from_fn(|i| p[i] + off[i] + 0.0));
            *m = Columns { pos, ..Columns::of(m) }.finish(Some(m));
        }
    }
    // Only a file normal can point against its face: every other corner's is 0 here, which clean_faces counts apart.
    let file_normals_flipped = if with_normals { cleaned.flipped_normals } else { 0.0 };
    Ok(Prepared { parts, triangles, faces: faces as f64, bent: f64::from(raw.bent), dropped: cleaned.dropped, flipped_to_cw: flipped as f64, materials_used, glow_clamped_corners, file_normals_flipped })
}

/// For each triangle kept, the lowest one kept of the polygon it was cut from; empty when none is of one with another.
fn whole_polygons(goes_on: &[bool], kept: &[usize]) -> Vec<u32> {
    let mut of = Vec::with_capacity(if goes_on.is_empty() { 0 } else { kept.len() });
    if goes_on.is_empty() {
        return of;
    }
    let mut next = 0;
    for (j, &i) in kept.iter().enumerate() {
        // One face with the last one kept when every triangle since then goes on.
        let same = j > 0 && goes_on[next..=i].iter().all(|g| *g);
        of.push(if same { of[j - 1] } else { j as u32 });
        next = i + 1;
    }
    of
}

/// The faces chosen turned round: two corners swapped. A face turned faces the other way, so its file normals (which
/// clean_faces made agree with it) turn with it.
fn turn_round(m: &Arc<Mesh>, flip: &[bool], file_normals: bool) -> Arc<Mesh> {
    let mut b = MeshBuilder::new(flip.len(), flip.len());
    let (pos, nrm) = (m.shape.pos.view(), m.nrm.view());
    for (f, turned) in flip.iter().enumerate() {
        let f = f as u32;
        if !turned {
            b.copy_face(m, f);
            continue;
        }
        for c in [f * 3, f * 3 + 2, f * 3 + 1] {
            let n = nrm.at(c);
            b.corner(*pos.at(c), if file_normals { n.map(|x| -x + 0.0) } else { *n }, m.uv.at(c), m.trailer(c));
        }
        b.face(1, m.attr(f), &[], None);
        b.as_in(m, f);
    }
    b.finish(Some(m))
}

/// The mesh cut into its pieces: triangles that share a corner (welded at FUZZ) are one, in order of first triangle.
fn pieces(m: &Arc<Mesh>, ids: &[[u32; 3]], n: usize) -> Vec<Arc<Mesh>> {
    let mut parent: Vec<u32> = (0..n as u32).collect();
    fn find(parent: &mut [u32], mut x: u32) -> u32 {
        while parent[x as usize] != x {
            parent[x as usize] = parent[parent[x as usize] as usize];
            x = parent[x as usize];
        }
        x
    }
    for t in ids {
        let roots = t.map(|i| find(&mut parent, i));
        let r = roots[0].min(roots[1]).min(roots[2]);
        roots.iter().for_each(|x| parent[*x as usize] = r);
    }
    let mut number: Vec<Option<u32>> = vec![None; n];
    let mut sizes: Vec<usize> = vec![];
    let piece: Vec<u32> = ids
        .iter()
        .map(|t| {
            let c = *number[find(&mut parent, t[0]) as usize].get_or_insert_with(|| {
                sizes.push(0);
                sizes.len() as u32 - 1
            });
            sizes[c as usize] += 1;
            c
        })
        .collect();
    if sizes.len() == 1 {
        return vec![m.clone()];
    }
    let mut out: Vec<MeshBuilder> = sizes.iter().map(|s| MeshBuilder::new(*s, *s)).collect();
    for (f, c) in piece.iter().enumerate() {
        out[*c as usize].copy_face(m, f as u32);
    }
    out.into_iter().map(|b| b.finish(None)).collect()
}

/// A shell: triangles joined across edges each shares with exactly one other, and whether every edge is so shared.
struct Shell {
    tris: Vec<u32>,
    closed: bool,
}

/// An edge no one other triangle shares.
const OPEN: u32 = u32::MAX;

/// Which triangles to turn round (swap two corners) so each shell winds one way: across every edge two triangles share (and
/// only two: an edge of three or more, a fin on a plate, joins nothing), they must run it in opposite directions. A shell
/// keeps the winding that most of its area has, so a file wound consistently is kept as it is (ties by area go to the face
/// count, then to the shell's first face). With 'outward', a closed shell is then turned to face out, or to face in when it
/// lies wholly inside an odd number of other closed shells (a solidified hull's inner skin). With 'file', no triangle is
/// turned. Facing out in the game's clockwise winding is a negative signed volume (the game's front is (c - a) × (b - a),
/// OpenShoresMain@5972fc2 src/lib/math/auscface.h:797-805). A choice throughout: the game neither checks nor fixes winding.
/// `m` has one triangle a face; `ids` are its corners' welded numbers.
pub fn orient(m: &Arc<Mesh>, ids: &[[u32; 3]], mode: ImportOptionsOrient) -> Result<Vec<bool>, SohError> {
    orient_faces(m, ids, &[], mode)
}

/// The same for triangles that are faces by `of` (`whole_polygons`; empty: each alone): one is turned whole or not at all. So
/// where a third triangle stands on an edge inside a face, the face's own two are still joined over it.
fn orient_faces(m: &Arc<Mesh>, ids: &[[u32; 3]], of: &[u32], mode: ImportOptionsOrient) -> Result<Vec<bool>, SohError> {
    let nt = ids.len();
    if mode == ImportOptionsOrient::File {
        return Ok(vec![false; nt]);
    }
    let pos = m.shape.pos.view();
    // Each use of an edge, by the edge and then in the triangles' order: a use is a triangle's side, 3 t + e.
    let side = |s: u32| {
        let (t, e) = (&ids[s as usize / 3], s as usize % 3);
        (t[e], t[(e + 1) % 3])
    };
    let dir = |s: u32| if side(s).0 < side(s).1 { 1i8 } else { -1 };
    let mut uses: Vec<(u64, u32)> = (0..3 * nt as u32)
        .map(|s| {
            let (a, b) = side(s);
            (u64::from(a.min(b)) << 32 | u64::from(a.max(b)), s)
        })
        .collect();
    uses.sort_unstable();
    let mut mate = vec![OPEN; 3 * nt];
    for pair in uses.chunk_by(|a, b| a.0 == b.0) {
        if let [(_, x), (_, y)] = pair {
            mate[*x as usize] = *y;
            mate[*y as usize] = if x / 3 == y / 3 { *y } else { *x };
        } else if !of.is_empty() {
            // A face's triangles follow each other, so their uses of an edge do too.
            for (x, y) in pair.windows(2).map(|w| (w[0].1, w[1].1)) {
                if x / 3 != y / 3 && of[x as usize / 3] == of[y as usize / 3] && dir(x) != dir(y) {
                    (mate[x as usize], mate[y as usize]) = (y, x);
                }
            }
        }
    }
    drop(uses);
    let mut o = vec![0i8; nt]; // +1 keep, -1 turn, 0 not reached yet
    let mut shells: Vec<Shell> = vec![];
    for s in 0..nt {
        if o[s] != 0 {
            continue;
        }
        o[s] = 1;
        let mut shell = Shell { tris: vec![s as u32], closed: true };
        let mut q = 0;
        while q < shell.tris.len() {
            let t = shell.tris[q];
            q += 1;
            for e in 0..3 {
                let at = t * 3 + e;
                let other = mate[at as usize];
                if other == OPEN {
                    shell.closed = false;
                    continue;
                }
                let u = other as usize / 3;
                if o[u] == 0 {
                    // Opposite directions once turned: dirT * o[t] = -dirU * o[u].
                    o[u] = -dir(at) * o[t as usize] * dir(other);
                    shell.tris.push(u as u32);
                }
            }
        }
        // The shell's own winding: the one most of its area has.
        let (mut keep_area, mut turn_area, mut turn_count) = (0.0, 0.0, 0);
        for t in &shell.tris {
            let [a, b, c] = pos.tri(*t);
            let n = cross(&sub(b, a), &sub(c, a));
            let area = hypot3(n[0], n[1], n[2]);
            if o[*t as usize] == 1 {
                keep_area += area;
            } else {
                turn_area += area;
                turn_count += 1;
            }
        }
        if turn_area > keep_area || (turn_area == keep_area && 2 * turn_count > shell.tris.len()) {
            shell.tris.iter().for_each(|t| o[*t as usize] = -o[*t as usize]);
        }
        shells.push(shell);
    }
    if mode == ImportOptionsOrient::Outward {
        face_outward(m, ids, &shells, &mut o)?;
    }
    Ok(o.iter().map(|x| *x == -1).collect())
}

/// The most corners of a closed shell tested for lying inside the others, spread over its corners. A choice.
const NEST_SAMPLES: f64 = 64.0;
/// The most triangles the nesting may look at, past which the import is refused: a bound on the time for files whose closed
/// shells nest or overlap heavily. A choice.
const NEST_WORK: usize = 10_000_000;
/// A triangle spanning more cells than this is tested by every ray instead.
const BIG: usize = 64;

/// A ray direction off every axis and diagonal, so a ray from a corner seldom grazes an edge.
static RAY: LazyLock<Vec3> = LazyLock::new(|| unit_div_hypot(&[0.5377, 0.3184, 0.7808]));

/// `orient`'s 'outward' step: each closed shell of non-zero volume turned to face out, or in when it lies wholly inside an odd
/// number of the other closed shells: up to NEST_SAMPLES of its corners each lie inside an odd number of the others, by the
/// parity of the other shells' triangles a ray from the corner crosses; corners that disagree count as outside. The rays all
/// run one way, so the triangles are binned once, in a grid on the plane square to the ray.
fn face_outward(m: &Arc<Mesh>, ids: &[[u32; 3]], shells: &[Shell], o: &mut [i8]) -> Result<(), SohError> {
    let closed: Vec<&Shell> = shells.iter().filter(|s| s.closed).collect();
    if closed.is_empty() {
        return Ok(());
    }
    let pos = m.shape.pos.view();
    let mut shell_of = vec![OPEN; ids.len()];
    for (k, s) in closed.iter().enumerate() {
        s.tris.iter().for_each(|t| shell_of[*t as usize] = k as u32);
    }
    let members: Vec<u32> = closed.iter().flat_map(|s| s.tris.iter().copied()).collect();
    // The plane square to RAY: axes u and w.
    let ray = *RAY;
    let u = unit_div_hypot(&cross(&ray, &[0.0, 0.0, 1.0]));
    let w = cross(&ray, &u);
    let proj = |p: &Vec3| [dot(p, &u), dot(p, &w)];
    const NOWHERE: [f64; 4] = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    let round = |b: [f64; 4], lo: [f64; 2], hi: [f64; 2]| [js_min(b[0], lo[0]), js_min(b[1], lo[1]), js_max(b[2], hi[0]), js_max(b[3], hi[1])];
    let mut all = NOWHERE;
    let mut boxes = vec![NOWHERE; ids.len()];
    for t in &members {
        let b = pos.tri(*t).iter().map(|p| proj(p)).fold(NOWHERE, |b, q| round(b, q, q));
        boxes[*t as usize] = b;
        all = round(all, [b[0], b[1]], [b[2], b[3]]);
    }
    // About two triangles a cell.
    let g = js_max(1.0, js_min(2048.0, (members.len() as f64 / 2.0).sqrt().ceil()));
    let size = |lo: f64, hi: f64| Some((hi - lo) / g).filter(|s| *s != 0.0 && !s.is_nan()).unwrap_or(1.0);
    let sizes = [size(all[0], all[2]), size(all[1], all[3])];
    let cell = |x: f64, axis: usize| js_min(g - 1.0, js_max(0.0, ((x - all[axis]) / sizes[axis]).floor())) as usize;
    let n = g as usize;
    // The cells a triangle's box covers, or None for a big one.
    let cells_of = |t: u32| {
        let b = &boxes[t as usize];
        let (i0, j0, i1, j1) = (cell(b[0], 0), cell(b[1], 1), cell(b[2], 0), cell(b[3], 1));
        ((i1 - i0 + 1) * (j1 - j0 + 1) <= BIG).then(|| (i0..=i1).flat_map(move |i| (j0..=j1).map(move |j| i * n + j)))
    };
    let big: Vec<u32> = members.iter().copied().filter(|t| cells_of(*t).is_none()).collect();
    let mut start = vec![0u32; n * n + 1];
    members.iter().filter_map(|t| cells_of(*t)).flatten().for_each(|c| start[c + 1] += 1);
    for c in 0..n * n {
        start[c + 1] += start[c];
    }
    let mut fill = start.clone();
    let mut held = vec![0u32; start[n * n] as usize];
    for t in &members {
        for c in cells_of(*t).into_iter().flatten() {
            held[fill[c] as usize] = *t;
            fill[c] += 1;
        }
    }
    let mut work = 0;
    // Whether the corner p of shell `own` is inside an odd number of the other closed shells.
    let mut odd_depth = |p: &Vec3, own: u32| -> Result<bool, SohError> {
        let [x, y] = proj(p);
        let in_grid = x >= all[0] && x <= all[2] && y >= all[1] && y <= all[3];
        let near = if in_grid {
            let c = cell(x, 0) * n + cell(y, 1);
            &held[start[c] as usize..start[c + 1] as usize]
        } else {
            &[]
        };
        // Counted before the look, so the bound holds however the triangles fall.
        work += big.len() + near.len();
        if work > NEST_WORK {
            return no(&format!(
                "its {} closed shells nest or overlap too much to turn each to face out (more than {} triangles looked at); import it with orient 'keep', which keeps the file's winding.",
                num(closed.len() as f64),
                num(NEST_WORK as f64)
            ));
        }
        let hits = big.iter().chain(near).filter(|t| {
            let b = &boxes[**t as usize];
            shell_of[**t as usize] != own && !(x < b[0] || x > b[2] || y < b[1] || y > b[3]) && ray_crosses(pos.tri(**t), p, &ray)
        });
        Ok(hits.count() % 2 == 1)
    };
    for (k, s) in closed.iter().enumerate() {
        let v = volume(m, &s.tris, o);
        if v == 0.0 {
            continue;
        }
        // The shell's distinct corners (welded), up to NEST_SAMPLES of them spread over its list.
        let mut seen: HashSet<u32> = HashSet::new();
        let corners: Vec<u32> = s.tris.iter().flat_map(|t| (0..3).map(move |e| t * 3 + e)).filter(|c| seen.insert(ids[*c as usize / 3][*c as usize % 3])).collect();
        let step = js_max(1.0, corners.len() as f64 / NEST_SAMPLES);
        let (mut inside, mut i) = (true, 0.0);
        while i < corners.len() as f64 && inside {
            inside = odd_depth(pos.at(corners[i as usize]), k as u32)?;
            i += step;
        }
        if (v < 0.0) == inside {
            s.tris.iter().for_each(|t| o[*t as usize] = -o[*t as usize]);
        }
    }
    Ok(())
}

/// A shell's signed volume as oriented by `o` (negative: it faces out, in the game's winding).
fn volume(m: &Arc<Mesh>, list: &[u32], o: &[i8]) -> f64 {
    let pos = m.shape.pos.view();
    let from = pos.at(list[0] * 3);
    list.iter().fold(0.0, |v, t| {
        let [a, b, c] = pos.tri(*t).map(|p| sub(p, from));
        v + dot(&a, &cross(&b, &c)) * f64::from(o[*t as usize])
    })
}

/// Whether the ray from `p` crosses the triangle ahead of p (Möller-Trumbore).
fn ray_crosses([a, b, c]: [&Vec3; 3], p: &Vec3, ray: &Vec3) -> bool {
    let (e1, e2) = (sub(b, a), sub(c, a));
    let h = cross(ray, &e2);
    let det = dot(&e1, &h);
    if det.abs() < 1e-18 {
        return false;
    }
    let s = sub(p, a);
    let u = dot(&s, &h) / det;
    if u < 0.0 || u > 1.0 {
        return false;
    }
    let q = cross(&s, &e1);
    let v = dot(ray, &q) / det;
    if v < 0.0 || u + v > 1.0 {
        return false;
    }
    dot(&e2, &q) / det > 1e-9
}

// ------------------------------------------------------------------ the parts

/// The most parts a design holds (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:853-874).
pub const MAX_PARTS: usize = 65534;

/// What an import makes in a design.
struct Plan {
    parts: Vec<Arc<Part>>,
    report: ImportReport,
    before: f64,
    after: f64,
    /// Most of the bytes are the outlines of hulls past the game's size limit: what helps is their units, not fewer triangles.
    too_wide: Option<String>,
}

/// The parts an import makes in `d`, under ids `d` doesn't use, and its report.
fn plan(d: &Arc<Design>, prep: &Prepared, opts: &ImportOptions) -> Result<Plan, SohError> {
    let mut used = vec![false; 1 << 16];
    d.parts.iter().for_each(|p| used[usize::from(p.id.0)] = true);
    let held = used.iter().filter(|u| **u).count();
    let n = prep.parts.len();
    if held + n > MAX_PARTS {
        return no(&format!(
            "split into connected pieces, the model would make {} part{}, and with the design's {} that passes the game's limit of {} parts. Nothing was changed. Import it whole (splitComponents false), or join pieces first.",
            num(n as f64),
            if n == 1 { "" } else { "s" },
            num(held as f64),
            num(MAX_PARTS as f64)
        ));
    }
    let ty = if opts.target == ImportOptionsTarget::Hull { HULL } else { MESH };
    // The first part as new_part makes one (the game constructor's values, checked to round-trip); the rest share its header
    // and suffix bytes, as each is the same fresh part with other faces.
    let first = new_part(d, &TypeOrName::Type(f64::from(ty)), &PartGeometry::Faces { faces: prep.parts[0].clone() }, None, &NewPartOptions { group: opts.group.clone(), operator: None })?;
    let suffix = if let PartBody::List { suffix, .. } = &first.body { suffix.clone() } else { [].into() };
    let free = (1..0xffffu16).filter(|id| !used[usize::from(*id)]);
    let parts: Vec<Arc<Part>> = prep
        .parts
        .iter()
        .zip(free)
        .map(|(mesh, id)| {
            let body = PartBody::List { mesh: mesh.clone(), suffix: suffix.clone() };
            Arc::new(Part { rev: Rev::mint(), id: PartId(id), ty, stored_ty: None, read_version: None, header: first.header.clone(), body, memo: OnceLock::new() })
        })
        .collect();
    // Each part's MemoryUsage and its quint16 key in AuScParts.
    let mut bytes: f64 = 0.0;
    for p in &parts {
        bytes += 2.0 + part_memory_usage(p, None)?.unwrap_or(0.0);
    }
    if !(bytes.trunc() == bytes && bytes.abs() <= 9_007_199_254_740_991.0) {
        // A hull's silhouette takes a pixel per half meter of its extent.
        let far = farthest(prep);
        return no(&format!("the model spans so far (its corners reach {} ft) that its memory figure can't be counted; check the units (unitsToFeet) and the model. Nothing was changed.", to_exponential(far, 2)));
    }
    let before = estimate_memory_usage(d)?;
    let after = before + bytes;
    let over = finalize_refuses_from();
    let outlines = || prep.parts.iter().map(|m| built_silhouette_bytes(Some(m))).sum::<f64>();
    let far = farthest(prep);
    let too_wide = (ty == HULL && far > HULL_SIZE_LIMIT_FT && outlines() > bytes / 2.0).then(|| {
        format!("Most of that is the outline the game keeps of a hull, which grows with its size and not with its triangles, and the model reaches {} ft from the origin: check its units (unitsToFeet)", num(far.round()))
    });
    let warning = if after >= over {
        Some(format!(
            "the design would come to {} bytes, over the game's {}-byte limit: Finalize will refuse it until it is under {} bytes (101 %). The import is made; {}.",
            num(after),
            num(MAX_MEMORY_BYTES),
            num(over),
            too_wide.as_ref().map_or("bring the design down before Finalize".to_owned(), |w| format!("undo it if this isn't what you meant. {w}"))
        ))
    } else if after > MAX_MEMORY_BYTES {
        // A whole-number percentage: OpenShoresMain@1c4a45c src/lib/data/designs/auscreport.cpp:389-397.
        Some(format!(
            "the design would come to {} bytes, over the game's {}-byte limit, but the game refuses a design only from {} (its percentage is a whole number), so it takes this one with a warning; adding more will pass it.",
            num(after),
            num(MAX_MEMORY_BYTES),
            num(over)
        ))
    } else {
        None
    };
    let report = ImportReport {
        triangles: prep.triangles,
        faces: prep.faces,
        bent: prep.bent,
        dropped: prep.dropped,
        flipped_to_cw: prep.flipped_to_cw,
        parts: n as f64,
        bytes_estimate: bytes,
        budget_left_after: MAX_MEMORY_BYTES - after,
        warning,
        materials_used: prep.materials_used.clone(),
        glow_clamped_corners: prep.glow_clamped_corners,
        file_normals_flipped: prep.file_normals_flipped,
    };
    Ok(Plan { parts, report, before, after, too_wide })
}

/// The largest corner coordinate an import makes, in feet.
fn farthest(prep: &Prepared) -> f64 {
    prep.parts.iter().flat_map(|m| m.shape.pos.view().iter()).flatten().fold(0.0, |m, x| js_max(m, x.abs()))
}

/// Imports a model file as one undoable step: its faces as Hull or Mesh parts, under the lowest free ids. The file is read when
/// the op is made, so one that can't be read is refused at once, as is one whose triangles can't fit under Drydock's safety
/// limit in an empty design. Running it refuses, changing nothing, a file whose triangles can't fit in what the design has
/// left under that limit and an import that would take the design past it. An import past the game's own limit is made, with a
/// note that Finalize will refuse the design. The faces are built once, the first time it runs.
pub struct ImportMesh {
    /// What the file gave, until the faces are built from it; how many triangles that was, and its bytes.
    raw: Mutex<Option<RawMesh>>,
    count: usize,
    held: f64,
    opts: ImportOptions,
    prepared: OnceLock<Result<Prepared, SohError>>,
}

impl ImportMesh {
    pub fn new(data: &[u8], opts: ImportOptions) -> Result<ImportMesh, SohError> {
        // No design yet: the most an empty one has room for.
        let raw = parse(data, &opts, &budget_limit(SAFETY_MEMORY_BYTES, "an empty design", Some(room_left() as f64)))?;
        Ok(ImportMesh { count: raw.count(), held: raw.bytes() as f64, raw: Mutex::new(Some(raw)), opts, prepared: OnceLock::new() })
    }
}

impl Op for ImportMesh {
    fn label(&self) -> String {
        if self.opts.target == ImportOptionsTarget::Hull { "Import hull" } else { "Import mesh" }.to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let d = before.design();
        // The parsed file is held already. Built once, the faces are there for every later run (a redo).
        let memory = self.prepared.get().is_none().then(|| room_left() as f64 + self.held);
        let limit = budget_limit(SAFETY_MEMORY_BYTES - estimate_memory_usage(d)?, "the design", memory);
        let count = self.count as f64;
        if count > limit.max {
            return Err((limit.refuse)(count, false));
        }
        let made = self.prepared.get_or_init(|| {
            // Taken once: get_or_init runs this once.
            let raw = self.raw.lock().unwrap_or_else(PoisonError::into_inner).take();
            raw.map_or_else(|| no("the model was let go of before its faces were built"), |raw| prepare(raw, &self.opts))
        });
        let prep = made.as_ref().map_err(Clone::clone)?;
        let p = plan(d, prep, &self.opts)?;
        if p.after > SAFETY_MEMORY_BYTES {
            let parts = p.report.parts;
            return no(&format!(
                "its {} in {} part{} would add about {} bytes to the game's memory figure, taking the design from its {} bytes to {}: past Drydock's safety limit for one import, {} bytes (ten times the game's limit). Nothing was changed. {}.",
                triangles(p.report.triangles),
                num(parts),
                if parts == 1.0 { "" } else { "s" },
                num(p.report.bytes_estimate),
                num(p.before),
                num(p.after),
                num(SAFETY_MEMORY_BYTES),
                p.too_wide.as_deref().unwrap_or("Reduce the model's triangles first (decimate it), or import it in pieces")
            ));
        }
        let told = ChangeEvent::parts(p.parts.iter().map(|p| p.id).collect(), vec![], vec![]).with_notes(p.report.warning);
        let design = d.with_parts(d.parts.after(d.parts.iter().cloned().chain(p.parts).collect()));
        Ok(Made::new(design, told))
    }
}

/// What importing `data` into `d` would make and cost, without changing anything: the triangles kept, dropped and turned, the
/// parts, the bytes they add to the game's memory figure, and what is left of the 120,000,000-byte limit after (below 0 when
/// over: this reports it, with a `warning` past the limit, and doesn't refuse for it).
pub fn preview_import(d: &Arc<Design>, data: &[u8], opts: &ImportOptions) -> Result<ImportReport, SohError> {
    let raw = parse(data, opts, &budget_limit(SAFETY_MEMORY_BYTES - estimate_memory_usage(d)?, "the design", Some(room_left() as f64)))?;
    Ok(plan(d, &prepare(raw, opts)?, opts)?.report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::design::DesignType;
    use crate::format::new_design::new_design;
    use crate::format::view::object;
    use crate::model::edit::{run, Edit};

    /// Four corners of a tetrahedron in the file's units: a hull a box of `size` holds.
    fn hull(size: [f64; 3], units_to_feet: f64) -> (Vec<u8>, ImportOptions) {
        let [x, y, z] = size;
        let text = format!("v 0 0 0\nv {x} 0 0\nv 0 {y} 0\nv 0 0 {z}\nf 1 3 2\nf 1 2 4\nf 2 3 4\nf 3 1 4\n");
        let word = |s: &str| Value::Str(s.to_owned());
        let opts = object([("format", word("obj")), ("unitsToFeet", Value::Num(units_to_feet)), ("upAxis", word("z")), ("target", word("hull"))]);
        (text.into_bytes(), ImportOptions::from_value(&opts, "opts").unwrap_or_else(|e| panic!("{}", e.message)))
    }

    #[test]
    fn a_file_past_the_memory_is_refused_in_words_and_one_past_the_design_as_before() {
        let said = |left: f64, memory: f64, count: f64| {
            let l = budget_limit(left, "the design", Some(memory));
            crate::import::raw::admit(&l, count).err().map(|e| e.message)
        };
        assert_eq!(said(SAFETY_MEMORY_BYTES, 1000.0 * BUILD_BYTES, 1000.0), None);
        assert!(said(SAFETY_MEMORY_BYTES, 1000.0 * BUILD_BYTES, 1001.0).is_some_and(|m| m.contains("the memory to build about 1,000") && m.contains("1,001 triangles")));
        assert!(said(1710.0, 5.0 * BUILD_BYTES, 11.0).is_some_and(|m| m.contains("safety limit")));
    }

    /// Millimeters read as meters: the outline is the weight, not the four triangles, and the units are what to look at.
    #[test]
    fn a_hull_in_the_wrong_unit_is_told_of_its_units() {
        let d = new_design(DesignType::Spacecraft, None).unwrap();
        let (data, opts) = hull([10e3, 30e3, 5e3], 3.28083989501312);
        let warning = preview_import(&d, &data, &opts).unwrap_or_else(|e| panic!("{}", e.message)).warning.unwrap();
        assert!(warning.contains("Finalize will refuse it") && warning.contains("check its units") && !warning.contains("bring the design down"), "{warning}");
        let (data, opts) = hull([30e3, 60e3, 10e3], 3.28083989501312);
        let edit = Edit::internal(Arc::new(ImportMesh::new(&data, opts).unwrap()));
        let why = run(&edit, &State::new(d.clone(), crate::companion::empty_companion()), &mut Cx::default()).err().map(|e| e.message).unwrap();
        assert!(why.contains("safety limit") && why.contains("check its units") && !why.contains("decimate"), "{why}");
        // The same model in its own unit.
        let (data, opts) = hull([30e3, 60e3, 10e3], 3.28083989501312e-3);
        assert!(preview_import(&d, &data, &opts).unwrap().warning.is_none());
    }

    /// A box with a bottom of six corners, one of its sides also wound the wrong way, beside a loose
    /// triangle: each polygon is one face, turned whole, and goes along into its own part.
    #[test]
    fn a_files_polygons_stay_one_face() {
        let text = "v 0 0 0\nv 1 0 0\nv 2 0 0\nv 2 2 0\nv 1 2 0\nv 0 2 0\nv 0 0 1\nv 1 0 1\nv 2 0 1\nv 2 2 1\nv 1 2 1\nv 0 2 1\nv 9 0 0\nv 9 1 0\nv 9 0 1\n\
            f 6 5 4 3 2 1\nf 7 8 9 10 11 12\nf 3 4 10 9\nf 7 12 6 1\nf 1 2 3 9 8 7\nf 4 5 6 12 11 10\nf 13 14 15\n";
        let turned = text.replace("f 4 5 6 12 11 10", "f 10 11 12 6 5 4");
        let (_, mut opts) = hull([1.0; 3], 1.0);
        opts.split_components = Some(true);
        let made = |text: &str| prepare(parse(text.as_bytes(), &opts, &budget_limit(SAFETY_MEMORY_BYTES, "the design", None)).unwrap_or_else(|e| panic!("{}", e.message)), &opts).unwrap_or_else(|e| panic!("{}", e.message));
        for (text, flipped) in [(text, 0.0), (&turned, 4.0)] {
            let p = made(text);
            assert_eq!((p.triangles, p.faces, p.bent, p.flipped_to_cw, p.parts.len()), (21.0, 7.0, 0.0, flipped, 2));
            let of = &p.parts[0].groups.as_ref().unwrap().of;
            assert_eq!(of[..], [0, 0, 0, 0, 4, 4, 4, 4, 8, 8, 10, 10, 12, 12, 12, 12, 16, 16, 16, 16]);
            assert!(p.parts[1].groups.is_none());
        }
    }
}
