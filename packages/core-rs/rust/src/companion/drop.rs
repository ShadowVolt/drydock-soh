// SPDX-License-Identifier: MIT
//! What a companion loses when an edit removes parts. Ids are used again (a new part takes the lowest free one), so an
//! entry left behind would name, mirror, reshape or read as the door of whatever part comes next under that id. Each
//! function gives back the very object it was given when it has nothing to drop.
//! (companion/links.ts unlinkParts, prop-library.ts dropPropParts, placed-props.ts dropPlacedParts and withPlacedProps,
//! rooms.ts dropRoomParts, model/document.ts dropRemovedParts.)

pub use super::placed_props::{with_placed_props, PLACED_PROPS_KEPT};
use super::rec::{Rec, Text};
use super::surface_paint::filter_mask_faces;
use super::types::*;
use crate::companion::IdMap;
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::interior::keep::{made_of, with_made};
use crate::js::json::Map;
use crate::vec3::Vec3;
use crate::wire::Value;
use std::collections::HashSet;
use std::sync::Arc;

pub type Ids = HashSet<PartId>;

/// `links` without these parts; a group left with one member goes.
pub fn unlink_parts(links: &Arc<Rec<LinkGroup>>, gone: &Ids) -> Arc<Rec<LinkGroup>> {
    let mut out: Option<Rec<LinkGroup>> = None;
    for (k, g) in links.iter().filter(|(_, g)| g.parts.iter().any(|p| gone.contains(&p.id))) {
        let parts: Vec<LinkMember> = g.parts.iter().filter(|p| !gone.contains(&p.id)).cloned().collect();
        let out = out.get_or_insert_with(|| (**links).clone());
        if parts.len() >= 2 {
            out.insert(k.clone(), LinkGroup { parts });
        } else {
            out.remove(k);
        }
    }
    out.map_or_else(|| links.clone(), Arc::new)
}

/// A library without these parts in its props; a prop left with none goes, its key and stable ids never given again.
pub fn drop_prop_parts(lib: &Arc<PropLibrary>, gone: &Ids) -> Arc<PropLibrary> {
    let mut props: Option<Rec<PropDef>> = None;
    for (k, p) in lib.props.iter().filter(|(_, p)| p.members.values().any(|id| gone.contains(id))) {
        let members: Rec<PartId> = p.members.iter().filter(|(_, id)| !gone.contains(id)).map(|(k, id)| (k.clone(), *id)).collect();
        let props = props.get_or_insert_with(|| lib.props.clone());
        if members.is_empty() && p.room.is_none() {
            props.remove(k);
        } else {
            props.insert(k.clone(), PropDef { members, ..p.clone() });
        }
    }
    props.map_or_else(|| lib.clone(), |props| Arc::new(PropLibrary { props, ..(**lib).clone() }))
}

/// The number of a stable id ('m12').
fn member_number(k: &Text) -> f64 {
    k.as_str().and_then(|s| s.strip_prefix('m')).filter(|n| !n.starts_with('0') && n.bytes().all(|b| b.is_ascii_digit())).and_then(|n| n.parse().ok()).unwrap_or(f64::NAN)
}

/// The companion with these parts out of its placed props. Each one's stable id goes on the prop's `removed` list as the
/// user's deletion, unless `own` names it; a placed prop left with no parts goes, and a library ref nothing names any
/// more with it.
pub fn drop_placed_parts(c: &Arc<Companion>, gone: &Ids, own: &Ids) -> Result<Arc<Companion>, SohError> {
    let Some(p) = &c.props else { return Ok(c.clone()) };
    let mut placed: Option<Rec<PlacedProp>> = None;
    for (k, pp) in p.placed.iter() {
        let (lost, parts): (Vec<_>, Vec<_>) = pp.parts.iter().cloned().partition(|x| gone.contains(&x.id));
        if lost.is_empty() {
            continue;
        }
        let placed = placed.get_or_insert_with(|| p.placed.clone());
        if parts.is_empty() && !has_rooms(c, pp) {
            placed.remove(k);
            continue;
        }
        let recorded: Vec<Text> = lost.into_iter().filter(|x| !own.contains(&x.id) && !pp.removed.contains(&x.from)).map(|x| x.from).collect();
        let mut removed = pp.removed.clone();
        if !recorded.is_empty() {
            removed.extend(recorded);
            removed.sort_by(|a, b| member_number(a).partial_cmp(&member_number(b)).unwrap_or(std::cmp::Ordering::Equal));
        }
        placed.insert(k.clone(), PlacedProp { parts, removed, ..pp.clone() });
    }
    placed.map_or_else(|| Ok(c.clone()), |placed| with_placed(c, placed))
}

/// The companion with these placed copies alone; a library ref that only the others named goes with them.
pub(super) fn with_placed(c: &Arc<Companion>, placed: Rec<PlacedProp>) -> Result<Arc<Companion>, SohError> {
    let Some(p) = &c.props else { return Ok(c.clone()) };
    let kept = c.unused.as_ref().and_then(|u| u.props.as_ref()?.placed.clone());
    let kept: Vec<&str> = kept.iter().flat_map(|m| m.iter()).filter_map(|(_, u)| library_of(u)).collect();
    let named = |k: &Text| placed.values().any(|x| x.library == *k) || kept.iter().any(|x| k == x);
    let was_named = |k: &Text| p.placed.values().any(|x| x.library == *k);
    let libraries: Rec<LibraryRef> = p.libraries.iter().filter(|(k, _)| named(k) || !was_named(k)).map(|(k, r)| (k.clone(), r.clone())).collect();
    with_placed_props(c, Arc::new(PlacedProps { libraries, placed, game: p.game.clone() }))
}

/// Whether some room of a placed copy is still in the design.
fn has_rooms(c: &Companion, pp: &PlacedProp) -> bool {
    pp.room.as_ref().zip(c.rooms.as_ref()).is_some_and(|(r, e)| r.rooms.values().any(|k| e.rooms.get(k).is_some()))
}

