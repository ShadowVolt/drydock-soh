// SPDX-License-Identifier: MIT
//! How a room meets closed Hull parts (`atHull`: 'whole', 'cut', or 'trim'), and the live boolean cutouts Drydock keeps in
//! hulls for rooms set to 'cut'. Stored in `RoomRecord.extra` under `'atHull'` and `'hullCuts'` so older versions preserve them
//! untouched.

use super::cuts::{close_link_holes, joined_sides, rejoin_restored};
use super::extent::{meets, part_bounds};
use super::patch_looks::looks_now;
use super::keep::{read_whole, whole_value, Looks, Whole};
use super::runs::run_shells;
use super::shape::{raise_pieces, ShellOptions, ROUND_WALL_FT};
use super::work::Work;
use crate::build::hull::boolean::{boolean_under, BooleanMode, BooleanOptions, BooleanOptionsNewFaces};
use crate::build::hull::forms::end_link_for_hole;
use crate::build::hull::kernel::{corner_of, signed_volume};
use crate::build::hull::lying::Diagonals;
use crate::build::rooms::list_mesh;
use crate::build::shapes::{faces_from_polygons, reverse_facing, turned_pieces};
use crate::companion::room_look::with_key;
use crate::companion::{Extra, OwnedJob, RoomRecord, RoomsEntry, Space, Text};
use crate::format::errors::SohError;
use crate::format::design::Design;
use crate::format::part_types::{HULL, MESH};
use crate::format::parts::PartId;
use crate::geometry::normals::Welder;
use crate::geometry::rasterise::{mesh_tris, tri_collapsed, tri_normal};
use crate::geometry::voids::open_edges;
use crate::js::json::Map;
use crate::mesh::{Mesh, MeshBuilder};
use crate::model::args::is_int;
use crate::model::commands::AttrPatch;
use crate::model::edit::State;
use crate::model::mat4::{apply_point, determinant3, invert_affine, Mat4};
use crate::model::transform::transform_faces;
use crate::vec3::{add, add_scaled, box_of, cross, dot, length, sub, unit_div_over, Bounds, Vec3};
use crate::wire::Value;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

const MODE_KEY: &str = "atHull";
const CUTS_KEY: &str = "hullCuts";
/// Of a trimmed room: that its people stop at the hull as its walls do (trim.rs). One trimmed before that was there hasn't got it.
const WALKED_KEY: &str = "walkedAtHull";
/// Of a trimmed room: how far its people stay from the hull, in feet, where somebody said so.
const INSET_KEY: &str = "hullInsetFt";

/// How far a room's boolean cutter is expanded outward past its walls, floor, and ceiling so the carved hull pocket sits cleanly
/// behind the room's own surfaces with no z-fighting (0.05 ft ≈ 15 mm).
const ROOM_CUT_PAD_FT: f64 = 0.05;

named! {
    /// How a room interacts with closed Hull parts that cross it.
    #[derive(Default)]
    pub enum RoomHull {
        /// Keep the room's full walls, floor, and ceiling intact even where a hull crosses it.
        #[default]
        Whole = "whole",
        /// Boolean-subtract the room's solid volume from intersecting closed Hull parts.
        Cut = "cut",
        /// Trim the room's plain walls, floor, and ceiling to stay inside the enclosing hull, and where people walk (trim.rs).
        Trim = "trim",
    }
}
by_name!(RoomHull);

/// A face created or split by a room's hull boolean, identified by its centroid, normal, and area in ship coordinates.
#[derive(Clone, PartialEq, Debug)]
pub struct FaceSig {
    pub mid: Vec3,
    pub nrm: Vec3,
    pub area: f64,
}

/// One boolean cutout Drydock keeps in a Hull part for a room: the original hull faces replaced and signatures of the faces added.
#[derive(Clone, PartialEq, Debug)]
pub struct RoomHullCut {
    pub part: PartId,
    pub whole: Vec<Whole>,
    pub made: Vec<FaceSig>,
}

