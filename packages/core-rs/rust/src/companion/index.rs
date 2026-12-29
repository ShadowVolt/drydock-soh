// SPDX-License-Identifier: MIT
//! The companion file (companion/index.ts): what Drydock keeps next to a design that the .SoH file has no place for. Its text
//! is read and written in text.rs; the edits of it alone, and its stale entries, are in edits.rs.

use crate::companion::faces::FaceRecord;
use crate::companion::placed_props::MakeLocalTarget;
use crate::companion::{Companion, LiveSymmetry, ModPackRef, NewPartType, Rec, ReferencePlane, SavedProbe, Sketch, Text};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::model::args::Args;
use crate::model::change::ChangeEvent;
use crate::model::edit::{Cx, Made, Op, State};
use crate::planned::Makers;
use crate::vec3::Vec3;
use crate::wire::Value;
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    use CompanionEdit as C;
    makers.add("setStationSet", |a, _| Ok(Arc::new(C::read("setStationSet", a)?)));
    makers.add("saveProbe", |a, _| Ok(Arc::new(C::read("saveProbe", a)?)));
    makers.add("deleteProbe", |a, _| Ok(Arc::new(C::read("deleteProbe", a)?)));
    makers.add("dropStaleEntries", |a, _| Ok(Arc::new(C::read("dropStaleEntries", a)?)));
    makers.add("setReference", |a, _| Ok(Arc::new(C::read("setReference", a)?)));
    makers.add("setReferences", |a, _| Ok(Arc::new(C::read("setReferences", a)?)));
    makers.add("removeReference", |a, _| Ok(Arc::new(C::read("removeReference", a)?)));
    makers.add("setLiveSymmetry", |a, _| Ok(Arc::new(C::read("setLiveSymmetry", a)?)));
    makers.add("unlinkPart", |a, _| Ok(Arc::new(C::read("unlinkPart", a)?)));
    makers.add("setSketch", |a, _| Ok(Arc::new(C::read("setSketch", a)?)));
    makers.add("setSketches", |a, _| Ok(Arc::new(C::read("setSketches", a)?)));
    makers.add("removeSketch", |a, _| Ok(Arc::new(C::read("removeSketch", a)?)));
    makers.add("setPartName", |a, _| Ok(Arc::new(C::read("setPartName", a)?)));
    makers.add("hideFaces", |a, _| Ok(Arc::new(C::read("hideFaces", a)?)));
    makers.add("showFaces", |a, _| Ok(Arc::new(C::read("showFaces", a)?)));
    makers.add("makeProp", |a, _| Ok(Arc::new(C::read("makeProp", a)?)));
    makers.add("updateProp", |a, _| Ok(Arc::new(C::read("updateProp", a)?)));
    makers.add("dissolveProp", |a, _| Ok(Arc::new(C::read("dissolveProp", a)?)));
    makers.add("makePropLocal", |a, _| Ok(Arc::new(C::read("makePropLocal", a)?)));
    makers.add("relocateLibrary", |a, _| Ok(Arc::new(C::read("relocateLibrary", a)?)));
    makers.add("setQuality", |a, _| Ok(Arc::new(C::read("setQuality", a)?)));
    makers.add("setNewPartType", |a, _| Ok(Arc::new(C::read("setNewPartType", a)?)));
    makers.add("setGuideStep", |a, _| Ok(Arc::new(C::read("setGuideStep", a)?)));
    makers.add("setIgnored", |a, _| Ok(Arc::new(C::read("setIgnored", a)?)));
    makers.add("setSystemMarkers", |a, _| Ok(Arc::new(C::read("setSystemMarkers", a)?)));
    makers.add("setModPacks", |a, _| Ok(Arc::new(C::read("setModPacks", a)?)));
    makers.add("putBackNotes", |a, _| Ok(Arc::new(C::read("putBackNotes", a)?)));
}

/// An entry whose parts the design no longer holds.
#[derive(Clone)]
pub struct StaleEntry {
    pub where_: StaleEntryWhere,
    /// The entry's key: a part id, a probe's name, a linked group's key, a sketch's id, a prop's key, or a placed prop's key.
    pub key: Text,
    /// The part ids the design no longer holds; none for a sketch, which names a picture (its text says which).
    pub missing: Vec<PartId>,
    pub text: String,
}

named! {
    /// An entry whose parts the design no longer holds.
    pub enum StaleEntryWhere {
        StationSets = "stationSets",
        Probes = "probes",
        Symmetry = "symmetry",
        Links = "links",
        Sketches = "sketches",
        Names = "names",
        HiddenFaces = "hiddenFaces",
        Doors = "doors",
        Library = "library",
        Props = "props",
        Surface = "surface",
        Rooms = "rooms",
        Groups = "groups",
        Folding = "folding",
        Drawings = "drawings",
    }
}

#[derive(Clone, Default)]
pub struct ReadCompanionO {
    pub unsaved: Option<bool>,
    pub check: Option<bool>,
}

