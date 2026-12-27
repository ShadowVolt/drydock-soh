// SPDX-License-Identifier: MIT
//! Copy and paste of parts: a clip is a design holding the copied parts with the design's header (so its palette), and a
//! paste copies a clip's parts into the open design, moved by a matrix, in one undoable step. Everything moves as
//! transformParts moves a part (model/transform.ts), and the faces keep their bytes but for the move and the palette
//! slot. No DOM, Node or Electron APIs.
//!
//! The game's own Copy and Paste, which this follows:
//! - Copy puts the selected parts, each under its own id, in a clip (AuDesignerView::DesignerCopy, OpenShoresMain@ae5f268
//!   src/lib/designer/core/audesignerview.cpp:13535-13570; AuScParts::CreateMIME, OpenShoresMain@ae5f268
//!   src/lib/data/designs/auscparts.cpp:1326-1398), and Paste adds them to the design (AuDesignerView::DesignerPaste,
//!   OpenShoresMain@ae5f268 src/lib/designer/core/audesignerview.cpp:14545-14582) as one undo step "Add Parts", each
//!   under a new id (DaDesigner::AddParts, OpenShoresMain@ae5f268 src/lib/atom/entities/design/dadesigner.cpp:2087-2131);
//! - an association naming another pasted part is renumbered to that part's new id (AuScParts::FixPartAssociations,
//!   OpenShoresMain@ae5f268 src/lib/data/designs/auscparts.cpp:2647-2670);
//! - a captain's berth or headlight bulb is one per design (IsOnePerDesign: AuScBerthCapt, OpenShoresMain@ae5f268
//!   src/lib/data/designs/auscparts.h:9026-9029; AuScLightBulb, OpenShoresMain@ae5f268
//!   src/lib/data/designs/auscparts.h:10814-10817): pasted into a design that has one (the lowest id of that type,
//!   AuScParts::FindPart, OpenShoresMain@ae5f268 src/lib/data/designs/auscparts.cpp:4073-4079), it updates the existing
//!   part instead of adding one (OpenShoresMain@ae5f268 src/lib/atom/entities/design/dadesigner.cpp:2098-2108), unless that part is hidden or locked, when nothing is
//!   updated and the pasted one is left out (AuScParts::UpdatePart, OpenShoresMain@ae5f268
//!   src/lib/data/designs/auscparts.cpp:977-991).
//!
//! Where this differs from the game, on purpose:
//! - the game's clip carries parts only, never the palette (CreateMIME above), so a paste into another design shows
//!   whatever that design's slots hold; here the slots the faces use are carried by carrySlots (build/kit.ts), as a kit
//!   library's are;
//! - the game keeps a reference naming a part not in the clip as it is, which in another design would name an unrelated
//!   part; here it is cleared to 0, on every paste, as the clip can't tell its own design from another;
//! - every part reference is renumbered among the copies, not only the association FixPartAssociations reads;
//! - where a pasted berth or bulb takes the existing one's place, a reference among the pasted parts naming it goes to
//!   the existing id. The game leaves it as it was, since the replaced part never enters its renumbering list
//!   (OpenShoresMain@ae5f268 src/lib/atom/entities/design/dadesigner.cpp:2100-2116).

