// SPDX-License-Identifier: MIT
//! Local changes to placed props (build/prop-overrides.ts): each placed part compared with its library part as placed,
//! Revert Overrides and Duplicate Linked.
//!
//! Prior art: Unity's per-property prefab override marks and Revert; Blender's library override Reset.

use crate::companion::game_textures::carried;
use crate::api::plain;
use crate::build::kit::{add_slots, check_copied, faces_of, grouped, list_carried, quoted_text, triangles_in, with_added, CarriedSlot, NewIds, SlotMap, SlotWords};
use crate::build::pictures::{bring, cached_slots, carry, Brought, Incoming, Shown};
use crate::build::paste::{ties_of, with_ties};
use crate::build::place_props::{cached_prop_groups, first_free, moved_record, placed_record, prop_door_path_note, put_placed_props, same_door_records, text_of, unused_placed};
use crate::build::rooms::num_setting;
use crate::build::ties::{tied_refs, TiedRefsResult};
use crate::companion::doors::{door_record_of, with_door_record};
use crate::companion::placed_props::{cached_parts, placed_of, placed_props_of};
use crate::companion::types::{CachedProp, DoorMade, DoorRecord, PlacedPart, PlacedProp, PlacedRoom};
use crate::companion::BakedMesh;
use crate::companion::{Companion, Rec, StationSet, Text};
use crate::format::binary::Writer;
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::{DOOR, TURRET};
use crate::format::parts::{part_family, station_layout, Family, Part, PartBody, PartHeader, PartId, StateMesh, StationLayout};
use crate::geometry::rasterise::FUZZ;
use crate::js::json::Map;
use crate::js::jsnum::to_js_string;
use crate::js::map::{JsMap, JsSet};
use crate::mesh::Mesh;
use crate::model::args::{field, in_front, FromValue};
use crate::model::body_common::body_version;
use crate::model::change::{ChangeEvent, PartIds};
use crate::model::commands::{check_matrix, check_part_round_trip, copy_part_as, max_parts, motions_with_reseats};
use crate::model::edit::{Cx, Made, Op, State};
use crate::interior::dim_fixes::{panes, plain_part, Lifted};
use crate::interior::room_light::{baked_in, light_here, unlit, with_lit, LightHere, Lit, LitCorners};
use crate::interior::saved_rooms::{bring_rooms, copy_rooms, frame_here, furniture_back, record_parts, rooms_brought, rooms_differ, set_placed_room};
use crate::interior::work::Work;
use crate::model::hull_motion::MadeFrom;
use crate::model::mat4::{multiply, Mat4};
use crate::model::pads::{read_pads, set_pads};
use crate::model::settings::write_settings;
use crate::model::state_parts::{decode_state_meshes, decode_turret, encode_turret, with_state_meshes, TurretBody};
use crate::model::transform::{clear_silhouette, moved_mark_offsets, point_of};
use crate::planned::Makers;
use crate::vec3::Vec3;
use crate::wire::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.add("revertPropOverrides", |a, _| Ok(Arc::new(RevertPropOverridesCommand { target: a.typed(0, "revertPropOverrides: target")? })));
    makers.add("duplicatePlacedProps", |a, _| {
        let keys = match a.value(0)? {
            Some(Value::List(l)) if !l.is_empty() => l.iter().map(|k| Text::from_value(k, "").ok().filter(|k| *k != "")).collect(),
            _ => None,
        };
        let placed: Vec<Text> = keys.ok_or_else(|| plain::must_be("duplicatePlacedProps: placed", "a list of one or more placed prop keys, like ['placed-1']"))?;
        Ok(Arc::new(DuplicatePlacedPropsCommand { placed, m: a.matrix(1)? }))
    });
}

/// A placed part's overrides: its shape, its paint, or both, differ from its library part's; `module`, there only when
/// true, says a station's, console's or turret's module does; `spots`, there only when true, says a station's or
/// console's crew spots do (withCrewSpotsOf).
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct PartOverride {
    pub shape: bool,
    pub paint: bool,
    pub module: bool,
    pub spots: bool,
}

/// What refuses a revert.
pub const REVERT_WHAT: &str = "can't revert the overrides";
/// Refused when the target holds nothing to set back.
pub const NOTHING_TO_REVERT: &str = "nothing to revert: its parts match the library as this design last read it";
/// Said of a step on placed props that is run without its companion. Every op here has one, so nothing refuses with it.
pub const PROPS_COMPANION_NEEDED: &str = "it reads the design's placed props, so it runs on the design with its companion";
/// What refuses a duplicate of placed props.
pub const DUPLICATE_PLACED_WHAT: &str = "can't duplicate the placed props";

/// Refused for a part outside every linked placed prop.
pub fn not_in_linked_prop_refusal(id: PartId) -> String {
    format!("part {id} isn't in a linked placed prop")
}

/// Refused for a placed prop key the design doesn't hold.
pub fn no_placed_prop_refusal(key: &Text) -> String {
    format!("there is no placed prop {}", quoted_text(&text_of(key)))
}

/// Ids as a sentence lists them: "4", "4 and 5", "4, 5 and 6".
pub(crate) fn list_ids(ids: &[PartId]) -> String {
    match ids {
        [] => String::new(),
        [one] => one.to_string(),
        [rest @ .., last] => format!("{} and {last}", crate::build::kit::id_texts(rest).join(", ")),
    }
}

/// One word for one part, another for more.
pub(crate) fn one<'a>(ids: &[PartId], a: &'a str, b: &'a str) -> &'a str {
    if ids.len() == 1 { a } else { b }
}

/// "Part 4", "Parts 4 and 5".
pub(crate) fn parts_text(ids: &[PartId]) -> String {
    format!("{} {}", one(ids, "Part", "Parts"), list_ids(ids))
}

/// The note for a revert placing deleted members again: they come back under the lowest free ids, beside any part their
/// shape was joined into, separated into or cut into since placing (that part is the user's and stays as it is).
pub fn prop_parts_back_note(prop: &str, ids: &[PartId]) -> String {
    let word = one(ids, "part", "parts");
    format!(
        "The prop \"{prop}\" has its deleted {word} back as {word} {}. Where one was joined into another part, separated or cut since placing, that other part stays as it is beside it.",
        list_ids(ids)
    )
}

/// The note for a door reverted while parts outside its prop are tied to it (helpers a rebuild added): they stay plain
/// parts.
pub fn prop_helpers_kept_note(prop: &str, ids: &[PartId]) -> String {
    format!(
        "{} tied to the door of the prop \"{prop}\" {} in the prop, so {} as {}.",
        parts_text(ids),
        one(ids, "isn't", "aren't"),
        one(ids, "it stays", "they stay"),
        one(ids, "it is", "they are")
    )
}

/// The note for stations or consoles whose library part stores its crew spots another way: they keep their own.
pub fn prop_spots_kept_note(prop: &str, path: &str, ids: &[PartId]) -> String {
    format!("{} of the prop \"{prop}\" {} own crew spots, since the library's part in {path} stores them another way.", parts_text(ids), one(ids, "keeps its", "keep their"))
}