impl RoomHullCut {
    /// The same for a hull that was moved whole by `m`.
    pub(super) fn moved(&self, m: &Mat4) -> Result<RoomHullCut, SohError> {
        let mut b = MeshBuilder::new(self.whole.iter().map(|w| w.corners.len() / 3).sum(), self.whole.len());
        for w in &self.whole {
            for (k, p) in w.corners.iter().enumerate() {
                match w.looks.as_ref().and_then(|l| l.corners.get(k)) {
                    Some((n, uv, extra)) => b.corner(*p, *n, *uv, extra),
                    None => b.corner(*p, [0.0, 0.0, 1.0], [0.0; 2], &[]),
                }
            }
            let edges: Vec<[u8; 48]> = w.edges.iter().map(edge_bytes).collect();
            b.face((w.corners.len() / 3).min(3) as u8, w.looks.as_ref().map_or(&[0][..], |l| &l.attr), &edges, None);
        }
        let now = transform_faces(&b.finish(None), m)?;
        let mirrored = determinant3(m) < 0.0;
        let whole = self.whole.iter().zip(0u32..).map(|(w, f)| {
            let corners: Vec<_> = now.corners(f).map(|c| corner_of(&now, c)).collect();
            Whole {
                corners: corners.iter().map(|c| c.pos).collect(),
                edges: now.face_edges(f).iter().map(edge_ends).collect(),
                looks: w.looks.as_ref().map(|l| Looks { attr: l.attr.clone(), corners: corners.iter().map(|c| (c.normal, c.uv, c.extra.clone())).collect() }),
                // A mirrored face has its corners the other way round, so its sides have other numbers.
                joined: w.joined.clone().filter(|l| !mirrored || l.is_empty()),
                ..w.clone()
            }
        });
        let whole = whole.collect();
        let inv = invert_affine(m)?;
        let made = self.made.iter().map(|s| {
            // A normal goes by the inverse, turned over; how much longer it gets is how much the area grows.
            let n: Vec3 = std::array::from_fn(|k| inv[k] * s.nrm[0] + inv[4 + k] * s.nrm[1] + inv[8 + k] * s.nrm[2]);
            let nrm = unit_div_over(&n, length(&n), 1e-12).unwrap_or(s.nrm);
            FaceSig { mid: apply_point(m, &s.mid), nrm, area: s.area * length(&n) * determinant3(m).abs() }
        });
        Ok(RoomHullCut { part: self.part, whole, made: made.collect() })
    }
}

/// The room's hull mode (`Whole` when not set).
pub fn at_hull(r: &RoomRecord) -> RoomHull {
    match r.extra.as_ref().and_then(|e| e.get(MODE_KEY)) {
        Some(Value::Str(s)) => RoomHull::from_name(s).unwrap_or(RoomHull::Whole),
        _ => RoomHull::Whole,
    }
}

/// Sets or clears `'atHull'` in `extra`. A room trimmed from now on is trimmed where people walk too.
pub fn with_at_hull(extra: Extra, mode: RoomHull) -> Extra {
    let trim = mode == RoomHull::Trim;
    let val = (mode != RoomHull::Whole).then(|| Value::Str(mode.name().to_owned()));
    let extra = with_key(with_key(extra, MODE_KEY, val), WALKED_KEY, trim.then_some(Value::Bool(true)));
    if trim { extra } else { with_key(extra, INSET_KEY, None) }
}

/// Whether people in a room stop at the hull it is trimmed to: not in one from before that was so.
pub fn walked_at_hull(r: &RoomRecord) -> bool {
    at_hull(r) == RoomHull::Trim && r.extra.as_ref().is_some_and(|e| e.get(WALKED_KEY) == Some(&Value::Bool(true)))
}

/// How far people stay from the hull in a trimmed room, in feet, where somebody said so.
pub fn hull_inset_of(r: &RoomRecord) -> Option<f64> {
    match r.extra.as_ref()?.get(INSET_KEY) {
        Some(Value::Num(x)) if x.is_finite() && *x >= 0.0 => Some(*x),
        _ => None,
    }
}

/// A trimmed room's `extra` with this distance, or with the one it has by itself. It is trimmed where people walk from then on.
pub fn with_hull_inset(extra: Extra, ft: Option<f64>) -> Extra {
    with_key(with_key(extra, INSET_KEY, ft.map(Value::Num)), WALKED_KEY, Some(Value::Bool(true)))
}

fn num_list(l: &[f64]) -> Value {
    Value::List(l.iter().map(|x| Value::Num(*x)).collect())
}

fn nums3(v: Option<&Value>) -> Option<Vec3> {
    let Some(Value::List(l)) = v else { return None };
    if l.len() != 3 {
        return None;
    }
    let mut out = [0.0; 3];
    for (i, x) in l.iter().enumerate() {
        let Value::Num(n) = x else { return None };
        if !n.is_finite() {
            return None;
        }
        out[i] = *n;
    }
    Some(out)
}

fn num(v: Option<&Value>) -> Option<f64> {
    if let Some(Value::Num(x)) = v {
        Some(*x).filter(|x| x.is_finite())
    } else {
        None
    }
}

fn read_sig(m: &Map) -> Option<FaceSig> {
    Some(FaceSig { mid: nums3(m.get("m"))?, nrm: nums3(m.get("n"))?, area: num(m.get("a"))? })
}

fn write_sig(s: &FaceSig) -> Value {
    let mut m = Map::new();
    m.insert("m".to_owned(), num_list(&s.mid));
    m.insert("n".to_owned(), num_list(&s.nrm));
    m.insert("a".to_owned(), Value::Num(s.area));
    Value::Obj(m)
}

