// SPDX-License-Identifier: MIT
//! 3D canopy and freeform window creation: turns an existing Hull or Mesh part into a translucent Window part,
//! ties it to a room's group, and keeps live healable boolean cutouts in intersecting closed Hull parts (and
//! intersecting room surfaces, with rooms' inner walls) stored in `RoomsEntry.extra["canopyCuts"]`. The closed shape each window cuts with is beside them, under
//! `"canopyShapes"`: Drydock 1.0.0-pre.4 writes the first key again without what it doesn't know, and leaves the second alone.
//! What an edit of another kind does to a window or its hull is put right after it (canopy_follow.rs).

use super::extent::{meets, part_bounds, room_bounds};
use super::given::RoomRef;
use super::make::{remake, Remake};
use super::room_hull::{
    heal_room_cut, is_non_crossing_refusal, mesh_bounds, read_cuts_list, record_cut, sync_hull_parts, turned_over, write_cuts_list, RoomHullCut,
};
use super::surfaces::{cut_flat, Flat, Surfaces};
use super::winding::Winding;
use super::work::Work;
use crate::build::body::lies::one_surface;
use crate::build::hull::boolean::{boolean_joined, boolean_under, BooleanMode, BooleanOptions, BooleanOptionsNewFaces, BooleanResult};
use crate::build::hull::kernel::{corner_of, signed_volume, TriGrid};
use crate::build::hull::lying::Diagonals;
use crate::build::hull::regions::field_corner;
use crate::build::hull::rings::form_mesh;
use crate::build::hull::slice::json_text;
use crate::build::new_part::{new_part, NewPartOptions, PartGeometry};
use crate::given::{TypeOrName, Which};
use crate::build::rooms::{group_text, list_mesh};
use crate::build::shapes::{faces_from_polygons, reverse_facing};
use crate::build::windows::WINDOW_OPACITY;
use crate::companion::drawings::{drawing_of, Drawing};
use crate::companion::room_look::with_key;
use crate::companion::{Companion, Extra, OwnedJob, RoomRecord, RoomsEntry, Space, Text, Walked};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::geometry::{decode_face_attr, encode_face_attr, FaceAttr};
use crate::format::part_types::{HULL, MESH, ROOM, ROOM_VOID, WINDOW};
use crate::format::parts::PartId;
use crate::geometry::normals::Welder;
use crate::geometry::rasterise::{mesh_tris, part_faces, tri_collapsed, tri_normal};
use crate::geometry::voids::open_edges;
use crate::js::json::Map;
use crate::mesh::{Columns, Mesh, MeshBuilder};
use crate::model::args::{is_int, FromValue};
use crate::model::change::ChangeEvent;
use crate::model::commands::{replace_parts, AttrPatch};
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::mat4::{apply_point, invert_affine, Mat4};
use crate::model::names::check_options;
use crate::model::transform::transform_faces;
use crate::planned::Makers;
use crate::vec3::{add, box_of, cross, distance, dot, length, lerp, sub, unit_div_over, Bounds, Vec2, Vec3};
use crate::wire::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

const CANOPY_CUTS_KEY: &str = "canopyCuts";
const CANOPY_SHAPES_KEY: &str = "canopyShapes";
/// Thickness offset (ft) for the inner sheet of projected two-sided window glass (matches `interior/outer.rs`).
const GLASS_THICK_FT: f64 = 0.02;
/// Proximity tolerance (ft) when matching faces back to a base surface across sequential booleans.
const SURFACE_MATCH_FT: f64 = 2e-3;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.own("makeWindowFromPart", |a, _| {
        let part = a.id(0)?;
        let what = format!("can't make part {part} into a window");
        Ok(Arc::new(MakeWindowFromPart { part, opts: a.typed_or_default(1, &what)? }))
    });
    makers.own("setCanopyWindow", |a, _| {
        let part = a.id(0)?;
        let what = format!("can't update canopy window {part}");
        Ok(Arc::new(SetCanopyWindow { part, opts: a.typed(1, &what)? }))
    });
}

fn refuse(message: &str) -> SohError {
    SohError::new(message)
}

/// How a 3D canopy window's glass relates to the cutter volume and intersecting hulls.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum CanopyStyle {
    /// Cutter acts as a boolean negative; rendered glass is the cut-out hull skin (`Hull ∩ Cutter`).
    #[default]
    Flush,
    /// Cutter exterior is the rendered glass dome (`Cutter \ Hull`, or the full shell outside all hulls).
    Canopy,
}

impl CanopyStyle {
    pub fn from_name(s: &str) -> Option<Self> {
        match s {
            "flush" => Some(Self::Flush),
            "canopy" => Some(Self::Canopy),
            _ => None,
        }
    }

    pub fn as_name(self) -> &'static str {
        match self {
            Self::Flush => "flush",
            Self::Canopy => "canopy",
        }
    }
}

/// Options for converting a part into a 3D Window part.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct MakeWindowOptions {
    /// Optional room whose group and lighting the new Window part joins.
    pub room: Option<RoomRef>,
    /// Glass opacity from 0 to 1.
    pub opacity: Option<f64>,
    /// Whether to cut a matching opening in the enclosing hull.
    pub cut_hull: Option<bool>,
    /// Whether to keep the source part instead of replacing it with the Window part.
    pub keep_source: Option<bool>,
    /// Whether the cutter yields flush hull glass (`Flush`, default) or a raised exterior dome (`Canopy`).
    pub style: Option<CanopyStyle>,
}

/// Converts Hull or Mesh part `part` into a Window part.
#[derive(Clone)]
pub struct MakeWindowFromPart {
    pub part: PartId,
    pub opts: MakeWindowOptions,
}

/// Options for updating an existing 3D Window / canopy part.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct SetCanopyWindowOptions {
    /// Whether this window cuts matching openings in intersecting closed Hull parts and room surfaces.
    pub cut_hull: Option<bool>,
    /// Glass opacity from 0 to 1.
    pub opacity: Option<f64>,
    /// `None` leaves the group unchanged; `Some(None)` clears the group to `""`; `Some(Some(room))` assigns the room's group.
    pub room: Option<Option<RoomRef>>,
    /// Window glass style: `Flush` (cut-out hull skin) or `Canopy` (raised exterior shell).
    pub style: Option<CanopyStyle>,
}

/// Updates an existing Window part's hull-cutting behavior, opacity, room group, and/or style.
#[derive(Clone)]
pub struct SetCanopyWindow {
    pub part: PartId,
    pub opts: SetCanopyWindowOptions,
}

/// One live 3D canopy Window tracked in `RoomsEntry.extra["canopyCuts"]`.
#[derive(Clone, PartialEq, Debug)]
pub struct CanopyRecord {
    pub window: PartId,
    /// Kept source part ID when `keep_source: true` so the canopy does not subtract itself from its source.
    pub skip: Option<PartId>,
    /// Projection style (`Flush` default for legacy records too).
    pub style: CanopyStyle,
    /// Made before windows had a style, and not touched since: its own mesh is still the whole shape.
    pub older: bool,
    /// The window or a hull it cuts was moved whole, and the rest is still to follow (canopy_follow.rs). Never saved.
    pub moved: bool,
    /// The closed shape it cuts with, face by face. A window with sections has it too: an earlier version drops those when it opens the file.
    pub source: Option<Vec<Vec<Vec3>>>,
    /// Deterministic geometry hash of the last auto-projected glass faces (positions/triangles only).
    pub glass_hash: Option<u64>,
    pub cuts: Vec<RoomHullCut>,
}

// ------------------------------------------------------------------ companion persistence

fn read_source_polys(v: Option<&Value>) -> Option<Vec<Vec<Vec3>>> {
    let Value::List(list) = v? else { return None };
    let mut polys = Vec::with_capacity(list.len());
    for poly_v in list {
        let Value::List(pts_v) = poly_v else { continue };
        let mut pts = Vec::with_capacity(pts_v.len());
        for p_v in pts_v {
            let Value::List(coords) = p_v else { break };
            if coords.len() != 3 {
                break;
            }
            let (Value::Num(x), Value::Num(y), Value::Num(z)) = (&coords[0], &coords[1], &coords[2]) else {
                break;
            };
            if !x.is_finite() || !y.is_finite() || !z.is_finite() {
                break;
            }
            pts.push([*x, *y, *z]);
        }
        if pts.len() >= 3 {
            polys.push(pts);
        }
    }
    (!polys.is_empty()).then_some(polys)
}

fn write_source_polys(polys: &[Vec<Vec3>]) -> Value {
    Value::List(
        polys
            .iter()
            .map(|poly| {
                Value::List(
                    poly.iter()
                        .map(|p| Value::List(vec![Value::Num(p[0]), Value::Num(p[1]), Value::Num(p[2])]))
                        .collect(),
                )
            })
            .collect(),
    )
}

pub(super) fn mesh_to_source_polys(m: &Mesh) -> Vec<Vec<Vec3>> {
    mesh_tris(m)
        .filter(|t| !tri_collapsed(t))
        .map(|t| t.to_vec())
        .collect()
}

/// Deterministic FNV-1a 64-bit hash over quantized triangle positions (ignores attributes/UVs so painting keeps glass live).
pub(super) fn mesh_geom_hash(m: &Mesh) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    let feed = |h: &mut u64, bytes: &[u8]| {
        for &b in bytes {
            *h ^= u64::from(b);
            *h = h.wrapping_mul(0x100000001b3);
        }
    };
    feed(&mut h, &m.faces().to_le_bytes());
    feed(&mut h, &(m.corners_len() as u64).to_le_bytes());
    for t in mesh_tris(m) {
        for p in &t {
            for &c in p {
                let q = (c * 1e4).round() as i64;
                feed(&mut h, &q.to_le_bytes());
            }
        }
    }
    h
}

/// Reads all live canopy window records from `RoomsEntry.extra`.
pub fn canopy_records(e: &RoomsEntry) -> Vec<CanopyRecord> {
    let Some(Value::List(list)) = e.extra.as_ref().and_then(|x| x.get(CANOPY_CUTS_KEY)) else { return vec![] };
    let shapes = if let Some(Value::List(l)) = e.extra.as_ref().and_then(|x| x.get(CANOPY_SHAPES_KEY)) { &l[..] } else { &[] };
    let shape_of = |id: &Value| shapes.iter().find_map(|v| if let Value::Obj(m) = v { Some(m).filter(|m| m.get("window") == Some(id)) } else { None });
    let mut out = vec![];
    for item in list {
        let Value::Obj(m) = item else { continue };
        let shape = m.get("window").and_then(shape_of);
        let at = |k: &str| m.get(k).or_else(|| shape.and_then(|s| s.get(k)));
        let Some(window) = is_int(m.get("window"), 1.0, 65535.0).map(|x| PartId(x as u16)) else { continue };
        let skip = is_int(m.get("skip"), 1.0, 65535.0).map(|x| PartId(x as u16));
        let style = if let Some(Value::Str(s)) = at("style") { CanopyStyle::from_name(s) } else { None };
        let moved = matches!(m.get("moved"), Some(Value::Bool(true)));
        let source = read_source_polys(at("source"));
        let glass_hash = match at("glassHash") {
            Some(Value::Str(s)) => s.parse::<u64>().ok(),
            _ => None,
        };
        let cuts = read_cuts_list(m.get("cuts"));
        let older = style.is_none() && glass_hash.is_none();
        out.push(CanopyRecord { window, skip, style: style.unwrap_or_default(), older, moved, source, glass_hash, cuts });
    }
    out
}

fn shape_value(rec: &CanopyRecord) -> Value {
    let mut m = Map::new();
    m.insert("window".to_owned(), Value::Num(f64::from(rec.window.0)));
    if !rec.older {
        m.insert("style".to_owned(), Value::Str(rec.style.as_name().to_owned()));
    }
    if let Some(polys) = &rec.source {
        m.insert("source".to_owned(), write_source_polys(polys));
    }
    if let Some(hash) = rec.glass_hash {
        m.insert("glassHash".to_owned(), Value::Str(hash.to_string()));
    }
    Value::Obj(m)
}

/// Writes or clears `"canopyCuts"` and `"canopyShapes"` in `extra`.
fn with_canopy_records(extra: Extra, records: &[CanopyRecord]) -> Extra {
    let val = if records.is_empty() {
        None
    } else {
        let items: Vec<Value> = records
            .iter()
            .map(|rec| {
                let mut m = Map::new();
                m.insert("window".to_owned(), Value::Num(f64::from(rec.window.0)));
                if let Some(skip) = rec.skip {
                    m.insert("skip".to_owned(), Value::Num(f64::from(skip.0)));
                }
                if !rec.older {
                    m.insert("style".to_owned(), Value::Str(rec.style.as_name().to_owned()));
                }
                if rec.moved {
                    m.insert("moved".to_owned(), Value::Bool(true));
                }
                if !rec.cuts.is_empty() {
                    m.insert("cuts".to_owned(), write_cuts_list(&rec.cuts));
                }
                Value::Obj(m)
            })
            .collect();
        Some(Value::List(items))
    };
    let shapes: Vec<Value> = records.iter().filter(|r| !r.older || r.source.is_some()).map(shape_value).collect();
    with_key(with_key(extra, CANOPY_CUTS_KEY, val), CANOPY_SHAPES_KEY, (!shapes.is_empty()).then_some(Value::List(shapes)))
}

/// Writes or clears `"canopyCuts"` in `RoomsEntry.extra`.
pub(super) fn write_canopy_records(w: &mut Work, records: &[CanopyRecord]) {
    w.change_rooms(|e| {
        e.extra = with_canopy_records(e.extra.clone(), records);
    });
}

/// Forgets the holes of windows in a part that got other faces.
pub(super) fn forget_cuts_in(w: &mut Work, part: PartId) {
    let mut recs = canopy_records(&w.rooms());
    if recs.iter().any(|r| r.cuts.iter().any(|c| c.part == part)) {
        recs.iter_mut().for_each(|r| r.cuts.retain(|c| c.part != part));
        write_canopy_records(w, &recs);
    }
}

/// Prunes deleted part IDs from `RoomsEntry.extra["canopyCuts"]`: drops hull cuts whose `part` is in `gone`,
/// clears `skip` if it is in `gone`, and drops canopy records whose `window` is in `gone` (removing the key if empty).
/// Returns `Some` only when changed.
pub fn without_parts(e: &RoomsEntry, gone: &HashSet<PartId>) -> Option<RoomsEntry> {
    let recs = canopy_records(e);
    if recs.is_empty() {
        return None;
    }
    let touched = recs.iter().any(|r| {
        gone.contains(&r.window)
            || r.skip.is_some_and(|s| gone.contains(&s))
            || r.cuts.iter().any(|c| gone.contains(&c.part))
    });
    if !touched {
        return None;
    }
    let kept: Vec<CanopyRecord> = recs
        .into_iter()
        .filter(|r| !gone.contains(&r.window))
        .map(|mut r| {
            r.skip = r.skip.filter(|s| !gone.contains(s));
            r.cuts.retain(|c| !gone.contains(&c.part));
            r
        })
        .collect();
    Some(RoomsEntry { extra: with_canopy_records(e.extra.clone(), &kept), ..e.clone() })
}

/// Whether any live canopy holds a hull cutout in `part`.
pub fn has_canopy_cuts_in(s: &State, part: PartId) -> bool {
    // Asked of every hull at each look at the ship, so no more of the records is read than this.
    fn list(v: Option<&Value>) -> &[Value] {
        if let Some(Value::List(l)) = v { l } else { &[] }
    }
    fn of<'v>(v: &'v Value, k: &str) -> Option<&'v Value> {
        if let Value::Obj(m) = v { m.get(k) } else { None }
    }
    let Some(e) = s.companion().rooms.as_ref() else { return false };
    let records = list(e.extra.as_ref().and_then(|x| x.get(CANOPY_CUTS_KEY)));
    records.iter().flat_map(|r| list(of(r, "cuts"))).any(|c| of(c, "part") == Some(&Value::Num(f64::from(part.0))))
}

