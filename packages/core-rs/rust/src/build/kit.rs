// SPDX-License-Identifier: MIT
//! Kit pieces (build/kit.ts): groups of parts in a library design, copied into rooms, and the palette slots copied faces
//! need, which pastes and props carry the same way.
//!
//! Game facts relied on:
//! - a design holds at most 0xfffe parts, and no part gets id 0 or 0xffff (AvailablePartId,
//!   OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:852-872); model/commands.rs max_parts;
//! - a part's group is compared as it is (QString ==, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:2892), and
//!   an empty name is taken as none (GroupName().isEmpty(), OpenShoresMain@5972fc2
//!   src/lib/data/designs/auscparts.cpp:9502); the group is stored from part version 0x10 (format/parts.rs);
//! - 15 palette slots, a face's index masked to 4 bits and 15 drawn as 14 (format/header.rs shown_slot); slot 1 with no
//!   image shows the hull material's plating whatever its library id (SCTEXI_Material; texture/planner.rs);
//! - kit pieces are Mesh parts in a room's group, never associated with another part: a Mesh associated with another part is
//!   hidden in flight (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:3730-3734), so a copy's part references are
//!   cleared, as duplicatePart clears them;
//! - the game draws a room's every Mesh once for each Room part in the room's group: each part that IsRoomMesh (only
//!   AuScRoom, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:4133-4136) gets its own draw list, keyed by its part
//!   id, and every Mesh of its group goes into that list (OpenShoresMain@5972fc2
//!   src/lib/atom/entities/vehicles/dasc.cpp:3347-3391). So a piece holding a Room part is refused: placed into a room, it
//!   would draw the room's kit once more for each copy. Room voids, barriers and doors are drawn as themselves and may
//!   belong to a piece.

use crate::companion::game_textures::{carried as carried_game, given, GameImages};
use crate::api::plain;
use crate::build::pictures::{bring, carry, Brought, Incoming};
use crate::build::rooms::{group_text, in_group, text_of_value};
use crate::checks::diagnostics_collision::hull_lit_groups;
use crate::checks::triangle_budget::{max_shape_triangles, over_budget, triangle_count, triangles};
use crate::companion::surface::next_texture_id;
use crate::companion::types::{Depth, SurfaceEntry, SurfaceTexture, TexturePlace, TextureSource};
use crate::companion::{Companion, Text};
use crate::format::clamp::clamp_notes;
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::geometry::{decode_face_attr, encode_face_attr};
use crate::format::header::{shown_slot, with_header, Header, Slot, LIBRARY_TEXTURE_COUNT, PALETTE_SIZE};
use crate::format::part_types::ROOM;
use crate::format::parts::{part_type_name, Part, PartBody, PartId, StateMesh};
use crate::geometry::obstruction::live_parts;
use crate::js::json::stringify;
use crate::js::jsnum::{parse_js_number, to_js_string, to_locale_en_us};
use crate::js::map::{JsMap, JsSet};
use crate::knowledge::textures::library_texture_name;
use crate::mesh::{Columns, Mesh};
use crate::model::args::{field, in_front};
use crate::model::change::{ChangeEvent, PartIds};
use crate::model::commands::{check_matrix, check_part_round_trip, copy_part_as, max_new_part_id, max_parts};
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::mat4::Mat4;
use crate::model::state_parts::{decode_state_meshes, with_state_meshes};
use crate::planned::Makers;
use crate::vec3::{box_of, Bounds};
use crate::wire::Value;
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.add("placeKit", |a, _| {
        let library: Arc<Design> = a.typed(0, "placeKit: the library")?;
        plain::refuse_building(library.head.design_type, "placeKit: the library")?;
        let placements = a.value(1)?.unwrap_or(Value::Undef);
        check_placements(&placements, "placeKit", "a list of { piece, matrix, group }")?;
        Ok(Arc::new(PlaceKit { library, placements, game: given(a.value(2)?.as_ref()) }))
    });
}

/// A list of objects with a transform each, as every op that places copies takes.
pub(crate) fn check_placements(v: &Value, op: &str, must: &str) -> Result<(), SohError> {
    let Value::List(l) = v else { return Err(plain::must_be(&format!("{op}: placements"), must)) };
    for (i, pl) in l.iter().enumerate() {
        let place = format!("{op}: placements[{i}]");
        let m = plain::object(pl, &place)?;
        plain::matrix(m.get("matrix").unwrap_or(&Value::Undef), &format!("{place}.matrix"))?;
    }
    Ok(())
}

/// One piece of a kit library: the parts sharing the group `name`, in file order, and the box round their faces.
#[derive(Clone)]
pub struct KitPiece {
    pub name: String,
    pub part_ids: Vec<PartId>,
    pub bounds: Bounds,
}

/// One copy of a piece: the piece's name, the matrix that moves it, and the group its copied parts go in.
#[derive(Clone)]
pub struct KitPlacement {
    pub piece: String,
    pub matrix: Mat4,
    pub group: String,
}

/// The slot that, holding no image, shows the hull material's plating whatever its library id (SCTEXI_Material).
const MATERIAL_SLOT: u8 = 1;
/// The part version from which a part stores its group (format/parts.ts).
pub const GROUP_SINCE: u8 = 0x10;