/// The note for paths whose library path stores its ends another way: they keep their old ends.
pub fn prop_ends_kept_note(prop: &str, path: &str, ids: &[PartId]) -> String {
    format!("{} of the prop \"{prop}\" {} old ends, since the library's path in {path} stores its ends another way.", parts_text(ids), one(ids, "keeps its", "keep their"))
}

// ------------------------------------------------------------------ comparing

/// How far apart two normals may be and still be the same: a turn measured back rounds them, a relight moves them far
/// more.
const NORMAL_NEAR: f64 = 1e-4;

fn near(a: f64, b: f64, by: f64) -> bool {
    a == b || (a - b).abs() <= by
}

fn near_all(a: &[f64], b: &[f64], by: f64) -> bool {
    a.iter().zip(b).all(|(a, b)| near(*a, *b, by))
}

/// Faces `a` (placed) against `b` (expected) where they correspond (the same count and, face by face, the same type and
/// triangle count): whether their shape differs and whether their paint does; null when they don't correspond. Which of them
/// are joined into one face is neither: nothing of the ship is changed by it. Also used
/// by updatePropsCommand (prop-update.ts).
pub fn face_diff(a: &Arc<Mesh>, b: &Arc<Mesh>) -> Option<PartOverride> {
    if a.shape.topo.kind != b.shape.topo.kind || a.shape.topo.start != b.shape.topo.start {
        return None;
    }
    if Arc::ptr_eq(a, b) {
        return Some(PartOverride::default());
    }
    let (pa, pb, na, nb) = (a.shape.pos.view(), b.shape.pos.view(), a.nrm.view(), b.nrm.view());
    let edge = |x: &[u8; 48], y: &[u8; 48]| near_all(&point_of(x, 0), &point_of(y, 0), FUZZ) && near_all(&point_of(x, 24), &point_of(y, 24), FUZZ);
    let edges = |f: u32| {
        let (x, y) = (a.face_edges(f), b.face_edges(f));
        x.len() == y.len() && x.iter().zip(y).all(|(x, y)| edge(x, y))
    };
    let corners = 0..a.corners_len() as u32;
    let same_shape = (0..a.faces()).all(edges) && corners.clone().all(|c| near_all(pa.at(c), pb.at(c), FUZZ) && near_all(na.at(c), nb.at(c), NORMAL_NEAR));
    let same_paint = (0..a.faces()).all(|f| a.attr(f) == b.attr(f)) && corners.clone().all(|c| near_all(&a.uv.at(c), &b.uv.at(c), FUZZ) && a.trailer(c) == b.trailer(c));
    Some(PartOverride { shape: !same_shape, paint: !same_paint, ..PartOverride::default() })
}

/// The state meshes of a state part, or null when it has none or they don't decode.
pub fn meshes_of(p: &Part) -> Option<&[StateMesh]> {
    decode_state_meshes(p).ok().flatten().map(|b| &b.meshes[..])
}

/// The bytes a part's stored points sit in (moved_mark_offsets): a path's body, a list's or quad's suffix.
fn mark_bytes(p: &Part) -> &[u8] {
    match &p.body {
        PartBody::List { suffix, .. } | PartBody::Quad { suffix, .. } => suffix,
        PartBody::Path(b) => b,
        PartBody::State(_) => &[],
    }
}

/// A path's ends, or a station's or console's crew spots: the stored points and directions within FUZZ of the expected
/// part's.
fn same_marks(a: &Part, b: &Part) -> bool {
    let marks = moved_mark_offsets(a);
    let (x, y) = (mark_bytes(a), mark_bytes(b));
    marks == moved_mark_offsets(b) && marks.iter().all(|o| near_all(&point_of(x, *o), &point_of(y, *o), FUZZ))
}

/// Turrets `a` and `b` posed alike: pivots, axes, muzzle, firing direction and gunner place within FUZZ, the pivot limits
/// within FUZZ, and the gunner's facing and the sight stored or not alike and within FUZZ. True for any other part type;
/// false for a turret whose body doesn't decode.
fn same_pose(a: &Part, b: &Part) -> bool {
    if a.ty != TURRET {
        return true;
    }
    let (Ok(x), Ok(y)) = (decode_turret(a), decode_turret(b)) else { return false };
    let points = |t: &TurretBody| [t.base_axis, t.base_pivot, t.gun_axis, t.gun_emit_loc, t.gun_emit_vec, t.gunner_location, t.gun_pivot];
    let limits = |t: &TurretBody| [t.base_pivot_max, t.base_pivot_min, t.gun_pivot_max, t.gun_pivot_min].map(f64::from);
    let opt = |u: &Option<Vec3>, w: &Option<Vec3>| match (u, w) {
        (Some(u), Some(w)) => near_all(u, w, FUZZ),
        (u, w) => u.is_none() && w.is_none(),
    };
    points(x).iter().zip(&points(y)).all(|(u, w)| near_all(u, w, FUZZ)) && near_all(&limits(x), &limits(y), FUZZ) && opt(&x.gunner_facing, &y.gunner_facing) && opt(&x.gun_sight_loc, &y.gun_sight_loc)
}

/// Turret `p` posed as turret `e` (its library part as placed): `e`'s pivots, axes, limits, muzzle, firing direction,
/// gunner place, gunner's facing and sight, with `p`'s own state meshes, stored state, module and gunner posture. The
/// pose is the turret's geometry, so it goes with the shape: Update Props and Revert give it where they give the shape.
/// `p` itself for any other part type. Throws SohError for a turret whose body doesn't decode.
pub fn with_pose_of(p: &Arc<Part>, e: &Part) -> Result<Arc<Part>, SohError> {
    let PartBody::State(s) = &p.body else { return Ok(p.clone()) };
    if p.ty != TURRET || e.ty != TURRET {
        return Ok(p.clone());
    }
    let (mine, lib) = (decode_turret(p)?, decode_turret(e)?);
    let posed = TurretBody { gunner_position: mine.gunner_position, module: mine.module, ..lib.clone() };
    Ok(Arc::new(encode_turret(p, s.current, s.meshes.clone(), &posed)?))
}

/// Whether `p` keeps crew spots in its suffix: a station or a console (stationLayout).
pub fn holds_crew_spots(p: &Part) -> bool {
    matches!(p.body, PartBody::Quad { .. }) && matches!(part_family(p.ty), Some(Family::Station | Family::Console))
}

/// Three big-endian doubles: one stored point.
const POINT_BYTES: usize = 24;