#[derive(Clone)]
pub struct ReadCompanionResult {
    pub companion: Arc<Companion>,
    pub readable: bool,
    pub warnings: Vec<String>,
    /// The joined faces the text has, for whoever has the design at hand (inside.rs): they are no part of the companion.
    pub faces: Option<FaceRecord>,
}

named! {
    /// What a recovery copy can leave out of its companion: a part kept as read because it couldn't be used, or layers past what a copy holds.
    pub enum RecoveryLeftOut {
        Textures = "textures",
        Props = "props",
        Library = "library",
        Layers = "layers",
    }
}

/// How writeCompanion writes; see there.
#[derive(Clone)]
pub struct WriteCompanionOptions {
    pub unsaved: bool,
    pub recovery: bool,
    /// A recovery copy's paint layers: the files whose pixels go in it, as those on disk don't hold them yet.
    pub layers: Option<Vec<String>>,
    /// Filled with a line for each thing left out of a recovery copy, and with what it was.
    pub warnings: Option<Vec<String>>,
    pub left_out: Option<Vec<RecoveryLeftOut>>,
}

/// A station set's change: the part ids to add to the set and to take out of it.
#[derive(Clone, Default)]
pub struct StationSetChange {
    pub add: Option<Vec<PartId>>,
    pub remove: Option<Vec<PartId>>,
}

/// Why `file` isn't a picture path a companion keeps, or null when it is one: text, relative to the design's folder, names joined by '/', none of them empty, '.' or '..', and no '\\' or ':' (no drive).
pub fn reference_file_problem(file: &Value) -> Option<String> {
    crate::companion::text::reference_file_problem(Some(file))
}

/// Why `v` isn't a ReferencePlane (its `extra` aside), or null when it is one.
pub fn reference_plane_problem(v: &Value) -> Option<String> {
    crate::companion::text::read_plane(v).err()
}

/// Why `v` isn't a LiveSymmetry, or null when it is one: exactly { axis, at, keep }.
pub fn live_symmetry_problem(v: &Value) -> Option<String> {
    crate::companion::text::read_symmetry(v).err()
}

/// Reads a companion's text: never throws.
pub fn read_companion(text: &str, o: &ReadCompanionO) -> ReadCompanionResult {
    crate::companion::text::read(text, o)
}

/// The companion as file text: keys sorted, two-space indent, a newline at the end.
pub fn write_companion(c: &Arc<Companion>, o: Option<&mut WriteCompanionOptions>) -> String {
    crate::companion::text::write(c, o)
}

/// JSON as the companion file has it: short lists on one line.
pub fn companion_json(v: &Value, pad: &str) -> String {
    let mut out = String::new();
    crate::companion::text::json(v, pad, None, &mut out);
    out
}

/// The entries that name a part the design doesn't hold, in the order stationSets, probes, symmetry, links (keys in numeric order, probes as listed, linked groups by key), then the sketches on a reference ...
pub fn stale_entries(d: &Arc<Design>, c: &Arc<Companion>) -> Result<Vec<StaleEntry>, SohError> {
    super::edits::stale(d, c)
}

/// Those of `stale_entries` in the station sets alone, for a report of these: the others look through the faces of every
/// part that has a mark.
pub fn stale_station_entries(d: &Arc<Design>, c: &Arc<Companion>) -> Result<Vec<StaleEntry>, SohError> {
    let only = Companion { station_sets: c.station_sets.clone(), ..(*super::empty_companion()).clone() };
    stale_entries(d, &Arc::new(only))
}

/// The companion file's path for a design file's: a final .SoH (any case) becomes .drydock.json, else .drydock.json is added.
pub fn companion_path_of(design_path: &str) -> String {
    let at = design_path.len().wrapping_sub(4);
    let stem = design_path.get(at..).filter(|e| e.eq_ignore_ascii_case(".soh")).map_or(design_path, |_| &design_path[..at]);
    format!("{stem}.drydock.json")
}

/// An edit of the companion alone. `run` answers each with `apply_companion_edit`; a new one is a variant here, and the compiler then names each place that must know it.
#[derive(Clone)]
pub enum CompanionEdit {
    SetStationSet { station_id: PartId, change: Option<StationSetChange> },
    SaveProbe { probe: SavedProbe },
    DeleteProbe { name: Text },
    DropStaleEntries,
    SetReference { plane: ReferencePlane },
    SetReferences { planes: Vec<ReferencePlane> },
    RemoveReference { id: Text },
    SetLiveSymmetry { part: PartId, sym: Option<LiveSymmetry> },
    UnlinkPart { ids: Vec<PartId> },
    SetSketch { sketch: Sketch },
    SetSketches { sketches: Vec<Sketch> },
    RemoveSketch { id: Text },
    SetPartName { id: PartId, name: Option<Text> },
    HideFaces { part: PartId, faces: Vec<Vec<Vec3>> },
    ShowFaces { part: PartId },
    MakeProp { name: Text, ids: Vec<PartId> },
    UpdateProp { key: Text, name: Text, ids: Vec<PartId>, keep: Vec<PartId> },
    DissolveProp { key: Text },
    MakePropLocal { targets: Vec<MakeLocalTarget> },
    RelocateLibrary { key: Text, path: Text, id: Text },
    SetQuality { quality: f64 },
    SetNewPartType { ty: NewPartType },
    SetGuideStep { step: Text, done: bool },
    SetIgnored { marks: Vec<super::ignored::IgnoreMark>, on: bool },
    SetSystemMarkers { markers: Option<Rec<Vec3>> },
    SetModPacks { packs: Option<Vec<ModPackRef>> },
    /// The companion of an earlier save, by its text, given back to a ship that lost it (inside.rs). The one that may give the design anew.
    PutBackNotes { text: String },
}