/// A number for the holes that windows keep in `part`: another one where they were cut otherwise.
pub(super) fn cuts_print(e: &RoomsEntry, part: PartId) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    let mut put = |x: f64| std::hash::Hash::hash(&x.to_bits(), &mut h);
    for c in canopy_records(e).iter().flat_map(|r| &r.cuts).filter(|c| c.part == part) {
        c.whole.iter().flat_map(|w| w.corners.iter().flatten()).for_each(|x| put(*x));
        c.made.iter().for_each(|m| m.mid.iter().chain([&m.area]).for_each(|x| put(*x)));
    }
    std::hash::Hasher::finish(&h)
}

/// Whether `part` is a tracked cutting canopy Window.
pub fn is_canopy_window(s: &State, part: PartId) -> bool {
    s.companion().rooms.as_ref().is_some_and(|e| canopy_records(e).iter().any(|r| r.window == part))
}

/// Whether any tracked cutting canopies exist in `s`.
pub fn any_canopies(s: &State) -> bool {
    s.companion().rooms.as_ref().is_some_and(|e| !canopy_records(e).is_empty())
}

// ------------------------------------------------------------------ canopy solid & glass projection helpers

/// Ensures a closed mesh is wound outward (positive signed volume). Returns `None` if open or degenerate.
pub(super) fn outward_closed(m: &Arc<Mesh>) -> Option<Arc<Mesh>> {
    if m.faces() == 0 || !open_edges(m).is_empty() {
        return None;
    }
    let vol = signed_volume(m);
    if vol.abs() < 1e-6 {
        return None;
    }
    Some(if vol < 0.0 { reverse_facing(m) } else { m.clone() })
}

/// The closed shape that a window's own sections draw, if it has any.
fn drawn_shape(c: &Companion, window: PartId) -> Option<Arc<Mesh>> {
    let Drawing::Form(f) = drawing_of(c, window)?.here() else { return None };
    outward_closed(&form_mesh(&f).ok()?.faces)
}

/// The closed shape a record keeps, if it does. Not one that the window has left since: an earlier version moves a window without it.
fn kept_shape(d: &Design, rec: &CanopyRecord) -> Option<Arc<Mesh>> {
    const NEAR_FT: f64 = 0.1;
    let solid = outward_closed(&faces_from_polygons(rec.source.as_ref()?, Some("canopy cutter")).ok()?)?;
    let strayed = is_glass_hand_edited(d, rec) && {
        let (pane, whole) = (d.parts.held(rec.window).and_then(|p| part_bounds(p))?, mesh_bounds(&solid)?);
        (0..3).any(|k| pane.min[k] < whole.min[k] - NEAR_FT || pane.max[k] > whole.max[k] + NEAR_FT)
    };
    (!strayed).then_some(solid)
}

/// Resolves the authoritative outward-wound closed cutter solid for a tracked canopy record:
/// 1. the faces it keeps (`rec.source`),
/// 2. the Window part's own mesh while no glass was ever made of it (windows from before there was any),
/// 3. the window's own sections,
/// 4. its mesh after all, if closed.
///
/// None for a window that was saved without its shape: it is a pane then, and nothing says what it was cut with.
pub(super) fn canopy_cutter_solid(d: &Design, c: &Companion, rec: &CanopyRecord) -> Option<Arc<Mesh>> {
    let own = || outward_closed(list_mesh(d.parts.held(rec.window).filter(|p| p.ty == WINDOW)?)?);
    let untouched = || if rec.glass_hash.is_none() { own() } else { None };
    kept_shape(d, rec).or_else(untouched).or_else(|| drawn_shape(c, rec.window)).or_else(own)
}

/// What to do about a window whose shape is lost.
const SHAPE_LOST: &str = "Loft a new shape in its place, or delete it and make the window again.";

/// Takes the shape a tool just gave a window, which stands whole in the design, for the one it cuts with. Its sections are
/// written down only after the holes are cut. `had`: whether the window had a shape to give the tool.
pub(super) fn take_new_shape(w: &mut Work, window: PartId, had: bool) -> Result<(), SohError> {
    let mut recs = canopy_records(&w.rooms());
    let Some(m) = w.design().parts.held(window).filter(|p| p.ty == WINDOW).and_then(|p| list_mesh(p)) else { return Ok(()) };
    let Some(rec) = recs.iter_mut().find(|r| r.window == window) else { return Ok(()) };
    match outward_closed(m) {
        Some(solid) => (rec.source, rec.moved) = (Some(mesh_to_source_polys(&solid)), false),
        None if had => return Err(refuse(&format!("can't change window {window} like this: it cuts the hull with a closed shape, and this leaves it open. Close it, or turn its hull cut off first. Nothing was changed."))),
        None => return Ok(()),
    }
    write_canopy_records(w, &recs);
    Ok(())
}

/// Whether part `id`, drawn at `places`, is a window whose glass is cut out of a hull there: none of its faces need lie on what it was drawn with.
pub(crate) fn is_pane_of(c: &Companion, d: &Design, id: PartId, places: &[Vec3]) -> bool {
    let tracked = || c.rooms.as_ref().is_some_and(|e| canopy_records(e).iter().any(|r| r.window == id));
    let glass = d.parts.held(id).filter(|p| p.ty == WINDOW).and_then(|p| part_bounds(p));
    matches!((glass, box_of(places.iter())), (Some(a), Some(b)) if meets(&a, &b)) && tracked()
}

/// Whether a tracked canopy window's current mesh geometry differs from its last auto-projected glass.
pub(super) fn is_glass_hand_edited(d: &Design, rec: &CanopyRecord) -> bool {
    let Some(expected) = rec.glass_hash else { return false };
    let Some(m) = d.parts.held(rec.window).and_then(|p| part_faces(p)) else { return false };
    mesh_geom_hash(m) != expected
}

/// Copies only faces from `res` that originated from solid A (`Which::A`), preserving exact attributes/UVs/groups.
fn filter_origin_a(res: &BooleanResult) -> Arc<Mesh> {
    let mut b = MeshBuilder::new(res.faces.corners_len() / 3, res.faces.faces() as usize);
    for (f, which) in res.origin.iter().enumerate() {
        if *which == Which::A {
            b.copy_face(&res.faces, f as u32);
        }
    }
    b.finish(Some(&res.faces))
}

fn point_to_tri_dist(p: &Vec3, t: &[Vec3; 3]) -> f64 {
    let n = cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0]));
    let len = length(&n);
    if len < 1e-12 {
        return distance(p, &t[0]);
    }
    let u = [n[0] / len, n[1] / len, n[2] / len];
    let plane_d = dot(&sub(p, &t[0]), &u).abs();
    let proj = [p[0] - u[0] * dot(&sub(p, &t[0]), &u), p[1] - u[1] * dot(&sub(p, &t[0]), &u), p[2] - u[2] * dot(&sub(p, &t[0]), &u)];
    let inside = (0..3).all(|i| {
        let e = sub(&t[(i + 1) % 3], &t[i]);
        dot(&cross(&e, &sub(&proj, &t[i])), &u) >= -SURFACE_MATCH_FT * length(&e)
    });
    if inside {
        plane_d
    } else {
        let mut best = f64::INFINITY;
        for i in 0..3 {
            let a = t[i];
            let b = t[(i + 1) % 3];
            let ab = sub(&b, &a);
            let denom = dot(&ab, &ab);
            let s = if denom > 1e-12 { (dot(&sub(p, &a), &ab) / denom).clamp(0.0, 1.0) } else { 0.0 };
            let q = [a[0] + ab[0] * s, a[1] + ab[1] * s, a[2] + ab[2] * s];
            best = best.min(distance(p, &q));
        }
        best
    }
}

/// Keeps only faces of `candidate` whose triangles lie on `base`'s surface (within `SURFACE_MATCH_FT` and aligned normal).
fn filter_on_base_surface(base: &Mesh, candidate: &Arc<Mesh>) -> Arc<Mesh> {
    let base_tris: Vec<[Vec3; 3]> = mesh_tris(base).filter(|t| !tri_collapsed(t)).collect();
    if base_tris.is_empty() {
        return MeshBuilder::new(0, 0).finish(None);
    }
    let base_norms: Vec<Vec3> = base_tris.iter().map(tri_normal).collect();
    let grid = TriGrid::new(&base_tris);
    let pad = [SURFACE_MATCH_FT; 3];
    let mut out = MeshBuilder::new(candidate.corners_len() / 3, candidate.faces() as usize);
    let pos = candidate.shape.pos.view();
    for f in 0..candidate.faces() {
        let mut keep = true;
        let mut saw_tri = false;
        for t in pos.tris_of(candidate.tris(f)) {
            let pts = t.map(|p| *p);
            if tri_collapsed(&pts) {
                continue;
            }
            saw_tri = true;
            let n = tri_normal(&pts);
            let mid = [(pts[0][0] + pts[1][0] + pts[2][0]) / 3.0, (pts[0][1] + pts[1][1] + pts[2][1]) / 3.0, (pts[0][2] + pts[1][2] + pts[2][2]) / 3.0];
            let lo = [mid[0] - pad[0], mid[1] - pad[1], mid[2] - pad[2]];
            let hi = [mid[0] + pad[0], mid[1] + pad[1], mid[2] + pad[2]];
            let on_base = grid.near(&lo, &hi).iter().any(|&i| {
                let idx = i as usize;
                dot(&n, &base_norms[idx]) > 0.99 && point_to_tri_dist(&mid, &base_tris[idx]) <= SURFACE_MATCH_FT
            });
            if !on_base {
                keep = false;
                break;
            }
        }
        if saw_tri && keep {
            out.copy_face(candidate, f);
        }
    }
    out.finish(Some(candidate))
}

/// Builds a two-sided glass sheet by adding an inward-offset reversed copy (`GLASS_THICK_FT`) along unit average vertex normals.
fn double_sided_glass(outer: &Arc<Mesh>) -> Arc<Mesh> {
    let mut welder = Welder::new();
    let mut sums: Vec<Vec3> = vec![];
    for t in mesh_tris(outer).filter(|t| !tri_collapsed(t)) {
        let n = tri_normal(&t);
        for p in &t {
            let i = welder.id(p) as usize;
            if i >= sums.len() {
                sums.resize(i + 1, [0.0; 3]);
            }
            sums[i][0] += n[0];
            sums[i][1] += n[1];
            sums[i][2] += n[2];
        }
    }
    let pos = outer.shape.pos.view();
    let mut inner = MeshBuilder::new(outer.corners_len() / 3, outer.faces() as usize);
    for f in 0..outer.faces() {
        for c in outer.corners(f) {
            let p = *pos.at(c);
            let step = welder
                .find(&p)
                .and_then(|i| sums.get(i as usize))
                .and_then(|s| unit_div_over(s, length(s), 1e-12))
                .map_or([0.0; 3], |u| [-u[0] * GLASS_THICK_FT, -u[1] * GLASS_THICK_FT, -u[2] * GLASS_THICK_FT]);
            inner.corner(add(&p, &step), *outer.nrm.view().at(c), outer.uv.at(c), outer.trailer(c));
        }
        inner.face(outer.kind(f), outer.attr(f), &[], None);
        inner.as_in(outer, f);
    }
    let inner_rev = reverse_facing(&inner.finish(None));
    let mut combined = MeshBuilder::new(outer.corners_len() * 2 / 3, outer.faces() as usize * 2);
    combined.copy_faces(outer, 0..outer.faces());
    combined.copy_faces(&inner_rev, 0..inner_rev.faces());
    combined.finish(None)
}

const NO_LOOK: FaceAttr = FaceAttr { tex_index: None, color_theme: None, opacity: None, paint: None, reflectivity: None, self_illumination: None, shine: None, surface_effect: None };

/// The glass `m` in the look of the faces the window had, `worn`: each face takes the nearest one's that faces the same way, and where it lies on that
/// one its place on the texture too. `opacity` goes over all of them.
fn dressed(m: &Arc<Mesh>, worn: &Arc<Mesh>, opacity: Option<f64>) -> Arc<Mesh> {
    /// With more comparisons than this every face takes the first one's look.
    const MOST: usize = 4_000_000;
    let look = |f: u32| {
        let mut a = decode_face_attr(worn.attr(f)).unwrap_or(NO_LOOK);
        a.opacity = Some(opacity.map_or_else(|| a.opacity.unwrap_or(WINDOW_OPACITY as f32), |o| o as f32));
        encode_face_attr(&a)
    };
    let pos = worn.shape.pos.view();
    let mut olds: Vec<(u32, u32, [Vec3; 3], Vec3)> = vec![];
    for f in 0..worn.faces() {
        for t in worn.tris(f) {
            let at = pos.tri(t).map(|p| *p);
            if !tri_collapsed(&at) {
                olds.push((f, t, at, tri_normal(&at)));
            }
        }
    }
    let first = if worn.faces() > 0 { look(0) } else { encode_face_attr(&FaceAttr { opacity: Some(opacity.unwrap_or(WINDOW_OPACITY) as f32), ..NO_LOOK }) };
    let few = olds.len() * m.faces() as usize <= MOST;
    let mut out = MeshBuilder::new(m.corners_len() / 3, m.faces() as usize);
    for f in 0..m.faces() {
        let tri = m.shape.pos.view().tris_of(m.tris(f)).map(|t| t.map(|p| *p)).find(|t| !tri_collapsed(t));
        let near = tri.filter(|_| few).and_then(|t| {
            let (mid, n): (Vec3, Vec3) = (std::array::from_fn(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0), tri_normal(&t));
            let same_way = olds.iter().filter(|o| dot(&o.3, &n) > 0.5).map(|o| (point_to_tri_dist(&mid, &o.2), o));
            same_way.min_by(|a, b| a.0.total_cmp(&b.0))
        });
        let on = near.filter(|x| x.0 <= GLASS_THICK_FT).map(|(_, o)| [0, 1, 2].map(|k| corner_of(worn, 3 * o.1 + k)));
        for c in m.corners(f) {
            let k = corner_of(m, c);
            let uv = on.as_ref().map_or(k.uv, |t| field_corner(t, &k.pos).uv);
            out.corner(k.pos, k.normal, uv, &k.extra);
        }
        let attr = near.map_or_else(|| first.clone(), |(_, o)| look(o.0));
        let edges: Vec<[u8; 48]> = m.face_edges(f).to_vec();
        out.face(m.kind(f), &attr, &edges, None);
        out.as_in(m, f);
    }
    out.finish(Some(m))
}

/// Applies glass opacity to every face of `m`. When `explicit` is `None`, leaves faces that are already transparent alone.
pub(crate) fn apply_glass_opacity(m: &Arc<Mesh>, explicit: Option<f64>) -> Result<Arc<Mesh>, SohError> {
    let target = explicit.unwrap_or(WINDOW_OPACITY) as f32;
    let mut updates: Vec<(u32, Vec<u8>)> = vec![];
    for f in 0..m.faces() {
        let mut attr = decode_face_attr(m.attr(f)).unwrap_or(FaceAttr {
            tex_index: None,
            color_theme: None,
            opacity: None,
            paint: None,
            reflectivity: None,
            self_illumination: None,
            shine: None,
            surface_effect: None,
        });
        let needs = explicit.is_some() || attr.opacity.is_none_or(|o| o >= 0.999);
        if needs {
            attr.opacity = Some(target);
            updates.push((f, encode_face_attr(&attr)));
        }
    }
    if updates.is_empty() {
        return Ok(m.clone());
    }
    let mut cols = Columns::of(m);
    cols.set_attrs(updates.iter().map(|(f, a)| (*f, &a[..])));
    Ok(cols.finish(Some(m)))
}

/// Resolves the actual part group of a tracked room from its owned `Room`/`RoomVoid` parts in `d`,
/// falling back to its primary light area group and then `r.name`.
fn room_part_group(d: &Design, r: &RoomRecord) -> String {
    let part_group = |id: PartId, want_ty: u8| {
        let p = d.parts.held(id).filter(|p| p.ty == want_ty)?;
        let g = group_text(p);
        (!g.is_empty()).then_some(g)
    };
    fn space_parts(s: &Space) -> &[PartId] {
        match s {
            Space::Parts(ids) => ids.as_slice(),
            _ => &[],
        }
    }
    for want_ty in [ROOM, ROOM_VOID] {
        if let Some(g) = r.parts.iter().filter_map(|o| o.part).find_map(|id| part_group(id, want_ty)) {
            return g;
        }
        let walked_parts = match &r.walked {
            Walked::Space(s) => space_parts(s),
            _ => &[],
        };
        if let Some(g) = space_parts(&r.seen).iter().chain(walked_parts).copied().find_map(|id| part_group(id, want_ty)) {
            return g;
        }
    }
    r.light
        .iter()
        .find(|l| l.fix.is_none())
        .map(|l| l.group.to_string())
        .filter(|g| !g.is_empty())
        .or_else(|| r.light.iter().map(|l| l.group.to_string()).find(|g| !g.is_empty()))
        .unwrap_or_else(|| r.name.to_string())
}