/// Station or console `p` with the crew spots of `e` (its library part as placed): the operator's place, the way they
/// face (stored or not, as `e` stores it, so the has-what bit follows), a fire control station's muzzle, a medic's
/// patient and the way they face, a transporter's pads. Every other byte (posture, module, effect, pad count) stays
/// `p`'s. `p` itself when nothing changes, or for a part with no crew spots. Null when the spots after the extras are
/// laid out another way (a medic's patient facing stored on one only, another pad count, another part version), so they
/// can't be matched.
pub fn with_crew_spots_of(p: &Arc<Part>, e: &Part) -> Result<Option<Arc<Part>>, SohError> {
    if !holds_crew_spots(p) {
        return Ok(Some(p.clone()));
    }
    let (PartBody::Quad { mesh, suffix: pb }, PartBody::Quad { suffix: eb, .. }) = (&p.body, &e.body) else { return Ok(None) };
    let (Some(sp), Some(se)) = (station_layout(p.ty, body_version(p), pb), station_layout(e.ty, body_version(e), eb)) else { return Ok(None) };
    // A station layout's spots after its extras (a fire control station's muzzle, a medic's patient, a transporter's pads),
    // from the extras on.
    let extra = |s: &StationLayout| -> Vec<usize> { [s.emit, s.patient, s.patient_facing].into_iter().flatten().chain(s.pads.iter().copied()).map(|o| o.wrapping_sub(s.extras)).collect() };
    let (rp, re) = (extra(&sp), extra(&se));
    let fits = |b: &[u8], s: &StationLayout, r: &[usize]| {
        [s.operator, s.facing].into_iter().flatten().chain(r.iter().map(|r| s.extras.wrapping_add(*r))).all(|o| o.checked_add(POINT_BYTES).is_some_and(|end| end <= b.len()))
    };
    if p.ty != e.ty || rp != re || sp.operator.is_none() != se.operator.is_none() || !fits(pb, &sp, &rp) || !fits(eb, &se, &re) {
        return Ok(None);
    }
    let extras = sp.extras.min(pb.len());
    let mut out: Vec<u8> = Vec::with_capacity(pb.len() + POINT_BYTES);
    if let (Some(at), Some(from), Some(posture)) = (sp.operator, se.operator, sp.posture) {
        // The bytes before the facing (has-what, m_Location, m_Module) with e's place, then e's facing when it stores one.
        out.extend_from_slice(&pb[..sp.facing.unwrap_or(extras)]);
        out[at..at + POINT_BYTES].copy_from_slice(&eb[from..from + POINT_BYTES]);
        out[posture] = if se.facing.is_some() { out[posture] | 0x80 } else { out[posture] & 0x7f };
        if let Some(f) = se.facing {
            out.extend_from_slice(&eb[f..f + POINT_BYTES]);
        }
    } else {
        out.extend_from_slice(&pb[..extras]);
    }
    let tail = out.len();
    out.extend_from_slice(&pb[extras..]);
    for r in &re {
        out[tail + r..tail + r + POINT_BYTES].copy_from_slice(&eb[se.extras + r..se.extras + r + POINT_BYTES]);
    }
    // Within FUZZ is the same: a prop turned as a whole leaves its spots a rounding off the library's.
    let next = Arc::new(p.with_body(PartBody::Quad { mesh: mesh.clone(), suffix: out.into() }));
    Ok(Some(if same_marks(p, &next) { p.clone() } else { next }))
}

/// `with_crew_spots_of` for a transporter with another number of pads as well: it takes `e`'s pads, how many there are and where.
pub fn with_spots_and_pads_of(p: &Arc<Part>, e: &Arc<Part>) -> Result<Option<Arc<Part>>, SohError> {
    if let Some(np) = with_crew_spots_of(p, e)? {
        return Ok(Some(np));
    }
    let (mine, theirs) = (read_pads(p), read_pads(e));
    if p.ty != e.ty || mine.len() == theirs.len() { Ok(None) } else { with_crew_spots_of(&set_pads(p, &theirs)?, e) }
}

/// Placed part `p` against `e`, its cached part moved by its placement: its shape and paint differ or not. Faces that
/// don't correspond (in any state of a state part) make a shape override with paint reported following, since no face can
/// be told apart. A state part's stored state and every setting are left out.
pub fn part_diff(p: &Part, e: &Part) -> PartOverride {
    let differs = PartOverride { shape: true, ..PartOverride::default() };
    if p.ty != e.ty {
        return differs;
    }
    match (&p.body, &e.body) {
        (PartBody::List { mesh: a, .. }, PartBody::List { mesh: b, .. }) | (PartBody::Quad { mesh: a, .. }, PartBody::Quad { mesh: b, .. }) => face_diff(a, b).unwrap_or(differs),
        (PartBody::Path(_), PartBody::Path(_)) => PartOverride { shape: !same_marks(p, e), ..PartOverride::default() },
        (PartBody::State(_), PartBody::State(_)) => {
            let (x, y) = match (meshes_of(p), meshes_of(e)) {
                (Some(x), Some(y)) => (x, y),
                (None, None) => return PartOverride::default(),
                _ => return differs,
            };
            if x.len() != y.len() || x.iter().zip(y).any(|(a, b)| a.state != b.state) {
                return differs;
            }
            let mut all = PartOverride { shape: !same_pose(p, e), ..PartOverride::default() };
            for (a, b) in x.iter().zip(y) {
                let Some(d) = face_diff(&a.mesh, &b.mesh) else { return differs };
                all.shape |= d.shape;
                all.paint |= d.paint;
            }
            all
        }
        _ => differs,
    }
}

/// The module a station, console or turret stores (its `module` setting), or null when it has no place for one.
pub fn module_setting(p: &Part) -> Option<f64> {
    num_setting(p, "module")
}

/// A placed prop's slot map as a Map.
pub fn slot_map(slots: &BTreeMap<u8, u8>) -> SlotMap {
    slots.iter().map(|(k, v)| (*k, *v)).collect()
}

/// Cached part `src` as placed part `x` should be: moved by its placement under its id, its faces where its pictures are.
pub(crate) fn expected_part(src: &Arc<Part>, x: &PlacedPart, shown: &Shown, what: &str) -> Result<Arc<Part>, SohError> {
    shown.on(&copy_part_as(src, x.id, what, Some(&x.matrix))?)
}

/// Cached part `src` as placed part `x` should be, with the room light that was baked into it in its library and without.
pub(crate) fn expected_lit(entry: &CachedProp, src: &Arc<Part>, x: &PlacedPart, shown: &Shown, what: &str) -> Result<Lit, SohError> {
    let part = expected_part(src, x, shown, what)?;
    let bare = unlit(src, entry.baked.as_ref().and_then(|b| b.parts.get(&src.id)))?;
    let bare = if Arc::ptr_eq(&bare, src) { part.clone() } else { expected_part(&bare, x, shown, what)? };
    Ok(Lit { part, bare })
}

/// The note for parts whose baked light went with the faces it was on, as their library's part has others. A draft for the owner's text pass.
pub(crate) fn prop_light_lost_note(prop: &str, path: &str, ids: &[PartId]) -> String {
    let (its, it) = (one(ids, "its shape", "their shapes"), one(ids, "it", "them"));
    format!("{} of the prop \"{prop}\" took {its} from {path}, so the light baked into {it} here is gone. Bake the room's light again.", parts_text(ids))
}

/// What a kept override depends on beside its part: its library part's text, its placement and where its pictures are, and the records of the
/// light baked into the two.
#[derive(PartialEq)]
pub struct OverrideKey {
    text: Text,
    matrix: Mat4,
    shown: Arc<Shown>,
    baked: [Option<Vec<BakedMesh>>; 2],
}

