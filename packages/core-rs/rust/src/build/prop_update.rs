// SPDX-License-Identifier: MIT
//! Update Props (build/prop-update.ts): the placed props of a design brought up to their library, local changes kept.
//!
//! Prior art: Unity's prefab propagation (an added child appears in every instance, a removed one leaves, overrides kept);
//! Blender's library override resync, whose dropped local changes this answers with a note for each.
//!
//! A sheet painted in layers that the library changed is dealt with first, for all the props on it at once (`renew`; the table is in
//! carry_stacks.rs), so that by the time a prop is updated its sheet is the library's, and no face shows a layout it wasn't laid for.

use crate::companion::game_textures::{carried as carried_game, images_of, GameImages};
use crate::api::plain;
use crate::build::carry_stacks::{carry_records, carry_stacks, holds_one_of, strips_of, Copied, Renewal, Sheet, Sheets};
use crate::build::pictures::{bring, cached_slots, carry, hash_of, Brought, Incoming, Shown};
use crate::build::kit::{add_slots, check_copied, faces_of, list_carried, stores_group, triangles_in, CarriedSlot, CarryRefusal, NewIds, SlotWords};
use crate::build::paste::with_ties;
use crate::build::place_props::{cached_prop_groups, cached_prop_matches, key_number, parts_problem, prop_as_read, prop_door_path_note, put_placed_props, same_door_records, shown_parts, text_of, without_view_bits, LibraryInput, GROUP_NOT_STORED};
use crate::build::prop_overrides::{check_most_parts, expected_lit, expected_part, face_diff, holds_crew_spots, list_ids, meshes_of, module_setting, one, part_diff, parts_text, prop_ends_kept_note, prop_light_lost_note, prop_overrides, prop_spots_kept_note, record_from, round_trips, ties_among, with_ends_of, with_faces, with_module, with_pose_of, with_spots_and_pads_of, PartOverride, PROPS_COMPANION_NEEDED};
use crate::build::prop_status::{no_library_ref_refusal, prop_status, PropStatus};
use crate::build::ties::{tied_refs, TIES_UNREADABLE};
use crate::companion::doors::{door_record_of, with_door_record};
use crate::companion::placed_props::{cache_part, cached_parts, cached_parts_of, placed_props_of};
use crate::companion::prop_library::{frame_of, library_of};
use crate::companion::surface::surface_of;
use crate::companion::types::{CachedProp, CachedSet, Checked, DoorRecord, LibraryRef, PlacedPart, PlacedProp, PlacedProps};
use crate::companion::{Companion, Rec, StationSet, SurfaceEntry, SurfaceTexture, Text};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::DOOR;
use crate::format::parts::{Part, PartBody, PartHeader, PartId, StateMesh, BIT_LOCK};
use crate::interior::dim_fixes::Lifted;
use crate::interior::room_light::{baked_in, light_here, unlit, with_lit, LightHere, Lit, LitCorners};
use crate::interior::saved_rooms::{bring_rooms, doors_staying, frame_here, frame_moved, rooms_brought};
use crate::interior::work::Work;
use crate::js::jsstr::cmp_utf16;
use crate::js::map::{JsMap, JsSet};
use crate::mesh::{Columns, Mesh};
use crate::model::args::{in_front, FromValue};
use crate::model::change::{merge_changes, parts_between, ChangeEvent, PartIds};
use crate::model::commands::{copy_part_as, motions_with_reseats};
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::mat4::{invert_affine, multiply, Mat4};
use crate::model::state_parts::with_state_meshes;
use crate::model::transform::clear_silhouette;
use crate::planned::Makers;
use crate::texture::image::png_size;
use crate::texture::make_room::may_pack_all;
use crate::texture::surface_state::{faces_by_slot, has_image, in_rect, with_entry, FaceAt};
use crate::wire::Value;
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.add("updateProps", |a, _| {
        let Some(Value::Obj(given)) = a.value(0)? else {
            return Err(plain::must_be("updateProps: libs", "an object of library ref keys to libraries as read, like { 'lib-1': { design, companion, path } }"));
        };
        let libs = given.iter().map(|(k, v)| Ok((text_of(k), LibraryInput::from_value(v, &format!("updateProps: libs.{}", text_of(k)))?))).collect::<Result<_, SohError>>()?;
        let only = match a.value(1)? {
            None | Some(Value::Undef) => None,
            Some(Value::List(l)) => l.iter().map(|k| Text::from_value(k, "").ok().filter(|k| *k != "")).collect::<Option<Vec<Text>>>().map(Some).ok_or_else(only_refusal)?,
            Some(_) => return Err(only_refusal()),
        };
        Ok(Arc::new(UpdatePropsCommand { libs, only }))
    });
}

fn only_refusal() -> SohError {
    plain::must_be("updateProps: only", "a list of prop keys, like ['prop-1']")
}

/// What refuses an update.
pub const UPDATE_PROPS_WHAT: &str = "can't update the props";

/// Notes on some parts `ids` of prop `prop` from the library at `path`.
type Note = fn(&str, &str, &[PartId]) -> String;

/// The note for a placed prop whose parts took the library's changes.
pub fn prop_updated_note(prop: &str, path: &str, ids: &[PartId]) -> String {
    format!("The prop \"{prop}\" was updated from {path}: {} {} changed.", one(ids, "part", "parts"), list_ids(ids))
}

/// The note for members new in the library, placed into a copy.
pub fn prop_parts_added_note(prop: &str, path: &str, ids: &[PartId]) -> String {
    format!("The prop \"{prop}\" in {path} has {}, placed here as {} {}.", one(ids, "a new part", "new parts"), one(ids, "part", "parts"), list_ids(ids))
}

/// The note for placed parts whose members left the prop in the library: they were removed here.
pub fn prop_parts_removed_note(prop: &str, path: &str, ids: &[PartId]) -> String {
    format!("{} left the prop \"{prop}\" in {path}, so {} removed here.", parts_text(ids), one(ids, "it was", "they were"))
}

/// The note for placed parts whose members left the prop in the library but which have local changes: they stay, plain.
pub fn prop_parts_kept_plain_note(prop: &str, path: &str, ids: &[PartId]) -> String {
    let (has, stays, plain) = (one(ids, "has", "have"), one(ids, "it stays", "they stay"), one(ids, "a plain part", "plain parts"));
    format!("{} left the prop \"{prop}\" in {path} but {has} local changes, so {stays} here as {plain}.", parts_text(ids))
}

/// "Parts 4 and 5 of the prop "Chair" keep their".
fn keeps(prop: &str, ids: &[PartId]) -> String {
    format!("{} of the prop \"{prop}\" {}", parts_text(ids), one(ids, "keeps its", "keep their"))
}

const REVERT: &str = "Revert Overrides takes the library's version.";

/// The note for parts with local paint whose new library shape has other faces: they stay as they are.
pub fn prop_paint_kept_note(prop: &str, path: &str, ids: &[PartId]) -> String {
    format!("{} local paint and old shape, since the new shape in {path} has other faces; {REVERT}", keeps(prop, ids))
}

/// The note for parts with a local shape whose faces don't match the library's: they keep their own paint.
pub fn prop_shape_kept_note(prop: &str, path: &str, ids: &[PartId]) -> String {
    format!("{} own paint, since {} local shape has other faces than the library's in {path}; {REVERT}", keeps(prop, ids), one(ids, "its", "their"))
}

/// The note for parts with local shape and paint whose library member changed: the change didn't reach them.
pub fn prop_both_kept_note(prop: &str, path: &str, ids: &[PartId]) -> String {
    format!("{} local shape and paint, so the change in {path} didn't reach {}; {REVERT}", keeps(prop, ids), one(ids, "it", "them"))
}

/// The note for parts with a local shape whose library member's shape changed: the new shape didn't reach them.
pub fn prop_shape_held_note(prop: &str, path: &str, ids: &[PartId]) -> String {
    format!("{} local shape, so the new shape in {path} didn't reach {}; {REVERT}", keeps(prop, ids), one(ids, "it", "them"))
}

/// The note for parts with local paint whose library member's paint changed: the new paint didn't reach them.
pub fn prop_paint_held_note(prop: &str, path: &str, ids: &[PartId]) -> String {
    format!("{} local paint, so the new paint in {path} didn't reach {}; {REVERT}", keeps(prop, ids), one(ids, "it", "them"))
}

/// The note for a prop the update skipped, naming why: it stays out of date and the other props update.
pub fn prop_skipped_note(prop: &str, path: &str, why: &str) -> String {
    format!("The prop \"{prop}\" from {path} wasn't updated, so it stays out of date: {why}.")
}

/// The note for locked parts the update changed: the lock keeps the hand off a part, not the library.
pub fn prop_locked_updated_note(prop: &str, path: &str, ids: &[PartId]) -> String {
    format!("{} of the prop \"{prop}\" {} locked; the update from {path} changed {} too.", parts_text(ids), one(ids, "is", "are"), one(ids, "it", "them"))
}

