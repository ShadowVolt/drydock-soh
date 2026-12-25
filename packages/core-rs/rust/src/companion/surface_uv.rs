// SPDX-License-Identifier: MIT
//! Surface B's fields of the companion's `surface` entry: seams marked or cleared by hand, waiting for the next unwrap,
//! corners pinned in UV, and faces given a detail weight or texels of their own (companion/surface-uv.ts). The game stores
//! none of them: its corners keep UVs per face, so a seam is any edge whose two faces' corner UVs differ. Each is stored by
//! corner positions, as hidden faces are: an edit moving a corner leaves the entry matching nothing, and it is stale, never
//! applied to another edge.

use super::given::{flag, has_other_keys, id, list, nums, obj, one_of, plain_num_list, str_value, word, Out};
use crate::companion::{Companion, FaceDetail, FaceOwn, IdMap, MeshRef, PendingSeam, SurfaceEntry, UvLayer, UvPin};
use crate::format::clamp::FaceOf;
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::parts::{Part, PartBody, PartId, StateId};
use crate::js::json::{array_index, Map};
use crate::js::jsnum::{js_round, to_js_string};
use crate::js::jsstr::cmp_utf16;
use crate::js::map::{JsMap, JsSet};
use crate::mesh::Mesh;
use crate::model::args::is_int;
use crate::model::commands::effect_uv_of;
use crate::model::state_parts::decode_state_meshes;
use crate::planned::Makers;
use crate::vec3::{Segment, Vec3};
use crate::wire::Value;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// A pinned or seam corner's position matches within this many feet.
pub const PIN_FT: f64 = 1e-4;

/// A pinned corner's UV matches within this.
pub const PIN_UV: f64 = 1e-6;

/// Detail weights: a linear scale on an island's px per foot before packing (High twice Normal's, Low half).
pub mod detail_weight {
    pub const HIGH: f64 = 2.0;
    pub const NORMAL: f64 = 1.0;
    pub const LOW: f64 = 0.5;

    /// All of them by the name they have in the TypeScript core.
    pub const ALL: &[(&str, f64)] = &[("high", HIGH), ("normal", NORMAL), ("low", LOW)];
}

const LAYERS: [(&str, UvLayer); 2] = [("base", UvLayer::Base), ("effect", UvLayer::Effect)];
const WEIGHTS: [(&str, bool); 2] = [("high", true), ("low", false)];

#[derive(Clone, Default)]
pub struct DetailOfS {
    pub detail: Option<Vec<FaceDetail>>,
}

#[derive(Clone, Default)]
pub struct OwnsTexelsS {
    pub own_texels: Option<Vec<FaceOwn>>,
}

#[derive(Clone)]
pub struct StaleSurfaceUvResult {
    pub seams: f64,
    pub pins: f64,
    pub marks: f64,
}

// ------------------------------------------------------------------ reading and writing

/// A part and an optional state.
fn read_where(m: &Map) -> Result<MeshRef, String> {
    let part = id(m.get("part")).ok_or("its part must be a part id")?;
    let state = match m.get("state") {
        None | Some(Value::Undef) => None,
        v => Some(is_int(v, 0.0, 255.0).map(|x| StateId(x as u8)).ok_or("its state must be a whole number from 0 to 255, or left out")?),
    };
    Ok(MeshRef { part, state })
}

/// A list of numbers copied as JSON copies it: -0 is 0.
pub(super) fn plain_nums<const N: usize>(v: Option<&Value>) -> Option<[f64; N]> {
    nums::<N>(v).map(|p| p.map(|x| x + 0.0))
}

pub(super) fn read_seam(v: &Value) -> Result<PendingSeam, String> {
    let m = obj(v).filter(|m| !has_other_keys(m, &["part", "state", "a", "b", "on"])).ok_or("a seam is { part, state?, a, b, on }")?;
    let on_mesh = read_where(m)?;
    let (a, b) = plain_nums(m.get("a")).zip(plain_nums(m.get("b"))).ok_or("its ends a and b must each be [x, y, z] in feet")?;
    Ok(PendingSeam { on_mesh, a, b, on: flag(m.get("on")).ok_or("its on must be true or false")? })
}

pub(super) fn read_pin(v: &Value) -> Result<UvPin, String> {
    let m = obj(v).filter(|m| !has_other_keys(m, &["part", "state", "at", "uv", "layer"])).ok_or("a UV pin is { part, state?, at, uv, layer }")?;
    let on_mesh = read_where(m)?;
    let at = plain_nums(m.get("at")).ok_or("its at must be [x, y, z] in feet")?;
    let uv = plain_nums(m.get("uv")).ok_or("its uv must be [u, v]")?;
    Ok(UvPin { on_mesh, at, uv, layer: one_of(m.get("layer"), &LAYERS).ok_or("its layer must be 'base' or 'effect'")? })
}