/// Placed part `p`'s override against member text `text` of `ref`'s prop `prop` placed by `x`, memoized; null when it
/// follows. `baked`: the records of the light in both.
fn override_of(p: &Arc<Part>, x: &PlacedPart, shown: &Shown, src: Option<&Arc<Part>>, baked: [Option<&Vec<BakedMesh>>; 2]) -> Option<PartOverride> {
    let work = |src: &Arc<Part>| -> Result<PartOverride, SohError> {
        let e = expected_part(src, x, shown, "propOverrides")?;
        let mut r = part_diff(p, &e);
        // Light baked into a room is no paint of the user's.
        if r.paint && baked.iter().any(|b| b.is_some()) {
            r.paint = part_diff(&*unlit(p, baked[0])?, &*expected_part(&unlit(src, baked[1])?, x, shown, "propOverrides")?).paint;
        }
        r.module = matches!((module_setting(p), module_setting(&e)), (Some(a), Some(b)) if a != b);
        // Spots the library lays out another way (with_crew_spots_of gives None) can't be told apart from a change made
        // here, so they read as no override: Revert Overrides is never promised for spots it could not set back.
        r.spots = holds_crew_spots(p) && with_spots_and_pads_of(p, &e)?.is_some_and(|s| !Arc::ptr_eq(&s, p));
        Ok(r)
    };
    let r = work(src?).unwrap_or(PartOverride { shape: true, ..PartOverride::default() });
    Some(r).filter(|r| *r != PartOverride::default())
}

/// Each placed part of a linked prop that differs from its cached part moved by its placement, by part id: its shape, its
/// paint, or both (paint: attribute bytes, UVs within FUZZ, extra bytes; shape: edges, triangles, positions within FUZZ
/// and normals within 1e-4, every state mesh of a state part, a path's ends; the light a bake left in either is no paint), and `module: true` when a station's,
/// console's or turret's module isn't the library's. Faces that don't correspond make a shape override with `paint:
/// false`. Other settings and a state part's stored state are never compared. Memoized per part object and cached member,
/// so asking again after an edit compares only the parts it changed.
pub fn prop_overrides(d: &Arc<Design>, c: &Arc<Companion>) -> BTreeMap<PartId, PartOverride> {
    let mut out = BTreeMap::new();
    let Some(props) = &c.props else { return out };
    let windows: HashSet<PartId> = panes(c).map(|x| x.0).collect();
    let lit = baked_in(c);
    for pp in props.placed.values() {
        let Some(lib) = props.libraries.get(&pp.library) else { continue };
        let Some(entry) = lib.cache.get(&pp.prop) else { continue };
        let shown = Arc::new(Shown::of(d, c, &cached_slots(entry), &pp.slots));
        let mut cached: Option<JsMap<String, Arc<Part>>> = None;
        for x in &pp.parts {
            let (Some(part), Some(text)) = (d.parts.held(x.id), entry.parts.get(&x.from)) else { continue };
            // A window whose inner side has a light of its own is still the window its library has.
            let whole = windows.contains(&x.id).then(|| plain_part(d, c, x.id)).flatten();
            let part = whole.as_ref().unwrap_or(part);
            let kept = &part.memo.get_or_init(Default::default).prop_override;
            let mine = lit.and_then(|b| b.parts.get(&x.id));
            // The library's number of the part is asked for only where there is a record to find by it.
            let theirs = entry.baked.as_ref().and_then(|b| b.parts.get(&cached.get_or_insert_with(|| cached_parts(lib, &pp.prop)).get(&text_of(&x.from))?.id));
            let r = kept.find(|k| k.matrix == x.matrix && k.shown == shown && k.text == *text && k.baked[0].as_ref() == mine && k.baked[1].as_ref() == theirs).unwrap_or_else(|| {
                let cached = cached.get_or_insert_with(|| cached_parts(lib, &pp.prop));
                let r = override_of(part, x, &shown, cached.get(&text_of(&x.from)), [mine, theirs]);
                kept.set(OverrideKey { text: text.clone(), matrix: x.matrix, shown: shown.clone(), baked: [mine.cloned(), theirs.cloned()] }, r);
                r
            });
            if let Some(r) = r {
                out.insert(x.id, r);
            }
        }
    }
    out
}

// ------------------------------------------------------------------ shared by revert, duplicate and update

/// Writes one setting, refused in `at`'s words.
pub(crate) fn with_module(p: &Part, module: f64, at: &str) -> Result<Arc<Part>, SohError> {
    let mut m = Map::new();
    m.insert("module".to_owned(), Value::Num(module));
    Ok(Arc::new(write_settings(p, &m).map_err(|e| in_front(at, e))?))
}

/// check_part_round_trip, refused in `at`'s words.
pub(crate) fn round_trips(p: &Arc<Part>, at: &str) -> Result<(), SohError> {
    check_part_round_trip(p).map_err(|e| in_front(at, e))
}

/// Path `p` with the ends of `e`; None when the two store them another way.
pub(crate) fn with_ends_of(p: &Arc<Part>, e: &Part) -> Option<Arc<Part>> {
    let (PartBody::Path(mine), PartBody::Path(lib)) = (&p.body, &e.body) else { return None };
    let marks = moved_mark_offsets(e);
    if marks != moved_mark_offsets(p) {
        return None;
    }
    let mut w = Writer::new();
    w.raw(mine);
    for off in marks {
        w.buf[off..off + POINT_BYTES].copy_from_slice(&lib[off..off + POINT_BYTES]);
    }
    Some(Arc::new(p.with_body(PartBody::Path(w.buf.into()))))
}

/// A list's or quad's part with other faces, its suffix kept; another kind of part as it is.
pub(crate) fn with_faces(p: &Arc<Part>, mesh: &Arc<Mesh>) -> Arc<Part> {
    let mesh = mesh.clone();
    match &p.body {
        PartBody::List { suffix, .. } => Arc::new(p.with_body(PartBody::List { mesh, suffix: suffix.clone() })),
        PartBody::Quad { suffix, .. } => Arc::new(p.with_body(PartBody::Quad { mesh, suffix: suffix.clone() })),
        _ => p.clone(),
    }
}

/// The ties that name one of `ids`.
pub(crate) fn ties_among(mut ties: TiedRefsResult, ids: &JsSet<PartId>) -> TiedRefsResult {
    ties.values = ties.values.into_entries().filter(|(_, id)| ids.has(&PartId(*id as u16))).collect();
    ties
}

/// Refuses more parts than a design holds, in fewer words than a placement's.
pub(crate) fn check_most_parts(count: usize, what: &str) -> Result<(), SohError> {
    let most = max_parts() as usize;
    if count > most {
        return Err(SohError::new(format!("{what}: the design would hold more than {} parts, the most the game gives a part id to. Nothing was changed.", grouped(most))));
    }
    Ok(())
}

/// A door's record from a cached one, moved by its placement, with the ids its helpers have here.
pub(crate) fn record_from(rec: &DoorRecord<Text>, id: PartId, m: &Mat4, id_of: &dyn Fn(&Text) -> Option<PartId>, was: Option<&DoorRecord>) -> Result<DoorRecord, SohError> {
    let bare = DoorRecord { motion: rec.motion, preset: rec.preset, sides: None, made: DoorMade { voids: vec![], paths: vec![], lining: vec![] }, normal: rec.normal, along: rec.along };
    let ids = |l: &[Text]| l.iter().filter_map(id_of).collect();
    let made = DoorMade { voids: ids(&rec.made.voids), paths: ids(&rec.made.paths), lining: ids(&rec.made.lining) };
    Ok(DoorRecord { sides: was.and_then(|w| w.sides), made, ..moved_record(&bare, id, m)? })
}