/// The note for a prop the library no longer holds: its copies stay as they are.
pub fn prop_not_in_library_note(prop: &str, path: &str) -> String {
    format!("The prop \"{prop}\" is no longer in {path}, so its copies here stay as they are; Make Local turns them into plain parts.")
}

/// The note for a prop whose library ref leads to another library: its copies stay as they are.
pub fn prop_other_library_note(prop: &str, path: &str) -> String {
    format!("The prop \"{prop}\" stays as it is: {path} is a different prop library now. Use Relocate to choose the file it came from.")
}

/// carrySlots's words for an update.
const SLOT_WORDS: SlotWords<'static> = SlotWords { what: UPDATE_PROPS_WHAT, source: "the library's", move_in: "in the library", items: "the props'", faces: "updated" };

/// Why a prop wasn't updated.
enum Refusal {
    /// It concerns the whole design (the parts limit, the part ids, too few free palette slots), so the update refuses.
    Whole(SohError),
    /// It concerns this prop alone, which is skipped with a note.
    Own(SohError),
}

impl From<SohError> for Refusal {
    fn from(e: SohError) -> Refusal {
        // A fault of the call and code that isn't there are no prop's own.
        if e.kind == "SohError" { Refusal::Own(e) } else { Refusal::Whole(e) }
    }
}

/// The reason a prop-local refusal gives, for its skip note: the refusal's own words, less the closing "Nothing was
/// changed."
fn reason_of(e: &SohError) -> String {
    let s = e.message.replacen(&format!("{UPDATE_PROPS_WHAT}: "), "", 1);
    let end = s.strip_suffix('.').unwrap_or(&s);
    let s = match end.strip_suffix("Nothing was changed") {
        Some(s) => {
            let s = s.trim_end();
            s.strip_suffix('.').unwrap_or(s)
        }
        None => &s,
    };
    s.strip_suffix('.').unwrap_or(s).to_owned()
}

/// Whether part `p`'s faces correspond to `e`'s: its own faces and, for a state part, every state mesh, state by state.
fn corresponds(p: &Part, e: &Part) -> bool {
    let same = |a: &Arc<Mesh>, b: &Arc<Mesh>| a.shape.topo.kind == b.shape.topo.kind && a.shape.topo.start == b.shape.topo.start;
    if p.ty != e.ty {
        return false;
    }
    match (&p.body, &e.body) {
        (PartBody::List { mesh: a, .. }, PartBody::List { mesh: b, .. }) | (PartBody::Quad { mesh: a, .. }, PartBody::Quad { mesh: b, .. }) => same(a, b),
        (PartBody::Path(_), PartBody::Path(_)) => true,
        (PartBody::State(_), PartBody::State(_)) => match (meshes_of(p), meshes_of(e)) {
            (Some(x), Some(y)) => x.len() == y.len() && x.iter().zip(y).all(|(a, b)| a.state == b.state && same(&a.mesh, &b.mesh)),
            (x, y) => x.is_none() && y.is_none(),
        },
        _ => false,
    }
}

/// Faces with the shape of `shape` (type, edges, positions, normals) and the paint of `paint` (attributes, UVs, extra
/// bytes), face by face.
fn merge_faces(shape: &Arc<Mesh>, paint: &Arc<Mesh>) -> Arc<Mesh> {
    let mut c = Columns::of(shape);
    c.uv = paint.uv.clone();
    c.attrs = paint.attrs.clone();
    c.trail = paint.trail.clone();
    c.hints = None;
    c.finish(Some(shape))
}

/// What a placed part takes from its library part: everything, the shape alone (its paint kept), or the paint alone (its
/// shape kept).
#[derive(Clone, Copy, PartialEq)]
enum Take {
    All,
    Shape,
    Paint,
}

impl Take {
    fn pick(self, mine: &Arc<Mesh>, lib: &Arc<Mesh>) -> Arc<Mesh> {
        let m = match self {
            Take::All => lib.clone(),
            Take::Shape => merge_faces(lib, mine),
            Take::Paint => merge_faces(mine, lib),
        };
        // Joined faces are no override, so nobody is asked about them: those joined here stay where the library has none.
        if m.groups.is_some() || mine.groups.is_none() || m.shape.topo != mine.shape.topo {
            return m;
        }
        let mut c = Columns::of(&m);
        c.groups = mine.groups.clone();
        c.finish(Some(&m))
    }
}

/// Placed part `p` given what it takes of `e` (its new library part moved by its placement, slots mapped): faces, every
/// state mesh of a state part (its stored state and settings kept) and a turret's pose with its shape, a path's ends. Its
/// id, header (group, hide and lock bits) and settings stay. A reshaped part's stored silhouette is made invalid, as a
/// revert does. `p` itself when nothing would change.
fn updated_part(p: &Arc<Part>, e: &Part, take: Take, at: &str) -> Result<(Arc<Part>, bool), SohError> {
    let mut np = p.clone();
    let mut ends_kept = false;
    match (&p.body, &e.body) {
        (PartBody::State(_), _) => {
            let (Some(mine), Some(lib)) = (meshes_of(p), meshes_of(e)) else { return Err(SohError::new(format!("{at}'s state meshes don't decode"))) };
            // With all taken the library may have other states; the ones past the part's own have nothing to match.
            let own = |i: usize| mine.get(i).map(|m| &m.mesh);
            let meshes: Box<[StateMesh]> = lib.iter().enumerate().map(|(i, m)| StateMesh { state: m.state, mesh: own(i).map_or_else(|| m.mesh.clone(), |o| take.pick(o, &m.mesh)) }).collect();
            let reshaped: Vec<_> = meshes.iter().enumerate().filter(|(i, m)| own(*i).and_then(|o| face_diff(o, &m.mesh)).is_none_or(|d| d.shape)).map(|(_, m)| m.state).collect();
            np = Arc::new(with_state_meshes(p, meshes, &reshaped)?);
            if take != Take::Paint {
                np = with_pose_of(&np, e).map_err(|e| in_front(at, e))?;
            }
        }
        (PartBody::Path(_), PartBody::Path(_)) if take != Take::Paint => match with_ends_of(p, e) {
            Some(n) => np = n,
            None => ends_kept = true,
        },
        (PartBody::List { mesh: mine, .. } | PartBody::Quad { mesh: mine, .. }, PartBody::List { mesh: lib, .. } | PartBody::Quad { mesh: lib, .. }) => np = with_faces(p, &take.pick(mine, lib)),
        _ => {}
    }
    let d = part_diff(&np, p);
    if !d.shape && !d.paint {
        return Ok((p.clone(), ends_kept));
    }
    if d.shape && !matches!(p.body, PartBody::State(_)) {
        np = Arc::new(clear_silhouette(&np)?);
    }
    round_trips(&np, at)?;
    Ok((np, ends_kept))
}

/// Placed part `p` with the module of `e` (its new library part as placed), when `p` follows the library's module (no
/// module override) and the library's has changed; `p` itself otherwise. Null-free: a part with no place for a module is
/// `p`.
fn with_library_module(p: &Arc<Part>, e: &Part, o: PartOverride, at: &str) -> Result<Arc<Part>, SohError> {
    match (module_setting(p), module_setting(e)) {
        (Some(mine), Some(theirs)) if !o.module && mine != theirs => {
            let np = with_module(p, theirs, at)?;
            round_trips(&np, at)?;
            Ok(np)
        }
        _ => Ok(p.clone()),
    }
}

/// Station or console `p` with the crew spots of `e` (its new library part as placed), when `p` follows the library's (no
/// `spots` override): `p` itself when it has none, they were changed here, or they are the same; null when the library's
/// part stores them another way (withCrewSpotsOf), so they stay.
fn with_library_spots(p: &Arc<Part>, e: &Arc<Part>, o: PartOverride, at: &str) -> Result<Option<Arc<Part>>, SohError> {
    if o.spots || !holds_crew_spots(p) {
        return Ok(Some(p.clone()));
    }
    let np = with_spots_and_pads_of(p, e)?;
    if let Some(n) = np.as_ref().filter(|n| !Arc::ptr_eq(n, p)) {
        round_trips(n, at)?;
    }
    Ok(np)
}

/// Whether member `m` differs between cached props `a` and `b`: its part (cachedPropMatches' rule), the contents of the
/// slots it uses, its door record.
fn member_changed(a: &CachedProp, b: &CachedProp, m: &Text, pa: Option<&Arc<Part>>, pb: &Arc<Part>) -> Result<bool, SohError> {
    let only = |e: &CachedProp, p: &Arc<Part>| -> Result<Arc<CachedProp>, SohError> {
        let mut used = JsSet::new();
        for mesh in faces_of(p).into_iter().flatten() {
            add_slots(&mut used, mesh)?;
        }
        let slot = |s: &u8| {
            let k = Text::from(s.to_string());
            let held = e.palette.get(&k).cloned().unwrap_or_else(|| Text::from(""));
            (k, held)
        };
        let one = |r: Option<&Text>| r.map(|t| (m.clone(), t.clone())).into_iter().collect();
        let doors = e.doors.get(m).map(|r| (m.clone(), r.clone())).into_iter().collect();
        Ok(Arc::new(CachedProp { name: e.name.clone(), parts: one(e.parts.get(m)), doors, palette: used.iter().map(slot).collect(), room: None, foot: None, sets: None, baked: None, checked: Checked::default() }))
    };
    let Some(pa) = pa else { return Ok(true) };
    Ok(!cached_prop_matches(&only(a, pa)?, &only(b, pb)?))
}