fn read_corners(m: &Map) -> Result<FaceOwn, String> {
    let on_mesh = read_where(m)?;
    let at = list(m.get("at")).filter(|l| l.len() >= MARK_PLACES).and_then(|l| l.iter().map(|p| plain_nums(Some(p))).collect());
    Ok(FaceOwn { on_mesh, at: at.ok_or("its at must be the face's corners, three or more [x, y, z] in feet")? })
}

/// A face by its corners.
pub(super) fn read_face(v: &Value) -> Result<FaceOwn, String> {
    read_corners(obj(v).filter(|m| !has_other_keys(m, &["part", "state", "at"])).ok_or("a face of its own texels is { part, state?, at }")?)
}

/// A face by its corners, with a detail weight.
pub(super) fn read_detail(v: &Value) -> Result<FaceDetail, String> {
    let m = obj(v).filter(|m| !has_other_keys(m, &["part", "state", "at", "weight"])).ok_or("a detail weight is { part, state?, at, weight }")?;
    let face = read_corners(m)?;
    Ok(FaceDetail { face, high: one_of(m.get("weight"), &WEIGHTS).ok_or("its weight must be 'high' or 'low'")? })
}

fn put_where(o: Out, w: &MeshRef) -> Out {
    o.put("part", Value::Num(f64::from(w.part.0))).maybe("state", w.state.map(|s| Value::Num(f64::from(s.0))))
}

pub(super) fn write_seam(s: &PendingSeam) -> Value {
    put_where(Out::new(), &s.on_mesh).put("a", plain_num_list(&s.a)).put("b", plain_num_list(&s.b)).put("on", Value::Bool(s.on)).done()
}

pub(super) fn write_pin(p: &UvPin) -> Value {
    put_where(Out::new(), &p.on_mesh).put("at", plain_num_list(&p.at)).put("uv", plain_num_list(&p.uv)).put("layer", word(p.layer, &LAYERS)).done()
}

fn face_out(f: &FaceOwn) -> Out {
    put_where(Out::new(), &f.on_mesh).put("at", Value::List(f.at.iter().map(|p| plain_num_list(p)).collect()))
}

pub(super) fn write_face(f: &FaceOwn) -> Value {
    face_out(f).done()
}

pub(super) fn write_detail(f: &FaceDetail) -> Value {
    face_out(&f.face).put("weight", str_value(if f.high { "high" } else { "low" })).done()
}

/// Why `v` isn't a PendingSeam, or null when it is one.
pub fn seam_problem(v: &Value) -> Option<String> {
    read_seam(v).err()
}

/// Why `v` isn't a UvPin, or null when it is one.
pub fn pin_problem(v: &Value) -> Option<String> {
    read_pin(v).err()
}

/// Why `v` isn't a face by its corners (FaceOwn, or FaceDetail with `weighted`), or null when it is one.
pub fn face_mark_problem(v: &Value, weighted: bool) -> Option<String> {
    if weighted { read_detail(v).err() } else { read_face(v).err() }
}

// ------------------------------------------------------------------ matching

/// A place on the 1e-4 ft grid (charts.ts posKey's rounding), its numbers as bits that are the same where their text is.
pub(super) type Place = [u64; 3];

pub(super) fn place(p: &Vec3) -> Place {
    p.map(|x| {
        let n = js_round(x * 1e4) + 0.0;
        if n.is_nan() { f64::NAN.to_bits() } else { n.to_bits() }
    })
}

fn place_key(p: &Vec3) -> String {
    let [x, y, z] = p.map(|x| to_js_string(js_round(x * 1e4)));
    format!("{x},{y},{z}")
}

/// A face's corners' positions, each place once (by posKey's 1e-4 ft grid), in the order first met.
pub fn face_corners(f: FaceOf<'_>) -> Vec<Vec3> {
    let (m, face) = f;
    let mut seen: Vec<Place> = vec![];
    let mut out = vec![];
    for p in m.shape.pos.view().iter_of(m.corners(face)) {
        let k = place(p);
        if !seen.contains(&k) {
            seen.push(k);
            out.push(*p);
        }
    }
    out
}

/// The fewest places a face's corners may lie on for it to be marked: the file takes no mark of fewer.
pub(crate) const MARK_PLACES: usize = 3;

