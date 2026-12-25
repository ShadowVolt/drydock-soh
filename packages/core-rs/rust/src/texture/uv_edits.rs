// SPDX-License-Identifier: MIT
//! UV edits on islands and corners: G, R and S on faces, islands or corners (transformUV), Stitch, Weld, Flip, Align and
//! Snap to texel, and the copy to every state. The game's own moves change only the picked corners of picked faces and
//! never the image: AuScFaceList::TextureMove, TextureRotate and TextureStretch (OpenShoresMain@1c4a45c
//! src/lib/math/auscface.cpp:5652-5700), each corner as AuScTri::TextureMove, TextureRotate (RotateZ by radians,
//! counterclockwise in UV) and TextureStretch work it, in double and stored as a float (OpenShoresMain@1c4a45c
//! src/lib/math/auscface.cpp:834-874, OpenShoresMain@1c4a45c src/lib/math/aupoint.h:1543-1552). Stitch and Weld keep the
//! look on authored pixels (look.rs); G, R and S slide UVs over a fixed image unless asked to keep it. A picture's UVs stay
//! within it (pack_islands.rs PICTURE_NEVER_TILED, ruling R29).

use crate::companion::surface::surface_of;
use crate::companion::surface_uv::{mesh_faces, pin_holds, seam_on, uv_on, PIN_FT};
use crate::companion::{Companion, SurfaceEntry, Text, UvLayer, UvPin};
use crate::format::clamp::clamp_notes;
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::parts::{PartBody, PartId, StateId};
use crate::given::{plural, FacesOrAll, MeshFace, StateOrAll};
use crate::js::json::Map;
use crate::js::jsnum::{fround, js_max, js_min, js_round, to_fixed, to_js_string};
use crate::js::map::{JsMap, JsSet};
use crate::mesh::{Columns, Mesh};
use crate::model::args::{field, is_int, FromValue};
use crate::model::change::{ChangeEvent, ChangeKind};
use crate::model::commands::{with_effect_uv, write_mesh_faces, MeshFaces};
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::mat4::cos_sin;
use crate::model::state_parts::decode_state_meshes;
use crate::planned::Makers;
use crate::texture::charts::{face_edges, pos_key};
use crate::texture::image_size::image_size_of;
use crate::texture::islands::{island_faces, islands_of, layer_selection, IslandsOfO, UvCornerRef};
use crate::texture::look::{has_authored_pixels, keep_look, FaceUvs, KeepLookO};
use crate::texture::pack_islands::{changed_entry, held_inside, inside_bounds, mesh_of, option_flag, option_layer, option_sources, picture_bounds, recording_entry, region_of, repeats_note, share_inside, uvs_of, Region};
use crate::texture::surface_state::{faces_by_slot, same_state_face, slot_of_face, with_entry, FaceAt, SurfaceSources};
use crate::texture::uv::{MeshSelection, UvSelection, UvSelectionInclude};
use crate::vec3::{Segment, Vec2, Vec3};
use crate::wire::Value;
use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

const TRANSFORM: &str = "can't transform UVs";
const STITCH: &str = "can't stitch UVs";
const WELD: &str = "can't weld UVs";
const FLIP: &str = "can't flip UVs";
const ALIGN: &str = "can't align UVs";
const SNAP: &str = "can't snap UVs to texels";

/// Adds the edits this file brings. Each reads its options and its axis before its target, as the original checks them.
pub fn register(makers: &mut Makers) {
    makers.add("transformUV", |a, _| {
        let t = a.typed(1, "t")?;
        Ok(Arc::new(TransformUV { sel: crate::texture::uv::given_selection(a.value(0)?), t }))
    });
    makers.add("stitchUVs", |a, _| {
        let opts = a.value(1)?;
        if let Some(Value::Obj(m)) = &opts {
            check_aspect(STITCH, "aspect", m.get("aspect"))?;
        }
        let opts = UvEditOpts::read(opts.as_ref(), STITCH, "{ layer?, aspect?, keepLook?, sources? }")?;
        Ok(Arc::new(StitchUVs { target: StitchUVsTarget::read(a.value(0)?.as_ref())?, opts }))
    });
    makers.add("weldUVs", |a, _| {
        let opts = UvEditOpts::read(a.value(1)?.as_ref(), WELD, "{ layer?, keepLook?, sources? }")?;
        Ok(Arc::new(WeldUVs { target: UvTarget::read(a.value(0)?.as_ref(), WELD)?, opts }))
    });
    makers.add("flipUVs", |a, _| {
        let axis = match a.value(1)? {
            Some(Value::Str(s)) if s == "u" => 0,
            Some(Value::Str(s)) if s == "v" => 1,
            _ => return Err(SohError::new(format!("{FLIP}: the axis is 'u' or 'v'"))),
        };
        let opts = UvEditOpts::read(a.value(2)?.as_ref(), FLIP, SLIDE_OPTIONS)?;
        Ok(Arc::new(FlipUVs { target: UvTarget::read(a.value(0)?.as_ref(), FLIP)?, axis, opts }))
    });
    makers.add("alignUVs", |a, _| {
        let opts = a.value(2)?;
        if let Some(Value::Obj(m)) = &opts {
            check_aspect(ALIGN, "aspect", m.get("aspect"))?;
        }
        let axis = match a.value(1)? {
            Some(Value::Str(s)) if s == "u" => Some(0),
            Some(Value::Str(s)) if s == "v" => Some(1),
            Some(Value::Str(s)) if s == "auto" => None,
            _ => return Err(SohError::new(format!("{ALIGN}: the axis is 'u', 'v' or 'auto'"))),
        };
        let opts = UvEditOpts::read(opts.as_ref(), ALIGN, SLIDE_OPTIONS)?;
        Ok(Arc::new(AlignUVs { target: UvTarget::read(a.value(0)?.as_ref(), ALIGN)?, axis, opts }))
    });
    makers.add("snapUVsToTexel", |a, _| {
        let opts = UvEditOpts::read(a.value(1)?.as_ref(), SNAP, SLIDE_OPTIONS)?;
        Ok(Arc::new(SnapUVsToTexel { target: UvTarget::read(a.value(0)?.as_ref(), SNAP)?, opts }))
    });
}

/// What a UV edit acts on: faces (every corner of each), islands by id (uv_islands), or corners.
#[derive(Clone)]
pub enum UvTarget {
    Faces(Vec<UvSelection>),
    Islands(Vec<String>),
    Corners(Vec<UvCornerRef>),
}

/// What the island and corner edits may be told; each reads the ones it has.
#[derive(Clone, Default)]
pub struct UvEditOpts {
    /// Base when left out.
    pub layer: Option<UvLayer>,
    /// The image's width over its height, for a move or a spread as an image that isn't square shows it. 1 when left out.
    pub aspect: Option<f64>,
    pub keep_look: Option<bool>,
    pub sources: Option<SurfaceSources>,
    pub all_states: bool,
}

const SLIDE_OPTIONS: &str = "{ layer?, allStates? }";

impl UvEditOpts {
    fn read(v: Option<&Value>, what: &str, options: &str) -> Result<UvEditOpts, SohError> {
        let m = match v {
            None => return Ok(UvEditOpts::default()),
            Some(Value::Obj(m)) => m,
            Some(_) => return Err(SohError::new(format!("{what}: the options are {options}"))),
        };
        UvEditOpts::of(m, what)
    }

    /// The options every one of these edits has: layer, keepLook and allStates; and what goes with them.
    fn of(m: &Map, what: &str) -> Result<UvEditOpts, SohError> {
        let layer = Some(option_layer(m, what)?);
        let keep_look = option_flag(m, "keepLook", what)?;
        let all_states = option_flag(m, "allStates", what)?.unwrap_or(false);
        let aspect = if let Some(Value::Num(x)) = m.get("aspect") { Some(*x) } else { None };
        Ok(UvEditOpts { layer, aspect, keep_look, sources: option_sources(m, what)?, all_states })
    }

    fn layer(&self) -> UvLayer {
        self.layer.unwrap_or(UvLayer::Base)
    }
}

/// Refuses `aspect` (the option named `name`) unless it is left out or a finite number above 0.
pub fn check_aspect(what: &str, name: &str, aspect: Option<&Value>) -> Result<(), SohError> {
    match aspect {
        None | Some(Value::Undef) => Ok(()),
        Some(Value::Num(x)) if x.is_finite() && *x > 0.0 => Ok(()),
        Some(_) => Err(SohError::new(format!("{what}: {name} is the image's width over its height, a finite number above 0"))),
    }
}

impl UvTarget {
    pub(crate) fn read(v: Option<&Value>, what: &str) -> Result<UvTarget, SohError> {
        match v {
            Some(v @ Value::List(_)) => return Ok(UvTarget::Faces(crate::texture::uv::given_selection(Some(v.clone())))),
            Some(Value::Obj(m)) => {
                if let Some(Value::List(ids)) = m.get("islands") {
                    return ids.iter().map(|id| String::from_value(id, &format!("{what}: an island's id"))).collect::<Result<_, _>>().map(UvTarget::Islands);
                }
                if let Some(Value::List(corners)) = m.get("corners") {
                    return corners.iter().map(|c| read_corner(c, what)).collect::<Result<_, _>>().map(UvTarget::Corners);
                }
            }
            _ => {}
        }
        Err(SohError::new(format!("{what}: the target is a list of faces, {{ islands: [ids] }} or {{ corners: [{{ part, state?, face, corner }}] }}")))
    }
}