/// Resolves an explicit `RoomRef` (room key, room name, or part id) to its part group name.
pub(super) fn resolve_room_group(w: &Work, rref: &RoomRef) -> Result<String, SohError> {
    if let Ok(key) = w.key(rref) {
        let rec = w.room(&key)?;
        return Ok(room_part_group(w.design(), &rec));
    }
    let e = w.rooms();
    match rref {
        RoomRef::Key(k) => {
            if let Some((_, rec)) = e.rooms.iter().find(|(_, r)| r.name == *k) {
                return Ok(room_part_group(w.design(), rec));
            }
            let lower = k.to_string().to_lowercase();
            let ci: Vec<_> = e.rooms.iter().filter(|(_, r)| r.name.to_string().to_lowercase() == lower).collect();
            if ci.len() == 1 {
                return Ok(room_part_group(w.design(), ci[0].1));
            }
            let found = super::read::found_rooms(w.design(), w.companion());
            let matched = found.iter().find(|f| f.name == *k).or_else(|| {
                let ci_f: Vec<_> = found.iter().filter(|f| f.name.to_string().to_lowercase() == lower).collect();
                (ci_f.len() == 1).then(|| ci_f[0])
            });
            if let Some(f) = matched {
                let g = f.parts.iter().filter_map(|id| w.design().parts.held(*id)).map(|p| group_text(p)).find(|g| !g.is_empty());
                return Ok(g.unwrap_or_else(|| f.name.to_string()));
            }
            Err(refuse(&format!("there is no room {k} in this ship. Nothing was changed.")))
        }
        RoomRef::Part(id) => {
            let found = super::read::found_rooms(w.design(), w.companion());
            if let Some(f) = found.iter().find(|f| f.parts.contains(id)) {
                let g = f.parts.iter().filter_map(|pid| w.design().parts.held(*pid)).map(|p| group_text(p)).find(|g| !g.is_empty());
                return Ok(g.unwrap_or_else(|| f.name.to_string()));
            }
            if let Some(p) = w.design().parts.held(*id).filter(|p| matches!(p.ty, ROOM | ROOM_VOID)) {
                let g = group_text(p);
                if !g.is_empty() {
                    return Ok(g);
                }
            }
            w.key(rref)?;
            unreachable!()
        }
    }
}

/// Finds the enclosing or nearest tracked room for `wb`.
fn nearest_room(w: &Work, wb: Option<&Bounds>) -> Option<(Text, Arc<RoomRecord>)> {
    let e = w.rooms();
    if e.rooms.is_empty() {
        return None;
    }
    let Some(wb) = wb else {
        return e.rooms.iter().next().map(|(k, r)| (k.clone(), r.clone()));
    };
    let wmid = lerp(&wb.min, &wb.max, 0.5);
    let mut best_overlap: Option<(f64, Text, Arc<RoomRecord>)> = None;
    let mut best_any: Option<(f64, Text, Arc<RoomRecord>)> = None;
    for (k, r) in e.rooms.iter() {
        let Some(rb) = room_bounds(Some(w.design()), r) else { continue };
        let rmid = lerp(&rb.min, &rb.max, 0.5);
        let d = distance(&wmid, &rmid);
        if meets(&rb, wb) && best_overlap.as_ref().is_none_or(|b| d < b.0) {
            best_overlap = Some((d, k.clone(), r.clone()));
        }
        if best_any.as_ref().is_none_or(|b| d < b.0) {
            best_any = Some((d, k.clone(), r.clone()));
        }
    }
    best_overlap.or(best_any).map(|(_, k, r)| (k, r))
}

/// Checks whether any vertex of `m` lies inside any closed Hull part of `d` (excluding `skip`).
fn any_vertex_inside_hull(d: &Design, m: &Mesh, skip: Option<PartId>) -> bool {
    let Some(mb) = mesh_bounds(m) else { return false };
    let pts: Vec<Vec3> = m.shape.pos.view().iter().copied().collect();
    if pts.is_empty() {
        return false;
    }
    for p in d.parts.iter().filter(|p| p.ty == HULL && Some(p.id) != skip) {
        let Some(hm) = list_mesh(p) else { continue };
        if hm.faces() == 0 || !open_edges(hm).is_empty() || signed_volume(hm) <= 0.0 {
            continue;
        }
        let Some(hb) = mesh_bounds(hm) else { continue };
        if !meets(&hb, &mb) {
            continue;
        }
        let w = Winding::new(mesh_tris(hm).map(|[a, b, c]| [c, b, a]).collect());
        if pts.iter().any(|pt| w.at(pt) > 0.5) {
            return true;
        }
    }
    false
}

// ------------------------------------------------------------------ healing & syncing

/// Heals all canopy cuts in `part` on `m` (without mutating `w`), in reverse canopy order (LIFO).
pub fn heal_all_canopy_cuts_in(w: &Work, part: PartId, m: &Arc<Mesh>) -> Arc<Mesh> {
    let recs = canopy_records(&w.rooms());
    let mut cuts: Vec<RoomHullCut> = vec![];
    for r in &recs {
        for c in &r.cuts {
            if c.part == part {
                cuts.push(c.clone());
            }
        }
    }
    let mut now = m.clone();
    for c in cuts.iter().rev() {
        if let Some(healed) = heal_room_cut(&now, c) {
            now = healed;
        }
    }
    now
}

/// Closes all canopy cuts in `part` on `w` (LIFO), restoring `part`'s faces and stripping those cuts from `canopyCuts`.
pub fn close_canopy_cuts_in(w: &mut Work, part: PartId) -> Result<bool, SohError> {
    let Some(m) = w.design().parts.held(part).and_then(|p| list_mesh(p)).cloned() else { return Ok(false) };
    let recs = canopy_records(&w.rooms());
    let mut entries: Vec<(PartId, RoomHullCut)> = vec![];
    for r in &recs {
        for c in &r.cuts {
            if c.part == part {
                entries.push((r.window, c.clone()));
            }
        }
    }
    if entries.is_empty() {
        return Ok(false);
    }
    let mut now = m;
    let mut healed_windows: Vec<PartId> = vec![];
    for (win, c) in entries.iter().rev() {
        if let Some(x) = heal_room_cut(&now, c) {
            now = x;
            healed_windows.push(*win);
        }
    }
    if healed_windows.is_empty() {
        return Ok(false);
    }
    w.replace_faces(part, &now)?;
    let mut next = recs;
    for r in &mut next {
        if healed_windows.contains(&r.window) {
            r.cuts.retain(|c| c.part != part);
        }
    }
    write_canopy_records(w, &next);
    Ok(true)
}

/// Applies all active closed canopies overlapping `part` (in window PartId order) as **open** hull holes
/// (dropping boolean pocket cap faces), recording LIFO healable cuts so healing restores the exact closed hull.
/// `wall`: these are a room's inner walls turned over (room_hull.rs `sync_hull_parts`). Their cuts are recorded as the walls face, and nothing is said of them that the hull's own cut says.
pub(super) fn apply_canopies_to_hull(
    w: &mut Work,
    part: PartId,
    wall: bool,
    now: &mut Arc<Mesh>,
    base_box: &Bounds,
) -> (bool, Vec<(PartId, Vec<RoomHullCut>)>) {
    let mut recs = canopy_records(&w.rooms());
    recs.sort_by_key(|r| r.window);
    let opts = BooleanOptions {
        new_faces: Some(BooleanOptionsNewFaces::FromCut { from_cut: AttrPatch::default() }),
        what: Some("cut hull for canopy window".to_owned()),
    };
    let base_before = now.clone();
    let mut closed_cur = base_before.clone();
    let mut steps: Vec<(PartId, Arc<Mesh>, Arc<Mesh>, BooleanResult)> = vec![];
    for rec in &recs {
        if rec.window == part || rec.skip == Some(part) {
            continue;
        }
        let Some(solid) = canopy_cutter_solid(w.design(), w.companion(), rec) else {
            let pane = w.design().parts.held(rec.window).filter(|p| p.ty == WINDOW).and_then(|p| part_bounds(p));
            if !wall && pane.is_some_and(|b| meets(base_box, &b)) {
                w.note(format!("Part {part} is closed behind window {}: the window was saved without the shape it was cut with, so it can't open the hull again. {SHAPE_LOST}", rec.window));
            }
            continue;
        };
        let Some(sb) = mesh_bounds(&solid) else { continue };
        if !meets(base_box, &sb) {
            continue;
        }
        let diagonals = Diagonals::under_things(w.design(), w.companion(), &[part], &[rec.window]);
        match boolean_under(&closed_cur, &solid, BooleanMode::Difference, &opts, true, &diagonals) {
            Ok(res) if res.first_cut_face.is_some() => {
                let next_closed = res.faces.clone();
                let prev = std::mem::replace(&mut closed_cur, next_closed.clone());
                steps.push((rec.window, prev, next_closed, res));
            }
            Ok(_) => {}
            Err(e) if is_non_crossing_refusal(&e.message) => {}
            Err(e) => {
                w.note(format!("Couldn't cut part {part} for canopy window {}: {}", rec.window, e.message));
            }
        }
    }
    if steps.is_empty() {
        return (false, vec![]);
    }
    let open_final = if steps.len() == 1 {
        filter_origin_a(&steps[0].3)
    } else {
        let last_closed = &steps[steps.len() - 1].2;
        filter_on_base_surface(&base_before, last_closed)
    };
    // The space between a hull and its inner walls is closed round the hole.
    let open_final = if wall {
        let cutting: Vec<PartId> = steps.iter().map(|s| s.0).collect();
        let mut hulls: Vec<PartId> = recs.iter().filter(|r| cutting.contains(&r.window)).flat_map(|r| &r.cuts).map(|c| c.part).filter(|p| w.design().parts.held(*p).is_some_and(|p| p.ty == HULL)).collect();
        hulls.sort_unstable();
        hulls.dedup();
        let hulls: Vec<Arc<Mesh>> = hulls.iter().filter_map(|p| w.design().parts.held(*p).and_then(|p| list_mesh(p)).cloned()).collect();
        let (joined, missed) = super::window_reveal::with_reveals(&turned_over(&open_final), &hulls);
        if missed {
            w.note(format!("Part {part} is open at a window, but the space between it and the hull couldn't be closed all round."));
        }
        turned_over(&joined)
    } else {
        open_final
    };
    let mut added_by_window: Vec<(PartId, Vec<RoomHullCut>)> = Vec::with_capacity(steps.len());
    for (i, (win, prev, next_closed, _)) in steps.iter().enumerate() {
        let after = if i + 1 == steps.len() { &open_final } else { next_closed };
        let cut = if wall { record_cut(part, &turned_over(prev), &turned_over(after)) } else { record_cut(part, prev, after) };
        added_by_window.push((*win, vec![cut]));
    }
    *now = open_final;
    (true, added_by_window)
}

/// Appends newly made hull cuts to their respective canopy records in `RoomsEntry.extra`.
pub(super) fn record_canopy_cuts(w: &mut Work, added: Vec<(PartId, Vec<RoomHullCut>)>) {
    let mut recs = canopy_records(&w.rooms());
    for (win, cuts) in added {
        if let Some(rec) = recs.iter_mut().find(|r| r.window == win) {
            rec.cuts.extend(cuts);
        }
    }
    write_canopy_records(w, &recs);
}

/// Drops canopy records whose Window part has been deleted (or changed away from Window) and holds no remaining cuts.
pub(super) fn prune_deleted_canopies(w: &mut Work) {
    let recs = canopy_records(&w.rooms());
    if recs.is_empty() {
        return;
    }
    let alive = |r: &CanopyRecord| w.design().parts.held(r.window).is_some_and(|p| p.ty == WINDOW) || !r.cuts.is_empty();
    if recs.iter().all(alive) {
        return;
    }
    let kept: Vec<CanopyRecord> = recs.into_iter().filter(alive).collect();
    write_canopy_records(w, &kept);
}

/// Projects a tracked canopy window's glass mesh from its cutter solid and intersecting closed hulls.
/// - `CanopyStyle::Flush`: glass = cut-out hull skin (`Hull ∩ Cutter`, `Which::A`).
/// - `CanopyStyle::Canopy`: glass = exterior dome (`Cutter \ Hull`, `Which::A` outside intersecting hulls).
/// Adds a `GLASS_THICK_FT` inward reversed copy when projected and `opacity > 1e-4`.
/// `worn`: the faces whose look the glass takes, where the window's own aren't those any more.
pub fn project_canopy_glass(w: &mut Work, window: PartId, explicit_opacity: Option<f64>, force: bool, worn: Option<&Arc<Mesh>>) -> Result<(), SohError> {
    let recs = canopy_records(&w.rooms());
    let Some(pos) = recs.iter().position(|r| r.window == window) else { return Ok(()) };
    let rec = recs[pos].clone();
    if !force && is_glass_hand_edited(w.design(), &rec) {
        return Ok(());
    }
    let Some(cutter) = canopy_cutter_solid(w.design(), w.companion(), &rec) else { return Ok(()) };
    let Some(cb) = mesh_bounds(&cutter) else { return Ok(()) };

    let mut hull_solids: Vec<(PartId, Arc<Mesh>)> = vec![];
    for p in w.design().parts.iter().filter(|p| p.ty == HULL && p.id != window && rec.skip != Some(p.id)) {
        let Some(hs) = super::cuts::hull_closed_before_canopies(w, p.id)? else { continue };
        if let Some(hb) = mesh_bounds(&hs) {
            if meets(&hb, &cb) {
                hull_solids.push((p.id, hs));
            }
        }
    }
    hull_solids.sort_by_key(|(id, _)| *id);

    let opts = BooleanOptions {
        new_faces: Some(BooleanOptionsNewFaces::FromCut { from_cut: AttrPatch::default() }),
        what: Some("project canopy glass".to_owned()),
    };

    let (outer, is_projected) = match rec.style {
        CanopyStyle::Flush => {
            if hull_solids.is_empty() {
                (cutter.clone(), false)
            } else {
                let mut combined = MeshBuilder::new(0, 0);
                let mut total_faces = 0usize;
                for (_, hs) in &hull_solids {
                    if let Ok(res) = boolean_joined(hs, &cutter, BooleanMode::Intersect, &opts) {
                        let patch = filter_origin_a(&res);
                        if patch.faces() > 0 {
                            total_faces += patch.faces() as usize;
                            combined.copy_faces(&patch, 0..patch.faces());
                        }
                    }
                }
                if total_faces > 0 {
                    (combined.finish(None), true)
                } else {
                    (cutter.clone(), false)
                }
            }
        }
        CanopyStyle::Canopy => {
            if hull_solids.is_empty() {
                (cutter.clone(), false)
            } else {
                let mut cur = cutter.clone();
                let mut single_res: Option<BooleanResult> = None;
                let mut cut_count = 0usize;
                for (_, hs) in &hull_solids {
                    match boolean_joined(&cur, hs, BooleanMode::Difference, &opts) {
                        Ok(res) if res.first_cut_face.is_some() => {
                            cur = res.faces.clone();
                            cut_count += 1;
                            single_res = Some(res);
                        }
                        Ok(_) => {}
                        Err(e) if is_non_crossing_refusal(&e.message) => {}
                        Err(e) => {
                            w.note(format!("Couldn't trim canopy window {window} against hull: {}", e.message));
                        }
                    }
                }
                if cut_count == 0 {
                    (cutter.clone(), false)
                } else {
                    let shell = if cut_count == 1 {
                        filter_origin_a(single_res.as_ref().unwrap())
                    } else {
                        filter_on_base_surface(&cutter, &cur)
                    };
                    if shell.faces() > 0 {
                        (shell, true)
                    } else {
                        (cutter.clone(), false)
                    }
                }
            }
        }
    };

    let Some(own) = w.design().parts.held(window).and_then(|p| part_faces(p)).cloned() else { return Ok(()) };
    let worn = worn.unwrap_or(&own);
    let whole_already = outward_closed(&own).is_some_and(|m| one_surface(&m, &cutter));
    let final_mesh = if !is_projected && whole_already {
        // Outside every hull and whole as it stands: it keeps its own faces (e.g. clean quads).
        apply_glass_opacity(&own, explicit_opacity)?
    } else {
        let shown = |f: u32| decode_face_attr(worn.attr(f)).ok().and_then(|a| a.opacity).map_or(WINDOW_OPACITY, f64::from);
        let seen = explicit_opacity.map_or_else(|| worn.faces() == 0 || (0..worn.faces()).any(|f| shown(f) > 1e-4), |o| o > 1e-4);
        dressed(&if is_projected && seen { double_sided_glass(&outer) } else { outer }, worn, explicit_opacity)
    };
    if rec.older && is_projected && rec.style == CanopyStyle::Flush {
        w.note(format!("Window {window} is from an earlier version of Drydock and is flush with the hull now. To have it raised, set its style to 'canopy'."));
    }
    let next_hash = mesh_geom_hash(&final_mesh);
    w.replace_faces(window, &final_mesh)?;

    let mut next_recs = canopy_records(&w.rooms());
    if let Some(r) = next_recs.iter_mut().find(|r| r.window == window) {
        (r.glass_hash, r.older, r.moved) = (Some(next_hash), false, false);
        // From here on the window's own mesh may be a pane, which says nothing of the shape.
        if r.source.is_none() {
            r.source = Some(mesh_to_source_polys(&cutter));
        }
    }
    write_canopy_records(w, &next_recs);
    Ok(())
}