use crate::companion::game_textures::{carried as carried_game, given, GameImages};
use crate::api::plain;
use crate::build::carry_stacks::{carry_stacks, Copied, Sheets};
use crate::build::pictures::{bring, carry, Brought, Incoming};
use crate::build::kit::{check_copied, check_part_room, described, every_face, faces_of, held_parts, id_texts, list_carried, list_text, triangles_in, used_slots, with_added, CarriedSlot, NewIds, SlotWords};
use crate::build::ties::{tied_refs, TiedRefsResult, TIES_UNREADABLE};
use crate::companion::drawings::drawings_alone;
use crate::companion::index::{ReadCompanionO, WriteCompanionOptions};
use crate::companion::text::{read, write};
use crate::companion::{empty_companion, Companion};
use crate::format::clamp::clamp_notes;
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::{BERTH_CAPT, LIGHT_BULB};
use crate::format::parts::{part_type_name, Part, PartId, BIT_HIDE, BIT_LOCK};
use crate::js::json::Map;
use crate::js::map::{JsMap, JsSet};
use crate::model::args::in_front;
use crate::model::change::{ChangeEvent, PartIds};
use crate::model::commands::{check_matrix, check_part_round_trip, copy_part_as};
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::mat4::Mat4;
use crate::model::settings::write_settings;
use crate::planned::Makers;
use crate::vec3::{box_of, Vec3};
use crate::wire::Value;
use std::collections::BTreeMap;
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.add("pasteParts", |a, _| {
        let clip: Arc<Design> = a.typed(0, "pasteParts: the clip")?;
        plain::refuse_building(clip.head.design_type, "pasteParts: the clip")?;
        Ok(Arc::new(PasteParts { clip, matrix: a.matrix(1)?, game: given(a.value(2)?.as_ref()), sheets: sheets_given(a.value(3)?.as_ref()) }))
    });
}

/// The part types a design holds one of (IsOnePerDesign; see the header).
pub(crate) const ONE_PER_DESIGN: [u8; 2] = [BERTH_CAPT, LIGHT_BULB];

const NOTHING_CHANGED: &str = "Nothing was changed.";

/// A clip of design `d`: its header (so its palette), with only the parts the game holds (of a repeated id, the last in
/// the file) whose ids `ids` names, in file order. Refuses an empty list, or an id the design doesn't hold.
pub fn clip_of(d: &Arc<Design>, ids: &[PartId]) -> Result<Arc<Design>, SohError> {
    let what = "can't copy the parts";
    if ids.is_empty() {
        return Err(SohError::new(format!("{what}: no part was named")));
    }
    let want: JsSet<PartId> = ids.iter().copied().collect();
    let missing = id_texts(want.iter().filter(|id| d.parts.held(**id).is_none()));
    if !missing.is_empty() {
        return Err(SohError::new(format!("{what}: the design has no {} {}", if missing.len() == 1 { "part" } else { "parts" }, list_text(&missing))));
    }
    Ok(d.with_parts(d.parts.after(held_parts(d).filter(|p| want.has(&p.id)).cloned().collect())))
}

/// The center of the box round a clip's faces (a state part's every state), or [0, 0, 0] when it has none.
pub fn clip_center(clip: &Arc<Design>) -> Vec3 {
    let every: Vec<&Arc<Part>> = held_parts(clip).collect();
    let meshes = every.iter().filter_map(|p| faces_of(p)).flatten();
    match box_of(meshes.flat_map(|m| m.shape.pos.view().iter())) {
        Some(b) if b.min[0] <= b.max[0] => [0, 1, 2].map(|a| (b.min[a] + b.max[a]) / 2.0),
        _ => [0.0; 3],
    }
}

/// Where a clip part goes: a new part under `id`, the existing part `id` it updates, or nowhere (`skip`, naming the part
/// kept).
#[derive(Clone, Copy, PartialEq)]
enum Destination {
    Add(PartId),
    Update(PartId),
    Skip(PartId),
}

impl Destination {
    fn id(self) -> PartId {
        match self {
            Destination::Add(id) | Destination::Update(id) | Destination::Skip(id) => id,
        }
    }
}