/// The part and the state (left out: None) an object names; None when they aren't such.
pub(crate) fn read_mesh_ref(m: &Map) -> Option<(PartId, Option<StateId>)> {
    let part = PartId(is_int(m.get("part"), 0.0, 65535.0)? as u16);
    match field(m, "state") {
        None => Some((part, None)),
        s => Some((part, Some(StateId(is_int(s, 0.0, 255.0)? as u8)))),
    }
}

pub(crate) fn read_corner(v: &Value, what: &str) -> Result<UvCornerRef, SohError> {
    let read = || {
        let Value::Obj(m) = v else { return None };
        let (part, state) = read_mesh_ref(m)?;
        let whole = |k: &str| is_int(m.get(k), 0.0, f64::from(u32::MAX)).map(|x| x as u32);
        Some(UvCornerRef { part, state, face: whole("face")?, corner: whole("corner")? })
    };
    read().ok_or_else(|| SohError::new(format!("{what}: each corner is {{ part, state?, face, corner }}, whole numbers")))
}

/// What names a mesh: its part, and its state for a door, gear, lift or turret.
pub type MeshKey = (PartId, Option<StateId>);

/// " state 3", or nothing for a mesh with no state.
fn state_text(state: Option<StateId>) -> String {
    state.map_or(String::new(), |s| format!(" state {}", s.0))
}

/// The faces of every state of state part `part`, by state; None for a part with none, or one that doesn't decode.
pub fn states_of(d: &Design, part: PartId) -> Option<Vec<(StateId, Arc<Mesh>)>> {
    let b = decode_state_meshes(d.parts.held(part)?).ok().flatten()?;
    Some(b.meshes.iter().map(|m| (m.state, m.mesh.clone())).collect())
}

/// The state a state part shows now; None for a part with none.
fn current_state(d: &Design, part: PartId) -> Option<StateId> {
    let p = d.parts.held(part)?;
    matches!(p.body, PartBody::State(_)).then(|| decode_state_meshes(p).ok().flatten().map(|b| b.current)).flatten()
}

// ------------------------------------------------------------------ what an edit acts on

/// One mesh's picked corners: by face, the corners (tris order, 3 a triangle) an edit moves.
#[derive(Clone)]
pub struct PickedCorners {
    pub m: MeshSelection,
    pub corners: JsMap<u32, Vec<u32>>,
}

/// The corners `target` names on `layer`, mesh by mesh: every corner of the faces a selection picks; every corner of the
/// islands named (read from `faces` when given, as uv_islands was asked: islands.rs island_faces); or the corners named
/// (a state part's current state when a corner names none). Refuses what isn't one, naming it.
pub fn picked_corners(d: &Arc<Design>, c: &Arc<Companion>, target: &UvTarget, layer: UvLayer, what: &str, faces: Option<&[UvSelection]>) -> Result<Vec<PickedCorners>, SohError> {
    let mut out: JsMap<MeshKey, PickedCorners> = JsMap::new();
    let mut add = |m: &MeshSelection, face: u32, corners: &[u32]| {
        let p = out.get_or_set((m.part, m.state), || PickedCorners { m: m.clone(), corners: JsMap::new() });
        let have = p.corners.get_or_set(face, Vec::new);
        have.extend_from_slice(corners);
        have.sort_unstable();
        have.dedup();
    };
    let every = |m: &MeshSelection, i: u32| (0..m.faces.corners(i).len() as u32).collect::<Vec<u32>>();
    match target {
        UvTarget::Faces(sel) => {
            for m in layer_selection(d, sel, layer, what)? {
                m.picked.iter().for_each(|i| add(&m, *i, &every(&m, *i)));
            }
        }
        UvTarget::Islands(ids) => {
            for id in ids {
                let r = island_faces(d, c, id, layer, faces, what)?;
                r.faces.iter().for_each(|i| add(&r.mesh, *i, &every(&r.mesh, *i)));
            }
        }
        UvTarget::Corners(corners) => {
            for r in corners {
                let state = r.state.or_else(|| current_state(d, r.part));
                let sel = UvSelection { part: r.part, faces: FacesOrAll::These(vec![r.face]), state: state.map(StateOrAll::One), include: Some(UvSelectionInclude::All), fault: None };
                let found = layer_selection(d, &[sel], layer, what)?;
                let Some(m) = found.first().filter(|m| r.face < m.faces.faces()) else {
                    return Err(SohError::new(format!("{what}: part {} has no face {}. Nothing was changed.", r.part, r.face)));
                };
                let n = m.faces.corners(r.face).len();
                if r.corner as usize >= n {
                    return Err(SohError::new(format!("{what}: face {} of part {} has no corner {} (it has {n}, numbered from 0 in tris order). Nothing was changed.", r.face, r.part, r.corner)));
                }
                add(m, r.face, &[r.corner]);
            }
        }
    }
    let list: Vec<PickedCorners> = out.into_entries().map(|e| e.1).collect();
    if list.iter().all(|p| p.corners.is_empty()) {
        return Err(SohError::new(format!("{what}: the target holds no face or corner. Nothing was changed.")));
    }
    Ok(list)
}

/// Face `face`'s corner UVs on `layer`, tris order.
pub fn uvs_on(m: &Mesh, face: u32, layer: UvLayer) -> Vec<Vec2> {
    m.corners(face).map(|c| uv_on(m, c, layer)).collect()
}

/// New UVs, mesh by mesh: face to its corner UVs (tris order).
pub type Laid = JsMap<MeshKey, JsMap<u32, Vec<Vec2>>>;

/// The picked faces' corner UVs now, as a Laid to change in place.
fn laid_now(picks: &[PickedCorners], layer: UvLayer) -> Laid {
    picks.iter().map(|p| ((p.m.part, p.m.state), p.corners.keys().map(|f| (*f, uvs_on(&p.m.faces, *f, layer))).collect())).collect()
}

/// A face where it lives, of a selected mesh.
fn face_at(m: &MeshSelection, face: u32) -> FaceAt {
    FaceAt { part: m.part, state: m.state, face, f: MeshFace { mesh: m.faces.clone(), face } }
}

// ------------------------------------------------------------------ writing

/// A mesh with new UVs for some faces (one per corner, tris order) on `layer`: Base ones stored as the game's floats, effect
/// ones with each corner's effect intensity and glow kept. Hints stay.
pub(crate) fn with_layer_uvs(m: &Arc<Mesh>, faces: &JsMap<u32, Vec<Vec2>>, layer: UvLayer) -> Arc<Mesh> {
    let mut new: Vec<(u32, Vec2)> = faces.iter().flat_map(|(f, uvs)| m.corners(*f).zip(uvs.iter().copied())).collect();
    new.sort_by_key(|n| n.0);
    let mut c = Columns::of(m);
    if layer == UvLayer::Base {
        c.uv = m.uv.set(new.into_iter().map(|(c, uv)| (c, uv.map(fround))));
    } else {
        let trailers: Vec<(u32, Vec<u8>)> = new.into_iter().filter_map(|(c, uv)| Some((c, with_effect_uv(m.trailer(c), &uv)?))).collect();
        c.set_trailers(trailers.iter().map(|(c, t)| (*c, &t[..])));
    }
    c.finish(Some(m))
}

/// A face with the UVs an edit gives it, a corner each in tris order.
#[derive(Clone)]
pub struct LaidFace {
    /// The face as it was before the edit.
    pub at: FaceAt,
    pub uvs: Vec<Vec2>,
}

/// Side of the cells corners are filed by, in feet: many times PIN_FT, so a pin's reach lies in a few cells.
const PLACE_CELL_FT: f64 = 0.01;

/// A mesh's corners filed by place, each by its change's place in the list (0 for the faces left behind), and its place in
/// that face.
type ByPlace = HashMap<[i64; 3], Vec<(usize, u32, u32)>>;

fn cell(p: &Vec3, by: [f64; 3]) -> [i64; 3] {
    std::array::from_fn(|k| ((p[k] + by[k]) / PLACE_CELL_FT).floor() as i64)
}

/// The cells a corner holding a pin at `at` can lie in (twice PIN_FT of reach, so rounding at a cell's edge can't miss one).
fn cells_around(at: &Vec3) -> Vec<[i64; 3]> {
    const FAR: f64 = 2.0 * PIN_FT;
    let mut out: Vec<[i64; 3]> = (0..8).map(|i| cell(at, std::array::from_fn(|k| if i >> k & 1 == 1 { FAR } else { -FAR }))).collect();
    out.sort_unstable();
    out.dedup();
    out
}

fn file(out: &mut ByPlace, m: &Mesh, face: u32, change: usize) {
    let pos = m.shape.pos.view();
    let from = m.corners(face).start;
    for c in m.corners(face) {
        out.entry(cell(pos.at(c), [0.0; 3])).or_default().push((change, c - from, c));
    }
}

