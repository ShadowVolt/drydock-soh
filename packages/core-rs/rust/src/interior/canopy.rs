// SPDX-License-Identifier: MIT
//! 3D canopy and freeform window creation: turns an existing Hull or Mesh part into a translucent Window part,
//! ties it to a room's group, and keeps live healable boolean cutouts in intersecting closed Hull parts (and
//! intersecting room surfaces) stored in `RoomsEntry.extra["canopyCuts"]`.

use super::extent::{meets, part_bounds, room_bounds};
use super::given::RoomRef;
use super::make::{remake, Remake};
use super::room_hull::{
    heal_room_cut, is_non_crossing_refusal, mesh_bounds, read_cuts_list, record_cut, sync_hull_parts, write_cuts_list, RoomHullCut,
};
use super::surfaces::{cut_flat, Flat, Surfaces};
use super::winding::Winding;
use super::work::Work;
use crate::build::hull::boolean::{boolean_joined, BooleanMode, BooleanOptions, BooleanOptionsNewFaces};
use crate::build::hull::kernel::signed_volume;
use crate::build::hull::slice::json_text;
use crate::build::new_part::{new_part, NewPartOptions, PartGeometry};
use crate::given::TypeOrName;
use crate::build::rooms::{group_text, list_mesh};
use crate::build::shapes::reverse_facing;
use crate::build::windows::WINDOW_OPACITY;
use crate::companion::room_look::with_key;
use crate::companion::{Extra, RoomRecord, RoomsEntry, Space, Text, Walked};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::geometry::{decode_face_attr, encode_face_attr, FaceAttr};
use crate::format::part_types::{HULL, MESH, ROOM, ROOM_VOID, WINDOW};
use crate::format::parts::PartId;
use crate::geometry::normals::Welder;
use crate::geometry::rasterise::{mesh_tris, part_faces, tri_collapsed};
use crate::geometry::voids::open_edges;
use crate::js::json::Map;
use crate::mesh::{Columns, Mesh};
use crate::model::args::{is_int, FromValue};
use crate::model::change::ChangeEvent;
use crate::model::commands::{replace_parts, AttrPatch};
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::mat4::invert_affine;
use crate::model::names::check_options;
use crate::model::transform::transform_faces;
use crate::planned::Makers;
use crate::vec3::{box_of, distance, dot, lerp, sub, Bounds, Vec2, Vec3};
use crate::wire::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

const CANOPY_CUTS_KEY: &str = "canopyCuts";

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
}

/// Updates an existing Window part's hull-cutting behavior, opacity, and/or room group.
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
    pub cuts: Vec<RoomHullCut>,
}

// ------------------------------------------------------------------ companion persistence

/// Reads all live canopy window records from `RoomsEntry.extra`.
pub fn canopy_records(e: &RoomsEntry) -> Vec<CanopyRecord> {
    let Some(Value::List(list)) = e.extra.as_ref().and_then(|x| x.get(CANOPY_CUTS_KEY)) else { return vec![] };
    let mut out = vec![];
    for item in list {
        let Value::Obj(m) = item else { continue };
        let Some(window) = is_int(m.get("window"), 1.0, 65535.0).map(|x| PartId(x as u16)) else { continue };
        let skip = is_int(m.get("skip"), 1.0, 65535.0).map(|x| PartId(x as u16));
        let cuts = read_cuts_list(m.get("cuts"));
        out.push(CanopyRecord { window, skip, cuts });
    }
    out
}

/// Writes or clears `"canopyCuts"` in `extra`.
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
                if !rec.cuts.is_empty() {
                    m.insert("cuts".to_owned(), write_cuts_list(&rec.cuts));
                }
                Value::Obj(m)
            })
            .collect();
        Some(Value::List(items))
    };
    with_key(extra, CANOPY_CUTS_KEY, val)
}

/// Writes or clears `"canopyCuts"` in `RoomsEntry.extra`.
pub(super) fn write_canopy_records(w: &mut Work, records: &[CanopyRecord]) {
    w.change_rooms(|e| {
        e.extra = with_canopy_records(e.extra.clone(), records);
    });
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
    s.companion().rooms.as_ref().is_some_and(|e| canopy_records(e).iter().any(|r| r.cuts.iter().any(|c| c.part == part)))
}

/// Whether `part` is a tracked cutting canopy Window.
pub fn is_canopy_window(s: &State, part: PartId) -> bool {
    s.companion().rooms.as_ref().is_some_and(|e| canopy_records(e).iter().any(|r| r.window == part))
}