/// Pastes the parts of `clip` (clipOf) into the design, in one undoable step: each part the clip holds is copied under
/// the lowest free id, moved by `matrix` as transformParts moves a part. A part reference naming another part of the clip
/// is set to that part's new id; one naming a part not in the clip is cleared, and a note names it. The palette slots the
/// faces use are carried by carrySlots, as placeKit carries a library's: refused, naming the slots, when there aren't
/// enough free. A captain's berth or headlight bulb pasted into a design that has one takes its place: the existing id
/// kept, its bytes the pasted part's, moved, listed as changed, with a note; when that part is hidden or locked it is
/// left as it is and the pasted one left out, as the game does, with a note. Refuses, changing nothing: an empty clip, a
/// matrix that can't move parts, a paste past the game's 65,534 parts or past MAX_SHAPE_TRIANGLES copied, a part that
/// can't be moved yet, a state part whose meshes don't decode, and a part reference that can't be read.
#[derive(Clone)]
pub struct PasteParts {
    pub clip: Arc<Design>,
    pub matrix: Mat4,
    /// Which of the clip's images hold pictures made from the game's textures (companion/game_textures.rs).
    pub game: GameImages,
    /// The layers of the sheets the clip's faces show, and the records of its marks, panel lines and drawings (clip_sheets), as those of a
    /// companion. None: the sheets come as pictures.
    pub sheets: Option<Arc<Companion>>,
}

fn sheets_given(v: Option<&Value>) -> Option<Arc<Companion>> {
    let Some(Value::Str(s)) = v else { return None };
    // The layers in it become files of this design. They are from a window of Drydock's own, as an unsaved layer in a recovery copy is.
    Some(read(s, &ReadCompanionO { unsaved: Some(true), ..ReadCompanionO::default() }).companion).filter(|c| c.surface.is_some() || c.drawings.is_some() || c.rooms.is_some())
}

/// What a clip of the parts `ids` of `d` takes along besides itself, as text for pasteParts: the sheets painted in layers that they show,
/// the marks and panel lines among them, what they were drawn with, and what windows cut with. None when there is nothing of the kind.
pub fn clip_sheets(d: &Arc<Design>, c: &Arc<Companion>, ids: &[PartId]) -> Result<Option<String>, SohError> {
    let parts: Vec<&Arc<Part>> = held_parts(d).filter(|p| ids.contains(&p.id)).collect();
    let (surface, drawings) = (Sheets::of(d, c, None, &parts)?.alone(ids), drawings_alone(c, ids));
    let rooms = crate::interior::canopy::windows_alone(c, ids);
    if surface.is_none() && drawings.is_none() && rooms.is_none() {
        return Ok(None);
    }
    let layers = surface.iter().filter_map(|s| s.pixels.as_ref()).flat_map(|p| p.iter()).map(|(f, _)| f.to_string()).collect();
    let mut o = WriteCompanionOptions { unsaved: true, recovery: true, layers: Some(layers), warnings: None, left_out: None };
    Ok(Some(write(&Companion { surface: surface.map(Arc::new), drawings: drawings.map(Arc::new), rooms, ..(*empty_companion()).clone() }, Some(&mut o))))
}

impl Op for PasteParts {
    fn label(&self) -> String {
        match self.clip.parts.ids() {
            1 => "Paste".to_owned(),
            n => format!("Paste {n} parts"),
        }
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let Pasted { design, change, carried, brought, sheets, copied } = paste_parts(before.design(), before.companion(), &self.clip, &self.matrix, self.sheets.as_ref())?;
        // The texture list follows the slots the paste carried (Surface A Task 3).
        Ok(Made::new(design, change).recording(move |c, d| {
            let c = list_carried(&brought.record(&c), &carried);
            let c = match &sheets {
                Some(s) => carry_stacks(d, &c, s, std::slice::from_ref(&copied))?,
                None => c,
            };
            carried_game(d, &c, &self.game)
        }))
    }
}

/// A copy's ties to the parts copied with it, in the words every copier has for ones that can't be read.
pub(crate) fn ties_of(p: &Arc<Part>, id: PartId, map: &JsMap<u32, u32>, at: &str) -> Result<TiedRefsResult, SohError> {
    tied_refs(p, id, map).map_err(|_| SohError::new(format!("{at} {TIES_UNREADABLE}. {NOTHING_CHANGED}")))
}

/// Writes the ties that name a part: copy_part_as cleared every reference already. The same part when there are none.
pub(crate) fn with_ties(copy: Arc<Part>, ties: &TiedRefsResult) -> Result<Arc<Part>, SohError> {
    let mut tied = Map::new();
    for (name, id) in ties.values.iter().filter(|(_, id)| **id != 0.0) {
        tied.insert(name.clone(), Value::Num(*id));
    }
    if tied.is_empty() { Ok(copy) } else { Ok(Arc::new(write_settings(&copy, &tied)?)) }
}