/// `entry` with every pin on `layer` held by a moved face taken to that corner's new UV (as stored, a float): pins are
/// matched by place and UV, so a corner moved by any edit (G, R, S, align, snap, flip, weld, stitch, the atlas, painting,
/// live unwrap) stays pinned, as Blender's pins move with a hand transform. Where a face of `d` the move leaves (a partial
/// pick of the island) holds the same pin, the pin stays for it and a second pin holds the moved corner, so both stay
/// pinned.
pub fn moved_pins(entry: &Arc<SurfaceEntry>, changes: &[LaidFace], d: &Arc<Design>, layer: UvLayer) -> Arc<SurfaceEntry> {
    let Some(pins) = entry.uv_pins.as_ref().filter(|p| !p.is_empty()) else { return entry.clone() };
    // Each mesh's changed corners, and its other faces' corners for the left-behind test, are filed by place once, so a
    // pin reads the few corners near it. The answer is a plain scan's: the first change, in list order, holding the pin, at
    // its first corner that holds it.
    let mut by_mesh: HashMap<MeshKey, Vec<usize>> = HashMap::new();
    for (i, ch) in changes.iter().enumerate() {
        by_mesh.entry((ch.at.part, ch.at.state)).or_default().push(i);
    }
    let mut moved: HashMap<MeshKey, ByPlace> = HashMap::new();
    let mut rest: HashMap<MeshKey, (Option<Arc<Mesh>>, ByPlace)> = HashMap::new();
    let mut changed = false;
    let mut out: Vec<UvPin> = Vec::with_capacity(pins.len());
    for p in pins.iter() {
        let key = (p.on_mesh.part, p.on_mesh.state);
        let Some(mine) = by_mesh.get(&key).filter(|_| p.layer == layer) else {
            out.push(p.clone());
            continue;
        };
        let near = cells_around(&p.at);
        let filed = moved.entry(key).or_insert_with(|| {
            let mut m = ByPlace::new();
            mine.iter().for_each(|c| file(&mut m, &changes[*c].at.f.mesh, changes[*c].at.f.face, *c));
            m
        });
        let held = near.iter().filter_map(|c| filed.get(c)).flatten().filter(|(c, _, corner)| pin_holds(p, &changes[*c].at.f.mesh, *corner)).min_by_key(|x| (x.0, x.1));
        let to = held.and_then(|(c, k, _)| changes[*c].uvs.get(*k as usize)).map(|uv| uv.map(fround));
        let Some(to) = to.filter(|to| *to != p.uv) else {
            out.push(p.clone());
            continue;
        };
        changed = true;
        // A face the move leaves, holding this pin too: it keeps the pin.
        let (mesh, rest) = rest.entry(key).or_insert_with(|| {
            let mesh = mesh_faces(d, key.0, key.1, None);
            let skip: HashSet<u32> = mine.iter().map(|c| changes[*c].at.face).collect();
            let mut m = ByPlace::new();
            if let Some(mesh) = &mesh {
                (0..mesh.faces()).filter(|f| !skip.contains(f)).for_each(|f| file(&mut m, mesh, f, 0));
            }
            (mesh, m)
        });
        if mesh.as_ref().is_some_and(|mesh| near.iter().filter_map(|c| rest.get(c)).flatten().any(|x| pin_holds(p, mesh, x.2))) {
            out.push(p.clone());
        }
        out.push(UvPin { uv: to, ..p.clone() });
    }
    if !changed {
        return entry.clone();
    }
    Arc::new(SurfaceEntry { uv_pins: Some(Arc::new(out)), ..(**entry).clone() })
}

/// `laid` as moved_pins' changes: each face as it was in `d`, with its new UVs.
pub fn changes_of(d: &Arc<Design>, laid: &Laid) -> Vec<LaidFace> {
    let mut out = vec![];
    for (&(part, state), faces) in laid.iter() {
        let Some(mesh) = mesh_faces(d, part, state, None) else { continue };
        for (i, uvs) in faces.iter().filter(|(i, _)| **i < mesh.faces()) {
            out.push(LaidFace { at: FaceAt { part, state, face: *i, f: MeshFace { mesh: mesh.clone(), face: *i } }, uvs: uvs.clone() });
        }
    }
    out
}

pub struct WriteLaidResult {
    pub design: Arc<Design>,
    pub change: ChangeEvent,
    /// The faces written, as they are now.
    pub written: Vec<MeshFace>,
}

/// The design with `laid`'s UVs written on `layer`, every mesh once: write_mesh_faces' change (the parts changed).
pub fn write_laid(d: &Arc<Design>, laid: &Laid, layer: UvLayer) -> Result<WriteLaidResult, SohError> {
    let mut writes: Vec<MeshFaces> = vec![];
    let mut written = vec![];
    for (&(part, state), faces) in laid.iter().filter(|(_, faces)| !faces.is_empty()) {
        let Some(mesh) = mesh_faces(d, part, state, None) else { continue };
        let next = with_layer_uvs(&mesh, faces, layer);
        written.extend(faces.keys().map(|i| MeshFace { mesh: next.clone(), face: *i }));
        writes.push(MeshFaces { part, state, faces: next });
    }
    let r = write_mesh_faces(d, &writes)?;
    Ok(WriteLaidResult { design: r.design, change: r.change, written })
}

#[derive(Clone)]
pub struct CopyToStatesResult {
    pub laid: Laid,
    pub notes: Vec<String>,
}

/// Every other state's same face (surface_state.rs same_state_face, ruling R5: the same index, triangle count and slot,
/// never a turret's) given the UVs `laid` has for the picked states' faces, unless a picked state has that face itself.
/// The states some face of which couldn't take them are named, part by part. A face whose island holds a pinned corner (on
/// `layer`) in another state keeps its UVs there.
pub fn copy_to_states(d: &Arc<Design>, laid: &Laid, c: &Arc<Companion>, layer: UvLayer) -> Result<CopyToStatesResult, SohError> {
    let mut out = Laid::new();
    let mut notes = vec![];
    let mut pinned_kept = 0;
    for (&(part, state), faces) in laid.iter() {
        let Some(state) = state else { continue };
        let (Some(p), Some(mine)) = (d.parts.held(part), mesh_faces(d, part, Some(state), None)) else { continue };
        let mut kept: Vec<String> = vec![];
        for (other, mesh) in states_of(d, part).unwrap_or_default() {
            if other == state || laid.has(&(part, Some(other))) {
                continue;
            }
            // An island of that state holding a pinned corner keeps its UVs there too: pins hold in every state.
            let picked = (0..mesh.faces()).collect();
            let held = pinned_faces_of(&MeshSelection { part, state: Some(other), faces: mesh.clone(), picked, geoms: JsMap::new(), skipped: vec![] }, layer, c)?;
            let mut all = true;
            for (i, uvs) in faces.iter() {
                if held.has(i) {
                    pinned_kept += 1;
                } else if *i < mesh.faces() && same_state_face(p.ty, (&mine, *i), (&mesh, *i))? {
                    out.get_or_set((part, Some(other)), JsMap::new).set(*i, uvs.clone());
                } else {
                    all = false;
                }
            }
            if !all {
                kept.push(other.0.to_string());
            }
        }
        if !kept.is_empty() {
            let (states, their, differ) = if kept.len() == 1 { ("state", "its", "its faces differ") } else { ("states", "their", "their faces differ") };
            notes.push(format!("Part {part}: {states} {} kept {their} UVs where {differ} from state {}'s (another triangle count or slot).", kept.join(", "), state.0));
        }
    }
    if pinned_kept > 0 {
        let (their, hold) = if pinned_kept == 1 { ("its", "its island holds") } else { ("their", "their islands hold") };
        notes.push(format!("{} in other states kept {their} UVs: {hold} a pinned corner there.", plural(f64::from(pinned_kept), "face", "faces")));
    }
    Ok(CopyToStatesResult { laid: out, notes })
}

/// The design and the list after an edit kept a look, and what to say of it.
pub struct KeptLooks {
    pub design: Arc<Design>,
    pub entry: Arc<SurfaceEntry>,
    pub notes: Vec<String>,
}

/// Before and after an edit, for keep_looks.
pub struct KeepLooksO<'a> {
    /// The design before the edit, and after it.
    pub before: &'a Arc<Design>,
    pub after: &'a Arc<Design>,
    pub companion: &'a Arc<Companion>,
    pub entry: &'a Arc<SurfaceEntry>,
    /// True keeps the look on every picture, false never, None where has_authored_pixels says.
    pub keep: Option<bool>,
    pub sources: Option<&'a SurfaceSources>,
    pub what: &'a str,
}