/// What a revert takes: a placed prop by key, or one placed part by id.
#[derive(Clone)]
pub enum PropTarget {
    Placed { placed: Text },
    Part { part: PartId },
}

/// Target `t` resolved to its placed prop, refused (in `what`'s words) when it names none.
fn resolve_target(c: &Arc<Companion>, t: &PropTarget, what: &str) -> Result<(Text, PlacedProp, Option<PartId>), SohError> {
    match t {
        PropTarget::Placed { placed: key } => {
            let placed = c.props.as_ref().and_then(|p| p.placed.get(key)).ok_or_else(|| SohError::new(format!("{what}: {}", no_placed_prop_refusal(key))))?;
            Ok((key.clone(), placed.clone(), None))
        }
        PropTarget::Part { part } => {
            let found = placed_of(c, *part).ok_or_else(|| SohError::new(format!("{what}: {}", not_in_linked_prop_refusal(*part))))?;
            Ok((found.key, found.placed, Some(*part)))
        }
    }
}

// ------------------------------------------------------------------ Revert Overrides

/// Revert Overrides: the overridden parts of placed prop `placed`, or part `part` alone, set back to the cached part
/// moved by its placement, its slots mapped as placed; for a placed prop, the members the user deleted (its `removed`)
/// placed again under the lowest free ids, where the prop stands (`frame_here`), their ties to the other members renumbered, their groups
/// as a placement gives them, and their stable ids taken out of `removed` by its companion step. Reverted parts keep
/// their ids, groups and settings (a door's stored state, access and switches too): only faces are set (every state mesh
/// of a state part, a turret's pose with them, a path's ends), a station's, console's or turret's module, and a station's
/// or console's crew spots. A path whose library path stores its ends another way (another count or layout of marks, from
/// another part version) keeps its ends, with propEndsKeptNote; a station whose library part stores its crew spots
/// another way keeps its own, with propSpotsKeptNote. A reverted door's record is set from the cached one moved by the
/// door's placement (its helpers renumbered, its sides kept), so the record never names a motion its states don't have;
/// parts tied to the door from outside its prop (helpers a rebuild added) stay plain parts, named in a note, but for one that
/// stands in for a helper of the prop's own that is gone: the record names it. A slot the
/// cached parts use and the placed prop doesn't map is carried in from the cached palette. One undo step, "Revert
/// Overrides". Refuses, changing nothing: a part outside every linked placed prop, an unknown placed prop, and a target
/// with nothing to revert.
#[derive(Clone)]
pub struct RevertPropOverridesCommand {
    pub target: PropTarget,
}

/// What a revert did, for the companion.
struct Reverted {
    key: Text,
    added: Vec<(PartId, Text)>,
    /// Where those stand, and what the library's prop was read as.
    at: Mat4,
    of: Arc<CachedProp>,
    slots: BTreeMap<u8, u8>,
    records: Vec<(PartId, DoorRecord)>,
    carried: Vec<CarriedSlot>,
    brought: Brought,
    /// The light baked here that lies on the library's faces now.
    lit: Vec<(PartId, Vec<LitCorners>)>,
}

impl Op for RevertPropOverridesCommand {
    fn label(&self) -> String {
        "Revert Overrides".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let c = before.given_companion(|| format!("{REVERT_WHAT}: {PROPS_COMPANION_NEEDED}"))?;
        // A copy of a saved room goes back with its rooms, and a part in a fix of a room's light without the fix, which is made again.
        if let Ok((key, pp, part)) = resolve_target(c, &self.target, REVERT_WHAT) {
            let cached = c.props.as_ref().and_then(|p| p.libraries.get(&pp.library)?.cache.get(&pp.prop).cloned());
            let whole = part.is_none() && pp.room.is_some();
            if let Some(cached) = cached.filter(|_| whole || pp.parts.iter().any(|x| plain_part(before.design(), c, x.id).is_some())) {
                return revert_rooms(before, &self.target, &key, &pp, &cached, whole);
            }
        }
        let (design, change, m) = revert_prop_overrides(before.design(), c, &self.target)?;
        let motions = motions_with_reseats(before.design(), &design, vec![]);
        Ok(Made::new(design, change).moving(motions).recording(move |c, d| record_reverted(d, &c, m)))
    }
}

fn record_reverted(d: &Arc<Design>, c: &Arc<Companion>, m: Reverted) -> Result<Arc<Companion>, SohError> {
    // The texture list follows the slots carried in (final review I2), as paste_parts and place_kit do.
    let mut out = with_lit(d, &list_carried(&m.brought.record(c), &m.carried), &m.lit)?;
    for (id, r) in &m.records {
        out = with_door_record(&out, *id, Some(r))?;
    }
    let props = placed_props_of(&out);
    let Some(was) = props.placed.get(&m.key) else { return Ok(out) };
    let mut now = was.clone();
    now.removed.retain(|s| !m.added.iter().any(|a| a.1 == *s));
    let back: Vec<PartId> = m.added.iter().map(|a| a.0).collect();
    now.parts.extend(m.added.into_iter().map(|(id, from)| PlacedPart { id, from, matrix: m.at }));
    now.slots = m.slots;
    // A station that is back has the set its library gave it.
    out = record_parts(&out, &now, &m.of, &back, false)?;
    let mut next = (*props).clone();
    next.placed.insert(m.key, now);
    back_from_cache(d, &put_placed_props(&out, next, REVERT_WHAT)?)
}

/// The marks of the game's textures on what came back from the caches.
fn back_from_cache(d: &Arc<Design>, c: &Arc<Companion>) -> Result<Arc<Companion>, SohError> {
    let game = placed_props_of(c).game.clone();
    game.map_or_else(|| Ok(c.clone()), |g| carried(d, c, &g))
}

/// The revert of a copy of a saved room: its parts, then its rooms when it is reverted `whole`.
fn revert_rooms<'a>(before: &State, target: &PropTarget, key: &Text, pp: &PlacedProp, cached: &Arc<CachedProp>, whole: bool) -> Result<Made<'a>, SohError> {
    let mut w = Work::begin(before)?;
    let mut fixes = Lifted::round(&mut w, std::slice::from_ref(pp))?;
    let nothing = format!("{REVERT_WHAT}: {NOTHING_TO_REVERT}");
    let mut added = vec![];
    match revert_prop_overrides(w.design(), w.companion(), target) {
        Ok((design, change, m)) => {
            added = m.added.iter().map(|a| a.0).collect();
            w.after(design, &change)?;
            let c = record_reverted(w.design(), w.companion(), m)?;
            w.change_companion(|x| *x = (*c).clone());
        }
        // Its parts may be as they were read while its rooms aren't.
        Err(e) if e.message == nothing && whole && rooms_differ(&w, pp, cached)? => {}
        Err(e) => return Err(e),
    }
    if whole {
        furniture_back(&mut w, key, cached)?;
        if let Some(b) = bring_rooms(&mut w, key, cached, cached, [&added, &added], true, &mut fixes)? {
            rooms_brought(&mut w, key, cached, cached, true, b)?;
        }
        let c = back_from_cache(w.design(), w.companion())?;
        w.change_companion(|x| *x = (*c).clone());
    }
    fixes.put_back(&mut w)?;
    Ok(w.finish(before))
}