/// What a paste made: the design and its change, and what its companion is to record of it.
pub struct Pasted {
    pub design: Arc<Design>,
    pub change: ChangeEvent,
    /// The slots carried for the texture list.
    pub carried: Vec<CarriedSlot>,
    pub brought: Brought,
    sheets: Option<Sheets>,
    copied: Copied,
}

/// `PasteParts` on a design. `from`: the texture list its sheets are in.
pub fn paste_parts(d: &Arc<Design>, c: &Arc<Companion>, clip: &Arc<Design>, matrix: &Mat4, from: Option<&Arc<Companion>>) -> Result<Pasted, SohError> {
    let what = "can't paste the parts";
    check_matrix(matrix).map_err(|e| in_front(what, e))?;
    let src: Vec<&Arc<Part>> = held_parts(clip).collect();
    if src.is_empty() {
        return Err(SohError::new(format!("{what}: the clip holds no parts")));
    }
    // ---- where each goes: a captain's berth or headlight bulb onto the design's own, every other part a new id
    let one_only = |p: &Part| ONE_PER_DESIGN.contains(&p.ty);
    let mut holder: BTreeMap<u8, (PartId, u8)> = BTreeMap::new();
    for ty in ONE_PER_DESIGN {
        if let Some(p) = held_parts(d).filter(|p| p.ty == ty).min_by_key(|p| p.id) {
            holder.insert(ty, (p.id, p.header.bits));
        }
    }
    let adding = src.iter().filter(|p| !(one_only(p) && holder.contains_key(&p.ty))).count();
    check_part_room(d, adding, what, "the paste adds", "")?;
    let mut new_ids = NewIds::of(d);
    let mut notes: Vec<String> = vec![];
    let mut dest: Vec<Destination> = Vec::with_capacity(src.len());
    for p in &src {
        let name = part_type_name(p.ty);
        match holder.get_mut(&p.ty).filter(|_| one_only(p)) {
            None => {
                let id = new_ids.next(what)?;
                dest.push(Destination::Add(id));
                if one_only(p) {
                    holder.insert(p.ty, (id, p.header.bits));
                }
            }
            Some((id, bits)) if *bits & (BIT_HIDE | BIT_LOCK) != 0 => {
                dest.push(Destination::Skip(*id));
                notes.push(format!("the pasted {} was left out: the design's part {id} is the one {name} the game allows, and it is hidden or locked, so the game leaves it as it is", described(p)));
            }
            Some((id, bits)) => {
                // A new id given earlier in this paste stays new; the design's own part is updated.
                let was_new = dest.contains(&Destination::Add(*id));
                dest.push(if was_new { Destination::Add(*id) } else { Destination::Update(*id) });
                *bits = p.header.bits;
                if !was_new {
                    notes.push(format!("the pasted part {} ({name}) took the place of the design's part {id}, keeping its id: the game allows one per design", p.id));
                }
            }
        }
    }
    // ---- the triangles, before anything is copied
    check_copied(src.iter().map(|p| triangles_in(p)).sum(), what, "the paste copies", ". Paste fewer parts at once. Nothing was changed.")?;
    // ---- the slots the copied faces use
    used_slots(src.iter().copied(), what, "the copied")?;
    let words = SlotWords { what, source: "the copied parts'", move_in: "in the design they were copied from", items: "the copied parts'", faces: "copied" };
    let incoming = Incoming { palette: &clip.head.header.slots, parts: src.iter().zip(&dest).filter(|(_, to)| !matches!(to, Destination::Skip(_))).map(|(p, _)| *p).collect(), list: None, from: BTreeMap::new(), sheets: None, whole: false };
    let sheets = from.map(|from| Sheets::of(clip, from, None, &incoming.parts)).transpose()?;
    let incoming = Incoming { sheets: sheets.as_ref(), ..incoming };
    let brought = bring(d, c, std::slice::from_ref(&incoming), &words)?;
    let d = &brought.design;
    let (carried, shown) = carry(d, &brought.companion, &incoming, &[], &words)?;
    notes.extend(sheets.iter().flat_map(|s| s.notes_for(c)));
    let copied = Copied { parts: src.iter().zip(&dest).filter(|(_, to)| !matches!(to, Destination::Skip(_))).map(|(p, to)| (p.id, to.id())).collect(), matrix: *matrix };
    // ---- the copies
    let mut made: JsMap<PartId, Arc<Part>> = JsMap::new();
    let mut cleared: Vec<String> = vec![];
    let renumbered: JsMap<u32, u32> = src.iter().zip(&dest).map(|(p, x)| (u32::from(p.id.0), u32::from(x.id().0))).collect();
    for (p, to) in src.iter().zip(&dest) {
        if matches!(to, Destination::Skip(_)) {
            continue;
        }
        let id = to.id();
        let at = format!("{what}: the copied {}", described(p));
        let ties = ties_of(p, id, &renumbered, &at)?;
        let copy = copy_part_as(p, id, &at, Some(matrix))?;
        cleared.extend(ties.cleared.iter().map(|r| format!("part {id}'s {} (it named part {})", r.name, crate::js::jsnum::to_js_string(r.was))));
        let copy = shown.on(&with_ties(copy, &ties).map_err(|e| in_front(&at, e))?)?;
        check_part_round_trip(&copy).map_err(|e| in_front(&at, e))?;
        made.set(id, copy);
    }
    if !cleared.is_empty() {
        notes.push(format!("ties to parts not copied were cleared: {}", list_text(&cleared)));
    }
    let ids_of = |new: bool| -> Vec<PartId> {
        let all: JsSet<PartId> = dest.iter().filter(|x| if new { matches!(x, Destination::Add(_)) } else { matches!(x, Destination::Update(_)) }).map(|x| x.id()).collect();
        all.iter().copied().collect()
    };
    let (updated, added) = (ids_of(false), ids_of(true));
    if made.is_empty() {
        return Ok(Pasted { design: d.clone(), change: brought.told(ChangeEvent::nothing().with_notes(notes)), carried: carried.carried, brought: brought.clone(), sheets, copied });
    }
    let taken: Vec<(u32, Arc<Part>)> = {
        let mut t: Vec<_> = updated.iter().filter_map(|id| Some((d.parts.place_of(*id)?, made.get(id)?.clone()))).collect();
        t.sort_unstable_by_key(|x| x.0);
        t
    };
    let new: Vec<Arc<Part>> = added.iter().filter_map(|id| made.get(id).cloned()).collect();
    let kept = if taken.is_empty() { d.clone() } else { d.with_parts(d.parts.with_replaced(&taken)) };
    let design = if new.is_empty() { kept } else { with_added(&kept, &new) };
    let mut all_notes = carried.notes.clone();
    all_notes.extend(clamp_notes(&carried.palette, every_face(made.values()))?);
    all_notes.extend(notes);
    if carried.added > 0 {
        // The palette is in the design's header, which only a design change covers; so the parts added, which a parts change
        // would list, are named in the notes.
        if !added.is_empty() {
            let one = added.len() == 1;
            all_notes.push(format!("{} {} {} added", if one { "part" } else { "parts" }, list_text(&id_texts(&added)), if one { "was" } else { "were" }));
        }
        let change = ChangeEvent::design(PartIds { added, removed: vec![], changed: updated }).with_notes(all_notes);
        return Ok(Pasted { design: carried.put(&design)?, change: brought.told(change), carried: carried.carried, brought: brought.clone(), sheets, copied });
    }
    Ok(Pasted { design, change: brought.told(ChangeEvent::parts(added, vec![], updated).with_notes(all_notes)), carried: carried.carried, brought: brought.clone(), sheets, copied })
}