/// The look kept where `laid` moves the Base UVs of faces on authored pixels (look.rs keep_look): each texture's faces,
/// island by island as they were (so a sample never reads a neighbor's texels), re-laid from their UVs before to after.
pub fn keep_looks(o: &KeepLooksO<'_>, laid: &Laid) -> Result<KeptLooks, SohError> {
    let (d, mut design, mut entry, mut notes) = (o.before, o.after.clone(), o.entry.clone(), vec![]);
    if o.keep == Some(false) {
        return Ok(KeptLooks { design, entry, notes });
    }
    let none = SurfaceSources::new();
    let sources = o.sources.unwrap_or(&none);
    let with = with_entry(o.companion, &entry);
    let mut authored: HashMap<Text, bool> = HashMap::new();
    let mut by_texture: JsMap<Text, (Region, JsMap<MeshKey, Vec<u32>>)> = JsMap::new();
    for (&(part, state), faces) in laid.iter() {
        let Some(mesh) = mesh_faces(d, part, state, None) else { continue };
        for i in faces.keys() {
            let at = FaceAt { part, state, face: *i, f: MeshFace { mesh: mesh.clone(), face: *i } };
            let Some(r) = region_of(d, &entry, &at)?.filter(|r| !r.t.repeats) else { continue };
            let keep = match (o.keep, authored.get(&r.t.id)) {
                (Some(k), _) | (None, Some(&k)) => k,
                _ => {
                    let k = has_authored_pixels(d, &with, r.t.id.as_str().unwrap_or(""))?;
                    authored.insert(r.t.id.clone(), k);
                    k
                }
            };
            if keep {
                by_texture.get_or_set(r.t.id.clone(), || (r, JsMap::new())).1.get_or_set((part, state), Vec::new).push(*i);
            }
        }
    }
    let by_slot = if by_texture.is_empty() { vec![] } else { faces_by_slot(d, o.what)? };
    for (r, meshes) in by_texture.values() {
        let mut moved: Vec<FaceUvs> = vec![];
        let mut keys: HashSet<(MeshKey, u32)> = HashSet::new();
        for (&(part, state), faces) in meshes.iter() {
            let (Some(mesh), Some(laid)) = (mesh_faces(d, part, state, None), laid.get(&(part, state))) else { continue };
            let mut picked = faces.clone();
            picked.sort_unstable();
            keys.extend(picked.iter().map(|i| ((part, state), *i)));
            let m = MeshSelection { part, state, faces: mesh.clone(), picked, geoms: JsMap::new(), skipped: vec![] };
            for group in groups_of(&m, UvLayer::Base, &[])? {
                let of: Vec<MeshFace> = group.iter().map(|i| MeshFace { mesh: mesh.clone(), face: *i }).collect();
                let after = group.iter().filter_map(|i| laid.get(i)).flat_map(|uvs| uvs.as_chunks::<3>().0).map(|t| t.map(|p| p.map(fround))).collect();
                moved.push(FaceUvs { before: of.iter().flat_map(uvs_of).collect(), faces: mesh_of(of.iter()), after });
            }
        }
        // The texture's faces this edit doesn't move keep their texels: no padding ring of a moved island writes over them.
        let mut keep = vec![];
        for x in by_slot.get(usize::from(r.slot)).into_iter().flatten() {
            if !keys.contains(&((x.part, x.state), x.face)) && region_of(d, &entry, x)?.is_some_and(|o| o.t.id == r.t.id) {
                keep.extend(uvs_of(&x.f));
            }
        }
        if let Some(kept) = keep_look(&design, &entry, &r.t, &moved, sources, o.what, &KeepLookO { size_px: None, keep: Some(keep) })? {
            design = kept.design;
            entry = kept.entry;
            notes.extend(kept.notes);
        }
    }
    Ok(KeptLooks { design, entry, notes })
}

/// The islands of one mesh's picked faces, each its faces' numbers.
fn groups_of(m: &MeshSelection, layer: UvLayer, seams: &[crate::companion::PendingSeam]) -> Result<Vec<Vec<u32>>, SohError> {
    let mut found = islands_of(std::slice::from_ref(m), layer, seams, &IslandsOfO::default())?;
    Ok(if found.is_empty() { vec![] } else { found.swap_remove(0).groups })
}

/// The pins of a companion on one layer.
pub(crate) fn pins_on(c: &Companion, layer: UvLayer) -> impl Iterator<Item = &UvPin> {
    c.surface.iter().flat_map(|s| s.uv_pins.iter()).flat_map(|p| p.iter()).filter(move |p| p.layer == layer)
}

/// The seams of a companion.
pub(crate) fn seams_of(c: &Companion) -> &[crate::companion::PendingSeam] {
    c.surface.as_ref().and_then(|s| s.seams.as_ref()).map_or(&[], |s| &s[..])
}

/// The picked faces of `m` whose island (on `layer`, cut at pending seams) holds a pinned corner: a method that lays UVs
/// afresh (a projection by hand, map to strip) leaves them as they lie, as every unwrap method does.
pub fn pinned_faces_of(m: &MeshSelection, layer: UvLayer, c: &Companion) -> Result<JsSet<u32>, SohError> {
    let pins: Vec<&UvPin> = pins_on(c, layer).filter(|p| p.on_mesh.part == m.part && p.on_mesh.state == m.state).collect();
    let mut out = JsSet::new();
    if pins.is_empty() {
        return Ok(out);
    }
    for g in groups_of(m, layer, seams_of(c))? {
        if g.iter().any(|i| m.faces.corners(*i).any(|v| pins.iter().any(|p| pin_holds(p, &m.faces, v)))) {
            for i in g {
                out.add(i);
            }
        }
    }
    Ok(out)
}

/// The note for faces a method left as they lie because their islands hold a pinned corner.
pub fn pinned_note(n: usize) -> String {
    let (their, hold) = if n == 1 { ("its", "its island holds") } else { ("their", "their islands hold") };
    format!("{} kept {their} UVs: {hold} a pinned corner.", plural(n as f64, "face", "faces"))
}

/// The region of a picture (a non-repeating texture with a place) a face shows, or None.
fn picture_at(d: &Arc<Design>, entry: &Arc<SurfaceEntry>, at: &FaceAt) -> Result<Option<Region>, SohError> {
    Ok(region_of(d, entry, at)?.filter(|r| !r.t.repeats))
}

pub struct RunEditOfO<'a> {
    pub layer: UvLayer,
    pub all_states: bool,
    pub keep: Option<bool>,
    pub sources: Option<&'a SurfaceSources>,
    pub what: &'a str,
}

/// What one UV edit made: the design, what it says, and the texture list when it changed.
pub struct UvEdited {
    pub design: Arc<Design>,
    pub told: ChangeEvent,
    pub entry: Option<Arc<SurfaceEntry>>,
}

impl UvEdited {
    pub fn made<'a>(self) -> Made<'a> {
        recording_entry(Made::new(self.design, self.told), self.entry)
    }
}

/// One edit's run: the UVs laid for the picked corners, copied to every state when asked, written on the layer, the look
/// kept as `keep` says, as one undo step.
pub fn run_edit_of(d: &Arc<Design>, c: &Arc<Companion>, o: &RunEditOfO<'_>, mut laid: Laid, mut notes: Vec<String>) -> Result<UvEdited, SohError> {
    let before = surface_of(d, c)?;
    if o.all_states {
        let copied = copy_to_states(d, &laid, c, o.layer)?;
        for (k, faces) in copied.laid.into_entries() {
            let m = laid.get_or_set(k, JsMap::new);
            faces.into_entries().for_each(|(i, uvs)| drop(m.set(i, uvs)));
        }
        notes.extend(copied.notes);
    }
    let w = write_laid(d, &laid, o.layer)?;
    notes.extend(clamp_notes(&d.head.header.slots, w.written.iter().map(|f| (&*f.mesh, f.face)))?);
    // Pins go with their corners, in every state the edit reached.
    let pinned = |e: &Arc<SurfaceEntry>| if e.uv_pins.as_ref().is_some_and(|p| !p.is_empty()) { moved_pins(e, &changes_of(d, &laid), d, o.layer) } else { e.clone() };
    if o.layer == UvLayer::Base && o.keep != Some(false) {
        let kept = keep_looks(&KeepLooksO { before: d, after: &w.design, companion: c, entry: &before, keep: o.keep, sources: o.sources, what: o.what }, &laid)?;
        if !Arc::ptr_eq(&kept.design, &w.design) || !Arc::ptr_eq(&kept.entry, &before) {
            notes.extend(kept.notes);
            let entry = changed_entry(c, &before, pinned(&kept.entry));
            return Ok(UvEdited { design: kept.design, told: ChangeEvent::unknown().with_notes(notes), entry });
        }
    }
    let entry = pinned(&before);
    let told = if w.change.kind == ChangeKind::Parts { w.change.with_notes(notes) } else { w.change };
    // Only the pins moved with their corners: the design changed as the UVs did, a parts change, so the view keeps its textures.
    Ok(UvEdited { design: w.design, told, entry: (!Arc::ptr_eq(&entry, &before)).then_some(entry) })
}

/// The bounds' middle of points (the finite ones), or None with none.
fn middle_of(ps: impl Iterator<Item = Vec2>) -> Option<Vec2> {
    let [u0, v0, u1, v1] = crate::texture::pack_islands::extent_of(ps.filter(|p| p[0].is_finite() && p[1].is_finite()));
    u0.is_finite().then(|| [(u0 + u1) / 2.0, (v0 + v1) / 2.0])
}

/// A picked corner's UV: its mesh, its face, its place there.
struct PickedUv {
    key: MeshKey,
    face: u32,
    corner: usize,
    uv: Vec2,
}