/// Re-projects glass for each unique tracked canopy window ID in `windows`.
/// `worn`: for some of them the faces whose look they take.
pub fn project_affected_canopies(w: &mut Work, windows: &[PartId], force: bool, worn: &[(PartId, Arc<Mesh>)]) -> Result<(), SohError> {
    let mut seen = HashSet::new();
    for &win in windows {
        if seen.insert(win) {
            project_canopy_glass(w, win, None, force, worn.iter().find(|x| x.0 == win).map(|x| &x.1))?;
        }
    }
    Ok(())
}

/// Returns the authoritative closed cutter solid for `part` when `part` is a tracked canopy window whose glass has not been hand-edited.
pub fn restore_canopy_source_mesh(w: &Work, part: PartId) -> Option<Arc<Mesh>> {
    let rec = canopy_records(&w.rooms()).into_iter().find(|r| r.window == part)?;
    if is_glass_hand_edited(w.design(), &rec) {
        return None;
    }
    canopy_cutter_solid(w.design(), w.companion(), &rec)
}

/// Restores a tracked canopy window's mesh in `w` to its closed cutter solid (preserving current face attributes).
pub fn restore_canopy_source_in(w: &mut Work, part: PartId) -> Result<bool, SohError> {
    let Some(rec) = canopy_records(&w.rooms()).into_iter().find(|r| r.window == part) else {
        return Ok(false);
    };
    let Some(cutter) = canopy_cutter_solid(w.design(), w.companion(), &rec) else {
        return Ok(false);
    };
    let Some(own) = w.design().parts.held(part).and_then(|p| part_faces(p)).cloned() else { return Ok(false) };
    w.replace_faces(part, &dressed(&cutter, &own, None))?;
    Ok(true)
}

/// The companion with what it keeps of windows and their holes following the parts `ids`, moved whole by `m`: the shapes of the windows among them, and
/// the faces to close the holes with of the hulls among them. The records say that they moved, for what is to follow (canopy_follow.rs).
pub(crate) fn follow_windows(c: &Arc<Companion>, ids: &[PartId], m: &Mat4) -> Result<Arc<Companion>, SohError> {
    let Some(e) = &c.rooms else { return Ok(c.clone()) };
    let mut recs = canopy_records(e);
    let mut any = false;
    for r in &mut recs {
        if ids.contains(&r.window) {
            r.source.iter_mut().flatten().flatten().for_each(|p| *p = apply_point(m, p));
            (r.moved, any) = (true, true);
        }
        for cut in r.cuts.iter_mut().filter(|x| ids.contains(&x.part)) {
            *cut = cut.moved(m)?;
            (r.moved, any) = (true, true);
        }
    }
    Ok(if any { with_records(c, &recs) } else { c.clone() })
}

/// The companion with these window records. One without a rooms record gets one.
pub(super) fn with_records(c: &Arc<Companion>, recs: &[CanopyRecord]) -> Arc<Companion> {
    let e = c.rooms.as_ref().map_or_else(|| RoomsEntry { next: 1.0, ..RoomsEntry::default() }, |e| (**e).clone());
    let extra = with_canopy_records(e.extra.clone(), recs);
    Arc::new(Companion { rooms: Some(Arc::new(RoomsEntry { extra, ..e })), ..(**c).clone() })
}

/// The window records that a clip of the parts `ids` takes along, as a rooms record without rooms. None when no window or window's hole is among them.
pub(crate) fn windows_alone(c: &Companion, ids: &[PartId]) -> Option<Arc<RoomsEntry>> {
    let mut recs = canopy_records(c.rooms.as_ref()?);
    recs.retain(|r| ids.contains(&r.window) || r.cuts.iter().any(|x| ids.contains(&x.part)));
    let e = RoomsEntry { next: 1.0, ..RoomsEntry::default() };
    (!recs.is_empty()).then(|| Arc::new(RoomsEntry { extra: with_canopy_records(None, &recs), ..e }))
}

/// The records of the windows among a paste's or a placed prop's parts, as the design they come from has them: `parts` gives each part's number there its
/// number here. A hull that comes without the window has its hole told under its own number: no window has that, so the hole is closed (canopy_follow.rs).
pub(crate) fn carry_windows(c: Arc<Companion>, from: &Companion, parts: &BTreeMap<PartId, PartId>, m: &Mat4) -> Result<Arc<Companion>, SohError> {
    let Some(theirs) = from.rooms.as_ref().map(|e| canopy_records(e)).filter(|l| !l.is_empty()) else { return Ok(c) };
    let mut recs = c.rooms.as_ref().map_or_else(Vec::new, |e| canopy_records(e));
    let had = recs.len();
    recs.retain(|r| !parts.values().any(|id| *id == r.window));
    let mut any = recs.len() != had;
    for r in theirs {
        let mut cuts = vec![];
        for x in &r.cuts {
            if let Some(part) = parts.get(&x.part) {
                cuts.push(RoomHullCut { part: *part, ..x.moved(m)? });
            }
        }
        if let Some(window) = parts.get(&r.window) {
            let source = r.source.map(|l| l.iter().map(|f| f.iter().map(|p| apply_point(m, p)).collect()).collect());
            recs.push(CanopyRecord { window: *window, skip: r.skip.and_then(|s| parts.get(&s).copied()), source, moved: true, cuts, ..r });
            any = true;
            continue;
        }
        for x in cuts {
            any = true;
            match recs.iter_mut().find(|r| r.window == x.part) {
                Some(r) => r.cuts.push(x),
                None => recs.push(CanopyRecord { window: x.part, skip: None, source: None, moved: true, cuts: vec![x], ..r.clone() }),
            }
        }
    }
    Ok(if any { with_records(&c, &recs) } else { c })
}

/// Hull parts, and rooms' inner walls, currently cut by `windows` or intersecting their closed solids.
pub fn hulls_affected_by_canopies(w: &Work, windows: &[PartId]) -> Vec<PartId> {
    if windows.is_empty() {
        return vec![];
    }
    let recs = canopy_records(&w.rooms());
    let mut out = vec![];
    for &win in windows {
        let mut skip = None;
        let mut cutter_bounds = None;
        if let Some(rec) = recs.iter().find(|r| r.window == win) {
            skip = rec.skip;
            for c in &rec.cuts {
                if !out.contains(&c.part) {
                    out.push(c.part);
                }
            }
            if let Some(solid) = canopy_cutter_solid(w.design(), w.companion(), rec) {
                cutter_bounds = mesh_bounds(&solid);
            }
        }
        if let Some(sb) = cutter_bounds {
            for p in w.design().parts.iter().filter(|p| p.id != win && Some(p.id) != skip) {
                if out.contains(&p.id) {
                    continue;
                }
                if p.ty != HULL && p.ty != MESH {
                    continue;
                }
                let Some(hb) = part_bounds(p) else { continue };
                if !meets(&hb, &sb) {
                    continue;
                }
                if p.ty == HULL || super::room_hull::is_inner_wall(&w.rooms(), w.design(), p.id) {
                    out.push(p.id);
                }
            }
        }
    }
    out
}

/// Moved `Hull` parts and inner walls whose canopy cutouts need healing before the move and re-cutting after.
pub fn moved_hull_parts_needing_sync(before: &Arc<RoomsEntry>, c_after: &Arc<crate::companion::Companion>, d_after: &Design, ids: &[PartId]) -> Vec<PartId> {
    let moved_hulls: Vec<PartId> = ids.iter().copied().filter(|id| d_after.parts.held(*id).is_some_and(|p| p.ty == HULL) || super::room_hull::is_inner_wall(before, d_after, *id)).collect();
    if moved_hulls.is_empty() {
        return vec![];
    }
    let mut out = vec![];
    let recs = canopy_records(before);
    for rec in &recs {
        for c in &rec.cuts {
            if moved_hulls.contains(&c.part) && !out.contains(&c.part) {
                out.push(c.part);
            }
        }
        let Some(solid) = canopy_cutter_solid(d_after, c_after, rec) else { continue };
        let Some(sb) = mesh_bounds(&solid) else { continue };
        for &id in &moved_hulls {
            if out.contains(&id) || rec.skip == Some(id) {
                continue;
            }
            if let Some(hb) = d_after.parts.held(id).and_then(|p| part_bounds(p)) {
                if meets(&hb, &sb) {
                    out.push(id);
                }
            }
        }
    }
    out
}

/// Tracked rooms whose bounds meet any of `windows` (using each canopy's cutter solid bounds when tracked).
pub fn rooms_near_canopies(w: &Work, windows: &[PartId]) -> Vec<Text> {
    if windows.is_empty() {
        return vec![];
    }
    let recs = canopy_records(&w.rooms());
    let boxes: Vec<Bounds> = windows
        .iter()
        .filter_map(|id| {
            if let Some(rec) = recs.iter().find(|r| r.window == *id) {
                if let Some(b) = canopy_cutter_solid(w.design(), w.companion(), rec).and_then(|m| mesh_bounds(&m)) {
                    return Some(b);
                }
            }
            w.design().parts.held(*id).and_then(|p| part_bounds(p))
        })
        .collect();
    if boxes.is_empty() {
        return vec![];
    }
    let mut out = vec![];
    for (k, r) in w.rooms().rooms.iter() {
        if let Some(rb) = room_bounds(Some(w.design()), r) {
            if boxes.iter().any(|b| meets(&rb, b)) {
                out.push(k.clone());
            }
        }
    }
    out
}

/// Drawn rooms with a shaft from a window out to one of these hulls (window_reveal.rs): it is made again with the hull.
pub(super) fn rooms_with_shafts(w: &Work, hulls: &[PartId]) -> Vec<Text> {
    let windows: Vec<PartId> = canopy_records(&w.rooms()).iter().filter(|r| r.cuts.iter().any(|c| hulls.contains(&c.part))).map(|r| r.window).collect();
    let has = |k: &Text| w.rooms().rooms.get(k).is_some_and(|r| r.parts.iter().any(|p| p.job == OwnedJob::Lining && p.key == *super::make::WINDOW_SHAFTS));
    rooms_near_canopies(w, &windows).into_iter().filter(has).collect()
}

/// Heals all hull cutouts owned by `window`, removes its canopy record, and remakes overlapping rooms.
/// Pass `extra_rooms` when `window` has already been removed from `w.design()` so previously overlapping rooms are still remade.
pub fn heal_canopy_cuts(w: &mut Work, window: PartId, extra_rooms: &[Text]) -> Result<Vec<Text>, SohError> {
    let recs = canopy_records(&w.rooms());
    let Some(pos) = recs.iter().position(|r| r.window == window) else { return Ok(vec![]) };
    let parts: Vec<PartId> = recs[pos].cuts.iter().map(|c| c.part).collect();
    let mut rooms = rooms_near_canopies(w, &[window]);
    for k in extra_rooms {
        if !rooms.contains(k) {
            rooms.push(k.clone());
        }
    }
    // Remove record first (after copying its cuts so sync_hull_parts still heals them!).
    // Close cuts on affected hulls, then drop the record and re-sync remaining cuts.
    let mut recut_links = vec![];
    for &part in &parts {
        for k in super::cuts::close_link_holes(w, part)? {
            if !recut_links.contains(&k) {
                recut_links.push(k);
            }
        }
        let _ = close_canopy_cuts_in(w, part)?;
    }
    let mut remaining = canopy_records(&w.rooms());
    remaining.retain(|r| r.window != window);
    write_canopy_records(w, &remaining);
    if !parts.is_empty() {
        for k in sync_hull_parts(w, &parts, &[])? {
            if !recut_links.contains(&k) {
                recut_links.push(k);
            }
        }
    }
    if !rooms.is_empty() {
        remake(w, &Remake { rooms: rooms.clone(), quiet: rooms, ..Remake::default() })?;
    }
    Ok(recut_links)
}

/// Heals any canopy cuts left behind by deleted canopy Window parts and removes their stale records.
pub fn sync_deleted_canopies(w: &mut Work) -> Result<Vec<Text>, SohError> {
    let recs = canopy_records(&w.rooms());
    let dead: Vec<PartId> = recs
        .iter()
        .filter(|r| !w.design().parts.held(r.window).is_some_and(|p| p.ty == WINDOW))
        .map(|r| r.window)
        .collect();
    let mut recut_links = vec![];
    for win in dead {
        for k in heal_canopy_cuts(w, win, &[])? {
            if !recut_links.contains(&k) {
                recut_links.push(k);
            }
        }
    }
    Ok(recut_links)
}

// ------------------------------------------------------------------ cutting room walls around canopies

/// Slices a closed mesh `m` (in room coordinates) by plane `f`, returning closed 2D cross-section loops.
fn mesh_section(m: &Mesh, f: &Flat) -> Vec<Vec<Vec2>> {
    let mut welder = Welder::new();
    let mut at: Vec<Vec3> = vec![];
    let mut tris: Vec<[u32; 3]> = vec![];
    for t in mesh_tris(m).filter(|t| !tri_collapsed(t)) {
        let ids = t.map(|p| {
            let i = welder.id(&p);
            if i as usize == at.len() {
                at.push(p);
            }
            i
        });
        tris.push(ids);
    }
    let over: Vec<f64> = at.iter().map(|p| dot(&sub(p, &f.o), &f.n)).collect();
    let above = |i: u32| over[i as usize] >= 0.0;
    let mut joins: BTreeMap<(u32, u32), Vec<(u32, u32)>> = BTreeMap::new();
    for t in &tris {
        let cut: Vec<(u32, u32)> = (0..3)
            .map(|k| (t[k], t[(k + 1) % 3]))
            .filter(|(a, b)| above(*a) != above(*b))
            .map(|(a, b)| (a.min(b), a.max(b)))
            .collect();
        if let [a, b] = cut[..] {
            joins.entry(a).or_default().push(b);
            joins.entry(b).or_default().push(a);
        }
    }
    let place = |(a, b): (u32, u32)| {
        let t = over[a as usize] / (over[a as usize] - over[b as usize]);
        f.flat(&lerp(&at[a as usize], &at[b as usize], t))
    };
    let mut out = vec![];
    while let Some(first) = joins.iter().find(|x| !x.1.is_empty()).map(|x| *x.0) {
        let (mut cur, mut ring) = (first, vec![]);
        while let Some(next) = joins.get_mut(&cur).and_then(Vec::pop) {
            ring.push(place(cur));
            if let Some(l) = joins.get_mut(&next) {
                if let Some(i) = l.iter().position(|x| *x == cur) {
                    l.remove(i);
                }
            }
            cur = next;
        }
        if ring.len() >= 3 {
            out.push(ring);
        }
    }
    out
}