/// The mark of a face on part (state) `on_mesh`; None for a sliver whose corners lie on too few places.
pub(crate) fn mark_of(on_mesh: MeshRef, f: FaceOf<'_>) -> Option<FaceOwn> {
    let at = face_corners(f);
    (at.len() >= MARK_PLACES).then_some(FaceOwn { on_mesh, at })
}

/// The key of a set of places (a face's corners): the same whatever their order.
pub fn corners_key(ps: &[Vec3]) -> String {
    let mut keys: Vec<String> = ps.iter().map(place_key).collect();
    keys.sort_by(|a, b| cmp_utf16(a, b));
    keys.dedup();
    keys.join("|")
}

/// The places of a marked face, to hold many faces against without a text for each.
#[derive(PartialEq, Eq, Hash)]
pub(super) struct Mark(Vec<Place>);

impl Mark {
    pub(super) fn new(at: &[Vec3]) -> Mark {
        let mut places: Vec<Place> = at.iter().map(place).collect();
        places.sort_unstable();
        places.dedup();
        Mark(places)
    }

    pub(super) fn holds(&self, (m, face): FaceOf<'_>) -> bool {
        let mut met: Vec<bool> = vec![];
        for p in m.shape.pos.view().iter_of(m.corners(face)) {
            let Ok(i) = self.0.binary_search(&place(p)) else { return false };
            if met.is_empty() {
                met.resize(self.0.len(), false);
            }
            met[i] = true;
        }
        met.len() == self.0.len() && met.iter().all(|x| *x)
    }

    pub(super) fn is_in(&self, m: &Mesh) -> bool {
        (0..m.faces()).any(|f| self.holds((m, f)))
    }
}

/// For each of the marked faces, the stored faces of `m` it is: two that lie back to back have one mark.
pub(super) fn faces_at<'a>(m: &Mesh, marked: impl Iterator<Item = &'a [Vec3]>) -> Vec<Vec<u32>> {
    let mut by: HashMap<Mark, Vec<usize>> = HashMap::new();
    let mut n = 0;
    for (i, at) in marked.enumerate() {
        by.entry(Mark::new(at)).or_default().push(i);
        n = i + 1;
    }
    let places: HashSet<Place> = by.keys().flat_map(|k| k.0.iter().copied()).collect();
    let mut out = vec![vec![]; n];
    let pos = m.shape.pos.view();
    for f in 0..m.faces() {
        // Most faces have no corner on a marked one.
        if !pos.iter_of(m.corners(f)).all(|p| places.contains(&place(p))) {
            continue;
        }
        by.get(&Mark::new(&face_corners((m, f)))).into_iter().flatten().for_each(|i| out[*i].push(f));
    }
    out
}

/// Whether face `f` is the face marked at `at` (the same places, each within the grid).
pub fn mark_holds(at: &[Vec3], f: FaceOf<'_>) -> bool {
    Mark::new(at).holds(f)
}

/// The Detail weight of face `f` of part `part` (state `state`) in `s` (the surface entry): its mark's, else Normal's 1.
pub fn detail_of(s: &DetailOfS, part: PartId, state: Option<StateId>, f: FaceOf<'_>) -> f64 {
    let here = MeshRef { part, state };
    let mark = s.detail.iter().flatten().find(|x| x.face.on_mesh == here && mark_holds(&x.face.at, f));
    mark.map_or(detail_weight::NORMAL, |m| if m.high { detail_weight::HIGH } else { detail_weight::LOW })
}

/// Whether face `f` of part `part` (state `state`) keeps texels of its own in `s` (the surface entry).
pub fn owns_texels(s: &OwnsTexelsS, part: PartId, state: Option<StateId>, f: FaceOf<'_>) -> bool {
    let here = MeshRef { part, state };
    s.own_texels.iter().flatten().any(|x| x.on_mesh == here && mark_holds(&x.at, f))
}

/// A corner's UV on `layer`.
pub fn uv_on(m: &Mesh, corner: u32, layer: UvLayer) -> [f64; 2] {
    match layer {
        UvLayer::Base => m.uv.at(corner),
        UvLayer::Effect => effect_uv_of(m.trailer(corner)),
    }
}

fn near(p: &Vec3, q: &Vec3, tol: f64) -> bool {
    (0..3).all(|i| (p[i] - q[i]).abs() <= tol)
}