const NOTHING_CHANGED: &str = "Nothing was changed.";

/// A count as a sentence shows it: 1,234.
pub(crate) fn grouped(n: usize) -> String {
    to_locale_en_us(n as f64, 0, 3)
}

pub(crate) fn count_of(n: usize, one: &str, many: &str) -> String {
    format!("{} {}", grouped(n), if n == 1 { one } else { many })
}

pub(crate) fn quoted_text(s: &str) -> String {
    stringify(&Value::Str(s.to_owned()), None)
}

/// Items as a sentence lists them ("1", "1 and 2", "1, 2 and 3"), the first 40 and then "and N more".
pub(crate) fn list_text(items: &[String]) -> String {
    let mut shown: Vec<String> = items.iter().take(40).cloned().collect();
    if items.len() > 40 {
        shown.push(format!("{} more", grouped(items.len() - 40)));
    }
    match shown.pop() {
        None => String::new(),
        Some(last) if shown.is_empty() => last,
        Some(last) => format!("{} and {last}", shown.join(", ")),
    }
}

pub(crate) fn id_texts<'a>(ids: impl IntoIterator<Item = &'a PartId>) -> Vec<String> {
    ids.into_iter().map(PartId::to_string).collect()
}

/// Ids as runs, "2 to 6, 9, 11 to 12" (in the order given; placed ids rise, so runs stay short).
fn id_runs(ids: &[PartId]) -> String {
    let runs: Vec<String> = ids
        .chunk_by(|a, b| u32::from(b.0) == u32::from(a.0) + 1)
        .map(|r| if r.len() == 1 { r[0].to_string() } else { format!("{} to {}", r[0], r[r.len() - 1]) })
        .collect();
    list_text(&runs)
}

pub(crate) fn described(p: &Part) -> String {
    format!("part {} ({})", p.id, part_type_name(p.ty))
}

/// The version a part came in: the one read, or the one it is written at.
pub(crate) fn stores_group(p: &Part) -> bool {
    p.read_version.unwrap_or(p.header.version) >= GROUP_SINCE
}

/// The parts the game holds: of a repeated id, the last in the file (partsById), in file order.
pub fn held_parts(d: &Design) -> impl Iterator<Item = &Arc<Part>> + Clone {
    d.parts.iter().enumerate().filter(|(i, p)| d.parts.place_of(p.id) == Some(*i as u32)).map(|(_, p)| p)
}

/// A part's meshes: its own, or a state part's every one. None when a state part's body doesn't decode.
pub fn faces_of(p: &Part) -> Option<impl Iterator<Item = &Arc<Mesh>> + Clone> {
    decode_state_meshes(p).ok()?;
    let (one, states) = match &p.body {
        PartBody::List { mesh, .. } | PartBody::Quad { mesh, .. } => (Some(mesh), &[][..]),
        PartBody::State(s) => (None, &s.meshes[..]),
        PartBody::Path(_) => (None, &[][..]),
    };
    Some(one.into_iter().chain(states.iter().map(|s| &s.mesh)))
}

/// The triangles of a part's every mesh; 0 when they don't decode.
pub(crate) fn triangles_in(p: &Part) -> f64 {
    crate::js::jsnum::js_sum(faces_of(p).into_iter().flatten().map(|m| f64::from(triangle_count(m))))
}

/// The box round some parts' faces, a state part's every state.
pub(crate) fn box_of_parts<'a>(parts: impl IntoIterator<Item = &'a Arc<Part>>) -> Option<Bounds> {
    let meshes = parts.into_iter().filter_map(|p| faces_of(p)).flatten();
    box_of(meshes.flat_map(|m| m.shape.pos.view().iter())).filter(|b| b.min[0] <= b.max[0])
}

/// Every face of some parts, as clamp_notes takes them.
pub(crate) fn every_face<'a>(parts: impl IntoIterator<Item = &'a Arc<Part>>) -> impl Iterator<Item = (&'a Mesh, u32)> {
    parts.into_iter().filter_map(|p| faces_of(p)).flatten().flat_map(|m| (0..m.faces()).map(move |f| (&**m, f)))
}

/// The pieces of a kit library: every group name the library's parts carry (an empty name is no group, as in the game),
/// in the order each first appears, with its parts' ids in file order and the box round their faces (a state part's every
/// state). A piece with no faces has the box [0, 0, 0] to [0, 0, 0].
pub fn kit_pieces(library: &Arc<Design>) -> Vec<KitPiece> {
    let mut by: JsMap<String, Vec<&Arc<Part>>> = JsMap::new();
    for p in held_parts(library) {
        let g = group_text(p);
        if !g.is_empty() {
            by.get_or_set(g, Vec::new).push(p);
        }
    }
    let none = Bounds { min: [0.0; 3], max: [0.0; 3] };
    let piece = |(name, parts): (String, Vec<&Arc<Part>>)| KitPiece {
        name,
        part_ids: parts.iter().map(|p| p.id).collect(),
        bounds: box_of_parts(parts).unwrap_or(none),
    };
    by.into_entries().map(piece).collect()
}

// ------------------------------------------------------------------ palette slots

/// Which slot here a shown slot of the source goes to.
pub type SlotMap = JsMap<u8, u8>;