/// Cuts a room's plain surfaces (`s`, in the room's frame) where any active closed canopy Window solid intersects them.
pub(super) fn cut_surfaces_around_canopies(w: &Work, r: &RoomRecord, s: &Surfaces) -> Result<Surfaces, SohError> {
    let recs = canopy_records(&w.rooms());
    if recs.is_empty() {
        return Ok(s.clone());
    }
    let Some(rb) = room_bounds(Some(w.design()), r) else { return Ok(s.clone()) };
    let to_room = invert_affine(&r.frame)?;
    let mut solids: Vec<Arc<Mesh>> = vec![];
    for rec in &recs {
        let Some(solid) = canopy_cutter_solid(w.design(), w.companion(), rec) else { continue };
        let Some(sb) = mesh_bounds(&solid) else { continue };
        if !meets(&rb, &sb) {
            continue;
        }
        solids.push(transform_faces(&solid, &to_room)?);
    }
    if solids.is_empty() {
        return Ok(s.clone());
    }
    let sets: std::cell::RefCell<Vec<usize>> = std::cell::RefCell::new(vec![]);
    cut_flat(
        s,
        &|f| {
            let mut rings = vec![];
            let mut which = vec![];
            for (idx, m) in solids.iter().enumerate() {
                for ring in mesh_section(m, f) {
                    which.push(idx);
                    rings.push(ring);
                }
            }
            *sets.borrow_mut() = which;
            rings
        },
        &|_, over| {
            let which = sets.borrow();
            let mut parity: HashMap<usize, bool> = HashMap::new();
            for &i in over {
                *parity.entry(which[i as usize]).or_default() ^= true;
            }
            // Keep surface only where it lies outside every canopy solid (even parity for all).
            parity.values().all(|inside| !*inside)
        },
    )
}

/// Registers `window_id` in `canopyCuts`, carves open openings in intersecting closed Hull parts,
/// projects the window's glass mesh (`Flush` or `Canopy`), and cuts intersecting room surfaces.
fn cut_canopy_into_hulls(
    w: &mut Work,
    window_id: PartId,
    skip: Option<PartId>,
    style: CanopyStyle,
    source: Option<Vec<Vec<Vec3>>>,
    explicit_opacity: Option<f64>,
) -> Result<(), SohError> {
    let raw_faces = w.design().parts.held(window_id).and_then(|p| part_faces(p)).cloned();
    let source = source.or_else(|| drawn_shape(w.companion(), window_id).map(|m| mesh_to_source_polys(&m)));
    let is_closed = source.is_some();
    if is_closed {
        let mut recs = canopy_records(&w.rooms());
        recs.retain(|r| r.window != window_id);
        recs.push(CanopyRecord { window: window_id, skip, style, older: false, moved: false, source, glass_hash: None, cuts: vec![] });
        write_canopy_records(w, &recs);

        let hull_parts = hulls_affected_by_canopies(w, &[window_id]);
        if !hull_parts.is_empty() {
            let recut_links = sync_hull_parts(w, &hull_parts, &[])?;
            if !recut_links.is_empty() {
                super::cuts::cut_again(w, recut_links)?;
            }
        } else if let Some(faces) = raw_faces.as_ref() {
            if !any_vertex_inside_hull(w.design(), faces, skip) {
                w.note("This canopy window is outside all closed hulls, so no hull opening was cut.");
            }
        }
        project_canopy_glass(w, window_id, explicit_opacity, true, None)?;
        let rooms = rooms_near_canopies(w, &[window_id]);
        if !rooms.is_empty() {
            remake(w, &Remake { rooms: rooms.clone(), quiet: rooms, ..Remake::default() })?;
        }
    } else if let Some(faces) = raw_faces.as_ref() {
        if !any_vertex_inside_hull(w.design(), faces, skip) {
            w.note("This canopy is an open shell with no vertex inside a hull (outside-hull), so no hull opening was cut.");
        } else {
            w.note("This canopy is an open shell, so no hull opening was cut; close its mesh to carve intersecting hulls automatically.");
        }
    } else {
        w.note("This canopy window has no faces, so no hull opening was cut.");
    }
    Ok(())
}

// ------------------------------------------------------------------ Op implementation

impl Op for MakeWindowFromPart {
    fn label(&self) -> String {
        "Make Window".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let Some(src) = before.design().parts.held(self.part).cloned() else {
            return Err(refuse(&format!("can't make part {} into a window: there is no such part", self.part)));
        };
        if !matches!(src.ty, HULL | MESH) {
            return Err(refuse(&format!("can't make part {} into a window: only Hull or Mesh parts can become a 3D window", self.part)));
        }
        let Some(initial_faces) = part_faces(&src).cloned() else {
            return Err(refuse(&format!("can't make part {} into a window: the part has no faces", self.part)));
        };
        if initial_faces.faces() == 0 {
            return Err(refuse(&format!("can't make part {} into a window: the part has no faces", self.part)));
        }

        let mut w = Work::begin(before)?;
        let keep_source = self.opts.keep_source == Some(true);
        let raw_faces = if keep_source {
            initial_faces
        } else {
            // Heal any link, canopy, or room holes in the source part BEFORE cloning its faces
            // so prior cutouts aren't baked into `glass_faces`.
            let _ = super::cuts::close_link_holes(&mut w, self.part)?;
            let _ = close_canopy_cuts_in(&mut w, self.part)?;
            let _ = super::room_hull::close_room_cuts_in(&mut w, self.part)?;
            w.design()
                .parts
                .held(self.part)
                .and_then(|p| part_faces(p))
                .cloned()
                .unwrap_or(initial_faces)
        };

        let wb = box_of(raw_faces.shape.pos.view().iter());
        let group = match &self.opts.room {
            Some(rref) => resolve_room_group(&w, rref)?,
            None => match nearest_room(&w, wb.as_ref()) {
                Some((_, r)) => room_part_group(w.design(), &r),
                None => group_text(&src),
            },
        };

        let glass_faces = apply_glass_opacity(&raw_faces, self.opts.opacity)?;
        let new_opts = NewPartOptions { group: (!group.is_empty()).then_some(group.clone()), ..NewPartOptions::default() };
        let built = new_part(w.design(), &TypeOrName::Type(f64::from(WINDOW)), &PartGeometry::Faces { faces: glass_faces.clone() }, None, &new_opts)?;

        let old_form = crate::companion::drawings::drawing_of(w.companion(), self.part).and_then(|d| match d.here() {
            crate::companion::drawings::Drawing::Form(f) => Some(f),
            _ => None,
        });

        let window_id = if keep_source {
            let id = w.add(&built)?;
            if let Some(form) = old_form {
                let with_form = crate::companion::drawings::with_drawing(w.companion(), id, Some(crate::companion::drawings::Drawing::Form(form)))?;
                w.change_companion(|c| *c = (*with_form).clone());
            }
            id
        } else {
            let mut replaced = built.with_body(built.body.clone());
            replaced.id = self.part;
            if !group.is_empty() {
                replaced.header.group = Some(group.encode_utf16().collect());
            }
            let next_design = replace_parts(w.design(), &[Arc::new(replaced)]);
            w.after(next_design, &ChangeEvent::parts(vec![], vec![], vec![self.part]))?;
            // Preserve Drawing::Form (so lofted canopies stay editable in Loft) and live symmetry;
            // clear Body drawings and linked-copy entries.
            let gone: crate::companion::drop::Ids = [self.part].into();
            let cleared = crate::companion::drawings::drop_drawings(w.companion(), &gone);
            let cleared = crate::companion::drawings::with_drawing(
                &cleared,
                self.part,
                old_form.map(crate::companion::drawings::Drawing::Form),
            )?;
            w.change_companion(|c| {
                let kept_sym = c.symmetry.get(&self.part).copied();
                *c = (*cleared).clone();
                if let Some(s) = kept_sym {
                    let mut sym = (*c.symmetry).clone();
                    sym.insert(self.part, s);
                    c.symmetry = Arc::new(sym);
                }
                c.links = crate::companion::drop::unlink_parts(&c.links, &gone);
            });
            self.part
        };

        let cut_hull = self.opts.cut_hull.unwrap_or(true);
        if cut_hull {
            let skip = keep_source.then_some(self.part);
            let style = self.opts.style.unwrap_or(CanopyStyle::Flush);
            let source = outward_closed(&raw_faces).map(|m| mesh_to_source_polys(&m));
            cut_canopy_into_hulls(&mut w, window_id, skip, style, source, self.opts.opacity)?;
        } else if self.opts.style == Some(CanopyStyle::Canopy) {
            w.note("A window has a style only while it cuts the hull, so the style was left out.");
        }

        Ok(w.finish(before))
    }
}

impl Op for SetCanopyWindow {
    fn label(&self) -> String {
        "Update Canopy Window".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let Some(win) = before.design().parts.held(self.part).cloned() else {
            return Err(refuse(&format!("can't update canopy window {}: there is no such part. Nothing was changed.", self.part)));
        };
        if win.ty != WINDOW {
            return Err(refuse(&format!("can't update canopy window {}: part {} is not a Window part. Nothing was changed.", self.part, self.part)));
        }
        if let Some(opacity) = self.opts.opacity {
            if !opacity.is_finite() || !(0.0..=1.0).contains(&opacity) {
                return Err(refuse(&format!("can't update canopy window {}: opacity must be a number from 0 to 1. Nothing was changed.", self.part)));
            }
        }

        let mut w = Work::begin(before)?;

        if let Some(room_opt) = &self.opts.room {
            let new_group_str = match room_opt {
                Some(rref) => resolve_room_group(&w, rref)?,
                None => String::new(),
            };
            if let Some(cur) = w.design().parts.held(self.part).cloned() {
                let new_group: Option<Arc<[u16]>> = (!new_group_str.is_empty()).then(|| new_group_str.encode_utf16().collect::<Vec<u16>>().into());
                if cur.header.group != new_group {
                    let updated_part = Arc::new(cur.with_header(crate::format::parts::PartHeader { group: new_group, ..cur.header.clone() }));
                    let next_design = replace_parts(w.design(), &[updated_part]);
                    w.after(next_design, &ChangeEvent::parts(vec![], vec![], vec![self.part]))?;
                }
            }
        }

        let was_cutting = is_canopy_window(&w.state(), self.part);
        let target_cutting = self.opts.cut_hull.unwrap_or(was_cutting);

        if self.opts.style.is_some() && !target_cutting {
            return Err(refuse(&format!("can't set the style of window {}: a window has one only while it cuts the hull. Give cutHull: true with it. Nothing was changed.", self.part)));
        }

        if was_cutting && !target_cutting {
            // Restore cutter solid before removing the record so the Window returns to its full unclipped shape.
            if !restore_canopy_source_in(&mut w, self.part)? {
                w.note(format!("The hull is closed behind window {}. The window was saved without the shape it was cut with, so it can't open the hull again. {SHAPE_LOST}", self.part));
            }
            let recut_links = heal_canopy_cuts(&mut w, self.part, &[])?;
            if !recut_links.is_empty() {
                super::cuts::cut_again(&mut w, recut_links)?;
            }
            if let Some(opacity) = self.opts.opacity {
                if let Some(faces) = w.design().parts.held(self.part).and_then(|p| part_faces(p)).cloned() {
                    let updated = apply_glass_opacity(&faces, Some(opacity))?;
                    if !Arc::ptr_eq(&updated, &faces) {
                        w.replace_faces(self.part, &updated)?;
                    }
                }
            }
        } else if !was_cutting && target_cutting {
            let style = self.opts.style.unwrap_or(CanopyStyle::Flush);
            let whole = w.design().parts.held(self.part).and_then(|p| part_faces(p)).and_then(outward_closed);
            let source = whole.map(|m| mesh_to_source_polys(&m));
            cut_canopy_into_hulls(&mut w, self.part, None, style, source, self.opts.opacity)?;
        } else if was_cutting {
            let rec = canopy_records(&w.rooms()).into_iter().find(|r| r.window == self.part);
            let lost = rec.as_ref().is_some_and(|r| canopy_cutter_solid(w.design(), w.companion(), r).is_none());
            let new_style = self.opts.style.filter(|s| !lost || rec.as_ref().is_some_and(|r| r.style != *s));
            if lost && new_style.is_some() {
                return Err(refuse(&format!("can't change the style of window {}: it was saved without the shape it was cut with. {SHAPE_LOST} Nothing was changed.", self.part)));
            }
            if let Some(new_style) = new_style {
                if rec.as_ref().is_some_and(|r| is_glass_hand_edited(w.design(), r)) {
                    w.note(format!("What was shaped by hand on window {} is gone: its glass is made anew.", self.part));
                }
                // The hole of a window from before there were styles is a pocket, which hides what is behind it: it is cut anew.
                let anew = rec.as_ref().is_some_and(|r| r.older);
                let mut recs = canopy_records(&w.rooms());
                if let Some(r) = recs.iter_mut().find(|r| r.window == self.part) {
                    (r.style, r.older) = (new_style, false);
                }
                write_canopy_records(&mut w, &recs);
                if anew {
                    let hulls = hulls_affected_by_canopies(&w, &[self.part]);
                    let links = sync_hull_parts(&mut w, &hulls, &[])?;
                    if !links.is_empty() {
                        super::cuts::cut_again(&mut w, links)?;
                    }
                }
                project_canopy_glass(&mut w, self.part, self.opts.opacity, true, None)?;
            } else if let Some(opacity) = self.opts.opacity {
                let hand_edited = rec.as_ref().is_some_and(|r| is_glass_hand_edited(w.design(), r));
                // One that was never made flush or raised stays as it is: this changes no shape.
                if hand_edited || lost || rec.as_ref().is_some_and(|r| r.older) {
                    if let Some(faces) = w.design().parts.held(self.part).and_then(|p| part_faces(p)).cloned() {
                        let updated = apply_glass_opacity(&faces, Some(opacity))?;
                        if !Arc::ptr_eq(&updated, &faces) {
                            w.replace_faces(self.part, &updated)?;
                        }
                    }
                } else {
                    project_canopy_glass(&mut w, self.part, Some(opacity), false, None)?;
                }
            }
        } else if let Some(opacity) = self.opts.opacity {
            if let Some(faces) = w.design().parts.held(self.part).and_then(|p| part_faces(p)).cloned() {
                let updated = apply_glass_opacity(&faces, Some(opacity))?;
                if !Arc::ptr_eq(&updated, &faces) {
                    w.replace_faces(self.part, &updated)?;
                }
            }
        }

        Ok(w.finish(before))
    }
}

fn given<'v>(o: &'v Map, k: &str) -> Option<&'v Value> {
    o.get(k).filter(|v| !matches!(v, Value::Null | Value::Undef))
}

fn parse_style(v: Option<&Value>, place: &str) -> Result<Option<CanopyStyle>, SohError> {
    match v {
        None => Ok(None),
        Some(Value::Str(s)) => match CanopyStyle::from_name(s) {
            Some(st) => Ok(Some(st)),
            None => Err(SohError::new(format!("{place}: style must be 'flush' or 'canopy', got \"{s}\""))),
        },
        other => Err(SohError::new(format!("{place}: style must be 'flush' or 'canopy', got {}", json_text(other)))),
    }
}

impl FromValue for MakeWindowOptions {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        check_options(Some(v), &["room", "opacity", "cutHull", "keepSource", "style"], "the options", place, &[], None)?;
        let Value::Obj(o) = v else {
            return Ok(MakeWindowOptions::default());
        };
        let room = given(o, "room").map(|r| RoomRef::from_value(r, &format!("{place}: room"))).transpose()?;
        let opacity = match given(o, "opacity") {
            None => None,
            Some(Value::Num(x)) if x.is_finite() && (0.0..=1.0).contains(x) => Some(*x),
            v => return Err(SohError::new(format!("{place}: opacity must be a number from 0 to 1, got {}", json_text(v)))),
        };
        let cut_hull = match given(o, "cutHull") {
            None => None,
            Some(Value::Bool(b)) => Some(*b),
            v => return Err(SohError::new(format!("{place}: cutHull must be true or false, got {}", json_text(v)))),
        };
        let keep_source = match given(o, "keepSource") {
            None => None,
            Some(Value::Bool(b)) => Some(*b),
            v => return Err(SohError::new(format!("{place}: keepSource must be true or false, got {}", json_text(v)))),
        };
        let style = parse_style(given(o, "style"), place)?;
        Ok(MakeWindowOptions { room, opacity, cut_hull, keep_source, style })
    }
}