/// Whether a corner is pinned by `pin`: its position and its UV on the pin's layer.
pub fn pin_holds(pin: &UvPin, m: &Mesh, corner: u32) -> bool {
    if !near(m.shape.pos.view().at(corner), &pin.at, PIN_FT) {
        return false;
    }
    let uv = uv_on(m, corner, pin.layer);
    (uv[0] - pin.uv[0]).abs() <= PIN_UV && (uv[1] - pin.uv[1]).abs() <= PIN_UV
}

/// Whether edge `s` runs between the two corners `p` and `q` (either way round).
pub fn seam_on(s: Segment, p: &Vec3, q: &Vec3) -> bool {
    near(&s.a, p, PIN_FT) && near(&s.b, q, PIN_FT) || near(&s.a, q, PIN_FT) && near(&s.b, p, PIN_FT)
}

/// The faces of a part, or of one of its states; None when there are none to match.
fn faces_on(p: &Part, state: Option<StateId>) -> Option<&Arc<Mesh>> {
    match (&p.body, state) {
        (PartBody::List { mesh, .. } | PartBody::Quad { mesh, .. }, None) => Some(mesh),
        (PartBody::State(_), Some(state)) => decode_state_meshes(p).ok()??.meshes.iter().find(|m| m.state == state).map(|m| &m.mesh),
        _ => None,
    }
}

/// The faces a mark is on, in the design.
pub(super) fn marked_mesh<'a>(d: &'a Design, w: &MeshRef) -> Option<&'a Arc<Mesh>> {
    faces_on(d.parts.held(w.part)?, w.state)
}

/// The faces of part `part` (state `state` of a door, gear, lift or turret), or null when there are none to match. (`held` is partsById(d) when left out.)
pub fn mesh_faces(d: &Arc<Design>, part: PartId, state: Option<StateId>, held: Option<&JsMap<u32, Arc<Part>>>) -> Option<Arc<Mesh>> {
    let p = match held {
        Some(held) => held.get(&u32::from(part.0)),
        None => d.parts.held(part),
    };
    faces_on(p?, state).cloned()
}

fn mark_live(d: &Design, f: &FaceOwn) -> bool {
    marked_mesh(d, &f.on_mesh).is_some_and(|m| Mark::new(&f.at).is_in(m))
}

fn pin_live(d: &Design, p: &UvPin) -> bool {
    marked_mesh(d, &p.on_mesh).is_some_and(|m| (0..m.corners_len() as u32).any(|c| pin_holds(p, m, c)))
}

fn seam_live(d: &Design, s: &PendingSeam) -> bool {
    let edge = Segment { a: s.a, b: s.b };
    let on = |[a, b, c]: [&Vec3; 3]| seam_on(edge, a, b) || seam_on(edge, b, c) || seam_on(edge, c, a);
    marked_mesh(d, &s.on_mesh).is_some_and(|m| m.shape.pos.view().tris().any(on))
}

/// The marks of a surface entry: its detail weights' faces, then its faces of their own texels.
fn marks(s: &SurfaceEntry) -> impl Iterator<Item = &FaceOwn> {
    s.detail.iter().flat_map(|l| l.iter()).map(|x| &x.face).chain(s.own_texels.iter().flat_map(|l| l.iter()))
}

/// How many of the companion's seams, UV pins and face marks (detail weights, own texels) are stale on `d`: a seam whose edge no face of its part (state) has, a pin no corner of its part (state) holds at its place and UV, a mark no ...
pub fn stale_surface_uv(d: &Arc<Design>, c: &Arc<Companion>) -> Result<StaleSurfaceUvResult, SohError> {
    let Some(s) = &c.surface else { return Ok(StaleSurfaceUvResult { seams: 0.0, pins: 0.0, marks: 0.0 }) };
    Ok(StaleSurfaceUvResult {
        seams: s.seams.iter().flat_map(|l| l.iter()).filter(|x| !seam_live(d, x)).count() as f64,
        pins: s.uv_pins.iter().flat_map(|l| l.iter()).filter(|x| !pin_live(d, x)).count() as f64,
        marks: marks(s).filter(|x| !mark_live(d, x)).count() as f64,
    })
}

/// The parts (as id text) with a stale seam or pin, ascending.
pub fn stale_surface_uv_parts(d: &Arc<Design>, c: &Arc<Companion>) -> Result<Vec<PartId>, SohError> {
    let Some(s) = &c.surface else { return Ok(vec![]) };
    let mut out = BTreeSet::new();
    out.extend(s.seams.iter().flat_map(|l| l.iter()).filter(|x| !seam_live(d, x)).map(|x| x.on_mesh.part));
    out.extend(s.uv_pins.iter().flat_map(|l| l.iter()).filter(|x| !pin_live(d, x)).map(|x| x.on_mesh.part));
    out.extend(marks(s).filter(|x| !mark_live(d, x)).map(|x| x.on_mesh.part));
    Ok(out.into_iter().collect())
}