/// The companion without the placed copies that have neither a part nor a room left, for the end of an edit of the rooms: a room's record
/// goes after its parts.
pub fn drop_empty_copies(c: &Arc<Companion>) -> Result<Arc<Companion>, SohError> {
    let Some(p) = c.props.as_ref().filter(|p| p.placed.values().any(|x| x.parts.is_empty() && !has_rooms(c, x))) else { return Ok(c.clone()) };
    with_placed(c, p.placed.iter().filter(|(_, x)| !x.parts.is_empty() || has_rooms(c, x)).map(|(k, x)| (k.clone(), x.clone())).collect())
}

fn library_of(unread: &Value) -> Option<&str> {
    match unread {
        Value::Obj(m) => match Map::get(m, "library") {
            Some(Value::Str(s)) => Some(s),
            _ => None,
        },
        _ => None,
    }
}

/// The part ids a space names: a model's, a hull's, or what a fit is made to.
fn space_ids(s: &Space) -> &[PartId] {
    match s {
        Space::Parts(ids) | Space::Hull { ids, .. } => ids,
        Space::Fit { of, .. } | Space::Filled { of, .. } => of,
        Space::Pieces(_) | Space::Run(_) | Space::Body(_) => &[],
    }
}

/// Every part id a room names: the parts it owns, the models its spaces are, its corrections and its uses.
pub fn room_part_ids(r: &RoomRecord) -> impl Iterator<Item = PartId> + '_ {
    let walked = if let Walked::Space(s) = &r.walked { space_ids(s) } else { &[] };
    let owned = r.parts.iter().filter_map(|p| p.part);
    let uses = r.uses.iter().flat_map(|u| [u.part, u.to]);
    owned.chain(space_ids(&r.seen).iter().copied()).chain(walked.iter().copied()).chain(r.belongs.add.iter().copied()).chain(r.belongs.remove.iter().copied()).chain(uses).chain(r.light.iter().filter_map(|l| l.fix.as_ref()).flat_map(LightFix::parts))
}

/// Every part id a link names: the door, window or lift itself and the parts it owns.
pub fn link_part_ids(l: &RoomLink) -> impl Iterator<Item = PartId> + '_ {
    l.part.into_iter().chain(l.parts.iter().filter_map(|p| p.part))
}

/// Takes these parts out of a room's Dim-room fixes.
fn fixes_without(r: &mut RoomRecord, gone: &Ids) {
    for l in r.light.iter_mut() {
        if let Some(f) = l.fix.as_mut().filter(|f| f.parts().any(|id| gone.contains(&id))) {
            *f = f.without(&|id| gone.contains(&id));
        }
    }
}

/// The object a barrier that stops people at it is kept for: the number its key begins with (interior/solids.rs).
pub(crate) fn solid_object(p: &OwnedPart) -> Option<PartId> {
    if p.job != OwnedJob::Solid {
        return None;
    }
    p.key.to_string().split('.').next()?.parse().ok().map(PartId)
}