impl FromValue for SetCanopyWindowOptions {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        check_options(Some(v), &["room", "opacity", "cutHull", "style"], "the options", place, &[], None)?;
        let Value::Obj(o) = v else {
            return Ok(SetCanopyWindowOptions::default());
        };
        let room = match o.get("room") {
            None | Some(Value::Undef) => None,
            Some(Value::Null) => Some(None),
            Some(val) => Some(Some(RoomRef::from_value(val, &format!("{place}: room"))?)),
        };
        let opacity = match given(o, "opacity") {
            None => None,
            Some(Value::Num(x)) if x.is_finite() && (0.0..=1.0).contains(x) => Some(*x),
            v => return Err(SohError::new(format!("{place}: opacity must be a number from 0 to 1, got {}", json_text(v)))),
        };
        let cut_hull = match given(o, "cutHull") {
            None => None,
            Some(Value::Bool(b)) => Some(*b),
            v => return Err(SohError::new(format!("{place}: cutHull must be true or false, got {}", json_text(v)))),
        };
        let style = parse_style(given(o, "style"), place)?;
        Ok(SetCanopyWindowOptions { cut_hull, opacity, room, style })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::hull::kernel::signed_volume;
    use crate::build::shapes::faces_from_polygons;
    use crate::companion::empty_companion;
    use crate::format::build::box_faces;
    use crate::format::design::DesignType;
    use crate::format::new_design::new_design;
    use crate::interior::make::{MakeRoom, RoomOpts, RoomShape, StarterShape};
    use crate::interior::shape::Starter;
    use crate::model::commands::DeletePart;
    use crate::model::edit::{run, Edit};
    use crate::model::mat4::translation;

    fn add_box(s: &State, ty: u8, min: Vec3, max: Vec3) -> (State, PartId) {
        let faces = box_faces(&min, &max);
        let part = new_part(s.design(), &TypeOrName::Type(f64::from(ty)), &PartGeometry::Faces { faces }, None, &NewPartOptions::default()).unwrap();
        let mut w = Work::begin(s).unwrap();
        let id = w.add(&part).unwrap();
        (w.state(), id)
    }

    fn base_state_with_hull_and_room() -> (State, PartId) {
        let s0 = State::new(new_design(DesignType::Spacecraft, None).unwrap(), empty_companion());
        let (s1, hull_id) = add_box(&s0, HULL, [-20.0, -20.0, -4.0], [20.0, 20.0, 12.0]);
        let room_op = MakeRoom {
            shape: RoomShape::Starter(StarterShape { kind: Starter::Box, size: [12.0, 12.0, 8.0], frame: Some(translation(&[0.0, 0.0, 0.0])) }),
            opts: RoomOpts { name: Some("Cockpit".into()), ..RoomOpts::default() },
        };
        let s2 = run(&Edit::internal(Arc::new(room_op)), &s1, &mut Cx::default()).unwrap().state;
        (s2, hull_id)
    }

    #[test]
    fn canopy_converts_assigns_group_opacity_and_cuts_hull() {
        let (s0, hull_id) = base_state_with_hull_and_room();
        let hull_before = list_mesh(s0.design().parts.held(hull_id).unwrap()).unwrap().clone();
        let vol_before = signed_volume(&hull_before);

        // A 3D canopy protruding through the hull roof above the cockpit.
        let (s1, canopy_id) = add_box(&s0, MESH, [-4.0, -4.0, 6.0], [4.0, 4.0, 15.0]);
        let done = run(
            &Edit::internal(Arc::new(MakeWindowFromPart { part: canopy_id, opts: MakeWindowOptions::default() })),
            &s1,
            &mut Cx::default(),
        )
        .unwrap();

        let win = done.state.design().parts.held(canopy_id).unwrap();
        assert_eq!(win.ty, WINDOW);
        assert_eq!(group_text(win), "Cockpit");
        let wm = list_mesh(win).unwrap();
        for f in 0..wm.faces() {
            let attr = decode_face_attr(wm.attr(f)).unwrap();
            assert!((attr.opacity.unwrap() - WINDOW_OPACITY as f32).abs() < 1e-4);
        }

        let hull_after = list_mesh(done.state.design().parts.held(hull_id).unwrap()).unwrap();
        assert!(!open_edges(hull_after).is_empty(), "expected open hull cutout edges instead of closed pocket cap");
        assert!(has_canopy_cuts_in(&done.state, hull_id));
        let win_box = mesh_bounds(wm).unwrap();
        assert!(win_box.max[2] <= 12.01, "expected flush cutout glass to stay on hull roof, got max z {}", win_box.max[2]);
        let _ = vol_before;
    }

    #[test]
    fn canopy_move_and_delete_heal_hull() {
        let (s0, hull_id) = base_state_with_hull_and_room();
        let hull_orig = list_mesh(s0.design().parts.held(hull_id).unwrap()).unwrap().clone();
        let orig_faces = hull_orig.faces();
        let orig_vol = signed_volume(&hull_orig);

        let (s1, canopy_id) = add_box(&s0, MESH, [-3.0, -3.0, 6.0], [3.0, 3.0, 15.0]);
        let s2 = run(
            &Edit::internal(Arc::new(MakeWindowFromPart { part: canopy_id, opts: MakeWindowOptions::default() })),
            &s1,
            &mut Cx::default(),
        )
        .unwrap()
        .state;
        assert!(has_canopy_cuts_in(&s2, hull_id));

        // Moving canopy far outside the hull via moved_with_holes heals the hull cleanly.
        let moved = super::super::cuts::moved_with_holes(&s2, &[canopy_id], &translation(&[100.0, 0.0, 0.0]))
            .unwrap()
            .expect("moving canopy should trigger cut healing");
        let (moved_design, ..) = moved.of_the_parts();
        let hull_healed = list_mesh(moved_design.parts.held(hull_id).unwrap()).unwrap();
        assert_eq!(hull_healed.faces(), orig_faces);
        assert!((signed_volume(hull_healed) - orig_vol).abs() < 1e-4);

        // Deleting canopy automatically heals the hull via `deleted_with_its_own`, restoring exact pre-cut geometry.
        let s3 = run(&Edit::internal(Arc::new(DeletePart { id: canopy_id })), &s2, &mut Cx::default()).unwrap().state;
        let hull_after_del = list_mesh(s3.design().parts.held(hull_id).unwrap()).unwrap();
        assert_eq!(hull_after_del.faces(), orig_faces);
        assert!((signed_volume(hull_after_del) - orig_vol).abs() < 1e-4);
        assert!(!has_canopy_cuts_in(&s3, hull_id));
        assert!(!is_canopy_window(&s3, canopy_id));
    }

    #[test]
    fn open_shell_outside_hull_emits_warning_and_keep_source_preserves_original() {
        let (s0, hull_id) = base_state_with_hull_and_room();
        // Open single quad outside the hull.
        let quad = faces_from_polygons(&[vec![[50.0, 0.0, 0.0], [54.0, 0.0, 0.0], [54.0, 4.0, 0.0], [50.0, 4.0, 0.0]]], Some("open canopy")).unwrap();
        let part = new_part(s0.design(), &TypeOrName::Type(f64::from(MESH)), &PartGeometry::Faces { faces: quad }, None, &NewPartOptions::default()).unwrap();
        let mut w = Work::begin(&s0).unwrap();
        let open_id = w.add(&part).unwrap();
        let s1 = w.state();

        let done = run(
            &Edit::internal(Arc::new(MakeWindowFromPart {
                part: open_id,
                opts: MakeWindowOptions { keep_source: Some(true), opacity: Some(0.4), ..MakeWindowOptions::default() },
            })),
            &s1,
            &mut Cx::default(),
        )
        .unwrap();
        assert!(done.told.notes.iter().any(|n| n.contains("outside-hull")));
        assert_eq!(done.state.design().parts.held(open_id).unwrap().ty, MESH);
        assert!(!has_canopy_cuts_in(&done.state, hull_id));
    }

    #[test]
    fn set_canopy_window_toggles_hull_cut_opacity_and_room() {
        let (s0, hull_id) = base_state_with_hull_and_room();
        // Add a second room so we can reassign the window to it.
        let room2_op = MakeRoom {
            shape: RoomShape::Starter(StarterShape { kind: Starter::Box, size: [10.0, 10.0, 8.0], frame: Some(translation(&[0.0, -14.0, 0.0])) }),
            opts: RoomOpts { name: Some("Lounge".into()), ..RoomOpts::default() },
        };
        let s0 = run(&Edit::internal(Arc::new(room2_op)), &s0, &mut Cx::default()).unwrap().state;

        let hull_orig = list_mesh(s0.design().parts.held(hull_id).unwrap()).unwrap().clone();
        let orig_faces = hull_orig.faces();
        let orig_vol = signed_volume(&hull_orig);

        let (s1, canopy_id) = add_box(&s0, MESH, [-3.0, -3.0, 6.0], [3.0, 3.0, 15.0]);
        let s2 = run(
            &Edit::internal(Arc::new(MakeWindowFromPart { part: canopy_id, opts: MakeWindowOptions::default() })),
            &s1,
            &mut Cx::default(),
        )
        .unwrap()
        .state;
        assert!(has_canopy_cuts_in(&s2, hull_id));
        assert!(is_canopy_window(&s2, canopy_id));
        let cut_open_count = open_edges(list_mesh(s2.design().parts.held(hull_id).unwrap()).unwrap()).len();
        assert!(cut_open_count > 0, "expected open cutout edges on cut hull");

        // Toggle cut_hull: false -> heals Hull back to exact original face count & volume while keeping the Window part.
        let s3 = run(
            &Edit::internal(Arc::new(SetCanopyWindow {
                part: canopy_id,
                opts: SetCanopyWindowOptions { cut_hull: Some(false), ..SetCanopyWindowOptions::default() },
            })),
            &s2,
            &mut Cx::default(),
        )
        .unwrap()
        .state;
        assert_eq!(s3.design().parts.held(canopy_id).unwrap().ty, WINDOW);
        assert!(!is_canopy_window(&s3, canopy_id));
        assert!(!has_canopy_cuts_in(&s3, hull_id));
        let hull_healed = list_mesh(s3.design().parts.held(hull_id).unwrap()).unwrap();
        assert_eq!(hull_healed.faces(), orig_faces);
        assert!((signed_volume(hull_healed) - orig_vol).abs() < 1e-4);

        // Toggle cut_hull: true -> re-carves the Hull cleanly.
        let s4 = run(
            &Edit::internal(Arc::new(SetCanopyWindow {
                part: canopy_id,
                opts: SetCanopyWindowOptions { cut_hull: Some(true), ..SetCanopyWindowOptions::default() },
            })),
            &s3,
            &mut Cx::default(),
        )
        .unwrap()
        .state;
        assert!(is_canopy_window(&s4, canopy_id));
        assert!(has_canopy_cuts_in(&s4, hull_id));
        assert_eq!(open_edges(list_mesh(s4.design().parts.held(hull_id).unwrap()).unwrap()).len(), cut_open_count);

        // Update opacity + room (Some(room_ref)) while leaving cut_hull omitted.
        let s5 = run(
            &Edit::internal(Arc::new(SetCanopyWindow {
                part: canopy_id,
                opts: SetCanopyWindowOptions {
                    cut_hull: None,
                    opacity: Some(0.55),
                    room: Some(Some(RoomRef::Key("Lounge".into()))),
                    style: None,
                },
            })),
            &s4,
            &mut Cx::default(),
        )
        .unwrap()
        .state;
        let win5 = s5.design().parts.held(canopy_id).unwrap();
        assert_eq!(group_text(win5), "Lounge");
        let wm5 = list_mesh(win5).unwrap();
        for f in 0..wm5.faces() {
            let attr = decode_face_attr(wm5.attr(f)).unwrap();
            assert!((attr.opacity.unwrap() - 0.55_f32).abs() < 1e-4);
        }
        assert!(is_canopy_window(&s5, canopy_id));

        // Omitted room leaves group untouched; explicit None clears group to "".
        let s6 = run(
            &Edit::internal(Arc::new(SetCanopyWindow {
                part: canopy_id,
                opts: SetCanopyWindowOptions { opacity: Some(0.3), room: None, cut_hull: None, style: None },
            })),
            &s5,
            &mut Cx::default(),
        )
        .unwrap()
        .state;
        assert_eq!(group_text(s6.design().parts.held(canopy_id).unwrap()), "Lounge");

        let s7 = run(
            &Edit::internal(Arc::new(SetCanopyWindow {
                part: canopy_id,
                opts: SetCanopyWindowOptions { room: Some(None), ..SetCanopyWindowOptions::default() },
            })),
            &s6,
            &mut Cx::default(),
        )
        .unwrap()
        .state;
        assert_eq!(group_text(s7.design().parts.held(canopy_id).unwrap()), "");

        // Refuses non-Window parts cleanly.
        let err = run(
            &Edit::internal(Arc::new(SetCanopyWindow {
                part: hull_id,
                opts: SetCanopyWindowOptions { opacity: Some(0.2), ..SetCanopyWindowOptions::default() },
            })),
            &s7,
            &mut Cx::default(),
        )
        .err()
        .expect("should refuse non-Window part");
        assert!(err.message.contains("not a Window part"));
    }

    fn box_form(min: Vec3, max: Vec3) -> crate::companion::drawings::FormDrawing {
        use crate::companion::drawings::{FormDrawing, FormEnds, FormSection};
        use crate::companion::Axis;
        use crate::model::mat4::identity;
        FormDrawing {
            axis: Axis::Y,
            frame: identity(),
            corners: vec!["c1".into(), "c2".into(), "c3".into(), "c4".into()],
            half: false,
            smooth: false,
            ends: FormEnds::Both,
            holes: vec![],
            steps: vec![],
            print: Default::default(),
            extra: None,
            sections: vec![
                FormSection {
                    id: "s1".into(),
                    at: min[1],
                    radii: vec![0.0; 4],
                    places: vec![[min[0], min[1], min[2]], [max[0], min[1], min[2]], [max[0], min[1], max[2]], [min[0], min[1], max[2]]],
                    extra: None,
                },
                FormSection {
                    id: "s2".into(),
                    at: max[1],
                    radii: vec![0.0; 4],
                    places: vec![[min[0], max[1], min[2]], [max[0], max[1], min[2]], [max[0], max[1], max[2]], [min[0], max[1], max[2]]],
                    extra: None,
                },
            ],
        }
    }