impl CompanionEdit {
    /// Its name in the op table.
    pub fn op(&self) -> &'static str {
        match self {
            CompanionEdit::SetStationSet { .. } => "setStationSet",
            CompanionEdit::SaveProbe { .. } => "saveProbe",
            CompanionEdit::DeleteProbe { .. } => "deleteProbe",
            CompanionEdit::DropStaleEntries => "dropStaleEntries",
            CompanionEdit::SetReference { .. } => "setReference",
            CompanionEdit::SetReferences { .. } => "setReferences",
            CompanionEdit::RemoveReference { .. } => "removeReference",
            CompanionEdit::SetLiveSymmetry { .. } => "setLiveSymmetry",
            CompanionEdit::UnlinkPart { .. } => "unlinkPart",
            CompanionEdit::SetSketch { .. } => "setSketch",
            CompanionEdit::SetSketches { .. } => "setSketches",
            CompanionEdit::RemoveSketch { .. } => "removeSketch",
            CompanionEdit::SetPartName { .. } => "setPartName",
            CompanionEdit::HideFaces { .. } => "hideFaces",
            CompanionEdit::ShowFaces { .. } => "showFaces",
            CompanionEdit::MakeProp { .. } => "makeProp",
            CompanionEdit::UpdateProp { .. } => "updateProp",
            CompanionEdit::DissolveProp { .. } => "dissolveProp",
            CompanionEdit::MakePropLocal { .. } => "makePropLocal",
            CompanionEdit::RelocateLibrary { .. } => "relocateLibrary",
            CompanionEdit::SetQuality { .. } => "setQuality",
            CompanionEdit::SetNewPartType { .. } => "setNewPartType",
            CompanionEdit::SetGuideStep { .. } => "setGuideStep",
            CompanionEdit::SetIgnored { .. } => "setIgnored",
            CompanionEdit::SetSystemMarkers { .. } => "setSystemMarkers",
            CompanionEdit::SetModPacks { .. } => "setModPacks",
            CompanionEdit::PutBackNotes { .. } => "putBackNotes",
        }
    }

    /// The edit of the arguments a caller gave, refused in the words of the api's COMPANION_CHECKS.
    pub fn read(op: &str, a: &mut Args) -> Result<CompanionEdit, SohError> {
        super::edits::read(op, a)
    }
}

impl Op for CompanionEdit {
    fn label(&self) -> String {
        super::edits::label(self, None)
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let (c, d) = (before.companion(), before.design());
        if let CompanionEdit::PutBackNotes { text } = self {
            let back = super::inside::put_back(d, text)?;
            let told = ChangeEvent::companion(vec![]).with_notes(back.notes);
            return Ok(Made::new(back.design, told).recording(move |_, _| Ok(back.companion)));
        }
        if let CompanionEdit::SetSystemMarkers { markers } = self {
            return super::edits::run_set_system_markers(before, markers);
        }
        // Nothing was removed, so the companion the record is given is the one before the edit.
        let (after, notes) = super::edits::apply(c, d, self)?;
        let told = ChangeEvent::companion(vec![]).with_notes(notes);
        Ok(Made::new(d.clone(), told).recording(move |_, _| Ok(after)).named(super::edits::label(self, Some(c))))
    }
}

/// The companion after one of its edits. It gives back the one it was given when nothing changes.
pub fn apply_companion_edit(c: &Arc<Companion>, d: &Arc<Design>, edit: &CompanionEdit) -> Result<Arc<Companion>, SohError> {
    Ok(super::edits::apply(c, d, edit)?.0)
}

/// What the user is told with a companion edit.
pub fn companion_edit_notes(c: &Arc<Companion>, d: &Arc<Design>, edit: &CompanionEdit) -> Result<Vec<String>, SohError> {
    Ok(super::edits::apply(c, d, edit)?.1)
}

/// The undo step's name, from the companion the edit goes onto: a sketch's says what happened.
pub fn companion_edit_label(edit: &CompanionEdit, before: Option<&Arc<Companion>>) -> String {
    super::edits::label(edit, before)
}