/// Reads a list of `RoomHullCut` entries from a wire `Value`.
pub(super) fn read_cuts_list(v: Option<&Value>) -> Vec<RoomHullCut> {
    let Some(Value::List(list)) = v else { return vec![] };
    let mut out = vec![];
    for item in list {
        let Value::Obj(m) = item else { continue };
        let Some(part) = is_int(m.get("part"), 1.0, 65535.0).map(|x| PartId(x as u16)) else { continue };
        let Some(Value::List(wl)) = m.get("whole") else { continue };
        let Some(whole): Option<Vec<Whole>> = wl.iter().map(|v| if let Value::Obj(o) = v { read_whole(o) } else { None }).collect() else { continue };
        let Some(Value::List(ml)) = m.get("made") else { continue };
        let Some(made): Option<Vec<FaceSig>> = ml.iter().map(|v| if let Value::Obj(o) = v { read_sig(o) } else { None }).collect() else { continue };
        out.push(RoomHullCut { part, whole, made });
    }
    out
}

/// Encodes a slice of `RoomHullCut` entries as a wire `Value::List`.
pub(super) fn write_cuts_list(cuts: &[RoomHullCut]) -> Value {
    Value::List(
        cuts.iter()
            .map(|c| {
                let mut m = Map::new();
                m.insert("part".to_owned(), Value::Num(f64::from(c.part.0)));
                m.insert("whole".to_owned(), Value::List(c.whole.iter().map(whole_value).collect()));
                m.insert("made".to_owned(), Value::List(c.made.iter().map(write_sig).collect()));
                Value::Obj(m)
            })
            .collect(),
    )
}

/// The hull cutouts Drydock remembers for a room.
pub fn room_hull_cuts(r: &RoomRecord) -> Vec<RoomHullCut> {
    read_cuts_list(r.extra.as_ref().and_then(|e| e.get(CUTS_KEY)))
}

/// Writes or clears `'hullCuts'` in `extra`.
pub fn with_room_hull_cuts(extra: Extra, cuts: &[RoomHullCut]) -> Extra {
    if cuts.is_empty() {
        return with_key(extra, CUTS_KEY, None);
    }
    with_key(extra, CUTS_KEY, Some(write_cuts_list(cuts)))
}

/// Strips cuts referencing deleted parts from a room's record. Returns `Some` only when changed.
pub fn without_parts(r: &RoomRecord, gone: &HashSet<PartId>) -> Option<RoomRecord> {
    let cuts = room_hull_cuts(r);
    if !cuts.iter().any(|c| gone.contains(&c.part)) {
        return None;
    }
    let kept: Vec<RoomHullCut> = cuts.into_iter().filter(|c| !gone.contains(&c.part)).collect();
    Some(RoomRecord { extra: with_room_hull_cuts(r.extra.clone(), &kept), ..r.clone() })
}

/// Whether any room holds a live hull cutout in `part`.
pub fn has_room_cuts_in(s: &State, part: PartId) -> bool {
    s.companion().rooms.as_ref().is_some_and(|e| e.rooms.values().any(|r| room_hull_cuts(r).iter().any(|c| c.part == part)))
}

/// Whether any room in `s` is set to `RoomHull::Cut`.
pub fn any_cut_rooms(s: &State) -> bool {
    s.companion().rooms.as_ref().is_some_and(|e| e.rooms.values().any(|r| at_hull(r) == RoomHull::Cut))
}

// ------------------------------------------------------------------ face diffing & healing

fn face_bits(m: &Mesh, f: u32) -> (Vec<u64>, Vec<u8>) {
    (m.shape.pos.view().iter_of(m.corners(f)).flatten().map(|x| x.to_bits()).collect(), m.attr(f).to_vec())
}

fn edge_ends(e: &[u8; 48]) -> [Vec3; 2] {
    let n = |i: usize| f64::from_be_bytes(std::array::from_fn(|k| e[8 * i + k]));
    [[n(0), n(1), n(2)], [n(3), n(4), n(5)]]
}

fn edge_bytes(e: &[Vec3; 2]) -> [u8; 48] {
    let mut out = [0; 48];
    e.iter().flatten().enumerate().for_each(|(i, x)| out[8 * i..8 * i + 8].copy_from_slice(&x.to_be_bytes()));
    out
}