    #[test]
    fn flush_cutout_punches_open_hull_hole_and_projects_flush_glass() {
        let (s0, hull_id) = base_state_with_hull_and_room();
        // Oversized cutter sticking out past both the hull roof (z=12) and bow (y=20).
        let (s1, cutter_id) = add_box(&s0, MESH, [-4.0, 10.0, 6.0], [4.0, 28.0, 18.0]);
        let s2 = run(
            &Edit::internal(Arc::new(MakeWindowFromPart {
                part: cutter_id,
                opts: MakeWindowOptions { style: Some(CanopyStyle::Flush), ..MakeWindowOptions::default() },
            })),
            &s1,
            &mut Cx::default(),
        )
        .unwrap()
        .state;

        let hull_after = list_mesh(s2.design().parts.held(hull_id).unwrap()).unwrap();
        assert!(!open_edges(hull_after).is_empty(), "hull must have open edges around flush window cutout");
        for f in 0..hull_after.faces() {
            let mut mid = [0.0; 3];
            let mut n = 0.0;
            for t in mesh_tris(hull_after).skip(hull_after.tris(f).start as usize).take(hull_after.tris(f).len()) {
                for p in &t {
                    mid[0] += p[0];
                    mid[1] += p[1];
                    mid[2] += p[2];
                    n += 1.0;
                }
            }
            if n > 0.0 {
                mid = [mid[0] / n, mid[1] / n, mid[2] / n];
                let inside = mid[0] > -3.99 && mid[0] < 3.99 && mid[1] > 10.01 && mid[1] < 27.99 && mid[2] > 6.01 && mid[2] < 17.99;
                assert!(!inside, "found opaque hull face capping inside cutter at {:?}", mid);
            }
        }

        let wm = list_mesh(s2.design().parts.held(cutter_id).unwrap()).unwrap();
        let wb = mesh_bounds(wm).unwrap();
        assert!(wb.max[1] <= 20.01, "flush glass must not protrude past hull bow (max y={})", wb.max[1]);
        assert!(wb.max[2] <= 12.01, "flush glass must not protrude above hull roof (max z={})", wb.max[2]);
        assert!(wm.faces() >= 4, "expected two-sided projected glass faces");
        // Verify two-sided: at least one face pointing +Z and one pointing -Z.
        let mut has_pos_z = false;
        let mut has_neg_z = false;
        for t in mesh_tris(wm) {
            let n = tri_normal(&t);
            if n[2] > 0.9 {
                has_pos_z = true;
            }
            if n[2] < -0.9 {
                has_neg_z = true;
            }
        }
        assert!(has_pos_z && has_neg_z, "expected both outward and inward glass faces");
    }

    #[test]
    fn raised_canopy_clips_buried_half_and_punches_open_hull_hole() {
        let (s0, hull_id) = base_state_with_hull_and_room();
        let (s1, cutter_id) = add_box(&s0, MESH, [-4.0, -4.0, 6.0], [4.0, 4.0, 16.0]);
        let s2 = run(
            &Edit::internal(Arc::new(MakeWindowFromPart {
                part: cutter_id,
                opts: MakeWindowOptions { style: Some(CanopyStyle::Canopy), ..MakeWindowOptions::default() },
            })),
            &s1,
            &mut Cx::default(),
        )
        .unwrap()
        .state;

        let hull_after = list_mesh(s2.design().parts.held(hull_id).unwrap()).unwrap();
        assert!(!open_edges(hull_after).is_empty(), "hull must have open cutout edges under raised canopy");

        let wm = list_mesh(s2.design().parts.held(cutter_id).unwrap()).unwrap();
        let wb = mesh_bounds(wm).unwrap();
        assert!(wb.min[2] >= 12.0 - GLASS_THICK_FT - 0.02, "buried canopy bottom should be clipped at hull roof (min z={})", wb.min[2]);
        assert!(wb.max[2] >= 15.95, "raised canopy dome top should stay intact (max z={})", wb.max[2]);
    }

    #[test]
    fn style_toggle_and_cut_hull_off_are_reversible_for_loft_and_non_loft() {
        use crate::build::hull::forms::{form_state, AddForm, FormState, NewFormOpts};
        let (s0, hull_id) = base_state_with_hull_and_room();
        let hull_orig = list_mesh(s0.design().parts.held(hull_id).unwrap()).unwrap().clone();
        let orig_faces = hull_orig.faces();
        let orig_vol = signed_volume(&hull_orig);

        // Loft Window canopy
        let loft_done = run(
            &Edit::internal(Arc::new(AddForm {
                shape: box_form([-3.0, -3.0, 6.0], [3.0, 3.0, 16.0]),
                opts: NewFormOpts { ty: Some("Window".into()), ..NewFormOpts::default() },
            })),
            &s0,
            &mut Cx::default(),
        )
        .unwrap();
        let loft_id = loft_done.told.ids.as_ref().unwrap().added[0];
        let s1 = run(
            &Edit::internal(Arc::new(SetCanopyWindow {
                part: loft_id,
                opts: SetCanopyWindowOptions { cut_hull: Some(true), style: Some(CanopyStyle::Flush), ..SetCanopyWindowOptions::default() },
            })),
            &loft_done.state,
            &mut Cx::default(),
        )
        .unwrap()
        .state;
        assert_eq!(form_state(s1.design(), s1.companion(), loft_id).unwrap(), Some(FormState::Drawn));
        assert!(mesh_bounds(list_mesh(s1.design().parts.held(loft_id).unwrap()).unwrap()).unwrap().max[2] <= 12.01);

        let s2 = run(
            &Edit::internal(Arc::new(SetCanopyWindow {
                part: loft_id,
                opts: SetCanopyWindowOptions { style: Some(CanopyStyle::Canopy), ..SetCanopyWindowOptions::default() },
            })),
            &s1,
            &mut Cx::default(),
        )
        .unwrap()
        .state;
        assert_eq!(form_state(s2.design(), s2.companion(), loft_id).unwrap(), Some(FormState::Drawn));
        assert!(mesh_bounds(list_mesh(s2.design().parts.held(loft_id).unwrap()).unwrap()).unwrap().min[2] >= 12.0 - GLASS_THICK_FT - 0.02);

        let s3 = run(
            &Edit::internal(Arc::new(SetCanopyWindow {
                part: loft_id,
                opts: SetCanopyWindowOptions { style: Some(CanopyStyle::Flush), ..SetCanopyWindowOptions::default() },
            })),
            &s2,
            &mut Cx::default(),
        )
        .unwrap()
        .state;
        assert_eq!(form_state(s3.design(), s3.companion(), loft_id).unwrap(), Some(FormState::Drawn));

        let s4 = run(
            &Edit::internal(Arc::new(SetCanopyWindow {
                part: loft_id,
                opts: SetCanopyWindowOptions { cut_hull: Some(false), ..SetCanopyWindowOptions::default() },
            })),
            &s3,
            &mut Cx::default(),
        )
        .unwrap()
        .state;
        let hull_healed = list_mesh(s4.design().parts.held(hull_id).unwrap()).unwrap();
        assert_eq!(hull_healed.faces(), orig_faces);
        assert!((signed_volume(hull_healed) - orig_vol).abs() < 1e-4);
        assert!(mesh_bounds(list_mesh(s4.design().parts.held(loft_id).unwrap()).unwrap()).unwrap().max[2] >= 15.99);
    }

    #[test]
    fn multiple_canopies_on_same_hull_both_open_and_heal_cleanly() {
        let (s0, hull_id) = base_state_with_hull_and_room();
        let hull_orig = list_mesh(s0.design().parts.held(hull_id).unwrap()).unwrap().clone();
        let orig_faces = hull_orig.faces();
        let orig_vol = signed_volume(&hull_orig);

        let (s1, c1) = add_box(&s0, MESH, [-12.0, -3.0, 6.0], [-6.0, 3.0, 15.0]);
        let (s2, c2) = add_box(&s1, MESH, [6.0, -3.0, 6.0], [12.0, 3.0, 15.0]);
        let s3 = run(&Edit::internal(Arc::new(MakeWindowFromPart { part: c1, opts: MakeWindowOptions::default() })), &s2, &mut Cx::default()).unwrap().state;
        let s4 = run(&Edit::internal(Arc::new(MakeWindowFromPart { part: c2, opts: MakeWindowOptions::default() })), &s3, &mut Cx::default()).unwrap().state;
        assert!(!open_edges(list_mesh(s4.design().parts.held(hull_id).unwrap()).unwrap()).is_empty());

        let s5 = run(&Edit::internal(Arc::new(DeletePart { id: c1 })), &s4, &mut Cx::default()).unwrap().state;
        assert!(!open_edges(list_mesh(s5.design().parts.held(hull_id).unwrap()).unwrap()).is_empty());
        assert!(has_canopy_cuts_in(&s5, hull_id));

        let s6 = run(&Edit::internal(Arc::new(DeletePart { id: c2 })), &s5, &mut Cx::default()).unwrap().state;
        let hull_done = list_mesh(s6.design().parts.held(hull_id).unwrap()).unwrap();
        assert_eq!(hull_done.faces(), orig_faces);
        assert!((signed_volume(hull_done) - orig_vol).abs() < 1e-4);
    }

    #[test]
    fn hull_edit_reconforms_flush_glass_and_canopy_move_updates_cut() {
        use crate::build::hull::forms::{AddForm, NewFormOpts, SetForm, SetFormOpts};
        let s0 = State::new(new_design(DesignType::Spacecraft, None).unwrap(), empty_companion());
        let hull_done = run(
            &Edit::internal(Arc::new(AddForm {
                shape: box_form([-15.0, -15.0, 0.0], [15.0, 15.0, 10.0]),
                opts: NewFormOpts { ty: Some("Hull".into()), ..NewFormOpts::default() },
            })),
            &s0,
            &mut Cx::default(),
        )
        .unwrap();
        let hull_id = hull_done.told.ids.as_ref().unwrap().added[0];
        let (s1, cutter_id) = add_box(&hull_done.state, MESH, [-3.0, -3.0, 5.0], [3.0, 3.0, 18.0]);
        let s2 = run(&Edit::internal(Arc::new(MakeWindowFromPart { part: cutter_id, opts: MakeWindowOptions::default() })), &s1, &mut Cx::default()).unwrap().state;
        assert!((mesh_bounds(list_mesh(s2.design().parts.held(cutter_id).unwrap()).unwrap()).unwrap().max[2] - 10.0).abs() < 0.05);

        // Raise the hull roof to z=14 via setForm -> flush glass should follow up to z=14!
        let s3 = run(
            &Edit::internal(Arc::new(SetForm {
                part: hull_id,
                shape: box_form([-15.0, -15.0, 0.0], [15.0, 15.0, 14.0]),
                opts: SetFormOpts::default(),
            })),
            &s2,
            &mut Cx::default(),
        )
        .unwrap()
        .state;
        assert!((mesh_bounds(list_mesh(s3.design().parts.held(cutter_id).unwrap()).unwrap()).unwrap().max[2] - 14.0).abs() < 0.05);

        // Move canopy far outside hull -> hull heals closed, window falls back to non-empty cutter solid.
        let moved = super::super::cuts::moved_with_holes(&s3, &[cutter_id], &translation(&[100.0, 0.0, 0.0])).unwrap().unwrap();
        let (moved_design, ..) = moved.of_the_parts();
        assert!(open_edges(list_mesh(moved_design.parts.held(hull_id).unwrap()).unwrap()).is_empty());
        assert!(list_mesh(moved_design.parts.held(cutter_id).unwrap()).unwrap().faces() > 0);
    }

    #[test]
    fn invisible_outside_hull_enclosure_keeps_full_shell() {
        let (s0, hull_id) = base_state_with_hull_and_room();
        let (s1, win_id) = add_box(&s0, MESH, [40.0, -3.0, 0.0], [46.0, 3.0, 6.0]);
        let s2 = run(
            &Edit::internal(Arc::new(MakeWindowFromPart {
                part: win_id,
                opts: MakeWindowOptions { opacity: Some(0.0), style: Some(CanopyStyle::Canopy), ..MakeWindowOptions::default() },
            })),
            &s1,
            &mut Cx::default(),
        )
        .unwrap()
        .state;
        let wm = list_mesh(s2.design().parts.held(win_id).unwrap()).unwrap();
        assert_eq!(wm.faces(), 6, "outside-hull enclosure should keep its full single-sided shell");
        assert!(open_edges(wm).is_empty());
        assert!(!has_canopy_cuts_in(&s2, hull_id));
    }

    #[test]
    fn trim_room_still_trims_against_hull_with_open_canopy_cutout() {
        use crate::build::hull::forms::{AddForm, NewFormOpts};
        use crate::interior::room_hull::RoomHull;
        let s0 = State::new(new_design(DesignType::Spacecraft, None).unwrap(), empty_companion());
        let hull_done = run(
            &Edit::internal(Arc::new(AddForm {
                shape: {
                    let mut f = box_form([-8.0, -15.0, 0.0], [8.0, 15.0, 10.0]);
                    f.sections[1].places = vec![[-8.0, 15.0, 0.0], [8.0, 15.0, 0.0], [8.0, 15.0, 4.0], [-8.0, 15.0, 4.0]];
                    f
                },
                opts: NewFormOpts { ty: Some("Hull".into()), ..NewFormOpts::default() },
            })),
            &s0,
            &mut Cx::default(),
        )
        .unwrap();
        let room_op = MakeRoom {
            shape: RoomShape::Starter(StarterShape { kind: Starter::Box, size: [8.0, 17.0, 8.0], frame: Some(translation(&[0.0, 3.5, 1.0])) }),
            opts: RoomOpts { name: Some("Deck".into()), at_hull: Some(RoomHull::Trim), ..RoomOpts::default() },
        };
        let s1 = run(&Edit::internal(Arc::new(room_op)), &hull_done.state, &mut Cx::default()).unwrap().state;
        let room_part_id = s1.design().parts.iter().find(|p| p.ty == ROOM).unwrap().id;
        let max_z_before = mesh_bounds(list_mesh(s1.design().parts.held(room_part_id).unwrap()).unwrap()).unwrap().max[2];
        assert!(max_z_before < 8.5, "expected Trim room to clip against closed sloped hull (max_z={max_z_before})");

        // Open a canopy cutout on the same hull, then remake/re-trim the room.
        let (s2, canopy_id) = add_box(&s1, MESH, [-2.0, -10.0, 6.0], [2.0, -7.0, 12.0]);
        let s3 = run(
            &Edit::internal(Arc::new(MakeWindowFromPart { part: canopy_id, opts: MakeWindowOptions::default() })),
            &s2,
            &mut Cx::default(),
        )
        .unwrap()
        .state;
        let room_key = s3.companion().rooms.as_ref().unwrap().rooms.iter().next().unwrap().0.clone();
        let s4 = {
            let mut w = Work::begin(&s3).unwrap();
            remake(&mut w, &Remake { rooms: vec![room_key], ..Remake::default() }).unwrap();
            w.state()
        };
        let max_z_after = mesh_bounds(list_mesh(s4.design().parts.held(room_part_id).unwrap()).unwrap()).unwrap().max[2];
        assert!(max_z_after < 8.5, "expected Trim room to keep trimming against hull with open canopy cutout (max_z={max_z_after})");
    }

    fn done(s: &State, op: impl Op + 'static) -> State {
        run(&Edit::internal(Arc::new(op)), s, &mut Cx::default()).unwrap_or_else(|e| panic!("{}", e.message)).state
    }

    /// The ship as its file gives it back.
    fn opened(s: &State) -> State {
        use crate::companion::{index::ReadCompanionO, inside::{take_in, text_of}};
        let file = crate::format::design::save_soh(s.design(), crate::format::container::FileVersion::Compressed).unwrap();
        let text = text_of(s.design(), s.companion(), &[0.0; 3], None);
        let t = take_in(&crate::format::design::load_soh(&file).unwrap(), &text, &ReadCompanionO::default());
        State::new(t.design, t.companion)
    }

    /// A hull with a window in its roof, made from a loft or from a plain mesh.
    fn windowed(loft: bool, style: CanopyStyle) -> (State, PartId, PartId) {
        use crate::build::hull::forms::{AddForm, NewFormOpts};
        let s = State::new(new_design(DesignType::Spacecraft, None).unwrap(), empty_companion());
        let (s, hull) = add_box(&s, HULL, [-20.0, -30.0, 0.0], [20.0, 30.0, 12.0]);
        let (min, max) = ([-4.0, -4.0, 6.0], [4.0, 4.0, 16.0]);
        let (s, win) = if loft {
            let made = run(&Edit::internal(Arc::new(AddForm { shape: box_form(min, max), opts: NewFormOpts { ty: Some("Mesh".into()), ..NewFormOpts::default() } })), &s, &mut Cx::default()).unwrap();
            (made.state, made.told.ids.unwrap().added[0])
        } else {
            add_box(&s, MESH, min, max)
        };
        (done(&s, MakeWindowFromPart { part: win, opts: MakeWindowOptions { style: Some(style), ..MakeWindowOptions::default() } }), hull, win)
    }

    fn bounds(s: &State, id: PartId) -> Bounds {
        mesh_bounds(list_mesh(s.design().parts.held(id).unwrap()).unwrap()).unwrap()
    }