/// The parts marked as overlays or never to follow (surface.overlays) that the design doesn't hold, ascending.
pub fn stale_overlay_parts(d: &Arc<Design>, c: &Arc<Companion>) -> Vec<PartId> {
    let marked = c.surface.as_ref().and_then(|s| s.overlays.as_ref());
    marked.iter().flat_map(|o| o.keys()).filter(|p| d.parts.held(**p).is_none()).copied().collect()
}

/// The parts kept as marks or panel lines (surface.marks, surface.lines) that the design doesn't hold, ascending.
pub fn stale_sheet_parts(d: &Arc<Design>, c: &Arc<Companion>) -> Vec<PartId> {
    let Some(s) = &c.surface else { return vec![] };
    let all: BTreeSet<PartId> = s.marks.iter().flat_map(|m| m.keys()).chain(s.lines.iter().flat_map(|l| l.keys())).copied().collect();
    all.into_iter().filter(|p| d.parts.held(*p).is_none()).collect()
}

/// Part ids given as text, as a stale entry's key has them. Text that is no part's id names none.
pub(super) fn part_ids(parts: &JsSet<String>) -> BTreeSet<PartId> {
    parts.iter().filter_map(|k| array_index(k).and_then(|n| u16::try_from(n).ok()).map(PartId)).collect()
}

/// The companion with the stale seams, pins and face marks of parts `parts` (id text) taken away, and the overlay marks of those the design doesn't hold; `c` itself when there are none.
pub fn drop_stale_surface_uv(c: &Arc<Companion>, d: &Arc<Design>, parts: &JsSet<String>) -> Result<Arc<Companion>, SohError> {
    let Some(s) = &c.surface else { return Ok(c.clone()) };
    let parts = part_ids(parts);
    let mut next = (**s).clone();
    let mut changed = false;
    let stays = |p: &PartId| !parts.contains(p) || d.parts.held(*p).is_some();
    if let Some(o) = s.overlays.as_ref().filter(|o| !o.keys().all(stays)) {
        let kept: IdMap<_> = o.iter().filter(|(k, _)| stays(k)).map(|(k, v)| (*k, *v)).collect();
        next.overlays = (!kept.is_empty()).then(|| Arc::new(kept));
        changed = true;
    }
    let lost = parts.iter().filter(|p| d.parts.held(**p).is_none()).copied().collect();
    if let Some(e) = super::surface_sheets::drop_sheet_parts(&next, &lost) {
        next = e;
        changed = true;
    }
    fn keep<T: Clone>(l: &mut Option<Arc<Vec<T>>>, changed: &mut bool, good: impl Fn(&T) -> bool) {
        let Some(was) = l.as_ref() else { return };
        let kept: Vec<T> = was.iter().filter(|x| good(x)).cloned().collect();
        if kept.len() != was.len() {
            *changed = true;
            *l = (!kept.is_empty()).then(|| Arc::new(kept));
        }
    }
    keep(&mut next.seams, &mut changed, |x| !parts.contains(&x.on_mesh.part) || seam_live(d, x));
    keep(&mut next.uv_pins, &mut changed, |x| !parts.contains(&x.on_mesh.part) || pin_live(d, x));
    keep(&mut next.detail, &mut changed, |x| !parts.contains(&x.face.on_mesh.part) || mark_live(d, &x.face));
    keep(&mut next.own_texels, &mut changed, |x| !parts.contains(&x.on_mesh.part) || mark_live(d, x));
    Ok(if changed { Arc::new(Companion { surface: Some(Arc::new(next)), ..(**c).clone() }) } else { c.clone() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::MeshBuilder;

    /// A sliver whose corners lie on two places has no mark, as the file could not hold it.
    #[test]
    fn a_sliver_has_no_mark() {
        let mut b = MeshBuilder::new(2, 2);
        for face in [[[0.0; 3], [1.0, 0.0, 0.0], [0.0; 3]], [[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]] {
            for p in face {
                b.corner(p, [0.0, 0.0, 1.0], [0.0; 2], &[0]);
            }
            b.face(1, &[0], &[], None);
        }
        let mesh = b.finish(None);
        let on = MeshRef { part: PartId(1), state: None };
        assert_eq!([0, 1].map(|f| mark_of(on, (&mesh, f)).map(|m| m.at.len())), [None, Some(3)]);
    }
}