fn revert_prop_overrides(d: &Arc<Design>, c: &Arc<Companion>, target: &PropTarget) -> Result<(Arc<Design>, ChangeEvent, Reverted), SohError> {
    let what = REVERT_WHAT;
    let no = |s: &str| SohError::new(format!("{what}: {s}"));
    let (key, placed, part) = resolve_target(c, target, what)?;
    let props = placed_props_of(c);
    // Reading the companion leaves out a placed prop without its library's cache, and members the cache lacks.
    let lib = props.libraries.get(&placed.library).ok_or_else(|| no("its library isn't among the design's"))?;
    let entry = lib.cache.get(&placed.prop).ok_or_else(|| no("the design holds no copy of its library's prop"))?;
    let cached = cached_parts(lib, &placed.prop);
    let source = |m: &Text| cached.get(&text_of(m)).ok_or_else(|| no("the design holds no copy of its library's prop"));
    let held = |id: PartId| d.parts.held(id);
    let over = prop_overrides(d, c);
    let targets: Vec<&PlacedPart> = placed.parts.iter().filter(|x| part.is_none_or(|p| p == x.id) && held(x.id).is_some()).collect();
    let reverting: Vec<&PlacedPart> = targets.iter().copied().filter(|x| over.contains_key(&x.id)).collect();
    let back: Vec<&Text> = placed.removed.iter().filter(|m| part.is_none() && cached.has(&text_of(m))).collect();
    // ---- the new ids for the members placed again, and every member's id here (by its id in the cache)
    let mut new_ids = NewIds::of(d);
    let stands = frame_here(c, &placed, entry)?;
    check_most_parts(d.parts.len() + back.len(), what)?;
    let mut added: Vec<PlacedPart> = vec![];
    for m in back {
        added.push(PlacedPart { id: new_ids.next(what)?, from: m.clone(), matrix: stands });
    }
    let mut here: JsMap<u32, u32> = JsMap::new();
    for x in placed.parts.iter().filter(|p| held(p.id).is_some()).chain(&added) {
        here.set(u32::from(source(&x.from)?.id.0), u32::from(x.id.0));
    }
    // ---- door records: a door among the targets (or placed again) has the cached record, moved and renumbered
    let id_here = |m: &Text| cached.get(&text_of(m)).and_then(|p| here.get(&u32::from(p.id.0))).map(|id| PartId(*id as u16));
    let mut records: Vec<(PartId, DoorRecord)> = vec![];
    let mut kept_helpers: JsSet<PartId> = JsSet::new();
    let placed_ids: JsSet<PartId> = placed.parts.iter().chain(&added).map(|p| p.id).collect();
    for x in targets.iter().copied().chain(&added) {
        let Some(rec) = entry.doors.get(&x.from).filter(|_| cached.get(&text_of(&x.from)).is_some_and(|p| p.ty == DOOR)) else { continue };
        let now = door_record_of(c, x.id);
        let mut want = record_from(rec, x.id, &x.matrix, &id_here, now.as_ref())?;
        // A helper the user deleted and a rebuild made again stands in for the prop's own: unnamed, the next rebuild would add a second.
        if let Some(now) = &now {
            let tied = |id: &PartId| held(*id).is_some_and(|p| num_setting(p, "assoc_part") == Some(f64::from(x.id.0)));
            let stands_in = |cached: usize, want: &mut Vec<PartId>, now: &[PartId]| {
                let gone = cached.saturating_sub(want.len());
                let made: Vec<PartId> = now.iter().filter(|id| tied(id) && !placed_ids.has(id) && !want.contains(id)).copied().take(gone).collect();
                want.extend(made);
            };
            stands_in(rec.made.voids.len(), &mut want.made.voids, &now.made.voids);
            stands_in(rec.made.paths.len(), &mut want.made.paths, &now.made.paths);
        }
        if now.as_ref().is_some_and(|now| same_door_records(now, &want)) {
            continue;
        }
        let named_again: Vec<PartId> = want.made.voids.iter().chain(&want.made.paths).copied().collect();
        records.push((x.id, want));
        // Parts tied to this door, or named by its record, from outside the prop: the user's, kept as they are.
        let tied = d.parts.iter().filter(|p| num_setting(p, "assoc_part") == Some(f64::from(x.id.0))).map(|p| p.id);
        let named = now.iter().flat_map(|r| r.made.voids.iter().chain(&r.made.paths).chain(&r.made.lining)).copied().filter(|id| held(*id).is_some());
        let mut outside: Vec<PartId> = tied.chain(named).filter(|id| !placed_ids.has(id) && !named_again.contains(id)).collect();
        outside.sort_unstable();
        for id in outside {
            kept_helpers.add(id);
        }
    }
    if reverting.is_empty() && added.is_empty() && records.is_empty() {
        return Err(no(NOTHING_TO_REVERT));
    }
    // ---- the pictures of the cached parts that the design lacks now, and slots for what the placed prop doesn't map
    let palette = cached_slots(entry);
    let parts = reverting.iter().copied().chain(&added).map(|x| source(&x.from)).collect::<Result<Vec<_>, _>>()?;
    let incoming = Incoming { palette: &palette, parts, list: None, from: placed.slots.clone(), sheets: None, whole: false };
    let words = SlotWords { what, source: "the prop's", move_in: "in the library", items: "the prop's", faces: "reverted" };
    let brought = bring(d, c, std::slice::from_ref(&incoming), &words)?;
    let d = &brought.design;
    let held = |id: PartId| d.parts.held(id);
    // The slots the reverted faces go back to aren't free, though no face may show them now.
    let mut used: JsSet<u8> = JsSet::new();
    for m in incoming.parts.iter().filter_map(|p| faces_of(p)).flatten() {
        add_slots(&mut used, m)?;
    }
    let taken = Shown::of(d, &brought.companion, &palette, &placed.slots).slots_shown(used.iter().copied());
    let (carried, shown) = carry(d, &brought.companion, &incoming, &taken, &words)?;
    let mut notes: Vec<String> = carried.notes.clone();
    let design = if carried.added > 0 { carried.put(d)? } else { d.clone() };
    let carried_now = carried.carried;
    let copying = added.iter().filter_map(|a| cached.get(&text_of(&a.from))).map(|p| triangles_in(p)).sum();
    check_copied(copying, what, "the deleted parts placed again hold", ". Nothing was changed.")?;
    // ---- the reverted parts: faces, and a station's, console's or turret's module
    let mut replaced: JsMap<PartId, Arc<Part>> = JsMap::new();
    let (mut ends_kept, mut spots_kept, mut light_lost, mut lit) = (vec![], vec![], vec![], vec![]);
    for x in &reverting {
        let (Some(p), Some(o)) = (held(x.id), over.get(&x.id)) else { continue };
        let at = format!("{what}: part {}", x.id);
        let theirs = expected_lit(entry, source(&x.from)?, x, &shown, &at).map_err(|e| in_front(&at, e))?;
        let mut e = theirs.part.clone();
        let mut np = p.clone();
        if o.shape || o.paint {
            let record = baked_in(c).and_then(|b| b.parts.get(&x.id));
            match light_here(&Lit { part: p.clone(), bare: unlit(p, record)? }, record, &theirs, &theirs)? {
                LightHere::Theirs => {}
                LightHere::Lost => light_lost.push(x.id),
                LightHere::Own(part, corners) => {
                    e = part;
                    lit.push((x.id, corners));
                }
            }
            match (&p.body, &e.body) {
                (PartBody::State(_), _) => {
                    let mine = meshes_of(p);
                    let want = meshes_of(&e).ok_or_else(|| SohError::new(format!("{at}: the library's part has state meshes that don't decode")))?;
                    let was = |i: usize| mine.and_then(|m| m.get(i)).filter(|m| m.state == want[i].state);
                    let reshaped: Vec<_> = (0..want.len()).filter(|&i| was(i).and_then(|m| face_diff(&m.mesh, &want[i].mesh)).is_none_or(|d| d.shape)).map(|i| want[i].state).collect();
                    np = Arc::new(with_state_meshes(&np, want.into(), &reshaped)?);
                    np = with_pose_of(&np, &e).map_err(|e| in_front(&at, e))?;
                }
                (PartBody::Path(_), PartBody::Path(_)) => match with_ends_of(p, &e) {
                    Some(n) => np = n,
                    None => ends_kept.push(x.id),
                },
                (_, PartBody::List { mesh, .. } | PartBody::Quad { mesh, .. }) => {
                    np = with_faces(p, mesh);
                    if o.shape {
                        np = Arc::new(clear_silhouette(&np)?);
                    }
                }
                _ => {}
            }
        }
        if let Some(module) = module_setting(&e).filter(|_| o.module) {
            np = with_module(&np, module, &at)?;
        }
        if o.spots {
            match with_spots_and_pads_of(&np, &e)? {
                None => spots_kept.push(x.id),
                Some(n) => np = n,
            }
        }
        round_trips(&np, &at)?;
        replaced.set(x.id, np);
    }
    // ---- the members placed again, and the ties of members kept to them
    let groups = cached_prop_groups(lib, &placed.prop, placed.room_group.as_ref().map(text_of).as_deref(), placed.back_group.as_ref().map(text_of).as_deref())?;
    let mut fresh: Vec<Arc<Part>> = vec![];
    for a in &added {
        let src = source(&a.from)?;
        let at = format!("{what}: the prop's member {}", text_of(&a.from));
        let ties = ties_of(src, a.id, &here, &at)?;
        let p = with_ties(copy_part_as(src, a.id, &at, Some(&stands))?, &ties).map_err(|e| in_front(&at, e))?;
        let mut p = shown.on(&p)?;
        let group = groups.get(&src.id).cloned().flatten().or_else(|| src.header.group.clone());
        if group != p.header.group {
            p = Arc::new(p.with_header(PartHeader { group, ..p.header.clone() }));
        }
        round_trips(&p, &at)?;
        fresh.push(p);
    }
    let added_ids: JsSet<PartId> = added.iter().map(|a| a.id).collect();
    for x in placed.parts.iter().filter(|_| !added.is_empty()) {
        let Some(p) = replaced.get(&x.id).or_else(|| held(x.id)).cloned() else { continue };
        let Ok(ties) = tied_refs(source(&x.from)?, x.id, &here) else { continue };
        let ties = ties_among(ties, &added_ids);
        if !ties.values.is_empty() {
            let at = format!("{what}: part {}", x.id);
            let np = with_ties(p, &ties).map_err(|e| in_front(&at, e))?;
            round_trips(&np, &at)?;
            replaced.set(x.id, np);
        }
    }
    let (name, path) = (text_of(&entry.name), text_of(&lib.path));
    let ids: Vec<PartId> = added_ids.iter().copied().collect();
    if !ids.is_empty() {
        notes.push(prop_parts_back_note(&name, &ids));
    }
    if !kept_helpers.is_empty() {
        notes.push(prop_helpers_kept_note(&name, &kept_helpers.iter().copied().collect::<Vec<_>>()));
    }
    if !ends_kept.is_empty() {
        notes.push(prop_ends_kept_note(&name, &path, &ends_kept));
    }
    if !spots_kept.is_empty() {
        notes.push(prop_spots_kept_note(&name, &path, &spots_kept));
    }
    if !light_lost.is_empty() {
        notes.push(prop_light_lost_note(&name, &path, &light_lost));
    }
    if records.iter().any(|(id, _)| added_ids.has(id)) {
        notes.push(prop_door_path_note(&name, &path));
    }
    let changed: Vec<PartId> = replaced.keys().copied().collect();
    let parts = design.parts.iter().map(|p| replaced.get(&p.id).unwrap_or(p)).chain(&fresh).cloned().collect();
    let told = if Arc::ptr_eq(&design, d) { ChangeEvent::parts(ids, vec![], changed) } else { ChangeEvent::design(PartIds { added: ids, removed: vec![], changed }) };
    let next = design.with_parts(design.parts.after(parts));
    let made = Reverted { key, added: added.into_iter().map(|a| (a.id, a.from)).collect(), at: stands, of: entry.clone(), slots: shown.slots().clone(), records, carried: carried_now, brought, lit };
    let told = made.brought.told(told.with_notes(notes));
    Ok((next, told, made))
}