    /// The box round the edges of the hole in a hull; None for a closed one.
    fn hole(s: &State, id: PartId) -> Option<Bounds> {
        let m = list_mesh(s.design().parts.held(id).unwrap()).unwrap();
        let ends: Vec<Vec3> = open_edges(m).into_iter().flat_map(|e| [e.a, e.b]).collect();
        box_of(ends.iter())
    }

    fn near(a: &Bounds, min: Vec3, max: Vec3) {
        assert!((0..3).all(|k| (a.min[k] - min[k]).abs() < 0.05 && (a.max[k] - max[k]).abs() < 0.05), "{a:?} is not {min:?} {max:?}");
    }

    fn styled(s: &State, win: PartId, style: CanopyStyle) -> State {
        done(s, SetCanopyWindow { part: win, opts: SetCanopyWindowOptions { style: Some(style), ..SetCanopyWindowOptions::default() } })
    }

    fn cutting(s: &State, win: PartId, on: bool) -> State {
        done(s, SetCanopyWindow { part: win, opts: SetCanopyWindowOptions { cut_hull: Some(on), ..SetCanopyWindowOptions::default() } })
    }

    #[test]
    fn a_window_keeps_its_shape_through_a_file() {
        for loft in [false, true] {
            for style in [CanopyStyle::Flush, CanopyStyle::Canopy] {
                let (s, hull, win) = windowed(loft, style);
                let s = opened(&s);
                assert_eq!(drawing_of(s.companion(), win).is_some(), loft);
                near(&hole(&s, hull).unwrap(), [-4.0, -4.0, 12.0], [4.0, 4.0, 12.0]);
                let moved = super::super::cuts::moved_with_holes(&s, &[win], &translation(&[0.0, 6.0, 0.0])).unwrap().unwrap().of_the_parts().0;
                near(&hole(&State::new(moved, s.companion().clone()), hull).unwrap(), [-4.0, 2.0, 12.0], [4.0, 10.0, 12.0]);
                near(&bounds(&styled(&s, win, CanopyStyle::Canopy), win), [-4.0, -4.0, 12.0], [4.0, 4.0, 16.0]);
                let off = cutting(&s, win, false);
                assert!(hole(&off, hull).is_none());
                near(&bounds(&off, win), [-4.0, -4.0, 6.0], [4.0, 4.0, 16.0]);
                near(&hole(&cutting(&opened(&off), win, true), hull).unwrap(), [-4.0, -4.0, 12.0], [4.0, 4.0, 12.0]);
            }
        }
    }

    #[test]
    fn a_change_of_a_windows_sections_moves_its_glass_and_its_hole() {
        use crate::build::hull::forms::{form_state, FormState, SetForm, SetFormOpts};
        for style in [CanopyStyle::Flush, CanopyStyle::Canopy] {
            let (s, hull, win) = windowed(true, style);
            for s in [s.clone(), opened(&s)] {
                let now = done(&s, SetForm { part: win, shape: box_form([-2.0, -3.0, 6.0], [2.0, 9.0, 16.0]), opts: SetFormOpts::default() });
                near(&hole(&now, hull).unwrap(), [-2.0, -3.0, 12.0], [2.0, 9.0, 12.0]);
                let b = bounds(&now, win);
                near(&Bounds { min: [b.min[0], b.min[1], 0.0], max: [b.max[0], b.max[1], 0.0] }, [-2.0, -3.0, 0.0], [2.0, 9.0, 0.0]);
                assert_eq!(form_state(now.design(), now.companion(), win).unwrap(), Some(FormState::Drawn));
            }
        }
    }

    /// The same ship as an earlier version saved it: the window whole, a closed pocket under it, and no word of a style.
    fn older(loft: bool) -> (State, PartId, PartId) {
        let (s, hull, win) = windowed(loft, CanopyStyle::Flush);
        let s = cutting(&s, win, false);
        let mut w = Work::begin(&s).unwrap();
        let whole = list_mesh(s.design().parts.held(hull).unwrap()).unwrap().clone();
        let solid = outward_closed(list_mesh(s.design().parts.held(win).unwrap()).unwrap()).unwrap();
        let cut = boolean_joined(&whole, &solid, BooleanMode::Difference, &BooleanOptions { new_faces: Some(BooleanOptionsNewFaces::FromCut { from_cut: AttrPatch::default() }), what: None }).unwrap().faces;
        w.replace_faces(hull, &cut).unwrap();
        let rec = CanopyRecord { window: win, skip: None, style: CanopyStyle::Flush, older: true, moved: false, source: None, glass_hash: None, cuts: vec![record_cut(hull, &whole, &cut)] };
        write_canopy_records(&mut w, &[rec]);
        (opened(&w.state()), hull, win)
    }

    #[test]
    fn an_older_window_is_whole_until_a_shape_changes_and_can_be_raised_after() {
        use crate::build::hull::forms::{SetForm, SetFormOpts};
        for loft in [false, true] {
            let (s, hull, win) = older(loft);
            assert!(hole(&s, hull).is_none() && canopy_records(s.companion().rooms.as_ref().unwrap())[0].older);
            let clear = done(&s, SetCanopyWindow { part: win, opts: SetCanopyWindowOptions { opacity: Some(0.5), ..SetCanopyWindowOptions::default() } });
            near(&bounds(&clear, win), [-4.0, -4.0, 6.0], [4.0, 4.0, 16.0]);
            let raised = styled(&s, win, CanopyStyle::Canopy);
            near(&hole(&raised, hull).unwrap(), [-4.0, -4.0, 12.0], [4.0, 4.0, 12.0]);
            near(&bounds(&raised, win), [-4.0, -4.0, 12.0], [4.0, 4.0, 16.0]);
            // An edit of the hull makes it flush, and says so.
            let whole = box_faces(&[-20.0, -30.0, 0.0], &[20.0, 30.0, 13.0]);
            let mut w = Work::begin(&clear).unwrap();
            close_canopy_cuts_in(&mut w, hull).unwrap();
            w.replace_faces(hull, &whole).unwrap();
            sync_hull_parts(&mut w, &[hull], &[]).unwrap();
            project_affected_canopies(&mut w, &[win], false, &[]).unwrap();
            let s = opened(&w.state());
            near(&bounds(&s, win), [-4.0, -4.0, 13.0 - GLASS_THICK_FT], [4.0, 4.0, 13.0]);
            near(&bounds(&styled(&s, win, CanopyStyle::Canopy), win), [-4.0, -4.0, 13.0], [4.0, 4.0, 16.0]);
            near(&bounds(&cutting(&s, win, false), win), [-4.0, -4.0, 6.0], [4.0, 4.0, 16.0]);
            if loft {
                let now = done(&s, SetForm { part: win, shape: box_form([-2.0, -3.0, 6.0], [2.0, 9.0, 16.0]), opts: SetFormOpts::default() });
                near(&hole(&now, hull).unwrap(), [-2.0, -3.0, 13.0], [2.0, 9.0, 13.0]);
            }
        }
    }

    #[test]
    fn a_window_saved_without_its_shape_says_so_and_can_get_another() {
        let (s, hull, win) = windowed(false, CanopyStyle::Flush);
        let mut w = Work::begin(&s).unwrap();
        let mut recs = canopy_records(&w.rooms());
        recs[0].source = None;
        write_canopy_records(&mut w, &recs);
        let s = w.state();
        assert!(run(&Edit::internal(Arc::new(SetCanopyWindow { part: win, opts: SetCanopyWindowOptions { style: Some(CanopyStyle::Canopy), ..SetCanopyWindowOptions::default() } })), &s, &mut Cx::default()).is_err());
        let clear = done(&s, SetCanopyWindow { part: win, opts: SetCanopyWindowOptions { opacity: Some(0.5), ..SetCanopyWindowOptions::default() } });
        assert!(hole(&clear, hull).is_some());
        let told = super::super::cuts::moved_with_holes(&s, &[win], &translation(&[0.0, 3.0, 0.0])).unwrap().unwrap().of_the_parts().1;
        assert!(!told.notes.is_empty());
    }

    #[test]
    fn the_glass_keeps_the_look_of_each_face() {
        let (s, _, win) = windowed(false, CanopyStyle::Flush);
        let m = list_mesh(s.design().parts.held(win).unwrap()).unwrap().clone();
        let mut cols = Columns::of(&m);
        let red = encode_face_attr(&FaceAttr { opacity: Some(0.8), reflectivity: Some(0.5), ..NO_LOOK });
        cols.set_attrs([(0, &red[..])]);
        let mut w = Work::begin(&s).unwrap();
        w.replace_faces(win, &cols.finish(Some(&m))).unwrap();
        let looks = |s: &State| {
            let m = list_mesh(s.design().parts.held(win).unwrap()).unwrap().clone();
            (0..m.faces()).filter(|f| decode_face_attr(m.attr(*f)).unwrap().reflectivity == Some(0.5)).count()
        };
        let s = w.state();
        assert_eq!(looks(&s), 1);
        let clear = done(&s, SetCanopyWindow { part: win, opts: SetCanopyWindowOptions { opacity: Some(0.4), ..SetCanopyWindowOptions::default() } });
        assert!(looks(&clear) >= 1 && looks(&clear) < list_mesh(clear.design().parts.held(win).unwrap()).unwrap().faces() as usize);
    }

    #[test]
    fn set_canopy_window_options_distinguishes_omitted_and_null_room() {
        let mut omitted = Map::new();
        omitted.insert("opacity".to_owned(), Value::Num(0.4));
        let parsed_omitted = SetCanopyWindowOptions::from_value(&Value::Obj(omitted), "setCanopyWindow").unwrap();
        assert_eq!(parsed_omitted.room, None);
        assert_eq!(parsed_omitted.opacity, Some(0.4));

        let mut cleared = Map::new();
        cleared.insert("room".to_owned(), Value::Null);
        let parsed_cleared = SetCanopyWindowOptions::from_value(&Value::Obj(cleared), "setCanopyWindow").unwrap();
        assert_eq!(parsed_cleared.room, Some(None));

        let mut assigned = Map::new();
        assigned.insert("room".to_owned(), Value::Str("room-1".to_owned()));
        let parsed_assigned = SetCanopyWindowOptions::from_value(&Value::Obj(assigned), "setCanopyWindow").unwrap();
        assert_eq!(parsed_assigned.room, Some(Some(RoomRef::Key("room-1".into()))));
    }

    #[test]
    fn canopy_cuts_non_filled_room_regenerated_inner_walls() {
        use crate::interior::make::{RegenerateInnerWalls, RegenerateInnerWallsOpts, INNER_LINING_KEY};
        // Order 1: regenerate inner walls first, then add canopy window.
        let (s0, hull) = base_state_with_hull_and_room();
        let room_key = s0.companion().rooms.as_ref().unwrap().rooms.iter().next().unwrap().0.clone();
        let s1 = done(
            &s0,
            RegenerateInnerWalls {
                room: RoomRef::Key(room_key.clone()),
                opts: RegenerateInnerWallsOpts { hull: Some(hull) },
            },
        );
        let lining_id = s1
            .companion()
            .rooms
            .as_ref()
            .unwrap()
            .rooms
            .get(&room_key)
            .unwrap()
            .parts
            .iter()
            .find(|p| p.job == OwnedJob::Lining && p.key == INNER_LINING_KEY)
            .and_then(|p| p.part)
            .expect("non-Filled room should hold regenerated inner wall lining");
        let (s2, win1) = add_box(&s1, MESH, [-4.0, -4.0, 6.0], [4.0, 4.0, 15.0]);
        let s3 = done(&s2, MakeWindowFromPart { part: win1, opts: MakeWindowOptions::default() });
        assert!(hole(&s3, hull).is_some(), "hull should be cut by window");
        assert!(hole(&s3, lining_id).is_some(), "regenerated inner wall should be cut by window");
        let recs = canopy_records(s3.companion().rooms.as_ref().unwrap());
        assert!(recs.iter().any(|r| r.window == win1 && r.cuts.iter().any(|c| c.part == lining_id)));

        // Order 2: canopy window exists first, then regenerate inner walls.
        let (b0, hull_b) = base_state_with_hull_and_room();
        let room_b = b0.companion().rooms.as_ref().unwrap().rooms.iter().next().unwrap().0.clone();
        let (b1, win_b) = add_box(&b0, MESH, [-4.0, -4.0, 6.0], [4.0, 4.0, 15.0]);
        let b2 = done(&b1, MakeWindowFromPart { part: win_b, opts: MakeWindowOptions::default() });
        let b3 = done(
            &b2,
            RegenerateInnerWalls {
                room: RoomRef::Key(room_b.clone()),
                opts: RegenerateInnerWallsOpts { hull: Some(hull_b) },
            },
        );
        let lining_b = b3
            .companion()
            .rooms
            .as_ref()
            .unwrap()
            .rooms
            .get(&room_b)
            .unwrap()
            .parts
            .iter()
            .find(|p| p.job == OwnedJob::Lining && p.key == INNER_LINING_KEY)
            .and_then(|p| p.part)
            .expect("regenerated inner wall should exist");
        assert!(hole(&b3, lining_b).is_some(), "regenerating inner walls under an existing window should cut them");
        let recs_b = canopy_records(b3.companion().rooms.as_ref().unwrap());
        assert!(recs_b.iter().any(|r| r.window == win_b && r.cuts.iter().any(|c| c.part == lining_b)));
    }

    #[test]
    fn canopy_cuts_standalone_inside_out_mesh_but_not_solid_mesh() {
        let s0 = State::new(new_design(DesignType::Spacecraft, None).unwrap(), empty_companion());
        let (s1, hull) = add_box(&s0, HULL, [-20.0, -20.0, 0.0], [20.0, 20.0, 12.0]);
        // Unowned closed inside-out lining shell (matches a hull interior copied and detached/orphaned).
        let inverted = super::super::room_hull::turned_over(&box_faces(&[-19.5, -19.5, 0.5], &[19.5, 19.5, 11.5]));
        let inverted_part = new_part(s1.design(), &TypeOrName::Type(f64::from(MESH)), &PartGeometry::Faces { faces: inverted }, None, &NewPartOptions::default()).unwrap();
        let mut w = Work::begin(&s1).unwrap();
        let inverted_id = w.add(&inverted_part).unwrap();
        let s2 = w.state();
        // Unowned closed outward solid mesh overlapping the same canopy.
        let (s3, solid_id) = add_box(&s2, MESH, [-2.0, -2.0, 8.0], [2.0, 2.0, 14.0]);
        let (s4, win) = add_box(&s3, MESH, [-4.0, -4.0, 6.0], [4.0, 4.0, 15.0]);
        let s5 = done(&s4, MakeWindowFromPart { part: win, opts: MakeWindowOptions::default() });
        assert!(hole(&s5, hull).is_some(), "hull should be cut");
        assert!(hole(&s5, inverted_id).is_some(), "standalone inside-out mesh should be cut");
        assert!(hole(&s5, solid_id).is_none(), "solid outward mesh should not be cut");

        // Moving the window should heal and re-cut the standalone inside-out mesh at the new position.
        let moved = super::super::cuts::moved_with_holes(&s5, &[win], &translation(&[6.0, 0.0, 0.0])).unwrap().unwrap().of_the_parts().0;
        let s6 = State::new(moved, s5.companion().clone());
        let h_inv = hole(&s6, inverted_id).expect("inside-out mesh should still have a hole after moving window");
        assert!((h_inv.min[0] - 2.0).abs() < 0.1 && (h_inv.max[0] - 10.0).abs() < 0.1, "unexpected hole bounds: {h_inv:?}");
        assert!(hole(&s6, solid_id).is_none(), "solid outward mesh should remain uncut");
    }

    #[test]
    fn plain_drawn_room_surfaces_not_treated_as_inner_wall() {
        let (s0, _hull) = base_state_with_hull_and_room();
        let entry = s0.companion().rooms.as_ref().unwrap();
        let surface_ids: Vec<PartId> = entry
            .rooms
            .values()
            .flat_map(|r| r.parts.iter().filter(|p| p.job == OwnedJob::Surfaces).filter_map(|p| p.part))
            .collect();
        assert!(!surface_ids.is_empty(), "drawn room should have Surfaces parts");
        for id in surface_ids {
            assert!(!super::super::room_hull::is_inner_wall(entry, s0.design(), id), "Surfaces part {id} must not be treated as an inner wall");
        }
    }
}