/// The picked corners' UVs, mesh by mesh, face by face.
fn picked_uvs(picks: &[PickedCorners], laid: &Laid) -> Vec<PickedUv> {
    let mut out = vec![];
    for p in picks {
        let key = (p.m.part, p.m.state);
        for (face, corners) in p.corners.iter() {
            let Some(uvs) = laid.get(&key).and_then(|m| m.get(face)) else { continue };
            out.extend(corners.iter().map(|c| PickedUv { key, face: *face, corner: *c as usize, uv: uvs[*c as usize] }));
        }
    }
    out
}

fn set_uv(laid: &mut Laid, x: &PickedUv, uv: Vec2) {
    if let Some(uvs) = laid.get_mut(&x.key).and_then(|m| m.get_mut(&x.face)) {
        uvs[x.corner] = uv;
    }
}

// ------------------------------------------------------------------ G, R and S

/// transformUV's transform: the game's moves (scale, then turn, then move), on what, about where, on which layer.
#[derive(Clone, Default)]
pub struct UvTransform {
    pub offset: Option<Vec2>,
    pub rotate_deg: Option<f64>,
    pub scale: Option<Vec2>,
    /// Islands by id (read from the faces picked), or corners. Every corner of the faces picked when left out.
    pub target: Option<UvTarget>,
    /// The middle of the target's UV bounds when left out.
    pub pivot: Option<UvTransformPivot>,
    pub layer: Option<UvLayer>,
    /// The image's width over its height: the turn is made at that proportion, so a turned island keeps its shape on the image. 1 when left out: the game's own turn, in plain UV.
    pub aspect: Option<f64>,
    pub all_states: bool,
    /// Re-lay a picture's pixels so the faces keep their look: false when left out (G, R and S slide UVs over a fixed image).
    pub keep_look: Option<bool>,
    pub sources: Option<SurfaceSources>,
}

#[derive(Clone, Copy)]
pub enum UvTransformPivot {
    /// Every island about its own bounds' middle.
    Each,
    At(Vec2),
}

/// The turn and stretch a transform made, as [a, b, c, d]: a UV (u, v) went to (a u + b v, c u + d v), then moved.
pub type UvLinear = [f64; 4];

/// A share of a transform: scale, then turn, then move, as the game's corners move.
struct Mover {
    k: Vec2,
    turn: Vec2,
    aspect: f64,
    by: Vec2,
}

impl Mover {
    fn new(t: &UvTransform, s: f64) -> Mover {
        let ([su, sv], [ou, ov]) = (t.scale.unwrap_or([1.0; 2]), t.offset.unwrap_or([0.0; 2]));
        Mover { k: [1.0 + (su - 1.0) * s, 1.0 + (sv - 1.0) * s], turn: cos_sin(t.rotate_deg.unwrap_or(0.0) * s), aspect: t.aspect.unwrap_or(1.0), by: [ou * s, ov * s] }
    }

    fn go(&self, uv: &Vec2, pv: &Vec2) -> Vec2 {
        let ([ku, kv], [cos, sin]) = (self.k, self.turn);
        // The game's three steps, each stored as a float before the next (OpenShoresMain@1c4a45c
        // src/lib/math/auscface.cpp:842-870): stretch, turn, move.
        let (sx, sy) = (fround((uv[0] - pv[0]) * ku + pv[0]), fround((uv[1] - pv[1]) * kv + pv[1]));
        let (x, y) = (sx - pv[0], sy - pv[1]);
        // Turned at the image's proportions; at aspect 1 the division and the product change no bit.
        let (rx, ry) = (fround(cos * x - (sin * y) / self.aspect + pv[0]), fround(sin * x * self.aspect + cos * y + pv[1]));
        [fround(rx + self.by[0]), fround(ry + self.by[1])]
    }

    fn linear(&self) -> UvLinear {
        let ([ku, kv], [cos, sin]) = (self.k, self.turn);
        [cos * ku, (-sin * kv) / self.aspect, sin * self.aspect * ku, cos * kv]
    }
}

/// One picked face of a transform.
struct Turned {
    key: MeshKey,
    face: u32,
    corners: Vec<u32>,
    uvs: Vec<Vec2>,
    pivot: Vec2,
    /// On a picture that isn't alone on its slot or one that is: its bounds, its name, and whether it is held inside them.
    on: Option<([f64; 4], String, bool)>,
}

impl Turned {
    fn at(&self, m: &Mover) -> Vec<Vec2> {
        let mut out = self.uvs.clone();
        for c in &self.corners {
            out[*c as usize] = m.go(&self.uvs[*c as usize], &self.pivot);
        }
        out
    }

    /// Whether the move takes it from inside its picture's bounds to outside.
    fn leaves(&self, b: &[f64; 4], m: &Mover) -> bool {
        !inside_bounds(b, self.at(m).as_chunks::<3>().0) && inside_bounds(b, self.uvs.as_chunks::<3>().0)
    }
}

/// transformUV(faces, { offset?, rotateDeg?, scale?, target?, pivot?, layer?, aspect?, allStates?, keepLook?, sources? }): scales,
/// then turns (counterclockwise in UV), then moves the target's UVs about the pivot, as the game's TextureStretch,
/// TextureRotate and TextureMove move each picked corner, worked in double and stored as floats. The target is the
/// faces picked (as autoUV picks them), islands of them by id, or corners; the pivot the middle of the target's UV
/// bounds, each island's own, or a UV. On the Effects layer it moves effect UVs and leaves the others. On a picture the
/// move stops at its edge (ruling R29), and the note says how much of it was made. G, R and S slide the UVs over the
/// image unless keepLook asks to re-lay its pixels. A UV that isn't a number stays as it is. `aspect` (the image's width
/// over its height) makes the turn at the image's proportions: u scaled by it, turned, scaled back. Left out, or 1, the
/// turn is the game's, bit for bit.
#[derive(Clone)]
pub struct TransformUV {
    pub sel: Vec<UvSelection>,
    pub t: UvTransform,
}

impl Op for TransformUV {
    fn label(&self) -> String {
        "Transform UVs".to_string()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        transform_uv_told(before.design(), before.companion(), &self.sel, &self.t).map(|r| r.0.made())
    }
}

/// `TransformUV` on a design, with the turn and stretch it made (less than asked when a picture's edge stopped it).
pub fn transform_uv_told(d: &Arc<Design>, c: &Arc<Companion>, sel: &[UvSelection], t: &UvTransform) -> Result<(UvEdited, UvLinear), SohError> {
    let what = TRANSFORM;
    let layer = t.layer.unwrap_or(UvLayer::Base);
    let picks = match &t.target {
        None => picked_corners(d, c, &UvTarget::Faces(sel.to_vec()), layer, what, None)?,
        Some(target) => picked_corners(d, c, target, layer, what, Some(sel))?,
    };
    let mut laid = laid_now(&picks, layer);
    // ---- each corner's pivot
    let mut pivots: HashMap<(MeshKey, u32), Vec2> = HashMap::new();
    if let Some(UvTransformPivot::Each) = t.pivot {
        for p in &picks {
            let key = (p.m.part, p.m.state);
            let mut picked: Vec<u32> = p.corners.keys().copied().collect();
            picked.sort_unstable();
            for group in groups_of(&MeshSelection { picked, ..p.m.clone() }, layer, seams_of(c))? {
                let uvs = group.iter().filter_map(|f| Some((p.corners.get(f)?, laid.get(&key)?.get(f)?))).flat_map(|(cs, uvs)| cs.iter().map(|c| uvs[*c as usize]));
                let mid = middle_of(uvs).unwrap_or([0.0; 2]);
                pivots.extend(group.iter().map(|f| ((key, *f), mid)));
            }
        }
    }
    let whole = match t.pivot {
        Some(UvTransformPivot::At(p)) => p,
        _ => middle_of(picked_uvs(&picks, &laid).iter().map(|x| x.uv)).unwrap_or([0.0; 2]),
    };
    let entry = surface_of(d, c)?;
    let mut faces: Vec<Turned> = vec![];
    for p in &picks {
        let key = (p.m.part, p.m.state);
        for (face, corners) in p.corners.iter() {
            let on = if layer == UvLayer::Base { picture_at(d, &entry, &face_at(&p.m, *face))? } else { None };
            faces.push(Turned {
                key,
                face: *face,
                corners: corners.clone(),
                uvs: laid.get(&key).and_then(|m| m.get(face)).cloned().unwrap_or_default(),
                pivot: pivots.get(&(key, *face)).copied().unwrap_or(whole),
                on: on.map(|r| (picture_bounds(&r), r.t.name.to_string(), held_inside(&r))),
            });
        }
    }
    // ---- a picture's corners stop at its edge (R29): the most of the move that keeps every one inside. A picture alone on
    // its slot doesn't stop: it repeats past its edge, and the notes say so.
    let mut notes = vec![];
    let mut share = 1.0;
    let held: Vec<(&Turned, &[f64; 4], &String)> = faces.iter().filter_map(|f| f.on.as_ref().filter(|o| o.2).map(|(b, name, _)| (f, b, name))).collect();
    if !held.is_empty() {
        let mut names: JsSet<&String> = JsSet::new();
        let any_outside = |s: f64| {
            let m = Mover::new(t, s);
            held.iter().any(|(f, b, _)| f.leaves(b, &m))
        };
        // Face by face, then again while a later face's stop leaves an earlier one outside (a turn isn't monotonic in the
        // share); past a few passes, halved until every face is inside.
        for _ in 0..4 {
            for (f, b, name) in &held {
                let s = share_inside(b, &mut |x| f.at(&Mover::new(t, x * share)).as_chunks::<3>().0.to_vec());
                if s < 1.0 {
                    share *= s;
                    names.add(name);
                }
            }
            if !any_outside(share) {
                break;
            }
        }
        for _ in 0..40 {
            if share <= 0.0 || !any_outside(share) {
                break;
            }
            let m = Mover::new(t, share);
            for (_, _, name) in held.iter().filter(|(f, b, _)| f.leaves(b, &m)) {
                names.add(name);
            }
            share /= 2.0;
        }
        if any_outside(share) {
            share = 0.0;
        }
        if share < 1.0 {
            let names: Vec<&str> = names.iter().map(|n| n.as_str()).collect();
            notes.push(format!("The move stopped at the edge of {}: {}% of it was made, as a picture is never tiled.", names.join(", "), to_fixed(share * 100.0, 0)));
        }
    }
    let m = Mover::new(t, share);
    let mut past: JsSet<&String> = JsSet::new();
    for f in &faces {
        if let Some((b, name, false)) = &f.on {
            if f.leaves(b, &m) {
                past.add(name);
            }
        }
        if let Some(of) = laid.get_mut(&f.key) {
            of.set(f.face, f.at(&m));
        }
    }
    notes.extend(past.iter().map(|n| repeats_note(n)));
    let o = RunEditOfO { layer, all_states: t.all_states, keep: Some(t.keep_look.unwrap_or(false)), sources: t.sources.as_ref(), what };
    Ok((run_edit_of(d, c, &o, laid, notes)?, m.linear()))
}