/// A library ref's key and a prop's in it.
type PropKey = (Text, Text);

/// One placed prop's outcome, for the companion step.
#[derive(Clone)]
struct Outcome {
    key: Text,
    was: PlacedProp,
    parts: Vec<PlacedPart>,
    slots: BTreeMap<u8, u8>,
    frame: Mat4,
}

/// The step as it stands: a copy of it before each prop is what a refusal of that prop's own goes back to.
#[derive(Clone)]
struct Step {
    replaced: JsMap<PartId, Arc<Part>>,
    removed: Vec<PartId>,
    fresh: Vec<Arc<Part>>,
    records: JsMap<PartId, DoorRecord>,
    /// The light baked into copies here, as it lies on the library's faces now.
    lit: Vec<(PartId, Vec<LitCorners>)>,
    outcomes: Vec<Outcome>,
    /// Each prop updated, by library ref and prop, as it is read now.
    caches: Vec<(Text, Text, Arc<CachedProp>)>,
    notes: Vec<String>,
    /// The props left out for a reason of their own, with their notes.
    skipped: Vec<(PropKey, String)>,
    slot_notes: Vec<String>,
    carried: Vec<CarriedSlot>,
    /// The palette as it stands, over the parts as they were before the step.
    cur: Arc<Design>,
    /// The slots the props updated so far show: `cur` lacks their new faces, so it can't tell that these aren't free.
    taken: Vec<u8>,
    ids: NewIds,
    reused: JsSet<PartId>,
}

impl Step {
    /// New parts take the lowest id no part holds; only when none is left do they take an id this step removes (a part may
    /// be removed and added again under one id), so at the parts limit a swap of one part for another still fits.
    fn next_id(&mut self, removing: &[PartId]) -> Result<PartId, Refusal> {
        if let Some(id) = self.ids.take() {
            return Ok(id);
        }
        let free = self.removed.iter().chain(removing).filter(|id| !self.reused.has(id)).min().copied();
        let free = free.ok_or_else(|| Refusal::Whole(SohError::new(format!("{UPDATE_PROPS_WHAT}: every part id is in use. Nothing was changed."))))?;
        self.reused.add(free);
        Ok(free)
    }
}

/// Update Props: brings the placed props of the library refs `libs` names (ref key to the library as read now) up to
/// their library, each prop whose status is 'outOfDate' (propStatus); `only`, when given, limits it to those prop keys.
/// Per placed prop, matching members by stable id: a member in both takes the library's shape and paint where its placed
/// part follows; with local paint it takes the new shape and keeps its paint face by face, or, when the new shape's faces
/// don't correspond, stays exactly as it is with a note; with a local shape it keeps its shape and takes the library's
/// paint face by face where faces correspond, else keeps its paint with a note; with both local it stays, with a note
/// when the library changed it. A door's state meshes are replaced through withStateMeshes, its stored state and settings
/// kept, and its record follows its states (the library's record moved by the door's placement, helpers by this copy's
/// ids, sides kept as the design's; a library door with no record leaves the design's with motion null, its states kept).
/// A member new in the library is placed under the lowest free id by the placed prop's frame, its group as a placement
/// gives it (roomGroup, backGroup), its ties to the prop's parts renumbered (tiedRefs) and theirs to it, unless the user
/// deleted it here (a copy of a saved room stands by its first room, `frame_here`); one gone from the library is removed (a step's own removal, so never recorded as the user's), but one
/// with an override stays as a plain part. Existing parts keep their ids, groups, settings and hide and lock bits; locked
/// parts are updated with a note. A station's, console's or turret's module takes the library's when the library's
/// changed and the placed one wasn't changed here (propOverrides' `module`); else it stays. A station's or console's crew
/// spots likewise (`spots`); laid out another way in the library, they stay, with propSpotsKeptNote. A turret's pose goes
/// with its shape. Slots whose contents changed, or that the placed prop doesn't map, are carried in (carrySlots) and the
/// slot map kept complete. Then the cache is the prop as read now. Props 'notInLibrary' or 'otherLibrary' are left as
/// they are, with a note each. Every note names the prop, the library's path and the parts. A prop with a problem of its
/// own (parts a prop can't hold, settings or ties that can't be read, a part version that stores no group, a part that
/// wouldn't round-trip) is skipped with propSkippedNote and stays out of date; the other props update. A local shape or
/// paint holding back the library's new one, and a path whose library path stores its ends another way, each get a note.
/// New parts take the lowest free ids, and only at the parts limit an id this step removes. One undo step, "Update
/// Props"; no change when every prop is current. Refuses, changing nothing: no companion, a ref key the design doesn't
/// hold, and the limits of the whole design (the parts limit counting this step's removals, the part ids, the triangle
/// budget, too few free palette slots). A prop whose slot 1 faces show the hull plating, in a design whose slot 1 holds
/// an image, is skipped like the other problems of one prop.
#[derive(Clone)]
pub struct UpdatePropsCommand {
    pub libs: JsMap<String, LibraryInput>,
    pub only: Option<Vec<Text>>,
}

/// One prop to update: its library ref, the library, its key and its placed props.
struct Prop<'a> {
    ref_key: &'a Text,
    held: &'a LibraryRef,
    lib: &'a LibraryInput,
    key: &'a Text,
    placed: &'a [&'a Text],
}

impl Op for UpdatePropsCommand {
    fn label(&self) -> String {
        "Update Props".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let mut skip = vec![];
        loop {
            let mut beside = vec![];
            let (made, more, again) = match self.attempt(before, &skip, &mut beside) {
                Ok(x) => x,
                // No slot for a library's sheet beside the one here, and nothing left that would free one: its props wait, the others don't.
                Err(e) if e.no_room.is_some() && may_pack_all() && !beside.is_empty() => {
                    skip.append(&mut beside);
                    continue;
                }
                Err(e) => return Err(e),
            };
            // The pictures came, or its parts changed, before it was known that this prop stays as it is: once more, without it.
            if more.is_empty() || !again {
                return Ok(made);
            }
            skip.extend(more);
        }
    }
}