fn face_sig(m: &Mesh, f: u32) -> FaceSig {
    let pos = m.shape.pos.view();
    let mut total_area = 0.0;
    let mut sum_mid = [0.0; 3];
    let mut sum_nrm = [0.0; 3];
    for t in pos.tris_of(m.tris(f)) {
        let pts = t.map(|p| *p);
        let c = cross(&sub(&pts[1], &pts[0]), &sub(&pts[2], &pts[0]));
        let a = length(&c) * 0.5;
        let tm: Vec3 = std::array::from_fn(|k| (pts[0][k] + pts[1][k] + pts[2][k]) / 3.0);
        let n = tri_normal(&pts);
        total_area += a;
        for k in 0..3 {
            sum_mid[k] += tm[k] * a;
            sum_nrm[k] += n[k] * a;
        }
    }
    let mid = if total_area > 1e-12 {
        [sum_mid[0] / total_area, sum_mid[1] / total_area, sum_mid[2] / total_area]
    } else {
        m.corners(f).next().map_or([0.0; 3], |c| *pos.at(c))
    };
    let nrm = unit_div_over(&sum_nrm, length(&sum_nrm), 1e-12).unwrap_or([0.0, 0.0, 1.0]);
    FaceSig { mid, nrm, area: total_area }
}

pub(super) fn record_cut(part: PartId, before: &Arc<Mesh>, after: &Mesh) -> RoomHullCut {
    let mut after_map: HashMap<(Vec<u64>, Vec<u8>), Vec<u32>> = HashMap::new();
    for g in 0..after.faces() {
        after_map.entry(face_bits(after, g)).or_default().push(g);
    }
    let mut matched_after = vec![false; after.faces() as usize];
    let mut whole = vec![];
    for f in 0..before.faces() {
        let key = face_bits(before, f);
        if let Some(g) = after_map.get_mut(&key).and_then(|v| v.pop()) {
            matched_after[g as usize] = true;
        } else {
            let corners: Vec<_> = before.corners(f).map(|c| corner_of(before, c)).collect();
            whole.push(Whole {
                nth: f,
                corners: corners.iter().map(|c| c.pos).collect(),
                edges: before.face_edges(f).iter().map(edge_ends).collect(),
                left: 0.0,
                looks: Some(Looks { attr: before.attr(f).to_vec(), corners: corners.iter().map(|c| (c.normal, c.uv, c.extra.clone())).collect() }),
                joined: Some(joined_sides(before, f)),
            });
        }
    }
    let made: Vec<FaceSig> = (0..after.faces()).filter(|g| !matched_after[*g as usize]).map(|g| face_sig(after, g)).collect();
    RoomHullCut { part, whole, made }
}

/// How far a face may be from the one a cut left and still be that one.
fn is_sig(s: &FaceSig, target: &FaceSig) -> bool {
    length(&sub(&s.mid, &target.mid)) <= 1e-2 && dot(&s.nrm, &target.nrm) >= 0.995 && (s.area - target.area).abs() <= 1e-2 * target.area.max(1.0)
}

/// How many of the faces that a cut left are still there.
pub(super) fn found_sigs(m: &Mesh, cut: &RoomHullCut) -> usize {
    let sigs: Vec<FaceSig> = (0..m.faces()).map(|f| face_sig(m, f)).collect();
    cut.made.iter().filter(|t| sigs.iter().any(|s| is_sig(s, t))).count()
}

/// Restores the exact pre-cut faces of `m` for `cut` when all added/split faces still match, with the look that what is left of them has now (patch_looks.rs).
/// Returns `None` if the cut was edited by hand.
pub fn heal_room_cut(m: &Arc<Mesh>, cut: &RoomHullCut) -> Option<Arc<Mesh>> {
    if cut.whole.is_empty() && cut.made.is_empty() {
        return Some(m.clone());
    }
    let sigs: Vec<FaceSig> = (0..m.faces()).map(|f| face_sig(m, f)).collect();
    let mut removed = vec![false; m.faces() as usize];
    for target in &cut.made {
        let best = sigs
            .iter()
            .enumerate()
            .filter(|(i, s)| !removed[*i] && is_sig(s, target))
            .min_by(|(_, a), (_, b)| length(&sub(&a.mid, &target.mid)).total_cmp(&length(&sub(&b.mid, &target.mid))));
        let Some((idx, _)) = best else { return None };
        removed[idx] = true;
    }
    // Re-insert restored original faces at their original indices, keeping all untouched faces in order.
    let mut kept: Vec<u32> = (0..m.faces()).filter(|f| !removed[*f as usize]).collect();
    let made: Vec<u32> = (0..m.faces()).filter(|f| removed[*f as usize]).collect();
    let now = looks_now(m, &made, &cut.whole);
    let mut whole_sorted: Vec<(&Whole, Option<&Looks>)> = cut.whole.iter().zip(&now).map(|(w, x)| (w, x.as_ref().or(w.looks.as_ref()))).collect();
    whole_sorted.sort_by_key(|w| w.0.nth);
    enum Item<'a> {
        Kept(u32),
        Restored(&'a Whole, Option<&'a Looks>),
    }
    let mut order: Vec<Item<'_>> = kept.drain(..).map(Item::Kept).collect();
    for (w, looks) in whole_sorted {
        let pos = (w.nth as usize).min(order.len());
        order.insert(pos, Item::Restored(w, looks));
    }
    let mut out = MeshBuilder::new(m.corners_len() / 3, order.len());
    let mut restored: Vec<(u32, &Whole)> = vec![];
    for item in order {
        match item {
            Item::Kept(f) => {
                out.copy_face(m, f);
            }
            Item::Restored(w, looks) => {
                let looks = looks?;
                for (k, p) in w.corners.iter().enumerate() {
                    let (nrm, uv, extra) = &looks.corners[k];
                    out.corner(*p, *nrm, *uv, extra);
                }
                let n = w.corners.len() / 3;
                let edges: Vec<[u8; 48]> = w.edges.iter().map(edge_bytes).collect();
                let f = out.face(n.min(3) as u8, &looks.attr, &edges, None);
                restored.push((f, w));
            }
        }
    }
    Some(rejoin_restored(out.finish(Some(m)), m.groups.is_some(), &restored))
}