pub(crate) fn has_image(s: &Slot) -> bool {
    s.image.as_ref().is_some_and(|i| !i.png.bytes.is_empty())
}

pub(crate) fn text_of_units(u: &[u16]) -> String {
    String::from_utf16_lossy(u)
}

/// How a slot reads in a message.
pub(crate) fn slot_text(s: &Slot, i: u8) -> String {
    if has_image(s) {
        return match &s.name {
            None => "an unnamed image".to_owned(),
            Some(n) => format!("the image {}", quoted_text(&text_of_units(n))),
        };
    }
    if i == MATERIAL_SLOT {
        return "the hull plating".to_owned();
    }
    if s.tex_lib_id < LIBRARY_TEXTURE_COUNT { format!("library texture {}", library_texture_name(s.tex_lib_id)) } else { "nothing".to_owned() }
}

/// Whether target slot `t` shows what library slot `s` does: the same image bytes (names don't matter), or, with no
/// image, slot 1's plating in slot 1, or the same library texture in any other slot.
pub(crate) fn same_slot(lib: &Slot, s: u8, tgt: &Slot, t: u8) -> bool {
    if has_image(lib) || has_image(tgt) {
        let same = |a: &crate::format::header::Stored, b: &crate::format::header::Stored| Arc::ptr_eq(&a.png, &b.png) || a.png.bytes == b.png.bytes;
        return has_image(lib) && has_image(tgt) && lib.image.as_ref().zip(tgt.image.as_ref()).is_some_and(|(a, b)| same(a, b));
    }
    if s == MATERIAL_SLOT || t == MATERIAL_SLOT {
        return s == t;
    }
    lib.tex_lib_id == tgt.tex_lib_id
}

/// The slot each attribute block of a mesh shows; a mesh's faces share their blocks.
fn block_slots(m: &Mesh) -> Result<Vec<u8>, SohError> {
    (0..m.attrs.blocks()).map(|n| Ok(shown_slot(decode_face_attr(m.attrs.block(n))?.tex_index))).collect()
}

/// Adds the slots a mesh's faces show.
pub(crate) fn add_slots(used: &mut JsSet<u8>, m: &Mesh) -> Result<(), SohError> {
    let slots = block_slots(m)?;
    for f in 0..m.faces() {
        used.add(slots[m.attrs.block_of(f)]);
    }
    Ok(())
}

/// The slots `parts` use (a state part's every state), refused in `what`'s words for state meshes that don't decode.
pub(crate) fn used_slots<'a>(parts: impl IntoIterator<Item = &'a Arc<Part>>, what: &str, whose: &str) -> Result<JsSet<u8>, SohError> {
    let mut used = JsSet::new();
    for p in parts {
        let Some(meshes) = faces_of(p) else {
            return Err(SohError::new(format!("{what}: {whose} {} has state meshes that don't decode, so its faces can't be copied. {NOTHING_CHANGED}", described(p))));
        };
        for m in meshes {
            add_slots(&mut used, m)?;
        }
    }
    Ok(used)
}

/// A mesh with its faces' slots renumbered by `map` (shown slot to slot), or None when every face is on its slot already.
/// It can be the mesh as it was: a face that names no slot, by a map that lacks slot 0, is written again as it is.
pub(crate) fn remap_mesh(m: &Arc<Mesh>, map: &SlotMap) -> Result<Option<Arc<Mesh>>, SohError> {
    let mut blocks: Vec<Option<Vec<u8>>> = Vec::with_capacity(m.attrs.blocks());
    for n in 0..m.attrs.blocks() {
        let mut a = decode_face_attr(m.attrs.block(n))?;
        let shown = shown_slot(a.tex_index);
        // A slot the map lacks goes to slot 0, as the original has it; every map made here names all the slots in use.
        let to = map.get(&shown).copied();
        // A face already on the slot it lands on keeps its bytes (a stored 15 shows as 14, so it stays 15 when 14 maps to 14).
        blocks.push(if Some(a.tex_index.unwrap_or(0)) == to || Some(shown) == to {
            None
        } else {
            // As the game writes it: the index only when it isn't the default 0 (OpenShoresMain@5972fc2
            // src/lib/math/auscface.cpp:1109-1128).
            a.tex_index = to.filter(|t| *t != 0);
            Some(encode_face_attr(&a))
        });
    }
    let mut new = (0..m.faces()).filter_map(|f| blocks[m.attrs.block_of(f)].as_deref().map(|b| (f, b))).peekable();
    if new.peek().is_none() {
        return Ok(None);
    }
    let mut c = Columns::of(m);
    c.set_attrs(new);
    Ok(Some(c.finish(Some(m))))
}

/// A copied part with every face's slot renumbered, a state part's every state mesh too.
pub fn remap_part(p: &Arc<Part>, map: &SlotMap) -> Result<Arc<Part>, SohError> {
    remap_with(p, &|m| remap_mesh(m, map))
}