// ------------------------------------------------------------------ Duplicate Linked

/// Duplicate Linked of placed props: each placed prop's parts copied as they stand (local changes and all, so its
/// overrides carry, as they are worked out) under the lowest free ids, moved by `m` as duplicatePart moves a copy
/// (copyPartAs), the ties among one prop's parts renumbered to its copies and every other reference cleared (tiedRefs);
/// each Door's record copied, moved by `m`, its helpers renumbered and its sides cleared (a placed door finds its own).
/// Each prop becomes a new placed prop with the same library, prop, room groups, removed members and slots, its frame and
/// its parts' placements times `m`. Linked copies (companion.links) are left as they were. One undo step, "Duplicate
/// Linked". Refuses, changing nothing: no placed props, an unknown or repeated key, a matrix that can't move parts, the
/// parts limit, the triangle budget, and a part whose references can't be read.
#[derive(Clone)]
pub struct DuplicatePlacedPropsCommand {
    pub placed: Vec<Text>,
    pub m: Mat4,
}

impl Op for DuplicatePlacedPropsCommand {
    fn label(&self) -> String {
        "Duplicate Linked".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let what = DUPLICATE_PLACED_WHAT;
        let (d, m) = (before.design(), &self.m);
        let no = |s: String| SohError::new(format!("{what}: {s}"));
        let c = before.given_companion(|| format!("{what}: {PROPS_COMPANION_NEEDED}"))?;
        if self.placed.iter().collect::<JsSet<_>>().len() != self.placed.len() {
            return Err(no("a placed prop is named twice".to_owned()));
        }
        let props = placed_props_of(c);
        let sources = self.placed.iter().map(|k| props.placed.get(k).ok_or_else(|| no(no_placed_prop_refusal(k)))).collect::<Result<Vec<&PlacedProp>, _>>()?;
        check_matrix(m).map_err(|e| in_front(what, e))?;
        let of = |pp: &'_ PlacedProp| -> Vec<(PlacedPart, Arc<Part>)> { pp.parts.iter().filter_map(|x| Some((x.clone(), plain_part(d, c, x.id).or_else(|| d.parts.held(x.id).cloned())?))).collect() };
        let parts: Vec<Vec<(PlacedPart, Arc<Part>)>> = sources.iter().map(|pp| of(pp)).collect();
        check_most_parts(d.parts.len() + parts.iter().map(Vec::len).sum::<usize>(), what)?;
        check_copied(parts.iter().flatten().map(|x| triangles_in(&x.1)).sum(), what, "these copies hold", ". Duplicate fewer props in one step. Nothing was changed.")?;
        let mut new_ids = NewIds::of(d);
        let mut copies: Vec<Arc<Part>> = vec![];
        let mut made: Vec<(Text, Vec<PlacedPart>)> = vec![];
        let mut records: Vec<(PartId, DoorRecord)> = vec![];
        let mut sets: Vec<(PartId, StationSet)> = vec![];
        let mut notes = vec![];
        for ((key, pp), list) in self.placed.iter().zip(&sources).zip(&parts) {
            let mut map: JsMap<u32, u32> = JsMap::new();
            for (x, _) in list {
                map.set(u32::from(x.id.0), u32::from(new_ids.next(what)?.0));
            }
            let mut placed = vec![];
            for (x, p) in list {
                let to = map.get(&u32::from(x.id.0)).map_or(x.id, |id| PartId(*id as u16));
                let at = format!("{what}: part {}", x.id);
                let ties = ties_of(p, to, &map, &at)?;
                let copy = with_ties(copy_part_as(p, to, &at, Some(m))?, &ties).map_err(|e| in_front(&at, e))?;
                round_trips(&copy, &at)?;
                copies.push(copy);
                placed.push(PlacedPart { id: to, from: x.from.clone(), matrix: multiply(m, &x.matrix) });
                // A station's set as it is here, among the copies.
                if let Some(s) = c.station_sets.get(&x.id) {
                    let ids = |l: &[PartId]| l.iter().filter_map(|id| map.get(&u32::from(id.0))).map(|id| PartId(*id as u16)).collect::<Vec<_>>();
                    let s = StationSet { add: ids(&s.add), remove: ids(&s.remove), extra: s.extra.clone() };
                    if !(s.add.is_empty() && s.remove.is_empty()) {
                        sets.push((to, s));
                    }
                }
                if let Some(rec) = door_record_of(c, x.id).filter(|_| p.ty == DOOR) {
                    records.push((to, placed_record(&rec, x.id, m, &map)?));
                    let lib = props.libraries.get(&pp.library);
                    let name = lib.and_then(|l| l.cache.get(&pp.prop)).map_or(&pp.prop, |p| &p.name);
                    notes.push(prop_door_path_note(&text_of(name), &text_of(lib.map_or(&pp.library, |l| &l.path))));
                }
            }
            made.push((key.clone(), placed));
        }
        let told = ChangeEvent::parts(copies.iter().map(|p| p.id).collect(), vec![], vec![]).with_notes(notes);
        let design = with_added(d, &copies);
        let from: Vec<MadeFrom> = parts.iter().zip(&made).flat_map(|(list, (_, now))| list.iter().zip(now)).map(|((x, _), new)| MadeFrom { new: new.id, of: x.id, m: *m }).collect();
        let with_rooms: Vec<(Arc<PlacedRoom>, HashMap<PartId, PartId>)> = sources.iter().zip(&made).filter_map(|(pp, (_, now))| {
            let ids = now.iter().filter_map(|x| Some((pp.parts.iter().find(|p| p.from == x.from)?.id, x.id))).collect();
            Some((pp.room.clone()?, ids))
        }).collect();
        let shared: Vec<Vec<Text>> = sources.iter().filter(|pp| pp.room.is_some()).map(|pp| props.libraries.get(&pp.library).and_then(|l| l.cache.get(&pp.prop)?.room.as_ref()).map_or_else(Vec::new, |r| r.shared.clone())).collect();
        let first = made.iter().zip(&sources).map(|(_, pp)| pp.room.is_some()).collect::<Vec<_>>();
        let record = move |c: Arc<Companion>| -> Result<(Arc<Companion>, Vec<Text>), SohError> {
            let mut out = c;
            for (id, r) in &records {
                out = with_door_record(&out, *id, Some(r))?;
            }
            if !sets.is_empty() {
                let mut all = (*out.station_sets).clone();
                all.extend(sets);
                out = Arc::new(Companion { station_sets: Arc::new(all), ..(*out).clone() });
            }
            let mut keys = vec![];
            let props = placed_props_of(&out);
            let mut next = (*props).clone();
            let mut k = first_free(props.placed.iter().map(|(k, _)| k).chain(unused_placed(&out)), "placed-");
            for (key, parts) in made {
                let Some(pp) = props.placed.get(&key) else { continue };
                let new = Text::from(format!("placed-{}", to_js_string(k)));
                keys.push(new.clone());
                next.placed.insert(new, PlacedProp { frame: multiply(m, &pp.frame), parts, room: None, ..pp.clone() });
                k += 1.0;
            }
            Ok((put_placed_props(&out, next, what)?, keys))
        };
        if with_rooms.is_empty() {
            return Ok(Made::new(design, told).made_from(from).recording(move |c, _| Ok(record(c)?.0)));
        }
        // Copies of saved rooms bring their rooms, as they stand here.
        let mut w = Work::begin(before)?;
        w.after(design, &told)?;
        let (c, keys) = record(w.companion().clone())?;
        w.change_companion(|x| *x = (*c).clone());
        let of_rooms = keys.iter().zip(&first).filter(|x| *x.1).map(|x| x.0);
        for ((key, (was, ids)), shared) in of_rooms.zip(&with_rooms).zip(&shared) {
            let rooms: Vec<Text> = was.rooms.values().filter(|k| w.room(k).is_ok()).cloned().collect();
            if rooms.is_empty() {
                continue;
            }
            // A name every copy keeps goes by what it is called here.
            let put = copy_rooms(&mut w, &rooms, shared, m, ids)?;
            let through = |mine: &Rec<Text>, new: &Rec<Text>| mine.iter().filter_map(|(k, here)| Some((k.clone(), new.get(here)?.clone()))).collect::<Rec<Text>>();
            let mut names: Rec<Text> = was.names.iter().map(|(n, here)| (n.clone(), put.names.get(here).unwrap_or(here).clone())).collect();
            put.names.iter().filter(|(n, _)| !was.names.values().any(|x| x == *n)).for_each(|(n, x)| names.insert(n.clone(), x.clone()));
            set_placed_room(&mut w, key, PlacedRoom { rooms: through(&was.rooms, &put.rooms), links: through(&was.links, &put.links), names });
        }
        Ok(w.finish(before).made_from(from))
    }
}

impl FromValue for PropTarget {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        if let Value::Obj(m) = v {
            if m.len() == 1 {
                if let Some(placed) = field(m, "placed").and_then(|k| Text::from_value(k, place).ok()).filter(|k| *k != "") {
                    return Ok(PropTarget::Placed { placed });
                }
                if let Some(part) = m.get("part") {
                    return Ok(PropTarget::Part { part: plain::id(part, &format!("{place}.part"))? });
                }
            }
        }
        Err(plain::must_be(place, "{ placed: 'placed-1' } (a placed prop) or { part: 12 } (one placed part)"))
    }
}