/// Two finite numbers.
fn vec2(v: Option<&Value>) -> Option<Vec2> {
    match v {
        Some(Value::List(l)) => match l[..] {
            [Value::Num(a), Value::Num(b)] if a.is_finite() && b.is_finite() => Some([a, b]),
            _ => None,
        },
        _ => None,
    }
}

impl FromValue for UvTransform {
    fn from_value(v: &Value, _: &str) -> Result<Self, SohError> {
        let refuse = |m: &str| SohError::new(format!("{TRANSFORM}: {m}"));
        let Value::Obj(m) = v else { return Err(refuse("the transform must be { offset?, rotateDeg?, scale?, target?, pivot?, layer?, aspect?, allStates?, keepLook? }")) };
        let pair = |k: &str, why: &str| field(m, k).map(|v| vec2(Some(v)).ok_or_else(|| refuse(why))).transpose();
        let offset = pair("offset", "offset must be [u, v], two finite numbers")?;
        let not_zero = "scale must be [su, sv], two finite numbers other than 0";
        let scale = pair("scale", not_zero)?;
        if scale.is_some_and(|s| s[0] == 0.0 || s[1] == 0.0) {
            return Err(refuse(not_zero));
        }
        let rotate_deg = match field(m, "rotateDeg") {
            None => None,
            Some(Value::Num(x)) if x.is_finite() => Some(*x),
            Some(_) => return Err(refuse("rotateDeg must be a finite number")),
        };
        check_aspect(TRANSFORM, "aspect", m.get("aspect"))?;
        let pivot = match field(m, "pivot") {
            None => None,
            Some(Value::Str(s)) if s == "bounds" => None,
            Some(Value::Str(s)) if s == "each" => Some(UvTransformPivot::Each),
            v => Some(UvTransformPivot::At(vec2(v).ok_or_else(|| refuse("pivot is 'bounds', 'each' or [u, v]"))?)),
        };
        let o = UvEditOpts::of(m, TRANSFORM)?;
        let target = match m.get("target") {
            None | Some(Value::Undef | Value::Null) => None,
            Some(Value::Str(s)) if s == "faces" => None,
            v => Some(UvTarget::read(v, TRANSFORM)?),
        };
        Ok(UvTransform { offset, rotate_deg, scale, target, pivot, layer: o.layer, aspect: o.aspect, all_states: o.all_states, keep_look: o.keep_look, sources: o.sources })
    }
}

// ------------------------------------------------------------------ Stitch

/// A 3D edge of a part by its ends.
#[derive(Clone)]
pub struct UvEdge {
    pub part: PartId,
    pub state: Option<StateId>,
    pub a: Vec3,
    pub b: Vec3,
}

/// What Stitch joins: the edges between corners named on one face, or edges by their ends.
#[derive(Clone)]
pub enum StitchUVsTarget {
    Corners(Vec<UvCornerRef>),
    Edges(Vec<UvEdge>),
}

impl StitchUVsTarget {
    fn read(v: Option<&Value>) -> Result<StitchUVsTarget, SohError> {
        if let Some(Value::Obj(m)) = v {
            if let Some(Value::List(edges)) = m.get("edges") {
                let read = |v: &Value| {
                    let Value::Obj(m) = v else { return None };
                    let (part, state) = read_mesh_ref(m)?;
                    let end = |k: &str| <[f64; 3]>::from_value(m.get(k)?, k).ok();
                    Some(UvEdge { part, state, a: end("a")?, b: end("b")? })
                };
                let refused = || SohError::new(format!("{STITCH}: each edge is {{ part, state?, a, b }}, its ends [x, y, z]"));
                return edges.iter().map(|e| read(e).ok_or_else(refused)).collect::<Result<_, _>>().map(StitchUVsTarget::Edges);
            }
            if let Some(Value::List(corners)) = m.get("corners") {
                return corners.iter().map(|c| read_corner(c, STITCH)).collect::<Result<_, _>>().map(StitchUVsTarget::Corners);
            }
        }
        Err(SohError::new(format!("{STITCH}: the target is {{ corners: [{{ part, state?, face, corner }}] }} or {{ edges: [{{ part, state?, a, b }}] }}")))
    }
}

/// The similarity (turn, one uniform scale, move; never a mirror) taking points nearest others in least squares, as a
/// complex map z' = A z + B: exact for two points. Fitted with u scaled by `aspect` (the image's width over its height),
/// so it is one as the image shows it; at 1 the products and the division change no bit.
fn similarity(pairs: &[StitchPair], aspect: f64) -> impl Fn(Vec2) -> Vec2 {
    let n = pairs.len() as f64;
    let mean = |of: fn(&StitchPair) -> Vec2| [0, 1].map(|k| pairs.iter().fold(0.0, |s, x| s + of(x)[k]) / n);
    let (pc, qc) = (mean(|p| p.from), mean(|p| p.to));
    let (mut re, mut im, mut den) = (0.0, 0.0, 0.0);
    for StitchPair { from: a, to: b, .. } in pairs {
        let (ax, ay, bx, by) = ((a[0] - pc[0]) * aspect, a[1] - pc[1], (b[0] - qc[0]) * aspect, b[1] - qc[1]);
        re += ax * bx + ay * by;
        im += ax * by - ay * bx;
        den += ax * ax + ay * ay;
    }
    let (ar, ai) = if den > 0.0 { (re / den, im / den) } else { (1.0, 0.0) };
    move |z| {
        let (x, y) = ((z[0] - pc[0]) * aspect, z[1] - pc[1]);
        [(ar * x - ai * y) / aspect + qc[0], ai * x + ar * y + qc[1]]
    }
}

/// A stitched corner: its UV on the side that moves and on the other, and its place.
struct StitchPair {
    from: Vec2,
    to: Vec2,
    place: String,
}

/// A face on an edge, with the corners (tris order) at its ends.
struct OnEdge {
    face: u32,
    at: [Vec<u32>; 2],
}

/// The faces of a mesh with an edge from `a` to `b`.
fn faces_on_edge(m: &Mesh, a: &Vec3, b: &Vec3) -> Vec<OnEdge> {
    let pos = m.shape.pos.view();
    let ends = [pos_key(a), pos_key(b)];
    let edge = Segment { a: *a, b: *b };
    (0..m.faces())
        .filter(|f| pos.tris_of(m.tris(*f)).any(|t| (0..3).any(|k| seam_on(edge, t[k], t[(k + 1) % 3]))))
        .map(|face| {
            let keys: Vec<String> = pos.iter_of(m.corners(face)).map(pos_key).collect();
            OnEdge { face, at: std::array::from_fn(|e| (0u32..).zip(&keys).filter(|(_, k)| **k == ends[e]).map(|(i, _)| i).collect()) }
        })
        .collect()
}

/// stitchUVs(target, opts?): joins islands across 3D edges, as Blender's Stitch with its island snapping: for each edge
/// (given by its ends, or the edges between corners named on one face) of exactly two faces, the partner island (the
/// second face's, or for corners the island holding them) is moved rigidly (turn, move, one uniform scale; best fit on
/// the stitched corners) so its corners meet the other side's, then those corners take the other side's UVs exactly.
/// A pinned island never moves: the other side does, and two pinned sides are refused. An edge of one face, or of three
/// or more, is refused by name; so is a stitch that would carry an island off a picture (R29). The look is kept on
/// authored pixels unless keepLook is false. With `aspect` (the image's width over its height) the move is rigid on an
/// image that isn't square; left out, or 1, it is fitted in plain UV.
#[derive(Clone)]
pub struct StitchUVs {
    pub target: StitchUVsTarget,
    pub opts: UvEditOpts,
}