/// A part with each of its meshes as `new` has it (None: as it was), a state part's every one.
pub(crate) fn remap_with(p: &Arc<Part>, new_of: &dyn Fn(&Arc<Mesh>) -> Result<Option<Arc<Mesh>>, SohError>) -> Result<Arc<Part>, SohError> {
    match &p.body {
        PartBody::List { mesh, suffix } => {
            let new = new_of(mesh)?.filter(|new| !Arc::ptr_eq(new, mesh));
            Ok(new.map_or_else(|| p.clone(), |new| Arc::new(p.with_body(PartBody::List { mesh: new, suffix: suffix.clone() }))))
        }
        PartBody::Quad { mesh, suffix } => {
            let new = new_of(mesh)?.filter(|new| !Arc::ptr_eq(new, mesh));
            Ok(new.map_or_else(|| p.clone(), |new| Arc::new(p.with_body(PartBody::Quad { mesh: new, suffix: suffix.clone() }))))
        }
        PartBody::State(_) => {
            let Some(b) = decode_state_meshes(p)? else { return Ok(p.clone()) };
            let new = b.meshes.iter().map(|m| new_of(&m.mesh)).collect::<Result<Vec<_>, SohError>>()?;
            if new.iter().all(Option::is_none) {
                return Ok(p.clone());
            }
            // The body is written again even when each mesh came out as it was, as the original does it: a stop with a null
            // name gets an empty one, an old door's hull-door byte is written as 1.
            let meshes = b.meshes.iter().zip(new).map(|(m, new)| StateMesh { state: m.state, mesh: new.unwrap_or_else(|| m.mesh.clone()) }).collect();
            Ok(Arc::new(with_state_meshes(p, meshes, &[])?))
        }
        PartBody::Path(_) => Ok(p.clone()),
    }
}

/// The words carrySlots puts in its refusals and notes for where the faces come from.
#[derive(Clone, Copy)]
pub struct SlotWords<'a> {
    /// What refuses.
    pub what: &'a str,
    /// Whose slots the faces sit on, as a possessive.
    pub source: &'a str,
    /// Where those faces could move to another slot.
    pub move_in: &'a str,
    /// Whose images could go in this design's slots, as a possessive.
    pub items: &'a str,
    /// The faces coming in.
    pub faces: &'a str,
}

/// carry_slots' refusal.
pub enum CarryRefusal {
    /// The source's slot 1 faces show the hull plating and this design's slot 1 holds an image: it comes from the faces coming
    /// in, not from the design running out of slots.
    Plating(SohError),
    Other(SohError),
}

impl From<CarryRefusal> for SohError {
    fn from(r: CarryRefusal) -> SohError {
        match r {
            CarryRefusal::Plating(e) | CarryRefusal::Other(e) => e,
        }
    }
}

impl From<SohError> for CarryRefusal {
    fn from(e: SohError) -> CarryRefusal {
        CarryRefusal::Other(e)
    }
}

/// What carrySlots gives: each source slot's slot here, the design's header and new palette, the slots added and notes
/// naming them.
#[derive(Clone)]
pub struct CarriedSlots {
    pub map: SlotMap,
    pub palette: [Slot; PALETTE_SIZE],
    pub added: usize,
    pub notes: Vec<String>,
    /// Each slot here that took a source slot's picture: the slot, and the name the source gave it (its image name or library label).
    pub carried: Vec<CarriedSlot>,
}

#[derive(Clone)]
pub struct CarriedSlot {
    pub slot: u8,
    pub name: Text,
    pub image: bool,
}

impl CarriedSlots {
    /// `d` with the palette the slots were carried into.
    pub(crate) fn put(&self, d: &Design) -> Result<Arc<Design>, SohError> {
        with_header(d, Header { slots: self.palette.clone(), ..(*d.head.header).clone() })
    }
}