/// The parts there are for the sake of these alone, which go when they do: what stops people at an object, and the inner side of a window
/// with a light of its own.
pub fn made_for(c: &Companion, of: &Ids) -> Vec<PartId> {
    let rooms = || c.rooms.iter().flat_map(|e| e.rooms.values());
    let barriers = rooms().flat_map(|r| &r.parts).filter(|p| solid_object(p).is_some_and(|id| of.contains(&id))).filter_map(|p| p.part);
    let panes = rooms().flat_map(|r| &r.light).filter_map(|l| l.fix.as_ref()).filter(|f| f.of.first().is_some_and(|id| of.contains(id))).filter_map(|f| f.glass.as_ref()).map(|g| g.part);
    let mut out: Vec<PartId> = barriers.chain(panes).filter(|id| !of.contains(id)).collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// The entries of the barriers of objects that are gone: they go too, or the next part with the number would read as solid. One whose barrier
/// is still there (its object was made one with another part) is the user's from now on, and stays in the room.
fn solids_without(parts: &mut Vec<OwnedPart>, gone: &Ids) {
    parts.retain_mut(|p| {
        if solid_object(p).is_none_or(|id| !gone.contains(&id)) {
            return true;
        }
        let Some(id) = p.part.filter(|id| !gone.contains(id)) else { return false };
        *p = OwnedPart { key: format!("yours {id}").into(), users: true, ..p.clone() };
        true
    });
}

/// The companion with these parts out of its rooms record: an owned part's entry stays, with no part, so the room knows
/// the user deleted it. Those `own` names are the command's to account for.
pub fn drop_room_parts(c: &Arc<Companion>, removed: &Ids, own: &Ids) -> Arc<Companion> {
    let Some(e) = &c.rooms else { return c.clone() };
    let gone: Ids = removed.difference(own).copied().collect();
    if gone.is_empty() {
        return c.clone();
    }
    let keep = |ids: &mut Vec<PartId>| ids.retain(|id| !gone.contains(id));
    let owned = |parts: &mut Vec<OwnedPart>| parts.iter_mut().filter(|p| p.part.is_some_and(|id| gone.contains(&id))).for_each(|p| p.part = None);
    let space = |s: &mut Space| match s {
        Space::Parts(ids) | Space::Hull { ids, .. } | Space::Fit { of: ids, .. } | Space::Filled { of: ids, .. } => keep(ids),
        Space::Pieces(_) | Space::Run(_) | Space::Body(_) => {}
    };
    let mut next: Option<RoomsEntry> = None;
    let names = |r: &RoomRecord| {
        room_part_ids(r).any(|id| gone.contains(&id))
            || r.parts.iter().filter_map(solid_object).any(|id| gone.contains(&id))
            || crate::interior::room_hull::room_hull_cuts(r).iter().any(|c| gone.contains(&c.part))
    };
    for (k, r) in e.rooms.iter().filter(|(_, r)| names(r)) {
        let mut r = crate::interior::room_hull::without_parts(r, &gone).unwrap_or_else(|| (**r).clone());
        solids_without(&mut r.parts, &gone);
        owned(&mut r.parts);
        space(&mut r.seen);
        if let Walked::Space(s) = &mut r.walked {
            space(s);
        }
        keep(&mut r.belongs.add);
        keep(&mut r.belongs.remove);
        r.uses.retain(|u| !gone.contains(&u.part) && !gone.contains(&u.to));
        fixes_without(&mut r, &gone);
        next.get_or_insert_with(|| (**e).clone()).rooms.insert(k.clone(), Arc::new(r));
    }
    for (k, l) in e.links.iter() {
        let made = made_without(l, &gone);
        if made.is_none() && !link_part_ids(l).any(|id| gone.contains(&id)) {
            continue;
        }
        let mut l = made.unwrap_or_else(|| (**l).clone());
        l.part = l.part.filter(|id| !gone.contains(id));
        owned(&mut l.parts);
        next.get_or_insert_with(|| (**e).clone()).links.insert(k.clone(), Arc::new(l));
    }
    if let Some(pruned) = crate::interior::canopy::without_parts(next.as_ref().unwrap_or(e), &gone) {
        next = Some(pruned);
    }
    next.map_or_else(|| c.clone(), |e| Arc::new(Companion { rooms: Some(Arc::new(e)), ..(**c).clone() }))
}

/// The companion with these parts out of every place of its rooms record that names a part beside an owner's own list: uses, corrections,
/// the models spaces are, and what a link remembers of doors and cut walls. For an edit of the rooms, whose own
/// removals `drop_room_parts` leaves alone: numbers are given again, and a new part must not hang where a gone one did, or be as solid. The
/// barriers of the gone ones are the caller's to delete (`made_for`).
pub fn untie_parts(c: &Arc<Companion>, gone: &Ids) -> Arc<Companion> {
    let Some(e) = &c.rooms else { return c.clone() };
    let mut next: Option<RoomsEntry> = None;
    let keep = |ids: &mut Vec<PartId>| ids.retain(|id| !gone.contains(id));
    let space = |s: &mut Space| match s {
        Space::Parts(ids) | Space::Hull { ids, .. } | Space::Fit { of: ids, .. } | Space::Filled { of: ids, .. } => keep(ids),
        Space::Pieces(_) | Space::Run(_) | Space::Body(_) => {}
    };
    for (k, r) in e.rooms.iter() {
        let of_gone = |p: &OwnedPart| solid_object(p).is_some_and(|id| gone.contains(&id));
        let bare = RoomRecord { parts: vec![], ..(**r).clone() };
        let cut_gone = crate::interior::room_hull::without_parts(r, gone);
        if cut_gone.is_none() && !room_part_ids(&bare).any(|id| gone.contains(&id)) && !r.parts.iter().any(of_gone) {
            continue;
        }
        let mut r = cut_gone.unwrap_or_else(|| (**r).clone());
        r.parts.retain(|p| !of_gone(p));
        space(&mut r.seen);
        if let Walked::Space(s) = &mut r.walked {
            space(s);
        }
        keep(&mut r.belongs.add);
        keep(&mut r.belongs.remove);
        r.uses.retain(|u| !gone.contains(&u.part) && !gone.contains(&u.to));
        fixes_without(&mut r, gone);
        next.get_or_insert_with(|| (**e).clone()).rooms.insert(k.clone(), Arc::new(r));
    }
    for (k, l) in e.links.iter() {
        if let Some(l) = made_without(l, gone) {
            next.get_or_insert_with(|| (**e).clone()).links.insert(k.clone(), Arc::new(l));
        }
    }
    if let Some(pruned) = crate::interior::canopy::without_parts(next.as_ref().unwrap_or(e), gone) {
        next = Some(pruned);
    }
    next.map_or_else(|| c.clone(), |e| Arc::new(Companion { rooms: Some(Arc::new(e)), ..(**c).clone() }))
}

/// A link that no longer remembers doors and cuts in these parts; None when it remembers none.
fn made_without(l: &RoomLink, gone: &Ids) -> Option<RoomLink> {
    let mut made = made_of(l);
    let was = made.held.len() + made.cuts.len();
    made.held.retain(|h| !gone.contains(&h.part));
    made.cuts.retain(|x| !gone.contains(&x.part));
    (made.held.len() + made.cuts.len() < was).then(|| with_made(l.clone(), &made))
}

/// A list with each item through `f`, None taking it out; the same one when that changes none.
fn through<T: Clone + PartialEq>(l: &Option<Arc<Vec<T>>>, f: impl Fn(&T) -> Option<T>) -> Option<Arc<Vec<T>>> {
    let was = l.as_ref()?;
    let new: Vec<T> = was.iter().filter_map(f).collect();
    if new == **was { Some(was.clone()) } else { (!new.is_empty()).then(|| Arc::new(new)) }
}

fn same<T>(a: &Option<Arc<T>>, b: &Option<Arc<T>>) -> bool {
    a.as_ref().map(Arc::as_ptr) == b.as_ref().map(Arc::as_ptr)
}

/// `s` with the marks on parts (pending seams, UV pins, face marks and the faces of paint layers' masks) each on the part
/// `to` gives for its own, or gone where it gives none.
fn marks_through(s: &Arc<SurfaceEntry>, to: &dyn Fn(PartId) -> Option<PartId>) -> Arc<SurfaceEntry> {
    let on = |w: &MeshRef| to(w.part).map(|part| MeshRef { part, ..*w });
    let face = |x: &FaceOwn| Some(FaceOwn { on_mesh: on(&x.on_mesh)?, at: x.at.clone() });
    let masked = filter_mask_faces(s, &mut |x| face(x));
    let next = SurfaceEntry {
        seams: through(&s.seams, |x| Some(PendingSeam { on_mesh: on(&x.on_mesh)?, ..x.clone() })),
        uv_pins: through(&s.uv_pins, |x| Some(UvPin { on_mesh: on(&x.on_mesh)?, ..x.clone() })),
        detail: through(&s.detail, |x| Some(FaceDetail { face: face(&x.face)?, high: x.high })),
        own_texels: through(&s.own_texels, face),
        ..(*masked).clone()
    };
    let unchanged = same(&next.seams, &s.seams) && same(&next.uv_pins, &s.uv_pins) && same(&next.detail, &s.detail) && same(&next.own_texels, &s.own_texels) && Arc::ptr_eq(&masked, s);
    if unchanged { s.clone() } else { Arc::new(next) }
}

/// The companion without what was set on these parts by their ids: names, station sets, hidden
/// faces, its firing point's part, the saved routes that end at one, its place in a group, the ignored places about one, and the marks of the texture list. A station's set loses the parts that are gone and keeps
/// the rest.
pub fn drop_part_marks(c: &Arc<Companion>, gone: &Ids) -> Arc<Companion> {
    fn without<T: Clone>(rec: &IdMap<T>, gone: &Ids) -> Option<IdMap<T>> {
        rec.keys().any(|id| gone.contains(id)).then(|| rec.iter().filter(|(id, _)| !gone.contains(id)).map(|(id, x)| (*id, x.clone())).collect())
    }
    let mut next = (**c).clone();
    let mut changed = false;
    if let Some(names) = without(&c.names, gone) {
        next.names = Arc::new(names);
        changed = true;
    }
    if let Some(hidden) = without(&c.hidden_faces, gone) {
        next.hidden_faces = Arc::new(hidden);
        changed = true;
    }
    if c.firing_points.iter().any(|(id, on)| gone.contains(id) || on.is_some_and(|p| gone.contains(&p))) {
        // The point stays where it is, and says that its part is gone: the number may be another part's soon.
        let left = c.firing_points.iter().filter(|(id, _)| !gone.contains(id)).map(|(id, on)| (*id, on.filter(|p| !gone.contains(p))));
        next.firing_points = Arc::new(left.collect());
        changed = true;
    }
    let lost = |s: &StationSet| s.add.iter().chain(&s.remove).any(|id| gone.contains(id));
    if c.station_sets.iter().any(|(id, s)| gone.contains(id) || lost(s)) {
        let mut sets = (*c.station_sets).clone();
        sets.retain(|id, s| {
            if gone.contains(id) {
                return false;
            }
            let was = lost(s);
            s.add.retain(|id| !gone.contains(id));
            s.remove.retain(|id| !gone.contains(id));
            !(was && s.add.is_empty() && s.remove.is_empty() && s.extra.is_none())
        });
        next.station_sets = Arc::new(sets);
        changed = true;
    }
    let ends = |p: &SavedProbe| [&p.from, &p.to].iter().any(|e| matches!(e, ProbeEnd::Part(id) if gone.contains(id)));
    if c.probes.iter().any(ends) {
        next.probes = Arc::new(c.probes.iter().filter(|p| !ends(p)).cloned().collect());
        changed = true;
    }
    if let Some(s) = &c.surface {
        let mut left = marks_through(s, &|id| (!gone.contains(&id)).then_some(id));
        if let Some(marks) = s.overlays.as_ref().and_then(|o| without(o, gone)) {
            left = Arc::new(SurfaceEntry { overlays: (!marks.is_empty()).then(|| Arc::new(marks)), ..(*left).clone() });
        }
        if let Some((b, parts)) = s.baked_light.as_ref().and_then(|b| Some((b, without(&b.parts, gone)?))) {
            let baked = BakedLight { parts, dimmed: b.dimmed.clone() };
            left = Arc::new(SurfaceEntry { baked_light: (!baked.parts.is_empty() || !baked.dimmed.is_empty()).then(|| Arc::new(baked)), ..(*left).clone() });
        }
        // The marks and panel lines that these parts are.
        if let Some(e) = super::surface_sheets::drop_sheet_parts(&left, gone) {
            left = Arc::new(e);
        }
        changed |= !Arc::ptr_eq(&left, s);
        next.surface = Some(left);
    }
    let next = if changed { Arc::new(next) } else { c.clone() };
    super::groups::drop_group_parts(&super::ignored::drop_ignored(&next, gone), gone)
}

/// The hidden faces, marks and firing points of parts `from` handed to part `into`, which took their faces as they were (Join): `before`
/// is the companion before the edit, `c` the one without the entries of the parts that are gone.
pub fn hand_marks_on(c: &Arc<Companion>, before: &Companion, from: &[PartId], into: PartId) -> Arc<Companion> {
    let hid: Vec<Vec<Vec3>> = from.iter().filter_map(|id| before.hidden_faces.get(id)).flatten().cloned().collect();
    let surface = before.surface.as_ref().map(|s| (s, marks_through(s, &|id| Some(if from.contains(&id) { into } else { id }))));
    let surface = surface.filter(|(was, now)| !Arc::ptr_eq(was, now)).map(|(_, now)| now);
    // Room light that was baked into them: their corners' numbers are others now, and Clear then goes by the glow itself.
    let lit = before.surface.as_ref().and_then(|s| s.baked_light.as_ref());
    let baked: Vec<BakedMesh> = from.iter().filter_map(|id| lit?.parts.get(id)).flatten().cloned().collect();
    let fired: Vec<PartId> = before.firing_points.iter().filter(|(id, on)| on.is_some_and(|p| from.contains(&p)) && c.firing_points.contains_key(id)).map(|(id, _)| *id).collect();
    if hid.is_empty() && surface.is_none() && baked.is_empty() && fired.is_empty() {
        return c.clone();
    }
    let mut next = (**c).clone();
    if !fired.is_empty() {
        let mut points = (*c.firing_points).clone();
        points.extend(fired.into_iter().map(|id| (id, Some(into))));
        next.firing_points = Arc::new(points);
    }
    if !hid.is_empty() {
        let mut hidden = (*c.hidden_faces).clone();
        hidden.entry(into).or_default().extend(hid);
        next.hidden_faces = Arc::new(hidden);
    }
    if let Some(s) = surface {
        let overlays = c.surface.as_ref().and_then(|s| s.overlays.clone());
        let baked_light = c.surface.as_ref().and_then(|s| s.baked_light.clone());
        // `s` is the list before the edit: what is kept by part is as it is now.
        let (marks, lines) = c.surface.as_ref().map_or((None, None), |s| (s.marks.clone(), s.lines.clone()));
        next.surface = Some(Arc::new(SurfaceEntry { overlays, baked_light, marks, lines, ..(*s).clone() }));
    }
    if let Some(s) = next.surface.as_ref().filter(|_| !baked.is_empty()) {
        let mut all = s.baked_light.as_deref().cloned().unwrap_or_default();
        all.parts.entry(into).or_default().extend(baked);
        next.surface = Some(Arc::new(SurfaceEntry { baked_light: Some(Arc::new(all)), ..(**s).clone() }));
    }
    Arc::new(next)
}

/// The companion after an edit removed these parts: without their live symmetry, their links, their records as doors and as
/// folding gear, their drawings, and what was set on them (`drop_part_marks`), with their ids taken out of the other doors' records, a library's props, the
/// placed props and the rooms. `own`: the parts whose place in a prop or a room the edit's own record accounts for. A
/// door's `sides` stay when a side's part goes, so a rebuild can name the side that is gone.
pub fn drop_removed_parts(c: &Arc<Companion>, removed: &[PartId], own: &[PartId]) -> Result<Arc<Companion>, SohError> {
    if removed.is_empty() {
        return Ok(c.clone());
    }
    let gone: Ids = removed.iter().copied().collect();
    let own: Ids = own.iter().copied().collect();
    let c = &drop_part_marks(c, &gone);
    let mut next = (**c).clone();
    let mut changed = false;
    if removed.iter().any(|id| c.symmetry.contains_key(id)) {
        next.symmetry = Arc::new(c.symmetry.iter().filter(|(id, _)| !gone.contains(id)).map(|(id, s)| (*id, *s)).collect());
        changed = true;
    }
    if removed.iter().any(|id| c.frames.contains_key(id)) {
        next.frames = Arc::new(c.frames.iter().filter(|(id, _)| !gone.contains(id)).map(|(id, m)| (*id, *m)).collect());
        changed = true;
    }
    next.links = unlink_parts(&c.links, &gone);
    changed |= !Arc::ptr_eq(&next.links, &c.links);
    let lost = |r: &DoorRecord| [&r.made.voids, &r.made.paths, &r.made.lining].iter().any(|l| l.iter().any(|id| gone.contains(id)));
    if c.doors.iter().any(|(id, r)| gone.contains(id) || lost(r)) {
        let mut doors = (*c.doors).clone();
        doors.retain(|id, _| !gone.contains(id));
        for r in doors.values_mut() {
            [&mut r.made.voids, &mut r.made.paths, &mut r.made.lining].into_iter().for_each(|l| l.retain(|id| !gone.contains(id)));
        }
        next.doors = Arc::new(doors);
        changed = true;
    }
    let folding = super::folding::drop_folding(c, &gone).folding.clone();
    changed |= folding.as_ref().map(Arc::as_ptr) != c.folding.as_ref().map(Arc::as_ptr);
    next.folding = folding;
    let drawings = super::drawings::drop_drawings(c, &gone).drawings.clone();
    changed |= drawings.as_ref().map(Arc::as_ptr) != c.drawings.as_ref().map(Arc::as_ptr);
    next.drawings = drawings;
    if let Some(lib) = &c.library {
        let after = drop_prop_parts(lib, &gone);
        changed |= !Arc::ptr_eq(&after, lib);
        next.library = Some(after);
    }
    let c = if changed { Arc::new(next) } else { c.clone() };
    Ok(drop_room_parts(&drop_placed_parts(&c, &gone, &own)?, &gone, &own))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::build::box_faces;
    use crate::format::parts::PartBody;
    use crate::model::change::Who;
    use crate::model::document::DesignDocument;
    use crate::model::edit::{Budget, Command, Cx, Edit};
    use crate::model::mat4::identity;
    use crate::model::op_table::Side;
    use crate::model::testing::{design, plain};

    fn t(s: &str) -> Text {
        s.into()
    }
    fn ids(l: &[u16]) -> Vec<PartId> {
        l.iter().map(|id| PartId(*id)).collect()
    }
    fn door(voids: &[u16], paths: &[u16], lining: &[u16]) -> DoorRecord {
        DoorRecord {
            motion: None,
            preset: DoorPreset::Hatch,
            sides: Some([DoorSide::Part(PartId(3)), DoorSide::Outside]),
            made: DoorMade { voids: ids(voids), paths: ids(paths), lining: ids(lining) },
            normal: None,
            along: None,
        }
    }
    fn group(l: &[u16]) -> LinkGroup {
        LinkGroup { parts: ids(l).into_iter().map(|id| LinkMember { id, matrix: identity() }).collect() }
    }
    fn placed(library: &str, parts: &[(u16, &str)], removed: &[&str]) -> PlacedProp {
        PlacedProp {
            library: t(library),
            prop: t("prop-1"),
            frame: identity(),
            room_group: None,
            back_group: None,
            parts: parts.iter().map(|(id, from)| PlacedPart { id: PartId(*id), from: t(from), matrix: identity() }).collect(),
            removed: removed.iter().map(|s| t(s)).collect(),
            slots: Default::default(),
            room: None,
        }
    }
    fn library_ref() -> LibraryRef {
        LibraryRef { path: t("../P.SoH"), id: t("x"), cache: Arc::default() }
    }
    fn dropped(c: &Arc<Companion>, removed: &[u16], own: &[u16]) -> Arc<Companion> {
        drop_removed_parts(c, &ids(removed), &ids(own)).unwrap()
    }

    #[test]
    fn a_deleted_part_takes_its_symmetry_and_its_place_among_linked_copies() {
        let sym = LiveSymmetry { axis: Axis::X, at: 0.0, keep_positive: true };
        let c = Arc::new(Companion {
            symmetry: Arc::new([(PartId(1), sym), (PartId(2), sym)].into()),
            links: Arc::new([(t("link-1"), group(&[1, 5])), (t("link-2"), group(&[2, 3, 4]))].into_iter().collect()),
            ..Companion::default()
        });
        let n = dropped(&c, &[1, 3], &[]);
        assert_eq!(n.symmetry.keys().copied().collect::<Vec<_>>(), [PartId(2)]);
        assert_eq!(n.links.iter().map(|(k, g)| (k.to_string(), g.parts.iter().map(|p| p.id.0).collect())).collect::<Vec<(String, Vec<u16>)>>(), [("link-2".to_owned(), vec![2, 4])]);
        // What no removed part is in stays the same object, and with nothing to drop the companion does.
        let n = dropped(&c, &[5], &[]);
        assert!(Arc::ptr_eq(&n.symmetry, &c.symmetry) && !Arc::ptr_eq(&n.links, &c.links) && Arc::ptr_eq(&n.doors, &c.doors));
        assert!(Arc::ptr_eq(&dropped(&c, &[9], &[]), &c) && Arc::ptr_eq(&dropped(&c, &[], &[]), &c));
    }

    /// A companion with something of every kind set on parts 1 and 2, whose faces are boxes, and a mask over both.
    fn marked() -> Arc<Companion> {
        let on = |part: u16| MeshRef { part: PartId(part), state: None };
        // The corners of the box's bottom.
        let face = |part: u16| FaceOwn { on_mesh: on(part), at: vec![[0.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 1.0, 0.0], [1.0, 0.0, 0.0]] };
        fn both<T>(f: impl Fn(u16) -> T) -> Option<Arc<Vec<T>>> {
            Some(Arc::new(vec![f(1), f(2)]))
        }
        let layer = PaintLayer {
            id: t("layer-1"), name: t("Fill"), kind: LayerKind::Fill, visible: true, opacity: 1.0, blend: Blend::Normal,
            mask: Some(LayerMask::Faces(vec![face(1), face(2)])), file: None, sha256: None, fill: Some(LayerFill::Color(LayerColor::Rgba([1, 2, 3, 255]))), recipe: None, extra: None,
        };
        let stack = PaintStack { size: [64, 64], layers: vec![layer], committed: None, planned_bytes: None, as_read: None, extra: None };
        let texture = SurfaceTexture {
            id: t("tex-1"), name: t("Sheet"), source: TextureSource::Stack(t("stack-1")), depth: Depth::Auto, dither: false, repeats: false,
            place: None, crop: None, source_hash: None, pictures: None, from: None, trim: None, game: None, no_source: false, extra: None,
        };
        let surface = SurfaceEntry {
            textures: Arc::new(vec![texture]),
            seams: both(|p| PendingSeam { on_mesh: on(p), a: [0.0; 3], b: [1.0, 0.0, 0.0], on: true }),
            uv_pins: both(|p| UvPin { on_mesh: on(p), at: [0.0; 3], uv: [0.0; 2], layer: UvLayer::Base }),
            detail: both(|p| FaceDetail { face: face(p), high: true }),
            own_texels: both(face),
            stacks: Some(Arc::new([(t("stack-1"), Arc::new(stack))].into_iter().collect())),
            ..SurfaceEntry::default()
        };
        Arc::new(Companion {
            names: Arc::new([(PartId(1), t("Nose")), (PartId(2), t("Tail"))].into()),
            station_sets: Arc::new([(PartId(1), StationSet { add: ids(&[2]), remove: vec![], extra: None }), (PartId(3), StationSet { add: ids(&[1, 2]), remove: vec![], extra: None }), (PartId(4), StationSet { add: vec![], remove: ids(&[1]), extra: None })].into()),
            hidden_faces: Arc::new([1, 2].map(|p| (PartId(p), vec![face(p).at])).into()),
            surface: Some(Arc::new(surface)),
            ..Companion::default()
        })
    }

    /// The parts something of the texture list is on: seams, pins, detail, own texels, and the mask's faces.
    fn marked_parts(c: &Companion) -> [Vec<u16>; 5] {
        let s = c.surface.as_ref().unwrap();
        let mask = s.stacks.iter().flat_map(|s| s.values()).flat_map(|s| &s.layers).filter_map(|l| if let Some(LayerMask::Faces(f)) = &l.mask { Some(f) } else { None });
        [
            s.seams.iter().flat_map(|l| l.iter()).map(|x| x.on_mesh.part.0).collect(),
            s.uv_pins.iter().flat_map(|l| l.iter()).map(|x| x.on_mesh.part.0).collect(),
            s.detail.iter().flat_map(|l| l.iter()).map(|x| x.face.on_mesh.part.0).collect(),
            s.own_texels.iter().flat_map(|l| l.iter()).map(|x| x.on_mesh.part.0).collect(),
            mask.flatten().map(|x| x.on_mesh.part.0).collect(),
        ]
    }

    /// The edit a caller names, as a step.
    fn step(name: &str, args: Vec<Value>) -> Command {
        Command::one(Edit::read(call(name, args), Side::Design, &mut Budget::default()).unwrap())
    }
    fn call(name: &str, args: Vec<Value>) -> Value {
        let mut m = Map::new();
        m.insert("op".to_owned(), Value::Str(name.to_owned()));
        m.insert("args".to_owned(), Value::List(args));
        Value::Obj(m)
    }
    /// Parts 1 to 3: the same box twice, and one that crosses x = 0.
    fn boxes() -> DesignDocument {
        let mesh = |id: u16, a: f64| Arc::new(plain(id, crate::format::part_types::MESH, 0x11, PartBody::List { mesh: box_faces(&[a, 0.0, 0.0], &[1.0; 3]), suffix: [].into() }));
        DesignDocument::new(design(vec![mesh(1, 0.0), mesh(2, 0.0), mesh(3, -1.0)]), Some(marked())).unwrap()
    }

    #[test]
    fn what_was_set_on_a_deleted_part_is_not_the_next_ones_and_comes_back_with_an_undo() {
        let n = |x: f64| Value::Num(x);
        let of = |c: &Companion| (c.names.keys().map(|k| k.0).collect::<Vec<_>>(), c.hidden_faces.keys().map(|k| k.0).collect::<Vec<_>>(), marked_parts(c));
        let mut d = boxes();
        let was = d.companion().clone();
        let m = d.apply(&step("deletePart", vec![n(1.0)]), Who::USER, &mut Cx::default()).unwrap();
        assert_eq!(of(d.companion()), (vec![2], vec![2], std::array::from_fn(|_| vec![2])));
        // The mask's note still counts the face that went with its part.
        assert!(m.event.notes.iter().any(|x| x.starts_with("1 of the 2 faces in the mask of Fill")), "{:?}", m.event.notes);
        let c = d.companion();
        // A set keeps the parts that are left; one with none left goes.
        assert_eq!(c.station_sets.iter().map(|(k, s)| (k.0, s.add.clone())).collect::<Vec<_>>(), [(3, ids(&[2]))]);
        // The copy takes the free id, the marks of the part it was made from, and nothing else of what part 1 had.
        let kept = c.clone();
        let m = d.apply(&step("duplicatePart", vec![n(2.0)]), Who::USER, &mut Cx::default()).unwrap();
        assert_eq!(m.event.ids.as_ref().map(|i| i.added.clone()), Some(ids(&[1])));
        let (names, mut hidden, mut marks) = of(d.companion());
        hidden.sort_unstable();
        marks.iter_mut().for_each(|l| l.sort_unstable());
        assert_eq!((names, hidden, marks), (vec![2], vec![1, 2], std::array::from_fn(|_| vec![1, 2])));
        assert_eq!(format!("{:?}", d.companion().station_sets), format!("{:?}", kept.station_sets));
        d.undo();
        d.undo();
        assert!(Arc::ptr_eq(d.companion(), &was) && d.part(PartId(1)).is_some());
        d.redo();
        assert!(Arc::ptr_eq(d.companion(), &kept));
        // The same inside a wrapper.
        let mut d = boxes();
        let mut link = Map::new();
        for (k, v) in [("part", n(3.0)), ("axis", Value::Str("x".to_owned())), ("at", n(0.0)), ("keep", Value::Str("positive".to_owned()))] {
            link.insert(k.to_owned(), v);
        }
        let wrapped = step("withSymmetry", vec![Value::List(vec![Value::Obj(link)]), Value::List(vec![call("deletePart", vec![n(1.0)])])]);
        d.apply(&wrapped, Who::USER, &mut Cx::default()).unwrap();
        assert_eq!(of(d.companion()), (vec![2], vec![2], std::array::from_fn(|_| vec![2])));
    }

    #[test]
    fn a_join_hands_the_marks_of_the_parts_joined_away_to_the_one_that_stays() {
        let mut d = boxes();
        let was = d.companion().clone();
        let m = d.apply(&step("joinParts", vec![Value::Num(3.0), Value::List(vec![Value::Num(1.0), Value::Num(2.0)])]), Who::USER, &mut Cx::default()).unwrap();
        let c = d.companion();
        assert!(c.names.is_empty() && c.hidden_faces.iter().map(|(k, f)| (k.0, f.len())).eq([(3, 2)]));
        assert_eq!(marked_parts(c), std::array::from_fn(|_| vec![3, 3]));
        assert!(m.event.notes.iter().all(|x| !x.contains("mask")), "{:?}", m.event.notes);
        d.undo();
        assert!(Arc::ptr_eq(d.companion(), &was));
    }

    #[test]
    fn a_deleted_door_goes_with_its_record_and_a_deleted_helper_leaves_the_doors_that_name_it() {
        let c = Arc::new(Companion { doors: Arc::new([(PartId(1), door(&[10], &[11], &[])), (PartId(2), door(&[12], &[10], &[13]))].into()), ..Companion::default() });
        let n = dropped(&c, &[1, 10, 13], &[]);
        assert_eq!(n.doors.len(), 1);
        assert_eq!(n.doors[&PartId(2)], door(&[12], &[], &[]));
        // The part of a side leaves the record as it is.
        assert!(Arc::ptr_eq(&dropped(&c, &[3], &[]), &c));
    }

    #[test]
    fn a_firing_point_outlives_its_part_and_goes_with_its_station() {
        let on = |l: &[(u16, Option<u16>)]| -> Arc<IdMap<Option<PartId>>> { Arc::new(l.iter().map(|(k, p)| (PartId(*k), p.map(PartId))).collect()) };
        let c = Arc::new(Companion { firing_points: on(&[(1, Some(5)), (2, Some(6)), (3, None)]), ..Companion::default() });
        assert_eq!(dropped(&c, &[5], &[]).firing_points, on(&[(1, None), (2, Some(6)), (3, None)]));
        assert_eq!(dropped(&c, &[1, 3], &[]).firing_points, on(&[(2, Some(6))]));
        assert!(Arc::ptr_eq(&dropped(&c, &[4], &[]), &c));
        // Joined into another part, the point goes on with that one.
        let joined = hand_marks_on(&dropped(&c, &[5], &[]), &c, &ids(&[5]), PartId(9));
        assert_eq!(joined.firing_points, on(&[(1, Some(9)), (2, Some(6)), (3, None)]));
        // The file has them as they are, and what can't be read stays in it.
        let text = crate::companion::text::write(&c, None);
        assert!(text.contains("\"3\": null"), "{text}");
        assert_eq!(crate::companion::text::read_companion(&text).unwrap().firing_points, c.firing_points);
        for odd in [r#"{ "drydock": 1, "firingPoints": { "7": "bow" } }"#, r#"{ "drydock": 1, "firingPoints": [7] }"#] {
            let read = crate::companion::text::read_companion(odd).unwrap();
            let again = crate::companion::text::write(&read, None);
            assert!(read.firing_points.is_empty() && again.contains("\"firingPoints\"") && again.contains('7'), "{again}");
        }
        assert!(!crate::companion::text::write(&Companion::default(), None).contains("firingPoints"));
    }

    #[test]
    fn a_library_prop_without_members_goes() {
        let prop = |of: &[(&str, u16)]| PropDef { name: t("n"), frame: identity(), members: of.iter().map(|(k, id)| (t(k), PartId(*id))).collect(), room: None, foot: None };
        let library = PropLibrary { id: t("lib"), next: 9.0, props: [(t("prop-1"), prop(&[("m2", 1), ("m3", 2)])), (t("prop-4"), prop(&[("m5", 3)]))].into_iter().collect() };
        let c = Arc::new(Companion { library: Some(Arc::new(library)), ..Companion::default() });
        let n = dropped(&c, &[2, 3], &[]).library.clone().unwrap();
        assert_eq!((n.next, n.props.len()), (9.0, 1));
        assert!(n.props.get(&t("prop-1")).unwrap().members.iter().map(|(k, id)| (k.to_string(), id.0)).eq([("m2".to_owned(), 1)]));
        assert!(Arc::ptr_eq(&dropped(&c, &[7], &[]), &c));
    }

    #[test]
    fn a_placed_part_is_recorded_as_deleted_unless_the_edit_accounts_for_it() {
        let props = PlacedProps { game: None,
            libraries: [(t("lib-1"), library_ref()), (t("lib-2"), library_ref()), (t("lib-3"), library_ref())].into_iter().collect(),
            placed: [(t("placed-1"), placed("lib-1", &[(1, "m12"), (2, "m3"), (4, "m4")], &["m7"])), (t("placed-2"), placed("lib-2", &[(5, "m1")], &[]))].into_iter().collect(),
        };
        let c = Arc::new(Companion { props: Some(Arc::new(props)), ..Companion::default() });
        let n = dropped(&c, &[1, 2, 5], &[2]).props.clone().unwrap();
        let p = n.placed.get(&t("placed-1")).unwrap();
        assert_eq!((p.parts.len(), &p.removed[..]), (1, &[t("m7"), t("m12")][..]));
        // An id that is on the list already comes on it once.
        let twice = PlacedProps { game: None, libraries: Default::default(), placed: [(t("placed-1"), placed("lib-1", &[(1, "m7"), (4, "m4")], &["m7"]))].into_iter().collect() };
        let c2 = Arc::new(Companion { props: Some(Arc::new(twice)), ..Companion::default() });
        assert_eq!(dropped(&c2, &[1], &[]).props.clone().unwrap().placed.get(&t("placed-1")).unwrap().removed[..], [t("m7")]);
        // The last prop of a library takes the ref with it; one that nothing named before stays.
        assert!(n.placed.len() == 1 && n.libraries.iter().map(|(k, _)| k.to_string()).eq(["lib-1", "lib-3"]));
        // The last placed prop and the last library take the section with them.
        let one = PlacedProps { game: None, libraries: [(t("lib-1"), library_ref())].into_iter().collect(), placed: [(t("placed-1"), placed("lib-1", &[(1, "m1")], &[]))].into_iter().collect() };
        let c = Arc::new(Companion { props: Some(Arc::new(one)), ..Companion::default() });
        assert!(dropped(&c, &[1], &[]).props.is_none());
        // A placed prop that couldn't be read still names its library.
        let unread: Map = {
            let (mut u, mut m) = (Map::new(), Map::new());
            u.insert("library".to_owned(), Value::Str("lib-1".to_owned()));
            m.insert("placed-9".to_owned(), Value::Obj(u));
            m
        };
        let unused = UnusedEntries { props: Some(UnusedProps { libraries: None, placed: Some(Arc::new(unread)) }), ..UnusedEntries::default() };
        let c = Arc::new(Companion { unused: Some(Arc::new(unused)), ..(*c).clone() });
        assert_eq!(dropped(&c, &[1], &[]).props.as_ref().map(|p| (p.libraries.len(), p.placed.len())), Some((1, 0)));
        // One file can't hold placed props beside an entry kept as read.
        let unused = UnusedEntries { props_value: Some(Value::Null), ..UnusedEntries::default() };
        let both = Arc::new(Companion { unused: Some(Arc::new(unused)), ..(*c).clone() });
        assert!(with_placed_props(&both, Arc::new(PlacedProps { game: None, libraries: [(t("lib-1"), library_ref())].into_iter().collect(), placed: Rec::new() })).is_err_and(|e| e.message == PLACED_PROPS_KEPT));
    }

    #[test]
    fn a_room_keeps_the_place_of_a_part_the_user_deleted() {
        let owned = |part: u16| OwnedPart { part: Some(PartId(part)), job: OwnedJob::Walked, key: t("k"), users: false, written: None, settings: t(""), surfaces: None };
        let room = |parts: Vec<OwnedPart>, seen: Space| RoomRecord {
            name: t("a"),
            frame: identity(),
            seen,
            walked: Walked::Space(Box::new(Space::Hull { ids: ids(&[1, 2]), at: [0.0; 3] })),
            surfaces: RoomSurfaces { floor: true, walls: true, ceiling: true },
            light: vec![],
            gravity: vec![],
            crew: false,
            access: 0,
            sight: false,
            corridor: false,
            inside: vec![],
            belongs: Belongs { add: ids(&[1]), remove: ids(&[2, 3]) },
            open_edges: vec![],
            note: None,
            uses: vec![RoomUse { part: PartId(4), to: PartId(1), at: identity() }, RoomUse { part: PartId(5), to: PartId(6), at: identity() }],
            parts,
            crawl: false,
            extra: None,
        };
        let link = RoomLink { kind: RoomLinkKind::Door, ends: vec![], outline: vec![], part: Some(PartId(1)), planned: false, gap: None, crew: false, parts: vec![owned(8)], extra: None };
        let rooms = RoomsEntry {
            rooms: [(t("room-1"), Arc::new(room(vec![owned(1), owned(8)], Space::Parts(ids(&[1, 9]))))), (t("room-2"), Arc::new(RoomRecord { walked: Walked::Nowhere, belongs: Belongs::default(), uses: vec![], ..room(vec![], Space::Pieces(vec![])) }))].into_iter().collect(),
            links: [(t("link-3"), Arc::new(link))].into_iter().collect(),
            next: 4.0,
            ..RoomsEntry::default()
        };
        let c = Arc::new(Companion { rooms: Some(Arc::new(rooms)), ..Companion::default() });
        let n = dropped(&c, &[1], &[]).rooms.clone().unwrap();
        let r = n.rooms.get(&t("room-1")).unwrap();
        assert_eq!(r.parts.iter().map(|p| p.part).collect::<Vec<_>>(), [None, Some(PartId(8))]);
        assert_eq!((&r.seen, &r.walked), (&Space::Parts(ids(&[9])), &Walked::Space(Box::new(Space::Hull { ids: ids(&[2]), at: [0.0; 3] }))));
        assert_eq!((&r.belongs, r.uses.len()), (&Belongs { add: vec![], remove: ids(&[2, 3]) }, 1));
        assert_eq!(n.links.get(&t("link-3")).unwrap().part, None);
        assert!(Arc::ptr_eq(n.rooms.get(&t("room-2")).unwrap(), c.rooms.as_ref().unwrap().rooms.get(&t("room-2")).unwrap()));
        assert!(Arc::ptr_eq(&dropped(&c, &[1], &[1]), &c) && Arc::ptr_eq(&dropped(&c, &[77], &[]), &c));
    }
}