impl Op for StitchUVs {
    fn label(&self) -> String {
        "Stitch UVs".to_string()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        stitch_uvs(before.design(), before.companion(), &self.target, &self.opts).map(UvEdited::made)
    }
}

/// An edge to stitch: its mesh's place in the list, its ends, and the side that moves when there's a choice (for corners
/// the face named).
struct ToStitch {
    mesh: usize,
    a: Vec3,
    b: Vec3,
    mover: Option<u32>,
}

/// An island moved to meet another.
struct Stitched {
    mesh: usize,
    mover: Vec<u32>,
    anchor: u32,
    pairs: Vec<StitchPair>,
}

fn point_text(p: &Vec3) -> String {
    p.map(to_js_string).join(", ")
}

/// `StitchUVs` on a design.
pub fn stitch_uvs(d: &Arc<Design>, c: &Arc<Companion>, target: &StitchUVsTarget, opts: &UvEditOpts) -> Result<UvEdited, SohError> {
    let what = STITCH;
    let refuse = |m: String| Err(SohError::new(format!("{what}: {m} Nothing was changed.")));
    let layer = opts.layer();
    let entry = surface_of(d, c)?;
    // ---- the edges
    let mut meshes: Vec<MeshSelection> = vec![];
    let mut edges: Vec<ToStitch> = vec![];
    match target {
        StitchUVsTarget::Edges(list) => {
            for e in list {
                let state = e.state.or_else(|| current_state(d, e.part));
                let sel = UvSelection { part: e.part, faces: FacesOrAll::All, state: state.map(StateOrAll::One), include: Some(UvSelectionInclude::All), fault: None };
                let Some(m) = layer_selection(d, &[sel], layer, what)?.into_iter().next() else { return refuse(format!("part {} has no faces.", e.part)) };
                let mesh = meshes.iter().position(|x| (x.part, x.state) == (m.part, m.state)).unwrap_or_else(|| {
                    meshes.push(m);
                    meshes.len() - 1
                });
                edges.push(ToStitch { mesh, a: e.a, b: e.b, mover: None });
            }
        }
        StitchUVsTarget::Corners(corners) => {
            for p in picked_corners(d, c, &UvTarget::Corners(corners.clone()), layer, what, None)? {
                let pos = p.m.faces.shape.pos.view();
                for (face, cs) in p.corners.iter() {
                    let from = p.m.faces.corners(*face).start;
                    let at: HashSet<String> = cs.iter().map(|k| pos_key(pos.at(from + k))).collect();
                    // The face's outline edges (its triangles' inner diagonals aside) whose two ends are both named.
                    for e in face_edges((&p.m.faces, *face), None) {
                        if at.contains(&pos_key(&e.a)) && at.contains(&pos_key(&e.b)) {
                            edges.push(ToStitch { mesh: meshes.len(), a: e.a, b: e.b, mover: Some(*face) });
                        }
                    }
                }
                meshes.push(p.m);
            }
        }
    }
    if edges.is_empty() {
        return refuse("the target names no edge (corners are stitched where two of them on one face make an edge).".to_string());
    }
    // ---- each edge's two faces, their islands, and which moves
    let mut islands: HashMap<usize, Vec<Vec<u32>>> = HashMap::new();
    let mut groups: JsMap<(usize, u32, u32), Stitched> = JsMap::new();
    let (mut outline, mut joined) = (0usize, 0usize);
    for e in &edges {
        let m = &meshes[e.mesh];
        let mut on = faces_on_edge(&m.faces, &e.a, &e.b);
        let name = format!("the edge of part {}{} from [{}] to [{}]", m.part, state_text(m.state), point_text(&e.a), point_text(&e.b));
        // Corners named on a face's outline (an edge no other face has) have nothing to meet: left out.
        if e.mover.is_some() && on.len() == 1 {
            outline += 1;
            continue;
        }
        let (Some(mut y), Some(mut x), true) = (on.pop(), on.pop(), on.is_empty()) else {
            let n = faces_on_edge(&m.faces, &e.a, &e.b).len();
            let has = match n {
                0 => "no face".to_string(),
                1 => "one face, so nothing to stitch it to".to_string(),
                _ => format!("{n} faces"),
            };
            return refuse(format!("{name} has {has}; a stitch joins an edge of exactly two faces."));
        };
        if let Entry::Vacant(at) = islands.entry(e.mesh) {
            let all = MeshSelection { picked: (0..m.faces.faces()).collect(), ..m.clone() };
            at.insert(groups_of(&all, layer, seams_of(c))?);
        }
        let isl = &islands[&e.mesh];
        let island_of = |face: u32| isl.iter().position(|g| g.contains(&face)).unwrap_or(0);
        let pinned = |g: usize| {
            let pins: Vec<&UvPin> = pins_on(c, layer).filter(|p| p.on_mesh.part == m.part && p.on_mesh.state == m.state).collect();
            isl[g].iter().any(|i| m.faces.corners(*i).any(|v| pins.iter().any(|p| pin_holds(p, &m.faces, v))))
        };
        // `y` moves to `x`: the named side, else the second face; a pinned island never moves.
        if e.mover == Some(x.face) {
            std::mem::swap(&mut x, &mut y);
        }
        let (mut anchor, mut mover) = (island_of(x.face), island_of(y.face));
        // The UVs at the edge's two ends on each side: the first corner there.
        let ends = |s: &OnEdge| -> Result<[Vec2; 2], SohError> {
            let uvs = uvs_on(&m.faces, s.face, layer);
            match (s.at[0].first(), s.at[1].first()) {
                (Some(a), Some(b)) => Ok([uvs[*a as usize], uvs[*b as usize]]),
                // The original fails here by an error of its own: an end within the edge's reach but on another spot of the grid.
                _ => Err(SohError::arg(format!("{what}: an end of {name} is on no corner of face {}", s.face))),
            }
        };
        if anchor == mover {
            let same = |p: &Vec2, q: &Vec2| (p[0] - q[0]).abs() <= 1e-6 && (p[1] - q[1]).abs() <= 1e-6;
            let (a, b) = (ends(&x)?, ends(&y)?);
            if same(&a[0], &b[0]) && same(&a[1], &b[1]) {
                joined += 1;
                continue;
            }
            return refuse(format!("both sides of {name} are one island, so it can't be moved to meet itself. Mark a seam and unwrap instead."));
        }
        if pinned(mover) {
            if pinned(anchor) {
                return refuse(format!("both islands at {name} are pinned, so neither can move. Unpin one."));
            }
            std::mem::swap(&mut anchor, &mut mover);
            std::mem::swap(&mut x, &mut y);
        }
        // Both sides on one texture: a stitch across two textures would join UVs that show different images.
        if layer == UvLayer::Base {
            let of = |s: &OnEdge| -> Result<(u8, Option<Text>), SohError> { Ok((slot_of_face((&m.faces, s.face))?, region_of(d, &entry, &face_at(m, s.face))?.map(|r| r.t.id.clone()))) };
            if of(&x)? != of(&y)? {
                return refuse(format!("the two sides of {name} show different textures, so their UVs can't be joined. Put them on one texture first."));
            }
        }
        let key = (e.mesh, isl[mover][0], isl[anchor][0]);
        // One island stitched to two others at once can't meet both.
        if groups.keys().any(|k| *k != key && (k.0, k.1) == (key.0, key.1)) {
            return refuse(format!("the island of face {} of part {} would be stitched to two islands at once, and it can meet only one. Stitch one at a time.", key.1, m.part));
        }
        let (to, from) = (ends(&x)?, ends(&y)?);
        let g = groups.get_or_set(key, || Stitched { mesh: e.mesh, mover: isl[mover].clone(), anchor: key.2, pairs: vec![] });
        for (k, p) in [&e.a, &e.b].into_iter().enumerate() {
            g.pairs.push(StitchPair { from: from[k], to: to[k], place: pos_key(p) });
        }
    }
    let outline_said = format!(
        "{} the corners make {} on a face's outline, with one face: no other face meets {} there",
        plural(outline as f64, "edge", "edges"), if outline == 1 { "lies" } else { "lie" }, if outline == 1 { "it" } else { "them" }
    );
    if groups.is_empty() {
        if outline > 0 && joined == 0 {
            return refuse(format!("{outline_said}, so nothing can be stitched. Name corners on an edge two faces share."));
        }
        return refuse(format!("every edge named is joined already{}.", if outline > 0 { format!(", and {outline_said}") } else { String::new() }));
    }
    // A chain (an island moved to one and met by another in the same call) would leave the first stitch apart: refused,
    // naming the island.
    for g in groups.values() {
        if groups.values().any(|h| g.mesh == h.mesh && g.mover[0] == h.anchor) {
            return refuse(format!("the island of face {} of part {} would move to meet one island while another moves to meet it, so the second stitch would come apart. Stitch them one at a time.", g.mover[0], meshes[g.mesh].part));
        }
    }
    // ---- each partner moved rigidly, its stitched corners on the other side's UVs exactly
    let mut notes = vec![];
    if outline > 0 {
        notes.push(format!("{outline_said}, so {} left out.", if outline == 1 { "it was" } else { "they were" }));
    }
    let mut laid = Laid::new();
    for g in groups.values() {
        let m = &meshes[g.mesh];
        let map = similarity(&g.pairs, opts.aspect.unwrap_or(1.0));
        let snap: HashMap<&str, Vec2> = g.pairs.iter().map(|p| (p.place.as_str(), p.to)).collect();
        let pos = m.faces.shape.pos.view();
        let of = laid.get_or_set((m.part, m.state), JsMap::new);
        let mut tris: Vec<[Vec2; 3]> = vec![];
        for i in &g.mover {
            let uvs: Vec<Vec2> = m.faces.corners(*i).map(|v| snap.get(pos_key(pos.at(v)).as_str()).copied().unwrap_or_else(|| map(uv_on(&m.faces, v, layer)))).collect();
            tris.extend_from_slice(uvs.as_chunks::<3>().0);
            of.set(*i, uvs);
        }
        if layer == UvLayer::Base {
            if let Some(r) = picture_at(d, &entry, &face_at(m, g.mover[0]))?.filter(|r| held_inside(r) && !inside_bounds(&picture_bounds(r), &tris)) {
                return refuse(format!("stitching would carry the island of face {} of part {} past the edge of {}, and a picture is never tiled. Move or pack it first.", g.mover[0], m.part, r.t.name));
            }
        }
        // The lowest face of the group's other side, for the note.
        let other = (0..m.faces.faces()).find(|i| !g.mover.contains(i) && pos.iter_of(m.faces.corners(*i)).any(|p| snap.contains_key(pos_key(p).as_str())));
        notes.push(format!(
            "The island of face {} of part {}{} moved to meet the island of face {} at {}.",
            g.mover[0], m.part, state_text(m.state), other.map_or("-1".to_string(), |i| i.to_string()), plural(g.pairs.len() as f64 / 2.0, "edge", "edges")
        ));
    }
    let o = RunEditOfO { layer, all_states: opts.all_states, keep: opts.keep_look, sources: opts.sources.as_ref(), what };
    run_edit_of(d, c, &o, laid, notes)
}