impl UpdatePropsCommand {
    /// The library's sheets that the props about to be updated show, as `Renewed` says. `also`, there: the props of other keys than `only`
    /// that have to follow, as they are on a sheet that was replaced.
    fn renew(&self, d: &Arc<Design>, c: &Arc<Companion>, skip: &[(PropKey, String)], beside: &mut Vec<(PropKey, String)>) -> Result<Renewed, SohError> {
        let props = placed_props_of(c);
        let skipped = |pp: &PlacedProp| skip.iter().any(|(k, _)| k.0 == pp.library && k.1 == pp.prop);
        let mut libs: Vec<(&String, &LibraryInput)> = self.libs.iter().collect();
        libs.sort_by(|a, b| cmp_utf16(a.0, b.0));
        let mut also: HashSet<PropKey> = HashSet::new();
        'again: loop {
            beside.clear();
            let mut out = Renewed { design: d.clone(), companion: c.clone(), sheets: vec![], also: also.clone(), notes: vec![], replaced: false };
            for (key, lib) in &libs {
                let ref_key = Text::from(&***key);
                let (Some(held), Some(l)) = (props.libraries.get(&ref_key), library_of(&lib.companion)) else { continue };
                let status = prop_status(c, key, Some(lib))?;
                let mut due: Vec<(&Text, Arc<CachedProp>)> = vec![];
                for (_, pp) in props.placed.iter().filter(|(k, pp)| self.is_due(&status, k, pp, &also) && !skipped(pp)) {
                    if due.iter().any(|x| *x.0 == pp.prop) {
                        continue;
                    }
                    if let Some(new) = prop_as_read(lib, &text_of(&pp.prop)).ok().flatten() {
                        due.push((&pp.prop, new));
                    }
                }
                let parts: Vec<Arc<Part>> = due.iter().flat_map(|(_, p)| shown_parts(p)).collect();
                let sheets = Sheets::of(&lib.design, &lib.companion, Some(&l.id), &parts.iter().collect::<Vec<_>>())?;
                let path = text_of(&held.path);
                for s in &sheets.all {
                    let entry = surface_of(&out.design, &out.companion)?;
                    let (i, changed_here) = match sheets.renewal(&entry, s) {
                        Renewal::Placed => continue,
                        Renewal::InPlace(i) => (i, false),
                        Renewal::Beside(i) => (i, true),
                    };
                    let t = &entry.textures[i];
                    if !changed_here {
                        // Every copy that shows it has to follow, whether it was asked for or not.
                        let cached = |pp: &PlacedProp| props.libraries.get(&pp.library).and_then(|l| l.cache.get(&pp.prop)).cloned();
                        let on: Vec<(&Text, &PlacedProp)> = props.placed.iter().filter(|(_, pp)| cached(pp).is_some_and(|p| holds_one_of(t, &*cached_slots(&p)))).collect();
                        let can = |(k, pp): &(&Text, &PlacedProp)| pp.library == ref_key && !skipped(pp) && status.get(&text_of(k)) == Some(&PropStatus::OutOfDate);
                        if on.iter().all(can) {
                            let more: Vec<PropKey> = on.iter().filter(|(k, pp)| !self.is_due(&status, k, pp, &also)).map(|(_, pp)| (pp.library.clone(), pp.prop.clone())).collect();
                            if !more.is_empty() {
                                also.extend(more);
                                continue 'again;
                            }
                            let theirs: HashSet<PartId> = on.iter().flat_map(|(_, pp)| pp.parts.iter().map(|x| x.id)).collect();
                            let others = others_on(&out.design, t, &theirs)?;
                            if let Some((design, companion, notes)) = sheets.replaced(&out.design, &out.companion, s, i, UPDATE_PROPS_WHAT)? {
                                (out.design, out.companion, out.replaced) = (design, companion, true);
                                out.notes.push(sheet_replaced_note(&t.name, &path, &others, strips_of(sheets.layers(s)).is_some()));
                                out.notes.extend(notes);
                                continue;
                            }
                        }
                    }
                    out.notes.push(sheet_beside_note(&t.name, &path, changed_here));
                    for (prop, new) in due.iter().filter(|(_, new)| shows_sheet(new, s)) {
                        let k: PropKey = (ref_key.clone(), (*prop).clone());
                        if !beside.iter().any(|x| x.0 == k) {
                            beside.push((k, sheet_waits_note(&text_of(&new.name), &t.name, &path)));
                        }
                    }
                }
                // Of what comes beside: one in the place of another told its own.
                out.notes.extend(sheets.notes_for(&out.companion));
                out.companion = sheets.met(&out.companion);
                out.sheets.push((ref_key, sheets));
            }
            return Ok(out);
        }
    }

    /// The pictures of every prop about to be updated, but those of `skip`, on the ship.
    fn pictures(&self, r: &Renewed, skip: &[(PropKey, String)]) -> Result<Brought, SohError> {
        let (d, c) = (&r.design, &r.companion);
        let props = placed_props_of(c);
        // Each prop as it is read now, and the slots its copies are on already that show what they did: one set for all copies alike.
        let mut due: Vec<(Arc<CachedProp>, Vec<Arc<Part>>, BTreeMap<u8, u8>, Option<&Sheets>)> = vec![];
        let mut libs: Vec<(&String, &LibraryInput)> = self.libs.iter().collect();
        libs.sort_by(|a, b| cmp_utf16(a.0, b.0));
        for (key, lib) in libs {
            let status = prop_status(c, key, Some(lib))?;
            let mut read: JsMap<&Text, Option<Arc<CachedProp>>> = JsMap::new();
            for (_, pp) in props.placed.iter().filter(|(k, pp)| self.is_due(&status, k, pp, &r.also)) {
                if skip.iter().any(|(k, _)| k.0 == pp.library && k.1 == pp.prop) {
                    continue;
                }
                // One that can't be read is left out by the update, with its reason.
                let new = read.get_or_set(&pp.prop, || prop_as_read(lib, &text_of(&pp.prop)).ok().flatten()).clone();
                let old = props.libraries.get(&pp.library).and_then(|l| l.cache.get(&pp.prop));
                let (Some(new), Some(old)) = (new, old) else { continue };
                let from = slots_kept(pp, old, &new);
                if !due.iter().any(|x| Arc::ptr_eq(&x.0, &new) && x.2 == from) {
                    let parts = shown_parts(&new);
                    due.push((new, parts, from, r.sheets.iter().find(|x| x.0 == pp.library).map(|x| &x.1)));
                }
            }
        }
        let palettes: Vec<_> = due.iter().map(|x| cached_slots(&x.0)).collect();
        let incoming: Vec<Incoming> = due.iter().zip(&palettes).map(|((_, parts, from, sheets), palette)| Incoming { palette, parts: parts.iter().collect(), list: None, from: from.clone(), sheets: *sheets, whole: false }).collect();
        bring(d, c, &incoming, &SLOT_WORDS)
    }

    /// The update, with the props of `skip` left as they are; which others it left out, and whether something of those is in it.
    fn attempt<'a>(&'a self, before: &'a State, skip: &[(PropKey, String)], beside: &mut Vec<(PropKey, String)>) -> Result<(Made<'a>, Vec<(PropKey, String)>, bool), SohError> {
        let what = UPDATE_PROPS_WHAT;
        let c = before.given_companion(|| format!("{what}: {PROPS_COMPANION_NEEDED}"))?;
        let props = placed_props_of(c);
        if let Some(key) = self.libs.keys().find(|k| props.libraries.get(&Text::from(&***k)).is_none()) {
            return Err(SohError::new(format!("{what}: {}", no_library_ref_refusal(key))));
        }
        // The fixes of a room's light come off what is updated, and are made again on what it is then.
        let mut begun = None;
        let due = if crate::interior::dim_fixes::any(c) { self.due(c)? } else { vec![] };
        if !due.is_empty() {
            let mut w = Work::begin(before)?;
            let fixes = Lifted::round(&mut w, &due)?;
            begun = (!fixes.is_empty()).then_some((w, fixes));
        }
        let (d, c) = begun.as_ref().map_or((before.design(), c), |(w, _)| (w.design(), w.companion()));
        let (d, c) = (&d.clone(), &c.clone());
        let over = prop_overrides(d, c);
        let renewed = self.renew(d, c, skip, beside)?;
        let brought = self.pictures(&renewed, skip)?;
        let came = brought.is_new() || renewed.replaced;
        let sheets_told = if renewed.replaced { Some(ChangeEvent::design(parts_between(d, &renewed.design))) } else { None };
        let (d, c) = (&brought.design.clone(), &brought.companion.clone());
        let mut step = Step {
            replaced: JsMap::new(),
            removed: vec![],
            fresh: vec![],
            records: JsMap::new(),
            lit: vec![],
            outcomes: vec![],
            caches: vec![],
            notes: vec![],
            skipped: vec![],
            slot_notes: vec![],
            carried: vec![],
            cur: d.clone(),
            taken: vec![],
            ids: NewIds::of(d),
            reused: JsSet::new(),
        };
        let mut libs: Vec<(&String, &LibraryInput)> = self.libs.iter().collect();
        libs.sort_by(|a, b| cmp_utf16(a.0, b.0));
        for (key, lib) in libs {
            let ref_key = Text::from(&**key);
            let Some(held) = props.libraries.get(&ref_key) else { continue };
            let status = prop_status(c, key, Some(lib))?;
            // The placed props by prop key, in placed key order.
            let mut keys: Vec<(&Text, &PlacedProp)> = props.placed.iter().filter(|(k, _)| status.has(&text_of(k))).collect();
            keys.sort_by(|a, b| key_number(a.0, "placed-").total_cmp(&key_number(b.0, "placed-")));
            let mut by_prop: JsMap<&Text, Vec<&Text>> = JsMap::new();
            for (k, pp) in keys.into_iter().filter(|(_, pp)| self.is_asked(pp, &renewed.also)) {
                by_prop.get_or_set(&pp.prop, Vec::new).push(k);
            }
            let path = text_of(&held.path);
            for (prop, placed) in by_prop.iter() {
                let old_name = held.cache.get(prop).map_or_else(String::new, |p| text_of(&p.name));
                match status.get(&text_of(placed[0])) {
                    Some(PropStatus::NotInLibrary) => step.notes.push(prop_not_in_library_note(&old_name, &path)),
                    Some(PropStatus::OtherLibrary) => step.notes.push(prop_other_library_note(&old_name, &path)),
                    // One prop, staged: a refusal of its own skips it with a note (it stays out of date) and the rest update.
                    Some(PropStatus::OutOfDate) => {
                        if let Some((_, note)) = skip.iter().find(|(k, _)| k.0 == ref_key && k.1 == **prop) {
                            step.notes.push(note.clone());
                            continue;
                        }
                        let mark = step.clone();
                        match update_one(&mut step, d, c, &over, &props, &Prop { ref_key: &ref_key, held, lib, key: prop, placed }) {
                            Ok(()) => {}
                            Err(Refusal::Whole(e)) => return Err(e),
                            Err(Refusal::Own(e)) => {
                                step = mark;
                                let name = library_of(&lib.companion).and_then(|l| l.props.get(prop).map(|p| text_of(&p.name))).unwrap_or(old_name);
                                let note = prop_skipped_note(&name, &path, &reason_of(&e));
                                step.skipped.push(((ref_key.clone(), (*prop).clone()), note.clone()));
                                step.notes.push(note);
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        check_copied(step.fresh.iter().map(|p| triangles_in(p)).sum(), what, "the parts new in the library hold", ". Nothing was changed.")?;
        if step.outcomes.is_empty() {
            return Ok((Made::new(before.design().clone(), ChangeEvent::nothing().with_notes(step.notes)), step.skipped, came));
        }
        let Step { skipped, replaced, removed, fresh, records, lit, outcomes, caches, notes, slot_notes, carried, cur, .. } = step;
        let new_header = !Arc::ptr_eq(&cur, d);
        let ids = PartIds { added: fresh.iter().map(|p| p.id).collect(), removed: removed.clone(), changed: replaced.keys().copied().collect() };
        let unchanged = replaced.is_empty() && fresh.is_empty() && removed.is_empty() && !new_header;
        let told = if unchanged {
            ChangeEvent::nothing()
        } else if new_header {
            ChangeEvent::design(ids)
        } else {
            ChangeEvent::parts(ids.added, ids.removed, ids.changed)
        };
        let design = if unchanged {
            d.clone()
        } else {
            let kept = cur.parts.iter().filter(|p| !removed.contains(&p.id)).map(|p| replaced.get(&p.id).unwrap_or(p));
            cur.with_parts(cur.parts.after(kept.chain(&fresh).cloned().collect()))
        };
        let told = brought.told(told.with_notes(renewed.notes.iter().cloned().chain(slot_notes).chain(notes)));
        let told = sheets_told.map_or_else(|| told.clone(), |first| merge_changes(&first, &told));
        // What each copy was read as before and is read as now, for its rooms and station sets.
        let read: Vec<Followed> = outcomes
            .iter()
            .filter_map(|o| {
                let was = props.libraries.get(&o.was.library)?.cache.get(&o.was.prop)?.clone();
                let now = caches.iter().find(|x| x.0 == o.was.library && x.1 == o.was.prop)?.2.clone();
                let added = o.parts.iter().map(|p| p.id).filter(|id| fresh.iter().any(|f| f.id == *id)).collect();
                Some(Followed { key: o.key.clone(), was, now, added })
            })
            .collect();
        let with_rooms = outcomes.iter().any(|o| o.was.room.is_some());
        let sets = read.clone();
        let mut game = GameImages::default();
        self.libs.values().for_each(|l| game.join(&images_of(&l.design, &l.companion)));
        let from = game.clone();
        // The marks and lines of the parts that have what the library has, by the library's numbers.
        let mut copies: Vec<(Text, Copied)> = vec![];
        for (o, new) in outcomes.iter().filter_map(|o| Some((o, caches.iter().find(|x| x.0 == o.was.library && x.1 == o.was.prop)?))) {
            let Some(lib) = self.libs.get(&text_of(&new.0)) else { continue };
            let Some(def) = library_of(&lib.companion).and_then(|l| l.props.get(&new.1).cloned()) else { continue };
            let to_frame = invert_affine(&frame_of(&lib.companion, &def))?;
            for x in o.parts.iter().filter(|x| over.get(&x.id).is_none_or(|v| !v.shape && !v.paint)) {
                let Some(there) = def.members.get(&x.from) else { continue };
                let matrix = multiply(&x.matrix, &to_frame);
                // Those moved as one are one copy, by which a mark finds its twin.
                match copies.iter_mut().find(|(k, c)| *k == o.key && c.matrix == matrix) {
                    Some((_, c)) => drop(c.parts.insert(*there, x.id)),
                    None => copies.push((o.key.clone(), Copied { parts: BTreeMap::from([(*there, x.id)]), matrix })),
                }
            }
        }
        let copies: Vec<(Text, Copied)> = copies.into_iter().filter_map(|(k, c)| Some((props.placed.get(&k)?.library.clone(), c))).collect();
        let record = move |c: Arc<Companion>, d: &Arc<Design>| -> Result<Arc<Companion>, SohError> {
            // The texture list follows the slots carried in (final review I2), as paste_parts and place_kit do.
            let mut out = with_lit(d, &list_carried(&brought.record(&renewed.record(&c)), &carried), &lit)?;
            for (library, sheets) in &renewed.sheets {
                out = carry_stacks(d, &out, sheets, &[])?;
                out = copies.iter().filter(|x| x.0 == *library).try_fold(out, |c, x| carry_records(d, &c, sheets, &x.1))?;
            }
            for (id, r) in records.iter() {
                out = with_door_record(&out, *id, Some(r))?;
            }
            let mut next = (*placed_props_of(&out)).clone();
            for (ref_key, prop, entry) in caches {
                // A ref that went with its last placed prop comes back as it was.
                let Some(mut held) = next.libraries.get(&ref_key).or_else(|| props.libraries.get(&ref_key)).cloned() else { continue };
                let mut cache = (*held.cache).clone();
                cache.insert(prop, entry);
                held.cache = Arc::new(cache);
                next.libraries.insert(ref_key, held);
            }
            for o in outcomes {
                // A placed prop left with no parts went with its last removal; one keeping parts is rebuilt from the step's own.
                if o.parts.is_empty() && o.was.room.is_none() {
                    next.placed.remove(&o.key);
                } else {
                    let base = next.placed.get(&o.key).cloned().unwrap_or(o.was);
                    next.placed.insert(o.key, PlacedProp { parts: o.parts, slots: o.slots, frame: o.frame, ..base });
                }
            }
            let c = carried_game(d, &put_placed_props(&out, next, what)?, &game)?;
            sets.iter().try_fold(c, |c, x| Ok(follow_sets(&c, x)))
        };
        // A part that goes takes along what stopped people at it, and its ties in the room it stands in, though the prop has no room itself.
        let from_rooms = !removed.is_empty() && c.rooms.is_some();
        if with_rooms || begun.is_some() || from_rooms {
            let (mut w, mut fixes) = match begun {
                Some(x) => x,
                None => (Work::begin(before)?, Lifted::default()),
            };
            w.after(design, &told)?;
            let c = record(w.companion().clone(), w.design())?;
            w.change_companion(|x| *x = (*c).clone());
            // All copies of a prop together, so that a room several of them stand at is made again once.
            let mut at = 0;
            for lot in read.chunk_by(|a, b| Arc::ptr_eq(&a.now, &b.now)) {
                let x = &lot[0];
                let brought = w.made_once(|w| {
                    let one = |(i, x): (usize, &Followed)| {
                        let waiting: Vec<PartId> = read[at + i..].iter().flat_map(|x| x.added.iter().copied()).collect();
                        bring_rooms(w, &x.key, &x.was, &x.now, [&x.added, &waiting], false, &mut fixes)
                    };
                    lot.iter().enumerate().map(one).collect::<Result<Vec<_>, _>>()
                });
                at += lot.len();
                let done = brought.and_then(|l| lot.iter().zip(l).filter_map(|(x, b)| Some((x, b?))).try_for_each(|(x, b)| rooms_brought(&mut w, &x.key, &x.was, &x.now, false, b)));
                match done.map_err(Refusal::from) {
                    Ok(()) => {}
                    Err(Refusal::Whole(e)) => return Err(e),
                    // Rooms that can't be brought are the prop's own trouble, and its parts stay as they are with them.
                    Err(Refusal::Own(e)) => {
                        let props = placed_props_of(before.companion());
                        let Some(pp) = props.placed.get(&x.key) else { return Err(e) };
                        let path = props.libraries.get(&pp.library).map_or_else(String::new, |l| text_of(&l.path));
                        let note = prop_skipped_note(&text_of(&x.now.name), &path, &reason_of(&e));
                        return Ok((Made::unchanged(before), vec![((pp.library.clone(), pp.prop.clone()), note)], true));
                    }
                }
            }
            let c = carried_game(w.design(), w.companion(), &from)?;
            w.change_companion(|x| *x = (*c).clone());
            fixes.put_back(&mut w)?;
            return Ok((w.finish(before), skipped, came));
        }
        let motions = motions_with_reseats(d, &design, vec![]);
        Ok((Made::new(design, told).moving(motions).accounting_for(removed).recording(move |c, d| record(c, d)), skipped, came))
    }

    fn is_due(&self, status: &JsMap<String, PropStatus>, k: &Text, pp: &PlacedProp, also: &HashSet<PropKey>) -> bool {
        status.get(&text_of(k)) == Some(&PropStatus::OutOfDate) && self.is_asked(pp, also)
    }

    fn is_asked(&self, pp: &PlacedProp, also: &HashSet<PropKey>) -> bool {
        self.only.as_ref().is_none_or(|o| o.contains(&pp.prop)) || also.contains(&(pp.library.clone(), pp.prop.clone()))
    }

    /// The placed props this update is about to change, less those that only follow a sheet (`renew`): their rooms' fixes stay on.
    fn due(&self, c: &Arc<Companion>) -> Result<Vec<PlacedProp>, SohError> {
        let props = placed_props_of(c);
        let mut out = vec![];
        for (key, lib) in self.libs.iter() {
            let status = prop_status(c, key, Some(lib))?;
            out.extend(props.placed.iter().filter(|(k, pp)| self.is_due(&status, k, pp, &HashSet::new())).map(|(_, pp)| pp.clone()));
        }
        Ok(out)
    }
}

/// The ship with the library's changed sheets in place of those here that nobody touched, before its props are updated.
struct Renewed {
    design: Arc<Design>,
    companion: Arc<Companion>,
    /// By library ref, the sheets that the props to update show.
    sheets: Vec<(Text, Sheets)>,
    also: HashSet<PropKey>,
    notes: Vec<String>,
    /// Whether some sheet was replaced.
    replaced: bool,
}

impl Renewed {
    /// The companion of the step with the texture list as it is here: `c` has what the edit's runner did since.
    fn record(&self, c: &Arc<Companion>) -> Arc<Companion> {
        let Some(now) = &self.companion.surface else { return c.clone() };
        let entry = c.surface.as_deref().cloned().unwrap_or_default();
        let e = SurfaceEntry {
            textures: now.textures.clone(),
            stacks: now.stacks.clone(),
            colors: now.colors.clone(),
            screen_styles: now.screen_styles.clone(),
            pixels: now.pixels.clone(),
            uv_pins: now.uv_pins.clone(),
            ..entry
        };
        if c.surface.is_none() || self.replaced { with_entry(c, &Arc::new(e)) } else { with_entry(c, &Arc::new(SurfaceEntry { textures: now.textures.clone(), ..c.surface.as_deref().cloned().unwrap_or_default() })) }
    }
}

/// Whether the prop shows an image that holds sheet `s`.
fn shows_sheet(p: &Arc<CachedProp>, s: &Sheet) -> bool {
    cached_slots(p).iter().filter(|x| has_image(x)).filter_map(|x| x.image.as_ref()).any(|i| hash_of(i) == s.sha256)
}

/// The parts besides `theirs` with a face on texture `t`.
fn others_on(d: &Arc<Design>, t: &SurfaceTexture, theirs: &HashSet<PartId>) -> Result<Vec<PartId>, SohError> {
    let Some(place) = t.place else { return Ok(vec![]) };
    let size = d.head.header.slots.get(usize::from(place.slot)).and_then(|s| s.image.as_ref()).map(|i| png_size(&i.png.bytes)).transpose()?;
    let on = |at: &&FaceAt| place.rect.zip(size).is_none_or(|(r, [w, h])| in_rect(at, &r.map(f64::from), w, h));
    let by_slot = faces_by_slot(d, UPDATE_PROPS_WHAT)?;
    let mut out: Vec<PartId> = by_slot[usize::from(place.slot)].iter().filter(on).map(|at| at.part).filter(|id| !theirs.contains(id)).collect();
    out.sort_unstable();
    out.dedup();
    Ok(out)
}

/// The note for a sheet that took the place of the library's earlier one. A draft for the owner's text pass, as the next two.
fn sheet_replaced_note(sheet: &Text, path: &str, others: &[PartId], strips: bool) -> String {
    let also = match others {
        [] => String::new(),
        ids if strips => format!(" {} on it too, and went with the strips.", with_verb(ids)),
        ids => format!(" {} on it too, so look at how the new picture lies there.", with_verb(ids)),
    };
    format!("The sheet \"{sheet}\" is now as {path} has it, in the same slot.{also}")
}

/// 'Part 12 has faces', 'Parts 12 and 13 have faces'.
fn with_verb(ids: &[PartId]) -> String {
    let text = parts_text(ids);
    let mut c = text.chars();
    let text: String = c.next().into_iter().flat_map(char::to_uppercase).chain(c).collect();
    format!("{text} {}", one(ids, "has faces", "have faces"))
}

/// The note for a library's sheet that came beside the one here.
fn sheet_beside_note(sheet: &Text, path: &str, changed_here: bool) -> String {
    if changed_here {
        format!("The sheet \"{sheet}\" was changed here and in {path}, so both are kept: the updated props show the library's, a texture of its own, and yours stays as it is.")
    } else {
        format!("The sheet \"{sheet}\" was changed in {path}, but something on it can't be brought over to the new one. So it stays as it is, and the updated props show the library's new one, a texture of its own.")
    }
}

/// The note for a prop that has to wait, as there is no slot for its library's sheet.
fn sheet_waits_note(prop: &str, sheet: &Text, path: &str) -> String {
    format!("The prop \"{prop}\" stays as it is: {path} has a new version of its sheet \"{sheet}\", which has to go beside the one here, and no palette slot is free or can be made free. Free a slot in the palette, then update the props again.")
}

/// A placed copy brought from one reading of its prop to another, and the parts that came with it.
#[derive(Clone)]
struct Followed {
    key: Text,
    was: Arc<CachedProp>,
    now: Arc<CachedProp>,
    added: Vec<PartId>,
}

/// A copy's station sets as the library has them now, where they are as it had them before; one the user changed here stays.
fn follow_sets(c: &Arc<Companion>, x: &Followed) -> Arc<Companion> {
    if x.was.sets == x.now.sets && x.added.is_empty() {
        return c.clone();
    }
    let props = placed_props_of(c);
    let Some(pp) = props.placed.get(&x.key) else { return c.clone() };
    let ids = |l: &[Text]| -> Vec<PartId> { l.iter().filter_map(|m| pp.parts.iter().find(|p| p.from == *m)).map(|p| p.id).collect() };
    let of = |p: &CachedProp, m: &Text| -> [Vec<PartId>; 2] { p.sets.as_ref().and_then(|s| s.get(m)).map_or([vec![], vec![]], |s: &CachedSet| [ids(&s.add), ids(&s.remove)]) };
    let mut all = (*c.station_sets).clone();
    let mut changed = false;
    for p in &pp.parts {
        let here = all.get(&p.id).map_or([vec![], vec![]], |s| [s.add.clone(), s.remove.clone()]);
        let (was, [add, remove]) = (of(&x.was, &p.from), of(&x.now, &p.from));
        if here != was || (here[0] == add && here[1] == remove) {
            continue;
        }
        changed = true;
        if add.is_empty() && remove.is_empty() {
            all.remove(&p.id);
        } else {
            all.insert(p.id, StationSet { add, remove, extra: None });
        }
    }
    if !changed { c.clone() } else { Arc::new(Companion { station_sets: Arc::new(all), ..(**c).clone() }) }
}

/// The slots a placed prop's faces are on, but those whose library slot shows something else now.
fn slots_kept(pp: &PlacedProp, old: &CachedProp, new: &CachedProp) -> BTreeMap<u8, u8> {
    let same = |k: &u8| {
        let k = Text::from(k.to_string());
        new.palette.get(&k).is_none_or(|now| old.palette.get(&k) == Some(now))
    };
    pp.slots.iter().filter(|(k, _)| same(k)).map(|(k, v)| (*k, *v)).collect()
}

/// A prop as it was read, by the frame that `m` takes its own to (`frame_moved`), to be compared with a reading in that.
fn reframed(p: &CachedProp, m: &Mat4) -> Result<CachedProp, SohError> {
    let parts = cached_parts_of(p);
    let own: JsMap<u32, u32> = parts.values().map(|x| (u32::from(x.id.0), u32::from(x.id.0))).collect();
    let mut out = CachedProp { checked: Checked::default(), ..p.clone() };
    for (k, x) in parts.iter() {
        let moved = with_ties(copy_part_as(x, x.id, UPDATE_PROPS_WHAT, Some(m))?, &tied_refs(x, x.id, &own)?)?;
        out.parts.insert(Text::from(&**k), Text::from(cache_part(&moved)?));
        if let Some(rec) = p.doors.get(&Text::from(&**k)) {
            let r = record_from(rec, x.id, m, &|_| None, None)?;
            out.doors.insert(Text::from(&**k), DoorRecord { normal: r.normal, along: r.along, ..rec.clone() });
        }
    }
    Ok(out)
}

/// Prop `propKey` of library ref `refKey`, out of date: each of its placed props `placedKeys` brought up to the library,
/// into the step's lists. Throws WholeRefusal for a limit of the whole design, a plain SohError for a problem of this
/// prop alone (the caller skips the prop).
fn update_one(step: &mut Step, d: &Arc<Design>, c: &Arc<Companion>, over: &BTreeMap<PartId, PartOverride>, props: &PlacedProps, x: &Prop<'_>) -> Result<(), Refusal> {
    let own = |s: String| Refusal::Own(SohError::new(s));
    let gone_prop = || own(format!("the library holds no prop {}", text_of(x.key)));
    let old = x.held.cache.get(x.key).ok_or_else(gone_prop)?;
    // ---- the prop as read now, checked as a placement checks it
    let l = library_of(&x.lib.companion).ok_or_else(gone_prop)?;
    let def = l.props.get(x.key).ok_or_else(gone_prop)?;
    let ids: Vec<PartId> = def.members.values().copied().filter(|id| x.lib.design.parts.held(*id).is_some()).collect();
    if let Some(problem) = parts_problem(x.lib, def, &ids) {
        return Err(own(problem));
    }
    let new = prop_as_read(x.lib, &text_of(x.key))?.ok_or_else(gone_prop)?;
    let name = Some(text_of(&new.name)).filter(|n| !n.is_empty()).unwrap_or_else(|| text_of(&def.name));
    let path = text_of(&x.held.path);
    let new_ref = LibraryRef { cache: Arc::new(Rec::from_iter([(x.key.clone(), new.clone())])), ..x.held.clone() };
    let (old_parts, new_parts) = (cached_parts(x.held, x.key), cached_parts(&new_ref, x.key));
    let (old_part, new_part) = (|m: &Text| old_parts.get(&text_of(m)), |m: &Text| new_parts.get(&text_of(m)));
    let (palette, old_palette) = (cached_slots(&new), cached_slots(old));
    let every = shown_parts(&new);
    // A saved room whose first room is another now is read in the frame of that one: its parts' places go over to it.
    let turned = frame_moved(old, &new)?;
    let old_now = turned.as_ref().map(|m| reframed(old, &invert_affine(m)?)).transpose()?;
    let old_now = old_now.as_ref().unwrap_or(old);
    let old_now_parts = cached_parts_of(old_now);
    let over_to = |m: &Mat4| turned.as_ref().map_or(*m, |t| multiply(m, t));
    let used = || new.palette.iter().filter_map(|(k, _)| k.as_str()?.parse::<u8>().ok());
    step.caches.push((x.ref_key.clone(), x.key.clone(), new.clone()));
    for placed_key in x.placed {
        let Some(pp) = props.placed.get(placed_key) else { continue };
        // ---- where its faces go now: on the pictures that came, and slots for the rest
        let from = slots_kept(pp, old, &new);
        // This prop's own other slots are taken too, whether a face shows them now or not.
        let kept = Shown::of(&step.cur, c, &palette, &from).slots_shown(used());
        let taken = [&step.taken[..], &kept].concat();
        let incoming = Incoming { palette: &palette, parts: every.iter().collect(), list: None, from, sheets: None, whole: false };
        // Slot 1's plating meeting this design's image concerns this prop alone; running out of slots, the design.
        let (carried, shown) = carry(&step.cur, c, &incoming, &taken, &SLOT_WORDS).map_err(|e| match e {
            CarryRefusal::Plating(e) => Refusal::Own(e),
            CarryRefusal::Other(e) => Refusal::Whole(e),
        })?;
        step.slot_notes.extend(carried.notes.iter().cloned());
        if carried.added > 0 {
            step.cur = carried.put(&step.cur)?;
            step.carried.extend(carried.carried);
        }
        step.taken.extend(shown.slots_shown(used()));
        let was_shown = Shown::of(d, c, &old_palette, &pp.slots);
        // ---- members in both, members gone
        let (mut changed, mut gone, mut plain): (Vec<PartId>, Vec<PartId>, Vec<PartId>) = (vec![], vec![], vec![]);
        let (mut paint_kept, mut shape_kept, mut shape_held, mut paint_held, mut both_kept) = (vec![], vec![], vec![], vec![], vec![]);
        let (mut ends_kept, mut spots_kept, mut locked, mut light_lost): (Vec<PartId>, Vec<PartId>, Vec<PartId>, Vec<PartId>) = (vec![], vec![], vec![], vec![]);
        let doors_stay = doors_staying(c, pp, [old, &new])?;
        let (mut staying, mut doors_following): (Vec<PlacedPart>, Vec<PlacedPart>) = (vec![], vec![]);
        for before in &pp.parts {
            let m = &PlacedPart { matrix: over_to(&before.matrix), ..before.clone() };
            let id = m.id;
            let Some(p) = d.parts.held(id) else { continue };
            let is_locked = p.header.bits & BIT_LOCK != 0;
            let Some(np) = new_part(&m.from) else {
                if over.contains_key(&id) || doors_stay.contains(&id) {
                    plain.push(id);
                } else {
                    gone.push(id);
                }
                continue;
            };
            staying.push(m.clone());
            let o = over.get(&id).copied().unwrap_or_default();
            let at = format!("part {id}");
            let theirs = expected_lit(&new, np, m, &shown, &at)?;
            let mut e = theirs.part.clone();
            let member_changed = || member_changed(old_now, &new, &m.from, old_now_parts.get(&text_of(&m.from)), np);
            // The module and the crew spots follow the library's unless they were changed here, whatever the faces do.
            let mut moduled = with_library_module(p, &e, o, &at)?;
            match with_library_spots(&moduled, &e, o, &at)? {
                Some(spotted) => moduled = spotted,
                None if member_changed()? => spots_kept.push(id),
                None => {}
            }
            if !Arc::ptr_eq(&moduled, p) {
                step.replaced.set(id, moduled.clone());
                changed.push(id);
                if is_locked {
                    locked.push(id);
                }
            }
            if o.shape && o.paint {
                if member_changed()? {
                    both_kept.push(id);
                }
                continue;
            }
            let mut take = Take::All;
            if o.paint || o.shape {
                if !corresponds(p, &e) {
                    if member_changed()? {
                        if o.paint { paint_kept.push(id) } else { shape_kept.push(id) }
                    }
                    continue;
                }
                take = if o.paint { Take::Shape } else { Take::Paint };
                // The member as this design last read it, placed the same way, tells a change the local one holds back.
                let was = old_part(&m.from).map(|src| expected_part(src, before, &was_shown, &at)).transpose()?;
                let diff = was.filter(|was| corresponds(was, &e)).map(|was| part_diff(&e, &was));
                if o.paint && diff.is_none_or(|d| d.paint) {
                    paint_held.push(id);
                } else if !o.paint && diff.is_none_or(|d| d.shape) {
                    shape_held.push(id);
                }
            }
            // Light baked or cleared here is no paint of the user's: the library's comes under it.
            let record = baked_in(c).and_then(|b| b.parts.get(&id));
            if let Some(src) = old_part(&m.from).filter(|_| take != Take::Shape && (record.is_some() || old.baked.is_some())) {
                let was = expected_lit(old, src, before, &was_shown, &at)?;
                match light_here(&Lit { part: p.clone(), bare: unlit(p, record)? }, record, &was, &theirs)? {
                    LightHere::Theirs => {}
                    LightHere::Lost => light_lost.push(id),
                    LightHere::Own(part, corners) => {
                        e = part;
                        step.lit.push((id, corners));
                    }
                }
            }
            let (part, kept) = updated_part(&moduled, &e, take, &at)?;
            if kept && member_changed()? {
                ends_kept.push(id);
            }
            if !Arc::ptr_eq(&part, &moduled) {
                step.replaced.set(id, part);
                if !changed.contains(&id) {
                    changed.push(id);
                }
                if is_locked && !locked.contains(&id) {
                    locked.push(id);
                }
            }
            if take != Take::Paint && p.ty == DOOR {
                doors_following.push(m.clone());
            }
        }
        locked.extend(gone.iter().filter(|id| d.parts.held(**id).is_some_and(|p| p.header.bits & BIT_LOCK != 0)));
        // ---- members new in the library, unless the user deleted them here
        let mut here: JsMap<u32, u32> = JsMap::new();
        for m in &staying {
            if let Some(p) = new_part(&m.from) {
                here.set(u32::from(p.id.0), u32::from(m.id.0));
            }
        }
        let is_new = |m: &Text| old_part(m).is_none() && !pp.removed.contains(m) && !staying.iter().any(|x| x.from == *m);
        let adding: Vec<(Text, &Arc<Part>)> = new_parts.iter().map(|(m, p)| (Text::from(&**m), p)).filter(|(m, _)| is_new(m)).collect();
        // The design after this step: less the parts it removes, plus the parts it adds.
        check_most_parts(d.parts.len() - step.removed.len() - gone.len() + step.fresh.len() + adding.len(), UPDATE_PROPS_WHAT).map_err(Refusal::Whole)?;
        let mut added: Vec<PlacedPart> = vec![];
        let stands = frame_here(c, pp, &new)?;
        for (m, p) in &adding {
            let id = step.next_id(&gone)?;
            here.set(u32::from(p.id.0), u32::from(id.0));
            added.push(PlacedPart { id, from: m.clone(), matrix: stands });
        }
        let group = |g: &Option<Text>| g.as_ref().map(text_of);
        let groups = if adding.is_empty() { BTreeMap::new() } else { cached_prop_groups(&new_ref, x.key, group(&pp.room_group).as_deref(), group(&pp.back_group).as_deref())? };
        let ties_of = |src: &Arc<Part>, id: PartId, whose: &str| tied_refs(src, id, &here).map_err(|_| SohError::new(format!("{whose} {TIES_UNREADABLE}")));
        for (a, (_, src)) in added.iter().zip(&adding) {
            let at = format!("its member {}", text_of(&a.from));
            if !stores_group(src) {
                return Err(own(format!("{at} {GROUP_NOT_STORED}")));
            }
            let ties = ties_of(src, a.id, &at)?;
            let np = shown.on(&with_ties(copy_part_as(src, a.id, &at, Some(&stands))?, &ties)?)?;
            let group = groups.get(&src.id).cloned().flatten().or_else(|| src.header.group.clone());
            let np = Arc::new(np.with_header(without_view_bits(&PartHeader { group, ..np.header.clone() })));
            round_trips(&np, &at)?;
            step.fresh.push(np);
        }
        // The ties of members kept to the members added.
        let added_ids: JsSet<PartId> = added.iter().map(|a| a.id).collect();
        for m in staying.iter().filter(|_| !added.is_empty()) {
            let (Some(p), Some(src)) = (step.replaced.get(&m.id).or_else(|| d.parts.held(m.id)).cloned(), new_part(&m.from)) else { continue };
            let back = ties_among(ties_of(src, m.id, &format!("part {}", m.id))?, &added_ids);
            if !back.values.is_empty() {
                step.replaced.set(m.id, with_ties(p, &back)?);
                if !changed.contains(&m.id) {
                    changed.push(m.id);
                }
            }
        }
        // ---- door records: a door following the library's states takes the library's record, moved and renumbered
        let all: Vec<PlacedPart> = staying.iter().chain(&added).cloned().collect();
        let id_of = |m: &Text| all.iter().rfind(|x| x.from == *m).map(|x| x.id);
        for m in &doors_following {
            let now = door_record_of(c, m.id);
            let want = match new.doors.get(&m.from) {
                Some(rec) => Some(record_from(rec, m.id, &m.matrix, &id_of, now.as_ref())?),
                // A library door with no record: the design's record names no motion, its states being the library's now.
                None => now.clone().map(|now| DoorRecord { motion: None, ..now }),
            };
            if let Some(want) = want.filter(|w| now.as_ref().is_none_or(|now| !same_door_records(w, now))) {
                step.records.set(m.id, want);
            }
        }
        for a in &added {
            if let Some(rec) = new.doors.get(&a.from) {
                step.records.set(a.id, record_from(rec, a.id, &a.matrix, &id_of, None)?);
            }
        }
        step.removed.extend(&gone);
        changed.sort_unstable();
        locked.sort_unstable();
        locked.dedup();
        let new_ids: Vec<PartId> = added.iter().map(|a| a.id).collect();
        let said: [(&[PartId], Note); 13] = [
            (&changed, prop_updated_note),
            (&new_ids, prop_parts_added_note),
            (&gone, prop_parts_removed_note),
            (&plain, prop_parts_kept_plain_note),
            (&paint_kept, prop_paint_kept_note),
            (&shape_kept, prop_shape_kept_note),
            (&shape_held, prop_shape_held_note),
            (&paint_held, prop_paint_held_note),
            (&both_kept, prop_both_kept_note),
            (&ends_kept, prop_ends_kept_note),
            (&spots_kept, prop_spots_kept_note),
            (&light_lost, prop_light_lost_note),
            (&locked, prop_locked_updated_note),
        ];
        step.notes.extend(said.iter().filter(|(ids, _)| !ids.is_empty()).map(|(ids, note)| note(&name, &path, ids)));
        if new.room.is_none() && adding.iter().any(|(_, p)| p.ty == DOOR) {
            step.notes.push(prop_door_path_note(&name, &path));
        }
        step.outcomes.push(Outcome { key: (*placed_key).clone(), was: pp.clone(), parts: all, slots: shown.slots().clone(), frame: over_to(&pp.frame) });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::place_props::PlacePropsCommand;
    use crate::companion::types::{PropDef, PropLibrary};
    use crate::companion::empty_companion;
    use crate::format::build::{box_faces, make_mesh_part};
    use crate::format::design::DesignType;
    use crate::format::geometry::{decode_face_attr, encode_face_attr, FaceAttr};
    use crate::format::header::{shown_slot, with_header, Header, LIBRARY_TEXTURE_COUNT};
    use crate::format::new_design::new_design;
    use crate::format::view::{nums, object, text};
    use crate::model::edit::{run, Edit};
    use crate::model::mat4::identity;

    /// A library of two props of a part each, on these palette slots, which hold these library textures.
    fn library(on: [(u8, u16); 2]) -> LibraryInput {
        let d = new_design(DesignType::Spacecraft, None).unwrap();
        let mut header: Header = (*d.head.header).clone();
        let (mut parts, mut props) = (vec![], Rec::new());
        for (i, (slot, texture)) in on.into_iter().enumerate() {
            header.slots[usize::from(slot)].tex_lib_id = texture;
            let id = PartId(i as u16 + 1);
            let mut c = Columns::of(&box_faces(&[0.0; 3], &[2.0; 3]));
            let attr = encode_face_attr(&FaceAttr { tex_index: Some(slot), ..FaceAttr::default() });
            c.set_attrs((0..6).map(|f| (f, &attr[..])));
            parts.push(Arc::new(make_mesh_part(id, c.finish(None), &crate::model::testing::made(1, 1, &[]).header)));
            props.insert(Text::from(format!("prop-{}", i + 1)), PropDef { name: Text::from(format!("Prop {i}")), frame: identity(), members: Rec::from_iter([(Text::from(format!("m{}", i + 3)), id)]), room: None, foot: None });
        }
        let design = with_header(&d.with_parts(d.parts.after(parts.into())), header).unwrap();
        let companion = Companion { library: Some(Arc::new(PropLibrary { id: Text::from("0123456789abcdef"), next: 9.0, props })), ..(*empty_companion()).clone() };
        LibraryInput { design, companion: Arc::new(companion), path: "Props.SoH".to_owned(), whole: false }
    }

    #[test]
    fn two_props_new_textures_take_two_slots() {
        let start = State::new(new_design(DesignType::Spacecraft, None).unwrap(), empty_companion());
        let slots = &start.design().head.header.slots;
        // Two textures of the game's that the default palette lacks.
        let new: Vec<u16> = (0..LIBRARY_TEXTURE_COUNT).filter(|t| slots.iter().all(|s| s.tex_lib_id != *t)).take(2).collect();
        let was = slots[2].tex_lib_id;
        let place = |prop: &str| object([("prop", text(prop)), ("matrix", nums(&identity())), ("roomGroup", Value::Null)]);
        let placed = Arc::new(PlacePropsCommand { lib: library([(2, was), (2, was)]), placements: Value::List(vec![place("prop-1"), place("prop-2")]), linked: true });
        let placed = run(&Edit::internal(placed), &start, &mut Cx::default()).unwrap().state;
        let key = placed_props_of(placed.companion()).libraries.iter().next().map(|(k, _)| text_of(k)).unwrap();
        let update = UpdatePropsCommand { libs: JsMap::from_iter([(key, library([(3, new[0]), (5, new[1])]))]), only: None };
        let done = run(&Edit::internal(Arc::new(update)), &placed, &mut Cx::default()).unwrap();
        let d = done.state.design();
        let shows: Vec<u16> = d.parts.iter().map(|p| {
            let m = p.meshes().next().unwrap();
            let slot = shown_slot(decode_face_attr(m.attr(0)).unwrap().tex_index);
            d.head.header.slots[usize::from(slot)].tex_lib_id
        }).collect();
        assert_eq!(shows, new, "{:?}", done.told.notes);
    }

    /// An edit that reads the placed props can't tell a design with none from one whose companion wasn't given: it asks for it.
    #[test]
    fn without_its_companion_a_design_has_no_prop_edit() {
        use crate::build::prop_overrides::{DuplicatePlacedPropsCommand, PropTarget, RevertPropOverridesCommand, DUPLICATE_PLACED_WHAT, REVERT_WHAT};
        use crate::model::edit::run_list;
        let key = || Text::from("placed-1");
        let edits: [(&str, Arc<dyn Op>); 4] = [
            (UPDATE_PROPS_WHAT, Arc::new(UpdatePropsCommand { libs: JsMap::from_iter([]), only: None })),
            (UPDATE_PROPS_WHAT, Arc::new(UpdatePropsCommand { libs: JsMap::from_iter([("lib-1".to_owned(), library([(2, 0), (2, 0)]))]), only: None })),
            (REVERT_WHAT, Arc::new(RevertPropOverridesCommand { target: PropTarget::Placed { placed: key() } })),
            (DUPLICATE_PLACED_WHAT, Arc::new(DuplicatePlacedPropsCommand { placed: vec![key()], m: identity() })),
        ];
        let d = new_design(DesignType::Spacecraft, None).unwrap();
        for (what, op) in edits {
            let edit = Edit::internal(op);
            let why = |s: &State| run(&edit, s, &mut Cx::default()).err().map(|e| e.message);
            let needed = format!("{what}: {PROPS_COMPANION_NEEDED}");
            assert_eq!(why(&State::alone(d.clone())), Some(needed.clone()));
            assert_ne!(why(&State::new(d.clone(), empty_companion())), Some(needed.clone()));
            // After another edit it is still not there.
            let first = Edit::internal(Arc::new(PlacePropsCommand { lib: library([(2, 0), (2, 0)]), placements: Value::List(vec![object([("prop", text("prop-1")), ("matrix", nums(&identity())), ("roomGroup", Value::Null)])]), linked: true }));
            let after = run_list(&[first, edit.clone()], &State::alone(d.clone()), &mut Cx::default()).err().map(|e| e.message);
            assert_eq!(after, Some(format!("edit 2: {needed}")));
        }
    }
}