/// The texture list after carrySlots (Surface A Task 3): a carried slot showing a picture the list has (a slot already
/// holding it) joins that texture, and needs nothing; a slot that took a new picture enters the list under its source's
/// name, sourced from the slot, and a texture the list had placed there loses its place. A list derived from the .SoH (no
/// entry) needs nothing.
pub fn list_carried(c: &Arc<Companion>, carried: &[CarriedSlot]) -> Arc<Companion> {
    let Some(surface) = c.surface.as_ref().filter(|_| !carried.is_empty()) else { return c.clone() };
    let taken = |t: &SurfaceTexture| t.place.as_ref().is_some_and(|p| carried.iter().any(|x| u16::from(x.slot) == p.slot));
    let mut textures: Vec<SurfaceTexture> = surface.textures.iter().map(|t| SurfaceTexture { place: t.place.filter(|_| !taken(t)), ..t.clone() }).collect();
    let unused = c.unused.as_ref().and_then(|u| u.surface.as_deref());
    let first = next_texture_id(surface, unused);
    let first = parse_js_number(first.as_str().and_then(|s| s.strip_prefix("tex-")).unwrap_or(""));
    for (i, x) in carried.iter().enumerate() {
        let slot = u16::from(x.slot);
        textures.push(SurfaceTexture {
            id: Text::from(format!("tex-{}", to_js_string(first + i as f64))),
            name: x.name.clone(),
            source: TextureSource::Slot(slot),
            depth: Depth::Auto,
            dither: false,
            repeats: !x.image,
            place: Some(TexturePlace { slot, rect: None }),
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
    Arc::new(Companion { surface: Some(Arc::new(SurfaceEntry { textures: Arc::new(textures), ..(**surface).clone() })), ..(**c).clone() })
}

/// The slots of design `d` the source slots `srcUsed` (shown slots, of the palette `srcPalette`) land on, carried by what
/// they show: a slot of the design showing the same image (the same bytes, whatever its name) or the same library texture
/// is used as it is (the same slot first); otherwise the source slot is copied into a free slot, one that holds no image,
/// isn't slot 1 (the hull plating), that no face of the design uses and that no other source slot was just matched to
/// (taking first those that hold nothing, then the others in order, slot 0, where new faces land, last); source slots
/// showing the same thing take one slot. Refuses, changing nothing, naming each slot, when there aren't enough, when the
/// source's slot 1 plating has no slot here, or when a state part of the design doesn't decode and a slot is needed. `w`
/// words the messages. Used by placeKit and pasteParts (build/paste.ts).
pub fn carry_slots(d: &Arc<Design>, src: &[Slot; PALETTE_SIZE], src_used: &JsSet<u8>, w: &SlotWords<'_>) -> Result<CarriedSlots, CarryRefusal> {
    carry_slots_beside(d, src, src_used, &[], w)
}

/// The same, with the slots in `taken` never free: those that faces this edit makes show, and that `d` doesn't hold yet.
/// (The TypeScript core doesn't ask this, and could put two props' textures in one slot.)
pub(crate) fn carry_slots_beside(d: &Arc<Design>, src: &[Slot; PALETTE_SIZE], src_used: &JsSet<u8>, taken: &[u8], w: &SlotWords<'_>) -> Result<CarriedSlots, CarryRefusal> {
    // The design's slots: what each holds and how many faces use it.
    let own = &d.head.header.slots;
    let slot = |t: u8| &own[usize::from(t)];
    let source = |s: u8| &src[usize::from(s)];
    let all = 0..PALETTE_SIZE as u8;
    let mut used = [0usize; PALETTE_SIZE];
    let mut undecoded: Vec<PartId> = vec![];
    for p in held_parts(d) {
        let Some(meshes) = faces_of(p) else {
            undecoded.push(p.id);
            continue;
        };
        for m in meshes {
            let slots = block_slots(m)?;
            for f in 0..m.faces() {
                used[usize::from(slots[m.attrs.block_of(f)])] += 1;
            }
        }
    }
    let mut map: SlotMap = JsMap::new();
    // The source slots that need a slot here, each standing for every source slot showing what it shows (two source slots
    // holding the same image take one slot here), with those slots in `alike`.
    let mut need: Vec<u8> = vec![];
    let mut alike: BTreeMap<u8, Vec<u8>> = BTreeMap::new();
    let mut wanted: Vec<u8> = src_used.iter().copied().collect();
    wanted.sort_unstable();
    for s in wanted {
        // The same slot first, when it shows the same, so a paste within a design keeps its faces' slots.
        let found = if same_slot(source(s), s, slot(s), s) { Some(s) } else { all.clone().find(|&t| same_slot(source(s), s, slot(t), t)) };
        if let Some(t) = found {
            map.set(s, t);
            continue;
        }
        match need.iter().copied().find(|&r| same_slot(source(r), r, source(s), s)) {
            None => {
                need.push(s);
                alike.insert(s, vec![s]);
            }
            Some(first) => alike.entry(first).or_default().push(s),
        }
    }
    let src_slots = |r: u8| {
        let all: Vec<String> = alike[&r].iter().map(u8::to_string).collect();
        format!("{} {}", if all.len() == 1 { "slot" } else { "slots" }, list_text(&all))
    };
    let mut palette = own.clone();
    let (mut notes, mut carried) = (vec![], vec![]);
    if !need.is_empty() {
        if need.iter().any(|&s| s == MATERIAL_SLOT && !has_image(source(s))) {
            return Err(CarryRefusal::Plating(SohError::new(format!(
                "{}: {} faces on slot 1 show the hull plating, and this design's slot 1 holds {}, so no slot here shows the plating. Move those faces to another slot {}, or clear the image from slot 1 here. {NOTHING_CHANGED}",
                w.what,
                w.source,
                slot_text(slot(1), 1),
                w.move_in
            ))));
        }
        if !undecoded.is_empty() {
            let slots: Vec<String> = need.iter().map(|&s| format!("{} ({})", src_slots(s), slot_text(source(s), s))).collect();
            return Err(CarryRefusal::Other(SohError::new(format!(
                "{}: the state meshes of {} {} don't decode, so which slots this design uses can't be known, and none can be taken for {} {}. {NOTHING_CHANGED}",
                w.what,
                if undecoded.len() == 1 { "part" } else { "parts" },
                id_texts(&undecoded).join(", "),
                w.source,
                slots.join(", ")
            ))));
        }
        // A slot matched above keeps what it shows for the faces mapped to it, so it is never free.
        let matched: HashSet<u8> = map.values().copied().collect();
        let is_free = |t: u8| t != MATERIAL_SLOT && !has_image(slot(t)) && used[usize::from(t)] == 0 && !matched.contains(&t) && !taken.contains(&t);
        let rank = |t: u8| if slot(t).tex_lib_id >= LIBRARY_TEXTURE_COUNT { 0 } else if t == 0 { 2 } else { 1 };
        let mut free: Vec<u8> = all.clone().filter(|&t| is_free(t)).collect();
        free.sort_by_key(|&t| (rank(t), t));
        if free.len() < need.len() {
            let wanted: Vec<String> = need.iter().map(|&s| format!("{} {} ({})", w.source, src_slots(s), slot_text(source(s), s))).collect();
            let why = |t: u8| {
                let mut parts = vec![];
                if t == MATERIAL_SLOT && !has_image(slot(t)) {
                    parts.push("the hull plating".to_owned());
                } else if has_image(slot(t)) {
                    parts.push(slot_text(slot(t), t));
                }
                let faces = used[usize::from(t)];
                if faces > 0 {
                    parts.push(format!("used by {}", count_of(faces, "face", "faces")));
                }
                let by: Vec<String> = map.iter().filter(|(_, to)| **to == t).map(|(from, _)| format!("slot {from}")).collect();
                // Said after what the slot shows, which is named here when nothing above named it.
                if !by.is_empty() {
                    let shows = if parts.is_empty() { format!("{}, ", slot_text(slot(t), t)) } else { String::new() };
                    parts.push(format!("{shows}matched to {} {}", w.source, list_text(&by)));
                } else if parts.is_empty() && taken.contains(&t) {
                    parts.push(format!("{}, pinned or used by faces of this same change", slot_text(slot(t), t)));
                }
                format!("slot {t} ({})", if parts.is_empty() { slot_text(slot(t), t) } else { parts.join(", ") })
            };
            let taken: Vec<String> = all.filter(|&t| !is_free(t)).map(why).collect();
            let left = if free.is_empty() {
                "no slot is free".to_owned()
            } else {
                format!("only {} free ({})", count_of(free.len(), "slot is", "slots are"), free.iter().map(|t| format!("slot {t}")).collect::<Vec<_>>().join(", "))
            };
            return Err(CarryRefusal::Other(SohError::new(format!(
                "{}: {} {} no slot of this design shows, and {left}: {}. A slot is free when it holds no image, isn't slot 1, no face uses it and no {} face is matched to it. Free a slot, or put {} images in slots of this design first. {NOTHING_CHANGED}",
                w.what,
                wanted.join(", "),
                if need.len() == 1 { "shows something" } else { "show things" },
                taken.join(", "),
                w.faces,
                w.items
            ))));
        }
        for (&s, &t) in need.iter().zip(&free) {
            let from = source(s);
            for a in &alike[&s] {
                map.set(*a, t);
            }
            palette[usize::from(t)] = from.clone();
            notes.push(format!("palette slot {t} now holds {} ({} {})", slot_text(from, s), w.source, src_slots(s)));
            let name = if has_image(from) {
                from.name.as_ref().map_or_else(|| Text::from(format!("Image in slot {t}")), |n| Text::from_units(n))
            } else if from.tex_lib_id < LIBRARY_TEXTURE_COUNT {
                Text::from(library_texture_name(from.tex_lib_id))
            } else {
                Text::from(format!("Slot {t}"))
            };
            carried.push(CarriedSlot { slot: t, name, image: has_image(from) });
        }
    }
    Ok(CarriedSlots { map, palette, added: need.len(), notes, carried })
}

// ------------------------------------------------------------------ adding parts

/// The ids new parts take: each the lowest no part has.
#[derive(Clone)]
pub(crate) struct NewIds {
    ids: HashSet<PartId>,
    next: u32,
}

impl NewIds {
    pub fn of(d: &Design) -> NewIds {
        NewIds { ids: d.parts.iter().map(|p| p.id).collect(), next: 0 }
    }

    /// The next id; None when every one is in use.
    pub fn take(&mut self) -> Option<PartId> {
        let most = max_new_part_id() as u32;
        while self.next <= most {
            self.next += 1;
            if self.next <= most && self.ids.insert(PartId(self.next as u16)) {
                return Some(PartId(self.next as u16));
            }
        }
        None
    }

    pub fn next(&mut self, what: &str) -> Result<PartId, SohError> {
        self.take().ok_or_else(|| SohError::new(format!("{what}: every part id is in use. {NOTHING_CHANGED}")))
    }
}

/// Refuses more parts than a design holds; `adds` begins what adds them, `after` ends the count it would hold.
pub(crate) fn check_part_room(d: &Design, adding: usize, what: &str, adds: &str, after: &str) -> Result<(), SohError> {
    let most = max_parts() as usize;
    if d.parts.len() + adding <= most {
        return Ok(());
    }
    // AvailablePartId: OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:852-872.
    let most = grouped(most);
    Err(SohError::new(format!(
        "{what}: the design has {} and {adds} {}, so it would hold {}{after}; the game gives a part an id only while a design holds fewer than {most}, so {most} is the most. {NOTHING_CHANGED}",
        count_of(d.parts.len(), "part", "parts"),
        grouped(adding),
        grouped(d.parts.len() + adding)
    )))
}

/// Refuses copies past the triangle budget.
pub(crate) fn check_copied(copying: f64, what: &str, copies: &str, after: &str) -> Result<(), SohError> {
    if copying > max_shape_triangles() {
        return Err(over_budget(what, &format!("{copies} {}", triangles(copying)), Some(after), None));
    }
    Ok(())
}

/// `d` with parts added at the end of its list.
pub(crate) fn with_added(d: &Arc<Design>, copies: &[Arc<Part>]) -> Arc<Design> {
    d.with_parts(d.parts.after(d.parts.iter().chain(copies).cloned().collect()))
}

/// Places kit pieces from `library` into the design, all in one undoable step. Each placement copies every part of its
/// piece (kitPieces) under the lowest free ids, moved by `matrix` as transformParts moves a part (a mirror re-winds each
/// triangle so its facing is kept, every corner's UV, glow and normal going with it), with its part references cleared
/// and in group `group`. The palette slots the pieces' faces use are carried by what they show: a slot of the design
/// showing the same image (the same bytes, whatever its name) or the same library texture is used as it is; otherwise the
/// library slot is copied into a free slot, one that holds no image, isn't slot 1 (the hull plating), that no face of the
/// design uses and that no other library slot was just matched to (taking first those that hold nothing, then the others
/// in order, slot 0, where new faces land, last); library slots showing the same thing take one slot. The slots added are
/// named in the change's notes, and, as the change is then a design change (the palette is in the header), so are the
/// parts added. Refuses, changing nothing, naming each slot, when there aren't enough. The notes also name each placement
/// group (but Hull, Post and Section) with no Room part in the design: its pieces draw unlit until a room is built for
/// it, or the group name is wrong. Also refuses, changing nothing: a placement whose piece the library lacks, holds a
/// Room part (see the game facts above), whose matrix can't move parts (see transformParts) or whose group is empty; a
/// part that can't be moved yet or stores an unreadable part reference; a state part whose meshes don't decode; and
/// placements that would take the design past the game's 65,534 parts.
#[derive(Clone)]
pub struct PlaceKit {
    pub library: Arc<Design>,
    /// A list of KitPlacements as the caller gave them, each read against the library's pieces.
    pub placements: Value,
    /// Which of the library's images hold pictures made from the game's textures (companion/game_textures.rs).
    pub game: GameImages,
}

impl Op for PlaceKit {
    fn label(&self) -> String {
        match &self.placements {
            Value::List(l) if l.len() == 1 => "Place a kit piece".to_owned(),
            Value::List(l) => format!("Place {} kit pieces", l.len()),
            _ => "Place 0 kit pieces".to_owned(),
        }
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let (design, change, carried, brought) = place_kit(before.design(), before.companion(), &self.library, &self.placements)?;
        Ok(Made::new(design, change).recording(move |c, d| carried_game(d, &list_carried(&brought.record(&c), &carried), &self.game)))
    }
}

const PLACE_WHAT: &str = "can't place the kit pieces";
/// carrySlots's words for a kit library.
const KIT_WORDS: SlotWords<'static> = SlotWords { what: PLACE_WHAT, source: "the library's", move_in: "in the library", items: "the pieces'", faces: "placed" };

/// The transform in a field, checked as a transform; one that isn't 16 numbers is refused in the same words.
pub(crate) fn matrix_in(v: Option<&Value>, at: &str) -> Result<Mat4, SohError> {
    let m = v.and_then(|v| plain::matrix(v, "").ok()).unwrap_or([f64::NAN; 16]);
    check_matrix(&m).map_err(|e| in_front(at, e))?;
    Ok(m)
}

fn read_placement(v: &Value, at: &str, pieces: &JsMap<String, KitPiece>, library: &Design) -> Result<KitPlacement, SohError> {
    let no = |s: String| SohError::new(format!("{at}{s}"));
    let Value::Obj(m) = v else { return Err(no(" must be { piece, matrix, group }".to_owned())) };
    let piece = field(m, "piece").and_then(text_of_value).ok_or_else(|| no(": the piece must be a name (text)".to_owned()))?;
    let name = quoted_text(&piece);
    let Some(held) = pieces.get(&piece) else {
        let names: Vec<String> = pieces.keys().take(40).map(|n| quoted_text(n)).collect();
        let known = if names.is_empty() {
            "it has no pieces (no part in it has a group)".to_owned()
        } else {
            format!("its pieces are {}{}", names.join(", "), if pieces.len() > 40 { ", ..." } else { "" })
        };
        return Err(no(format!(": the library has no piece {name}; {known}. {NOTHING_CHANGED}")));
    };
    let rooms: Vec<String> = held.part_ids.iter().filter(|id| library.parts.held(**id).is_some_and(|p| p.ty == ROOM)).map(PartId::to_string).collect();
    if !rooms.is_empty() {
        // The room's every Mesh is drawn once per Room part of its group: OpenShoresMain@5972fc2
        // src/lib/atom/entities/vehicles/dasc.cpp:3347-3391.
        return Err(no(format!(
            ": the piece {name} holds {} {}. The game draws a room's every Mesh once for each Room part in its group, so each copy would draw the room's kit again. Take the Room parts out of the piece's group in the library (a room void, barrier or door may stay). {NOTHING_CHANGED}",
            if rooms.len() == 1 { "Room part" } else { "Room parts" },
            list_text(&rooms)
        )));
    }
    let group = field(m, "group").and_then(text_of_value).filter(|g| !g.is_empty());
    let group = group.ok_or_else(|| no(": the group must be a name (text, not empty): the room whose light the piece takes".to_owned()))?;
    Ok(KitPlacement { piece, matrix: matrix_in(field(m, "matrix"), at)?, group })
}

/// `PlaceKit` on a design: the design, the change, and the slots carried for the texture list.
pub fn place_kit(d: &Arc<Design>, c: &Arc<Companion>, library: &Arc<Design>, placements: &Value) -> Result<(Arc<Design>, ChangeEvent, Vec<CarriedSlot>, Brought), SohError> {
    let what = PLACE_WHAT;
    let Value::List(given) = placements else { return Err(SohError::new(format!("{what}: the placements must be a list of {{ piece, matrix, group }}"))) };
    let pieces: JsMap<String, KitPiece> = kit_pieces(library).into_iter().map(|p| (p.name.clone(), p)).collect();
    let placements = given.iter().enumerate().map(|(i, v)| read_placement(v, &format!("{what}: placement {}", i + 1), &pieces, library)).collect::<Result<Vec<_>, _>>()?;
    if placements.is_empty() {
        return Ok((d.clone(), ChangeEvent::nothing(), vec![], bring(d, c, &[], &KIT_WORDS)?));
    }
    let ids_of = |pl: &KitPlacement| pieces.get(&pl.piece).map_or(&[][..], |p| &p.part_ids);
    let held = |id: &PartId| library.parts.held(*id);
    // ---- the part limit, before anything is made
    check_part_room(d, placements.iter().map(|pl| ids_of(pl).len()).sum(), what, "these placements add", " parts")?;
    // ---- the triangles, before anything is copied: a piece can be placed many times over, so the copies can be far larger
    // than the library
    let mut in_piece: JsMap<&str, f64> = JsMap::new();
    let copying: f64 = placements.iter().map(|pl| *in_piece.get_or_set(&pl.piece, || ids_of(pl).iter().filter_map(held).map(|p| triangles_in(p)).sum())).sum();
    check_copied(copying, what, "these placements copy", ". Place fewer pieces in one call. Nothing was changed.")?;
    // ---- the library slots the placed pieces use
    let placed: JsSet<PartId> = placements.iter().flat_map(|pl| ids_of(pl).iter().copied()).collect();
    used_slots(placed.iter().filter_map(held), what, "the library's")?;
    let incoming = Incoming { palette: &library.head.header.slots, parts: placed.iter().filter_map(held).collect(), list: None, from: BTreeMap::new(), sheets: None, whole: false };
    let brought = bring(d, c, std::slice::from_ref(&incoming), &KIT_WORDS)?;
    let d = &brought.design;
    let (CarriedSlots { palette, added, mut notes, carried, .. }, shown) = carry(d, &brought.companion, &incoming, &[], &KIT_WORDS)?;
    // ---- the copies
    let mut new_ids = NewIds::of(d);
    let mut copies: Vec<Arc<Part>> = vec![];
    for (i, pl) in placements.iter().enumerate() {
        for src in ids_of(pl).iter().filter_map(held) {
            let at = format!("{what}: placement {} ({}): the library's {}", i + 1, quoted_text(&pl.piece), described(src));
            if !stores_group(src) {
                return Err(SohError::new(format!("{at} is from a part version that stores no group. {NOTHING_CHANGED}")));
            }
            let copy = copy_part_as(src, new_ids.next(what)?, &at, Some(&pl.matrix))?;
            let copy = in_group(&*shown.on(&copy)?, &pl.group);
            check_part_round_trip(&copy).map_err(|e| in_front(&at, e))?;
            copies.push(copy);
        }
    }
    notes.extend(clamp_notes(&palette, every_face(&copies))?);
    let ids: Vec<PartId> = copies.iter().map(|p| p.id).collect();
    // The group is the only tie between a piece and its room's light: a group with no live Room part draws its Mesh parts
    // with the hull (see kit-unlit, checks/diagnostics_collision.rs), so a misspelled or not yet built room is said here.
    // The groups lit like the hull on purpose are left out.
    let lit: HashSet<String> = live_parts(d).iter().filter(|p| p.ty == ROOM).map(|p| group_text(p)).collect();
    let groups: JsSet<&str> = placements.iter().map(|pl| &*pl.group).collect();
    let unlit = groups.iter().filter(|g| !lit.contains(**g) && !hull_lit_groups().has(&(**g).to_owned()));
    let group_notes: Vec<String> = unlit.map(|g| format!("group {} has no Room part: the pieces placed in it will draw unlit until a room is built for it, or the group name is wrong", quoted_text(g))).collect();
    let design = with_added(d, &copies);
    if added > 0 {
        // The palette is in the design's header, which only a design change covers; so the parts added, which a parts change
        // would list, are named in the notes.
        let one = ids.len() == 1;
        notes.push(format!("{} {} {} added", if one { "part" } else { "parts" }, id_runs(&ids), if one { "was" } else { "were" }));
        notes.extend(group_notes);
        let design = with_header(&design, Header { slots: palette, ..(*d.head.header).clone() })?;
        return Ok((design, brought.told(ChangeEvent::design(PartIds { added: ids, removed: vec![], changed: vec![] }).with_notes(notes)), carried, brought));
    }
    notes.extend(group_notes);
    Ok((design, brought.told(ChangeEvent::parts(ids, vec![], vec![]).with_notes(notes)), carried, brought))
}