// ------------------------------------------------------------------ Weld, Flip, Align, Snap

/// weldUVs(target, opts?): puts the picked corners at each 3D spot of a part on their mean UV (Blender's Merge at
/// Center): only the corners picked, so two islands meant to stay apart stay apart unless both sides are picked. The
/// look is kept on authored pixels unless keepLook is false.
#[derive(Clone)]
pub struct WeldUVs {
    pub target: UvTarget,
    pub opts: UvEditOpts,
}

impl Op for WeldUVs {
    fn label(&self) -> String {
        "Weld UVs".to_string()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let (d, c, opts) = (before.design(), before.companion(), &self.opts);
        let layer = opts.layer();
        let picks = picked_corners(d, c, &self.target, layer, WELD, None)?;
        let mut laid = laid_now(&picks, layer);
        let mut n = 0;
        for p in &picks {
            let pos = p.m.faces.shape.pos.view();
            let mut spots: JsMap<String, Vec<PickedUv>> = JsMap::new();
            for x in picked_uvs(std::slice::from_ref(p), &laid) {
                let v = p.m.faces.corners(x.face).start + x.corner as u32;
                spots.get_or_set(pos_key(pos.at(v)), Vec::new).push(x);
            }
            for list in spots.values() {
                // A face counts once at a spot (its triangles' corners there share its UV), so the mean is the faces'.
                let mut seen = HashSet::new();
                let uvs: Vec<Vec2> = list.iter().filter(|x| seen.insert(x.face)).map(|x| x.uv).collect();
                if uvs.len() < 2 {
                    continue;
                }
                let mean = [0, 1].map(|k| uvs.iter().fold(0.0, |s, x| s + x[k]) / uvs.len() as f64);
                if list.iter().all(|x| x.uv == mean) {
                    continue;
                }
                n += 1;
                list.iter().for_each(|x| set_uv(&mut laid, x, mean));
            }
        }
        let note = format!("{} welded: the corners selected there put on their mean UV.", plural(f64::from(n), "spot", "spots"));
        let o = RunEditOfO { layer, all_states: opts.all_states, keep: opts.keep_look, sources: opts.sources.as_ref(), what: WELD };
        run_edit_of(d, c, &o, laid, vec![note]).map(UvEdited::made)
    }
}

/// An edit that slides the picked corners over a fixed image: `f` changes `laid`'s picked corners and says what it did.
fn slide<'a>(before: &State, what: &str, target: &UvTarget, opts: &UvEditOpts, f: impl FnOnce(&[PickedCorners], &mut Laid) -> Result<String, SohError>) -> Result<Made<'a>, SohError> {
    let (d, c, layer) = (before.design(), before.companion(), opts.layer());
    let picks = picked_corners(d, c, target, layer, what, None)?;
    let mut laid = laid_now(&picks, layer);
    let note = f(&picks, &mut laid)?;
    run_edit_of(d, c, &RunEditOfO { layer, all_states: opts.all_states, keep: Some(false), sources: None, what }, laid, vec![note]).map(UvEdited::made)
}

/// Its name in a note.
fn axis_name(k: usize) -> &'static str {
    ["u", "v"][k]
}

/// flipUVs(target, axis, opts?): mirrors the picked corners' u or v about the middle of their UV bounds, over a fixed image.
#[derive(Clone)]
pub struct FlipUVs {
    pub target: UvTarget,
    /// 0 for u, 1 for v.
    pub axis: usize,
    pub opts: UvEditOpts,
}

impl Op for FlipUVs {
    fn label(&self) -> String {
        "Flip UVs".to_string()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        slide(before, FLIP, &self.target, &self.opts, |picks, laid| {
            let k = self.axis;
            let all = picked_uvs(picks, laid);
            let mid = middle_of(all.iter().map(|x| x.uv)).unwrap_or([0.0; 2]);
            for x in &all {
                let mut q = x.uv;
                q[k] = 2.0 * mid[k] - x.uv[k];
                set_uv(laid, x, q);
            }
            Ok(format!("{} flipped in {} about {}.", plural(all.len() as f64, "corner", "corners"), axis_name(k), to_fixed(mid[k], 4)))
        })
    }
}

/// alignUVs(target, axis, opts?): sets the picked corners' u or v (auto: the one they spread least along) to their mean,
/// over a fixed image. Auto reads the spread as an image of `aspect` (its width over its height) shows it; left out, or
/// 1, in plain UV.
#[derive(Clone)]
pub struct AlignUVs {
    pub target: UvTarget,
    /// 0 for u, 1 for v, None for auto.
    pub axis: Option<usize>,
    pub opts: UvEditOpts,
}

impl Op for AlignUVs {
    fn label(&self) -> String {
        "Align UVs".to_string()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        slide(before, ALIGN, &self.target, &self.opts, |picks, laid| {
            let all = picked_uvs(picks, laid);
            let spread = |k: usize| all.iter().fold(f64::NEG_INFINITY, |a, x| js_max(a, x.uv[k])) - all.iter().fold(f64::INFINITY, |a, x| js_min(a, x.uv[k]));
            let k = self.axis.unwrap_or_else(|| if spread(0) * self.opts.aspect.unwrap_or(1.0) <= spread(1) { 0 } else { 1 });
            let mean = all.iter().fold(0.0, |s, x| s + x.uv[k]) / js_max(1.0, all.len() as f64);
            for x in &all {
                let mut q = x.uv;
                q[k] = mean;
                set_uv(laid, x, q);
            }
            Ok(format!("{} aligned: {} set to {}.", plural(all.len() as f64, "corner", "corners"), axis_name(k), to_fixed(mean, 4)))
        })
    }
}

/// snapUVsToTexel(target, opts?): puts each picked corner on the nearest texel corner of the image its face shows (its
/// slot's image or library texture, at its own size: image_size_of), over a fixed image. The Effects layer is refused:
/// its frames' sizes are the game's own.
#[derive(Clone)]
pub struct SnapUVsToTexel {
    pub target: UvTarget,
    pub opts: UvEditOpts,
}

impl Op for SnapUVsToTexel {
    fn label(&self) -> String {
        "Snap UVs to texels".to_string()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        if self.opts.layer() == UvLayer::Effect {
            return Err(SohError::new(format!("{SNAP}: effect frames are the game's own images, so their texel size isn't known here; snap works on the Base layer. Nothing was changed.")));
        }
        slide(before, SNAP, &self.target, &self.opts, |picks, laid| {
            let mut n = 0;
            for p in picks {
                for x in picked_uvs(std::slice::from_ref(p), laid) {
                    let [w, h] = image_size_of(before.design(), slot_of_face((&p.m.faces, x.face))?)?;
                    set_uv(laid, &x, [js_round(x.uv[0] * w) / w, js_round(x.uv[1] * h) / h]);
                    n += 1;
                }
            }
            Ok(format!("{} snapped to texel corners.", plural(f64::from(n), "corner", "corners")))
        })
    }
}