/// Whether any tracked cutting canopies exist in `s`.
pub fn any_canopies(s: &State) -> bool {
    s.companion().rooms.as_ref().is_some_and(|e| !canopy_records(e).is_empty())
}

// ------------------------------------------------------------------ canopy solid helpers

/// Returns the outward-wound closed solid mesh of a canopy window, or `None` if missing, non-Window, or open.
fn canopy_solid(d: &Design, window: PartId) -> Option<Arc<Mesh>> {
    let p = d.parts.held(window).filter(|p| p.ty == WINDOW)?;
    let m = list_mesh(p)?;
    if m.faces() == 0 || !open_edges(m).is_empty() {
        return None;
    }
    let vol = signed_volume(m);
    if vol.abs() < 1e-6 {
        return None;
    }
    Some(if vol < 0.0 { reverse_facing(m) } else { m.clone() })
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
fn resolve_room_group(w: &Work, rref: &RoomRef) -> Result<String, SohError> {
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

/// Applies all active closed canopies overlapping `part` (in window PartId order), returning whether `now` changed and newly recorded cuts.
pub(super) fn apply_canopies_to_hull(
    w: &mut Work,
    part: PartId,
    now: &mut Arc<Mesh>,
    base_box: &Bounds,
) -> (bool, Vec<(PartId, Vec<RoomHullCut>)>) {
    let mut recs = canopy_records(&w.rooms());
    recs.sort_by_key(|r| r.window);
    let mut changed = false;
    let mut added_by_window: Vec<(PartId, Vec<RoomHullCut>)> = vec![];
    let opts = BooleanOptions {
        new_faces: Some(BooleanOptionsNewFaces::FromCut { from_cut: AttrPatch::default() }),
        what: Some("cut hull for canopy window".to_owned()),
    };
    for rec in &recs {
        if rec.window == part || rec.skip == Some(part) {
            continue;
        }
        let Some(solid) = canopy_solid(w.design(), rec.window) else { continue };
        let Some(sb) = mesh_bounds(&solid) else { continue };
        if !meets(base_box, &sb) {
            continue;
        }
        match boolean_joined(now, &solid, BooleanMode::Difference, &opts) {
            Ok(res) if res.first_cut_face.is_some() => {
                let cut = record_cut(part, now, &res.faces);
                *now = res.faces;
                changed = true;
                added_by_window.push((rec.window, vec![cut]));
            }
            Ok(_) => {}
            Err(e) if is_non_crossing_refusal(&e.message) => {}
            Err(e) => {
                w.note(format!("Couldn't cut part {part} for canopy window {}: {}", rec.window, e.message));
            }
        }
    }
    (changed, added_by_window)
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

/// Hull parts currently cut by `windows` or intersecting their closed solids.
pub fn hulls_affected_by_canopies(w: &Work, windows: &[PartId]) -> Vec<PartId> {
    if windows.is_empty() {
        return vec![];
    }
    let recs = canopy_records(&w.rooms());
    let mut out = vec![];
    for &win in windows {
        let mut skip = None;
        if let Some(rec) = recs.iter().find(|r| r.window == win) {
            skip = rec.skip;
            for c in &rec.cuts {
                if !out.contains(&c.part) {
                    out.push(c.part);
                }
            }
        }
        if let Some(solid) = canopy_solid(w.design(), win) {
            if let Some(sb) = mesh_bounds(&solid) {
                for p in w.design().parts.iter().filter(|p| p.ty == HULL && p.id != win && Some(p.id) != skip) {
                    if let Some(hb) = part_bounds(p) {
                        if meets(&hb, &sb) && !out.contains(&p.id) {
                            out.push(p.id);
                        }
                    }
                }
            }
        }
    }
    out
}

/// Moved `Hull` parts whose canopy cutouts need healing before the move and re-cutting after.
pub fn moved_hull_parts_needing_sync(before: &Arc<RoomsEntry>, d_after: &Design, ids: &[PartId]) -> Vec<PartId> {
    let moved_hulls: Vec<PartId> = ids.iter().copied().filter(|id| d_after.parts.held(*id).is_some_and(|p| p.ty == HULL)).collect();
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
        let Some(solid) = canopy_solid(d_after, rec.window) else { continue };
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

/// Tracked rooms whose bounds meet any of `windows`.
pub fn rooms_near_canopies(w: &Work, windows: &[PartId]) -> Vec<Text> {
    if windows.is_empty() {
        return vec![];
    }
    let boxes: Vec<Bounds> = windows
        .iter()
        .filter_map(|id| w.design().parts.held(*id).and_then(|p| part_bounds(p)))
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
        let Some(solid) = canopy_solid(w.design(), rec.window) else { continue };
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

/// Registers `window_id` in `canopyCuts` and carves matching openings in intersecting closed Hull parts and room surfaces.
/// Emits a note if the window is open or outside all closed hulls.
fn cut_canopy_into_hulls(w: &mut Work, window_id: PartId, skip: Option<PartId>) -> Result<(), SohError> {
    let Some(faces) = w.design().parts.held(window_id).and_then(|p| part_faces(p)).cloned() else {
        w.note("This canopy window has no faces, so no hull opening was cut.");
        return Ok(());
    };
    let is_closed = open_edges(&faces).is_empty() && signed_volume(&faces).abs() > 1e-6;
    if is_closed {
        let mut recs = canopy_records(&w.rooms());
        recs.retain(|r| r.window != window_id);
        recs.push(CanopyRecord { window: window_id, skip, cuts: vec![] });
        write_canopy_records(w, &recs);

        let hull_parts = hulls_affected_by_canopies(w, &[window_id]);
        if !hull_parts.is_empty() {
            let recut_links = sync_hull_parts(w, &hull_parts, &[])?;
            if !recut_links.is_empty() {
                super::cuts::cut_again(w, recut_links)?;
            }
        } else if !any_vertex_inside_hull(w.design(), &faces, skip) {
            w.note("This canopy window is outside all closed hulls, so no hull opening was cut.");
        }
        let rooms = rooms_near_canopies(w, &[window_id]);
        if !rooms.is_empty() {
            remake(w, &Remake { rooms: rooms.clone(), quiet: rooms, ..Remake::default() })?;
        }
    } else if !any_vertex_inside_hull(w.design(), &faces, skip) {
        w.note("This canopy is an open shell with no vertex inside a hull (outside-hull), so no hull opening was cut.");
    } else {
        w.note("This canopy is an open shell, so no hull opening was cut; close its mesh to carve intersecting hulls automatically.");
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
            cut_canopy_into_hulls(&mut w, window_id, skip)?;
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

        if let Some(opacity) = self.opts.opacity {
            if let Some(faces) = w.design().parts.held(self.part).and_then(|p| part_faces(p)).cloned() {
                let updated = apply_glass_opacity(&faces, Some(opacity))?;
                if !Arc::ptr_eq(&updated, &faces) {
                    w.replace_faces(self.part, &updated)?;
                }
            }
        }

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

        if let Some(cut_hull) = self.opts.cut_hull {
            let currently_cutting = is_canopy_window(&w.state(), self.part);
            if !cut_hull && currently_cutting {
                let recut_links = heal_canopy_cuts(&mut w, self.part, &[])?;
                if !recut_links.is_empty() {
                    super::cuts::cut_again(&mut w, recut_links)?;
                }
            } else if cut_hull && !currently_cutting {
                cut_canopy_into_hulls(&mut w, self.part, None)?;
            }
        }

        Ok(w.finish(before))
    }
}

fn given<'v>(o: &'v Map, k: &str) -> Option<&'v Value> {
    o.get(k).filter(|v| !matches!(v, Value::Null | Value::Undef))
}

impl FromValue for MakeWindowOptions {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        check_options(Some(v), &["room", "opacity", "cutHull", "keepSource"], "the options", place, &[], None)?;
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
        Ok(MakeWindowOptions { room, opacity, cut_hull, keep_source })
    }
}

impl FromValue for SetCanopyWindowOptions {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        check_options(Some(v), &["room", "opacity", "cutHull"], "the options", place, &[], None)?;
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
        Ok(SetCanopyWindowOptions { cut_hull, opacity, room })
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
        assert!(signed_volume(hull_after) < vol_before - 10.0, "expected canopy boolean subtraction to carve hull");
        assert!(has_canopy_cuts_in(&done.state, hull_id));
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
        let carved_vol = signed_volume(list_mesh(s2.design().parts.held(hull_id).unwrap()).unwrap());
        assert!(carved_vol < orig_vol - 10.0);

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
        let recarved_vol = signed_volume(list_mesh(s4.design().parts.held(hull_id).unwrap()).unwrap());
        assert!((recarved_vol - carved_vol).abs() < 1e-3);

        // Update opacity + room (Some(room_ref)) while leaving cut_hull omitted.
        let s5 = run(
            &Edit::internal(Arc::new(SetCanopyWindow {
                part: canopy_id,
                opts: SetCanopyWindowOptions {
                    cut_hull: None,
                    opacity: Some(0.55),
                    room: Some(Some(RoomRef::Key("Lounge".into()))),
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
                opts: SetCanopyWindowOptions { opacity: Some(0.3), room: None, cut_hull: None },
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
}