/// Closes all room hull cuts in `part` on mesh `m` (without mutating `w`), in reverse room-key order (LIFO).
pub fn heal_all_room_cuts_in(w: &Work, part: PartId, m: &Arc<Mesh>) -> Arc<Mesh> {
    let e = w.rooms();
    let mut cuts: Vec<RoomHullCut> = vec![];
    for (_, r) in e.rooms.iter() {
        for c in room_hull_cuts(r) {
            if c.part == part {
                cuts.push(c);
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

/// Closes all room hull cuts in `part` on `w` (LIFO), updating `part`'s mesh and stripping those entries from every room's `hullCuts`.
pub fn close_room_cuts_in(w: &mut Work, part: PartId) -> Result<bool, SohError> {
    let Some(m) = w.design().parts.held(part).and_then(|p| list_mesh(p)).cloned() else { return Ok(false) };
    let e = w.rooms();
    let mut entries: Vec<(Text, RoomHullCut)> = vec![];
    for (k, r) in e.rooms.iter() {
        for c in room_hull_cuts(r) {
            if c.part == part {
                entries.push((k.clone(), c));
            }
        }
    }
    if entries.is_empty() {
        return Ok(false);
    }
    let mut now = m;
    let mut healed_keys: Vec<Text> = vec![];
    for (k, c) in entries.iter().rev() {
        if let Some(x) = heal_room_cut(&now, c) {
            now = x;
            healed_keys.push(k.clone());
        }
    }
    if healed_keys.is_empty() {
        return Ok(false);
    }
    w.replace_faces(part, &now)?;
    let unique: BTreeSet<Text> = healed_keys.into_iter().collect();
    for k in unique {
        if let Ok(r) = w.room(&k) {
            let left: Vec<RoomHullCut> = room_hull_cuts(&r).into_iter().filter(|c| c.part != part).collect();
            let extra = with_room_hull_cuts(r.extra.clone(), &left);
            w.set_room(&k, RoomRecord { extra, ..(*r).clone() });
        }
    }
    Ok(true)
}

// ------------------------------------------------------------------ building the room cutter solid

/// Expands a closed outward-wound mesh outward by `pad_ft` along welded vertex planes, keeping sharp corners crisp.
fn offset_outward(m: &Arc<Mesh>, pad_ft: f64) -> Arc<Mesh> {
    if pad_ft <= 0.0 {
        return m.clone();
    }
    let mut welder = Welder::new();
    let mut normals: Vec<Vec<Vec3>> = vec![];
    for t in mesh_tris(m).filter(|t| !tri_collapsed(t)) {
        let n = tri_normal(&t);
        for p in &t {
            let i = welder.id(p) as usize;
            normals.resize(normals.len().max(i + 1), vec![]);
            normals[i].push(n);
        }
    }
    let steps: Vec<Vec3> = normals
        .iter()
        .map(|ns| {
            let mut s = [0.0; 3];
            for _ in 0..40 {
                for n in ns {
                    s = add_scaled(&s, n, pad_ft - dot(n, &s));
                }
            }
            // Guard against extreme acute spikes.
            let max_step = pad_ft * 4.0;
            let len = length(&s);
            if len > max_step {
                let k = max_step / len;
                [s[0] * k, s[1] * k, s[2] * k]
            } else {
                s
            }
        })
        .collect();
    let pos = m.shape.pos.view();
    let mut out = MeshBuilder::new(m.corners_len() / 3, m.faces() as usize);
    for f in 0..m.faces() {
        for c in m.corners(f) {
            let p = pos.at(c);
            let step = welder.find(p).and_then(|i| steps.get(i as usize)).copied().unwrap_or([0.0; 3]);
            out.corner(add(p, &step), *m.nrm.view().at(c), m.uv.at(c), m.trailer(c));
        }
        out.face(m.kind(f), m.attr(f), &[], None);
        out.as_in(m, f);
    }
    out.finish(None)
}

/// Builds outward-wound closed cutter solid(s) for a room's seen space in ship coordinates, padded slightly past its walls/floor/ceiling.
fn room_cutter_solids(r: &Arc<RoomRecord>) -> Result<Vec<Arc<Mesh>>, SohError> {
    let raw: Vec<Arc<Mesh>> = match &r.seen {
        Space::Pieces(pieces) if !pieces.is_empty() => {
            let raised = raise_pieces(pieces, &ShellOptions { set_in_ft: Some(0.0), under_ft: Some(0.0), ..ShellOptions::default() }, ROUND_WALL_FT, true)?;
            let mut out = vec![];
            for b in &raised.raised.bodies {
                let polys: Vec<Vec<Vec3>> = b.sides.iter().map(|s| s.corners.clone()).collect();
                out.push(faces_from_polygons(&polys, Some("the room's cutter"))?);
            }
            out
        }
        Space::Run(run) => run_shells(run, 0.0)?.shells.into_iter().map(|s| s.faces).collect(),
        Space::Body(b) => vec![super::body_room::air_in(b)?],
        _ => vec![],
    };
    let mut solids = vec![];
    for shell in raw {
        let mut s = transform_faces(&shell, &r.frame)?;
        if !open_edges(&s).is_empty() {
            continue;
        }
        let vol = signed_volume(&s);
        if vol.abs() < 1e-6 {
            continue;
        }
        if vol < 0.0 {
            s = reverse_facing(&s);
        }
        solids.push(offset_outward(&s, ROOM_CUT_PAD_FT));
    }
    Ok(solids)
}

pub(super) fn mesh_bounds(m: &Mesh) -> Option<Bounds> {
    box_of(m.shape.pos.view().iter())
}

pub(super) fn is_non_crossing_refusal(msg: &str) -> bool {
    let m = msg.to_ascii_lowercase();
    m.contains("wholly inside") || m.contains("nothing") || m.contains("don't meet") || m.contains("do not meet") || m.contains("doesn't touch") || m.contains("does not touch") || m.contains("no overlap") || m.contains("removes nothing")
}

// ------------------------------------------------------------------ live syncing

/// All faces turned to face the other way, lit as they were. Twice is as it was, to the bit.
pub(super) fn turned_over(m: &Arc<Mesh>) -> Arc<Mesh> {
    turned_pieces(m, &vec![true; m.faces() as usize])
}

/// Mesh parts serving as a room's inner hull walls: `Space::Parts` (Filled rooms) and `OwnedJob::Lining` `INNER_LINING_KEY` (non-Filled rooms).
pub(super) fn room_inner_wall_ids(r: &RoomRecord) -> Vec<PartId> {
    let mut ids: Vec<PartId> = vec![];
    if let Space::Parts(seen_ids) = &r.seen {
        ids.extend(seen_ids.iter().copied());
    }
    for p in &r.parts {
        if p.job == OwnedJob::Lining && p.key == super::make::INNER_LINING_KEY {
            if let Some(id) = p.part {
                if !ids.contains(&id) {
                    ids.push(id);
                }
            }
        }
    }
    ids
}

/// Whether `part` is owned by any room or link record (e.g. plain room `Surfaces`, `Walked`, `Light`, `WINDOW_SHAFTS`, or link `lining`/`glass`).
fn is_owned_by_rooms_or_links(e: &RoomsEntry, part: PartId) -> bool {
    e.rooms.values().any(|r| r.parts.iter().any(|p| p.part == Some(part)))
        || e.links.values().any(|l| l.part == Some(part) || l.parts.iter().any(|p| p.part == Some(part)))
}

/// Whether `part` is a Mesh part serving as hull inner walls: a room's inner walls (`Space::Parts` or
/// `OwnedJob::Lining` `INNER_LINING_KEY`), or an unowned closed inside-out shell (or one already carrying a canopy cut).
pub(super) fn is_inner_wall(e: &RoomsEntry, d: &Design, part: PartId) -> bool {
    let Some(p) = d.parts.held(part).filter(|p| p.ty == MESH) else {
        return false;
    };
    if e.rooms.values().any(|r| room_inner_wall_ids(r).contains(&part)) {
        return true;
    }
    if is_owned_by_rooms_or_links(e, part) {
        return false;
    }
    if super::canopy::canopy_records(e).iter().any(|rec| rec.cuts.iter().any(|c| c.part == part)) {
        return true;
    }
    list_mesh(p).is_some_and(|m| open_edges(m).is_empty() && signed_volume(m) < 0.0)
}

/// Opens a room's inner walls at the windows that cut the hull round it. The links whose holes in them were closed for it and have to be cut again.
pub(super) fn open_walls_at_windows(w: &mut Work, key: &Text) -> Result<Vec<Text>, SohError> {
    let r = w.room(key)?;
    let ids = room_inner_wall_ids(&r);
    if ids.is_empty() || super::canopy::canopy_records(&w.rooms()).is_empty() {
        return Ok(vec![]);
    }
    sync_hull_parts(w, &ids, &[])
}

/// Heals and re-applies all active `RoomHull::Cut` room boolean cutouts on `parts` (in deterministic room-key order).
/// Returns any link keys whose holes were closed on those parts and need to be re-cut.
///
/// A room's inner walls are among them for the windows alone. They are a hull's skin that faces the other way: they are turned over, cut as a hull is, and turned back.
pub fn sync_hull_parts(w: &mut Work, parts: &[PartId], quiet_rooms: &[Text]) -> Result<Vec<Text>, SohError> {
    let mut recut_links: Vec<Text> = vec![];
    let mut touched_canopies: Vec<PartId> = vec![];
    let mut unique_parts: BTreeSet<PartId> = parts.iter().copied().collect();
    // The inner walls that a window opens with a hull are joined to it round the window, so they come after it, each time.
    for rec in super::canopy::canopy_records(&w.rooms()) {
        if rec.cuts.iter().any(|c| unique_parts.contains(&c.part)) {
            unique_parts.extend(rec.cuts.iter().map(|c| c.part).filter(|p| is_inner_wall(&w.rooms(), w.design(), *p)));
        }
    }
    let (walls, hulls): (Vec<PartId>, Vec<PartId>) = unique_parts.into_iter().partition(|p| is_inner_wall(&w.rooms(), w.design(), *p));
    for part in hulls.iter().chain(&walls).copied() {
        let wall = walls.contains(&part);
        if !wall && w.design().parts.held(part).is_none_or(|p| p.ty != HULL) {
            continue;
        }
        // Track canopy windows that currently cut this hull before closing them.
        for rec in super::canopy::canopy_records(&w.rooms()) {
            if rec.cuts.iter().any(|c| c.part == part) && !touched_canopies.contains(&rec.window) {
                touched_canopies.push(rec.window);
            }
        }
        // 1. Close link holes first (LIFO).
        let closed_links = close_link_holes(w, part)?;
        for k in closed_links {
            if !recut_links.contains(&k) {
                recut_links.push(k);
            }
        }
        // 2. Close existing canopy window cuts (LIFO).
        let _ = super::canopy::close_canopy_cuts_in(w, part)?;
        // 3. Close existing room hull cuts (LIFO) so `part` is back to its clean whole solid.
        let _ = close_room_cuts_in(w, part)?;
        let Some(base) = w.design().parts.held(part).and_then(|p| list_mesh(p)).map(|m| if wall { turned_over(m) } else { m.clone() }) else { continue };
        if !open_edges(&base).is_empty() || signed_volume(&base) <= 0.0 {
            continue;
        }
        let Some(base_box) = mesh_bounds(&base) else { continue };
        // 4. Apply every `RoomHull::Cut` room whose cutter overlaps this hull, in room-key order.
        let cut_rooms: Vec<(Text, Arc<RoomRecord>)> = w
            .rooms()
            .rooms
            .iter()
            .filter(|(_, r)| !wall && at_hull(r) == RoomHull::Cut)
            .map(|(k, r)| (k.clone(), r.clone()))
            .collect();
        let mut now = base.clone();
        let mut changed = false;
        let mut new_cuts_by_room: Vec<(Text, Vec<RoomHullCut>)> = vec![];
        let opts = BooleanOptions {
            new_faces: Some(BooleanOptionsNewFaces::FromCut { from_cut: AttrPatch::default() }),
            what: Some("cut hull around room".to_owned()),
        };
        for (key, r) in &cut_rooms {
            let solids = room_cutter_solids(r)?;
            let mut mine = vec![];
            for solid in solids {
                let Some(sb) = mesh_bounds(&solid) else { continue };
                if !meets(&base_box, &sb) {
                    continue;
                }
                match boolean_under(&now, &solid, BooleanMode::Difference, &opts, true, &Diagonals::under_things(w.design(), w.companion(), &[part], &[])) {
                    Ok(res) if res.first_cut_face.is_some() => {
                        mine.push(record_cut(part, &now, &res.faces));
                        now = res.faces;
                        changed = true;
                    }
                    Ok(_) => {}
                    Err(e) if is_non_crossing_refusal(&e.message) => {}
                    Err(e) => {
                        if !quiet_rooms.contains(key) {
                            w.note(format!("Couldn't cut part {part} around {}: {}", r.name, e.message));
                        }
                    }
                }
            }
            if !mine.is_empty() {
                new_cuts_by_room.push((key.clone(), mine));
            }
        }
        // 5. Apply every active 3D canopy window whose solid volume overlaps this hull, in window PartId order.
        let (canopy_changed, new_cuts_by_canopy) = super::canopy::apply_canopies_to_hull(w, part, wall, &mut now, &base_box);
        for (win, _) in &new_cuts_by_canopy {
            if !touched_canopies.contains(win) {
                touched_canopies.push(*win);
            }
        }
        changed |= canopy_changed;
        if changed {
            end_link_for_hole(w, part)?;
            w.replace_faces(part, &if wall { turned_over(&now) } else { now })?;
            for (key, added) in new_cuts_by_room {
                if let Ok(r) = w.room(&key) {
                    let mut all = room_hull_cuts(&r);
                    all.extend(added);
                    let extra = with_room_hull_cuts(r.extra.clone(), &all);
                    w.set_room(&key, RoomRecord { extra, ..(*r).clone() });
                }
            }
            if !new_cuts_by_canopy.is_empty() {
                super::canopy::record_canopy_cuts(w, new_cuts_by_canopy);
            }
        }
    }
    if !touched_canopies.is_empty() {
        super::canopy::project_affected_canopies(w, &touched_canopies, false, &[])?;
    }
    super::canopy::prune_deleted_canopies(w);
    Ok(recut_links)
}

/// Syncs hull cutouts for `rooms`: heals hulls previously cut by them and cuts any closed Hull parts overlapping those set to `Cut`.
/// Fast no-op when none of `rooms` hold cuts or are set to `Cut`.
pub fn sync_rooms_hull_cuts(w: &mut Work, rooms: &[Text], quiet: &[Text]) -> Result<Vec<Text>, SohError> {
    let mut parts: Vec<PartId> = vec![];
    for key in rooms {
        let Ok(r) = w.room(key) else { continue };
        for c in room_hull_cuts(&r) {
            if !parts.contains(&c.part) {
                parts.push(c.part);
            }
        }
        if at_hull(&r) == RoomHull::Cut {
            let solids = room_cutter_solids(&r)?;
            let boxes: Vec<Bounds> = solids.iter().filter_map(|s| mesh_bounds(s)).collect();
            if !boxes.is_empty() {
                for p in w.design().parts.iter().filter(|p| p.ty == HULL) {
                    if let Some(hb) = part_bounds(p) {
                        if boxes.iter().any(|b| meets(&hb, b)) && !parts.contains(&p.id) {
                            parts.push(p.id);
                        }
                    }
                }
            }
        }
    }
    if parts.is_empty() {
        return Ok(vec![]);
    }
    sync_hull_parts(w, &parts, quiet)
}

/// Heals every hull cutout owned by `key` (used when removing a room), re-applying any other `Cut` rooms on those same hulls.
pub fn heal_room_hull_cuts(w: &mut Work, key: &Text) -> Result<Vec<Text>, SohError> {
    let Ok(r) = w.room(key) else { return Ok(vec![]) };
    let parts: Vec<PartId> = room_hull_cuts(&r).into_iter().map(|c| c.part).collect();
    if parts.is_empty() {
        return Ok(vec![]);
    }
    // Temporarily clear `atHull` so `sync_hull_parts` heals this room's cuts while keeping other rooms' cuts.
    let extra = with_at_hull(r.extra.clone(), RoomHull::Whole);
    w.set_room(key, RoomRecord { extra, ..(*r).clone() });
    sync_hull_parts(w, &parts, std::slice::from_ref(key))
}

/// Moved `Hull` parts whose room cutouts need healing before the move and re-cutting after (any moved hull with room cuts,
/// or any moved hull that now overlaps a `RoomHull::Cut` room).
pub fn moved_hull_parts_needing_sync(before: &Arc<RoomsEntry>, now: &Arc<RoomsEntry>, d_after: &crate::format::design::Design, ids: &[PartId], _m: &Mat4) -> Vec<PartId> {
    let mut out = vec![];
    let moved_hulls: Vec<PartId> = ids.iter().copied().filter(|id| d_after.parts.held(*id).is_some_and(|p| p.ty == HULL)).collect();
    if moved_hulls.is_empty() {
        return out;
    }
    for (_, r_before) in before.rooms.iter() {
        for c in room_hull_cuts(r_before) {
            if moved_hulls.contains(&c.part) && !out.contains(&c.part) {
                out.push(c.part);
            }
        }
    }
    for (_, r_now) in now.rooms.iter().filter(|(_, r)| at_hull(r) == RoomHull::Cut) {
        let Ok(solids) = room_cutter_solids(r_now) else { continue };
        let boxes: Vec<Bounds> = solids.iter().filter_map(|s| mesh_bounds(s)).collect();
        for &id in &moved_hulls {
            if out.contains(&id) {
                continue;
            }
            if let Some(hb) = d_after.parts.held(id).and_then(|p| part_bounds(p)) {
                if boxes.iter().any(|b| meets(&hb, b)) {
                    out.push(id);
                }
            }
        }
    }
    out
}
