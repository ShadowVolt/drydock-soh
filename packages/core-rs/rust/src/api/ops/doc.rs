// SPDX-License-Identifier: MIT
//! A document kept between calls (model/document.rs over a handle): opening it, its edits and its history.
//! `core/src/host/check-host.ts` and `core/src/model/document.ts` are what the answers are compared with.

use super::mirror::{sent, whole_rasters};
use super::{ops, Kept, On};
use crate::api::composed::load_design;
use crate::api::edits_in::{read_edit, read_edits};
use crate::api::hand_edits::edits_arg;
use crate::api::live_mirror::{follow, Followed};
use crate::api::plain_in::{field, flag, int, map, opt, wrong, Res};
use crate::api::plain_out::{event, plain, plain_names, record, Plain};
use crate::companion::rec::{Rec, Text};
use crate::companion::index::ReadCompanionO;
use crate::companion::surface::misplaced_notes;
use crate::companion::surface_paint::RenameLayerFilesFiles;
use crate::companion::inside::take_in;
use crate::companion::{empty_companion, Companion, MeshRef, Raster, SurfaceEntry};
use crate::boundary::{within_stop, Bound};
use crate::build::systems_edits::SettleHullVolume;
use crate::format::binary::Bytes;
use crate::format::parts::{PartId, StateId};
use crate::format::view::{object, or_undef};
use crate::handles::{self, Held, Mark};
use crate::js::map::{JsMap, JsSet};
use crate::model::change::{ChangeEvent, ChangeRecord, How, Who};
use crate::model::document::{CameWith, DesignDocument, Moved};
use crate::model::edit::{with_budget, Budget, Command, Cx, Edit, State};
use crate::model::history::Limits;
use crate::model::layer_files::{SavedPixelsO, SavedSource};
use crate::model::op_table::{find, Side};
use crate::ops::Ops;
use crate::texture::paint::commit::{committed_sheets, CommitSheets};
use crate::texture::paint::raster::PixelDelta;
use crate::vec3::Vec3;
use crate::wire::{EditNamed, SohError, Value};
use std::collections::HashSet;
use std::sync::Arc;

pub fn register(ops: &mut Ops) {
    ops!(ops,
        "doc.open" => open,
        "doc.edit" => doc edit,
        "doc.amend" => doc amend,
        "doc.settle" => doc settle,
        "doc.undo" => doc undo,
        "doc.redo" => doc redo,
        "doc.takeBack" => doc take_back,
        "doc.history" => doc history,
        "doc.stateAt" => doc state_at,
        "doc.state" => doc state,
        "doc.cursor" => doc cursor,
        "doc.inPlace" => doc in_place,
        "doc.files" => doc files,
        "doc.tidy" => doc tidy,
    );
}

/// A file and its companion, or a state that is there already (`on`): one of the two.
pub struct OpenAsk {
    pub file: Option<Bytes>,
    pub on: Option<On>,
    /// The companion file's text; None for a design that has none. Not read with `on`.
    pub companion: Option<String>,
    /// The companion file beside the design couldn't be read, whatever `companion` holds (a page that opens such a design
    /// again gives its own). No text turns this off: nothing of the companion is ever given for the file.
    pub unreadable: bool,
    /// The text may hold unsaved images: a recovery copy, or the page's copy of a lost worker's own.
    pub trust_unsaved: bool,
    /// What the page held when the worker was lost.
    pub held: Option<HeldPaint>,
    pub limits: Option<LimitsAsk>,
}
/// The paint a page gives back: by layer file its whole pixels, the unsaved images as base64 PNGs, and the layer files
/// whose pixels are still those on disk.
pub struct HeldPaint {
    pub pixels: Rec<Arc<Raster>>,
    pub images: Rec<String>,
    pub on_disk: Vec<Text>,
}
/// model/history.rs Limits, those a host may set; the rest are its own.
pub struct LimitsAsk {
    pub steps: Option<u32>,
    pub geometry: Option<f64>,
    pub pixels: Option<f64>,
}
pub struct OpenOut {
    /// The document: the caller's to close.
    pub doc: Kept,
    pub state: StateOut,
    /// False when the companion's text couldn't be read: the document has an empty one, and a save leaves the file alone.
    pub readable: bool,
    pub warnings: Vec<String>,
    /// The joined faces that came apart, as another program changed the ship since: where Join Flat Faces is offered.
    pub faces_apart: Vec<FacesApart>,
}
/// `faces` of a mesh's joined faces weren't found again. `state` is None for a part without states.
pub struct FacesApart {
    pub part: PartId,
    pub state: Option<StateId>,
    pub faces: u32,
}
impl FacesApart {
    pub fn of(all: &[(MeshRef, u32)]) -> Vec<FacesApart> {
        all.iter().map(|(on, n)| FacesApart { part: on.part, state: on.state, faces: *n }).collect()
    }
}
/// A state as its two halves, each a new handle, with its mark.
pub struct StateOut {
    pub design: Arc<crate::format::design::Design>,
    pub companion: Arc<Companion>,
    pub mark: Mark,
}

/// Edits as one step. `follow`: live symmetry, linked copies and picks on the far half are followed as a hand edit's are
/// (api/live_mirror.rs, then api/hand_edits.rs); false runs exactly what is given.
pub struct EditAsk {
    /// Each `{ op, args }`, as the api's builders make them.
    pub edits: Vec<Value>,
    /// A companion edit `{ op, args }` in the same step, after the edits.
    pub companion: Option<Value>,
    /// The step's name in the history; None for the edit's own (one edit, or the companion edit alone).
    pub label: Option<String>,
    pub who: Who,
    pub follow: bool,
    /// One edit alone is a list too: refused by its number and its name, as several are. Without it, in its own words.
    pub listed: Option<bool>,
    /// Give `sent`, for the other copies of the state.
    pub send: bool,
}
pub struct MoveAsk {
    pub send: bool,
}
pub enum Settling {
    /// Every sheet out of date with its layers drawn again, or those of these textures.
    CommitSheets(Option<Vec<Text>>),
    HullVolume,
}
pub struct SettleAsk {
    pub what: Settling,
    pub who: Who,
    pub send: bool,
}
pub struct SettleOut {
    /// None when nothing was to be settled.
    pub answer: Option<Answer>,
    pub sheets: SheetNotes,
}
/// What a commit has to say: on the sheets just drawn, and the textures whose last sheet stays.
#[derive(Default)]
pub struct SheetNotes {
    pub notes: Vec<String>,
    pub uncommitted: Vec<Uncommitted>,
}
pub struct Uncommitted {
    pub texture: Text,
    pub name: Text,
    pub why: String,
}

/// What a document says of a change to it. Without one (`changed` false) there is no step, and `event` still has the notes.
pub struct Answer {
    pub changed: bool,
    pub record: ChangeRecord,
    /// The change in the old form, for the readers still to be moved to the record.
    pub event: Arc<ChangeEvent>,
    /// The state shown now.
    pub mark: Mark,
    /// The marks of the history's states that a settle or a change in place put others in the place of: before, and now.
    pub became: Vec<(Mark, Mark)>,
    /// The labels of what undo and redo would do now.
    pub undo: Option<Arc<str>>,
    pub redo: Option<Arc<str>>,
    /// When asked for (`send`), and something changed. None all the same when memory has no room for it: the other copies
    /// load the whole again.
    pub sent: Option<Sent>,
    pub keep: Keep,
    /// What live symmetry did, of an edit or an amend that was asked to follow; left out for every other move.
    pub followed: Option<Followed>,
}

/// What a host keeps of a call to make the document again after a crash: the module, and every handle, is gone then. It
/// keeps the file, the companion's text and the `doc.open` it began with, and after them, in order, each ask whose answer
/// says so. The asks since then lead to the same states in a new instance.
/// - An ask is written down before the call, so the one that crashed is there; one that was refused, or answers null, goes.
/// - `doc.tidy` is kept when it `dropped` states: how far undo goes depends on it. `doc.cursor` is kept when it `moved`.
/// - Marks, handles and `Rev`s are of the instance that is gone: never replay one.
#[derive(Default)]
pub struct Keep {
    /// Whether the ask did anything. False: leave it out.
    pub ask: bool,
    /// Where in the ask a design or a companion stood by its handle ("edits[2].args[0].design"): keep what it holds (the
    /// design's file, the companion's text) in that place, as the handle dies with the module.
    pub whole: Vec<String>,
}

/// What another copy of the state needs to follow a change: `mirror.patch` takes it as it is, and the page reads the
/// sections. Nothing in it is a handle, so it crosses between threads.
#[derive(Default)]
pub struct Sent {
    /// The design's patch as bytes (mirror.rs); None when the design is the same.
    pub patch: Option<Bytes>,
    pub sections: Vec<Section>,
    /// The paint tiles that changed, by layer file.
    pub pixels: Vec<PixelDelta>,
    /// The unsaved images made (base64 PNG) or dropped (null), by file.
    pub images: Rec<Option<Arc<str>>>,
}
/// A section of the companion as it is now, `value` Undef when it is gone. `key` is a `CompanionKey`'s name, or `cursor`,
/// `other` or `unused`; `faces`, which only `mirror.load` takes, is of the design (mirror.rs). The surface's value leaves out `pixels` and `unsaved`, which `Sent` has beside it.
pub struct Section {
    pub key: String,
    pub value: Value,
}

pub struct HistoryOut {
    /// Oldest first.
    pub steps: Vec<HistoryStep>,
    /// How many of them are in the state shown.
    pub at: u32,
    /// Every state's mark, one more than the steps, oldest first.
    pub marks: Vec<Mark>,
}
pub struct HistoryStep {
    pub label: Arc<str>,
    pub who: Who,
}
pub struct StateAtAsk {
    pub index: u32,
}
/// `at` None only asks.
pub struct CursorAsk {
    pub at: Option<Vec3>,
}
pub struct CursorOut {
    pub at: Vec3,
    pub moved: bool,
}

plain_names!(InPlaceKind);
named! {
    /// A change in every state of the history, with no step.
    pub enum InPlaceKind {
        RenameReferences = "renameReferences",
        RenameLibraryPaths = "renameLibraryPaths",
        DropSavedSources = "dropSavedSources",
        LoadPixels = "loadPixels",
        SavedPixels = "savedPixels",
    }
}
/// One of the document's changes in place, with the fields that kind takes; the others are left out. A save makes all of
/// its own in one call (save.rs `done`).
pub struct InPlaceAsk {
    pub kind: InPlaceKind,
    /// renameReferences, renameLibraryPaths: old names to new ones.
    pub renamed: Option<Rec<String>>,
    /// dropSavedSources: by unsaved image `{ file, png }`, the file it is in now and the base64 PNG written there.
    pub saved: Option<Value>,
    /// loadPixels, savedPixels (`wrote`): pixels by layer file.
    pub pixels: Option<Rec<Arc<Raster>>>,
    /// loadPixels: the files' hashes.
    pub hashes: Option<Rec<Text>>,
    /// savedPixels: by layer file `{ file, sha256? }`, its name now and its hash.
    pub files: Option<Value>,
    pub moved: Option<bool>,
    pub sources: Option<Rec<String>>,
    pub send: bool,
}
/// What the document knows of its files (model/layer_files.rs).
pub struct FilesOut {
    pub layers: Vec<LayerStateOut>,
    pub off_record: Vec<Text>,
    /// The names any state of the history has.
    pub layer_files: Vec<Text>,
    pub source_files: Vec<Text>,
    pub library_paths: Vec<Text>,
}
pub struct LayerStateOut {
    pub file: Text,
    pub sha256: Option<Text>,
    pub loaded: bool,
    pub changed: bool,
}
/// One piece of the work edits leave for later. The host calls it when its queue is empty, while `more`.
pub struct TidyOut {
    /// How many of the oldest states went.
    pub dropped: u32,
    pub more: bool,
}
/// An ask that names only its document.
pub struct Only {}

plain! {
    OpenAsk { file, on, companion, unreadable, trust_unsaved, held, limits }
    HeldPaint { pixels, images, on_disk }
    LimitsAsk { steps, geometry, pixels }
    OpenOut { doc, state, readable, warnings, faces_apart }
    FacesApart { part, state, faces }
    EditAsk { edits, companion, label, who, follow, listed[?], send }
    MoveAsk { send }
    SettleOut { answer, sheets }
    SheetNotes { notes, uncommitted }
    Uncommitted { texture, name, why }
    Keep { ask, whole }
    Sent { patch, sections, pixels, images }
    Section { key, value }
    HistoryOut { steps, at, marks }
    HistoryStep { label, who }
    StateAtAsk { index }
    CursorAsk { at }
    CursorOut { at, moved }
    InPlaceAsk { kind, renamed, saved, pixels, hashes, files, moved, sources, send }
    FilesOut { layers, off_record, layer_files, source_files, library_paths }
    LayerStateOut { file, sha256, loaded, changed }
    TidyOut { dropped, more }
    StateOut { design, companion, mark }
}
impl Plain for Only {
    fn out(&self) -> Value {
        Value::Undef
    }
    fn read(_: &Value) -> Res<Only> {
        Ok(Only {})
    }
}
impl Plain for SettleAsk {
    fn out(&self) -> Value {
        Value::Undef
    }
    fn read(v: &Value) -> Res<SettleAsk> {
        let m = map(v)?;
        let what = match field(m, "what") {
            Value::Str(s) if s == "commitSheets" => Settling::CommitSheets(opt(field(m, "only"), Plain::read)?),
            Value::Str(s) if s == "settleHullVolume" => Settling::HullVolume,
            _ => return wrong("what a settle does"),
        };
        Ok(SettleAsk { what, who: int(field(m, "who")).map(Who)?, send: flag(field(m, "send"))? })
    }
}
impl Plain for Answer {
    fn out(&self) -> Value {
        object([
            ("changed", self.changed.out()),
            ("record", record(&self.record)),
            ("event", event(&self.event)),
            ("mark", self.mark.out()),
            ("became", self.became.out()),
            ("undo", self.undo.out()),
            ("redo", self.redo.out()),
            ("sent", or_undef(self.sent.as_ref(), Plain::out)),
            ("keep", self.keep.out()),
            ("followed", or_undef(self.followed.as_ref(), Plain::out)),
        ])
    }
    fn read(_: &Value) -> Res<Answer> {
        wrong("anything Rust reads")
    }
}
impl Plain for (Mark, Mark) {
    fn out(&self) -> Value {
        Value::List(vec![self.0.out(), self.1.out()])
    }
    fn read(_: &Value) -> Res<Self> {
        wrong("anything Rust reads")
    }
}
impl Plain for Rec<Option<Arc<str>>> {
    fn out(&self) -> Value {
        let mut m = crate::js::json::Map::new();
        for (k, v) in self.iter() {
            m.insert_key(k.clone(), v.out());
        }
        Value::Obj(m)
    }
    fn read(v: &Value) -> Res<Self> {
        let mut out = Rec::new();
        for (k, v) in map(v)?.iter() {
            out.insert(k.clone(), Plain::read(v)?);
        }
        Ok(out)
    }
}

impl StateOut {
    pub fn of(s: &State) -> StateOut {
        StateOut { design: s.design().clone(), companion: s.companion().clone(), mark: Mark::of(s) }
    }
}

// ------------------------------------------------------------------ the ops

/// A file, or a state that is there, as a document. Refused, no document and no handle is left.
pub fn open(a: OpenAsk) -> Result<OpenOut, SohError> {
    let _stop = Bound::stop();
    if let Some(h) = &a.held {
        whole_rasters(&h.pixels)?;
    }
    let (mut warnings, mut came_with, mut faces_apart) = (vec![], CameWith::NoCompanion, vec![]);
    let (design, companion) = match (a.file, a.on) {
        (Some(file), None) => {
            let mut design = load_design(&file)?;
            let companion = a.companion.map(|t| {
                let r = take_in(&design, &t, &ReadCompanionO { unsaved: Some(a.trust_unsaved), check: None });
                warnings = r.warnings;
                came_with = if r.readable { CameWith::Companion } else { CameWith::Unreadable };
                design = r.design;
                faces_apart = FacesApart::of(&r.apart);
                r.companion
            });
            (design, companion)
        }
        (None, Some(On(s))) => {
            if !Arc::ptr_eq(s.companion(), &empty_companion()) {
                came_with = CameWith::Companion;
            }
            (s.design().clone(), Some(s.companion().clone()))
        }
        _ => return Err(SohError::arg("doc.open takes a file or a state (on), one of the two")),
    };
    // The paint a page kept goes in the place of what the text had.
    let companion = match (companion, &a.held) {
        (Some(c), Some(h)) if c.surface.is_some() => {
            let surface = c.surface.as_ref().map(|s| {
                let images: Rec<Arc<str>> = h.images.iter().map(|(f, png)| (f.clone(), png.as_str().into())).collect();
                let unsaved = (!images.is_empty()).then(|| Arc::new(images));
                Arc::new(SurfaceEntry { unsaved, pixels: (!h.pixels.is_empty()).then(|| Arc::new(h.pixels.clone())), ..(**s).clone() })
            });
            Some(Arc::new(Companion { surface, ..(*c).clone() }))
        }
        (c, _) => c,
    };
    let limits = a.limits.map_or_else(Limits::default, |l| {
        let or = Limits::default();
        Limits { steps: l.steps.map_or(or.steps, |n| n as usize), geometry: l.geometry.map_or(or.geometry, |n| n as u64), pixels: l.pixels.map_or(or.pixels, |n| n as u64), ..or }
    });
    let mut d = DesignDocument::with_limits(design, companion, limits)?;
    d.came_with = if a.unreadable { CameWith::Unreadable } else { came_with };
    let readable = d.came_with != CameWith::Unreadable;
    warnings.extend(misplaced_notes(d.design(), d.companion())?);
    if let Some(h) = &a.held {
        // The files that still hold these pixels are known by the hashes the companion records.
        let same = d.layer_states().into_iter().filter(|l| l.loaded && h.on_disk.contains(&l.file));
        let files = same.filter_map(|l| Some((l.file.clone(), RenameLayerFilesFiles { file: l.file, sha256: Some(l.sha256?) }))).collect();
        d.saved_pixels(&files, &SavedPixelsO::default())?;
    }
    within_stop()?;
    let state = StateOut::of(d.state());
    Ok(OpenOut { doc: Kept(handles::hold(Held::Doc(Box::new(d)))?), state, readable, warnings, faces_apart })
}

const UNREADABLE: &str = "the companion file couldn't be read when the design was opened, so station sets and probes can't be changed: fix or remove the file and open the design again";

pub(crate) fn readable(d: &DesignDocument) -> Result<(), SohError> {
    if d.came_with == CameWith::Unreadable { Err(SohError::new(UNREADABLE)) } else { Ok(()) }
}

/// Before an op that may make the design bigger. The history first gives back what it can: that is work it owes anyway, and
/// no state changes by it.
fn room_to_grow(d: &mut DesignDocument) -> Result<(), SohError> {
    if within_stop().is_err() {
        while d.tidy().more {}
    }
    within_stop()
}

/// The edits of an ask as the one command that runs them on `s`. One alone runs as itself, so its refusal is its own words;
/// several, none, or one that is `listed`, are a list. A companion edit alone is a step of its own. With it, what following did (`follows`).
pub(super) fn command(s: &State, edits: Vec<Value>, companion: Option<Value>, label: Option<String>, follows: bool, listed: bool) -> Result<(Command, Option<Followed>), SohError> {
    let then = companion.map(|e| read_edit(&e, Side::Companion, &mut Budget::default())).transpose()?;
    let (edits, did) = match follows {
        true if edits.is_empty() => (edits, Some(Followed::default())),
        true => follow(s.design(), s.companion(), edits_arg("handEdits", Value::List(edits))?).map(|(e, did)| (e, Some(did)))?,
        false => (edits, None),
    };
    let cmd = match (edits.len(), then) {
        (0, Some(e)) => {
            let cmd = Command::one(e);
            let cmd = match label.filter(|l| !l.is_empty()) {
                Some(l) => cmd.named(l),
                None => cmd,
            };
            return Ok((cmd, did));
        }
        (1, then) if !listed => {
            let e = &edits[0];
            let side = match e {
                Value::Obj(m) => match m.get("op") {
                    Some(Value::Str(op)) => find(op).map_or(Side::Design, |r| r.side),
                    _ => Side::Design,
                },
                _ => Side::Design,
            };
            let cmd = Command::one(with_budget(|b| read_edit(e, side, b))?);
            (label.map_or(cmd.clone(), |l| cmd.named(l)), then)
        }
        (_, then) => (Command::list(with_budget(|b| read_edits(&edits, b))?, label.unwrap_or_default())?, then),
    };
    let cmd = match cmd {
        (cmd, Some(e)) => cmd.then(e),
        (cmd, None) => cmd,
    };
    Ok((cmd, did))
}

/// Of an ask with one edit and nothing after it, that edit's name in a refusal: `Some(None)` for one with no name.
pub(super) fn alone(edits: &[Value], companion: Option<&Value>) -> Option<Option<String>> {
    let ([e], None) = (edits, companion) else { return None };
    Some(match e {
        Value::Obj(m) => match m.get("op") {
            Some(Value::Str(op)) => Some(op.clone()),
            _ => None,
        },
        _ => None,
    })
}
/// A refusal with the number and name of the edit that was `alone` in its ask. Its words stay the edit's own.
pub(super) fn of_alone(alone: Option<Option<String>>, e: SohError) -> SohError {
    match alone {
        Some(op) if e.edit.is_none() && e.kind == "SohError" => SohError { edit: Some(Box::new(EditNamed { number: 1, op, reason: e.message.clone() })), ..e },
        _ => e,
    }
}

/// Where in an ask's edits something stands by its handle, as "edits[2].args[0].design".
fn by_handle_in(v: &Value, at: &str, out: &mut Vec<String>) {
    match v {
        Value::Handle(_) => out.push(at.to_owned()),
        Value::List(l) => l.iter().enumerate().for_each(|(i, x)| by_handle_in(x, &format!("{at}[{i}]"), out)),
        Value::Obj(m) => m.iter().for_each(|(k, x)| by_handle_in(x, &format!("{at}.{k}"), out)),
        _ => {}
    }
}
fn handles_of(a: &EditAsk) -> Vec<String> {
    let mut out = vec![];
    a.edits.iter().enumerate().for_each(|(i, e)| by_handle_in(e, &format!("edits[{i}]"), &mut out));
    a.companion.iter().for_each(|e| by_handle_in(e, "companion", &mut out));
    out
}

/// The one way a step is made: read the edits, follow, run them, push the step. A list of none with no companion edit is
/// refused as `Command::list` refuses it: without a label. With one it does nothing. Refused, the document is as it was.
pub fn edit(d: &mut DesignDocument, a: EditAsk) -> Result<Answer, SohError> {
    if a.companion.is_some() {
        readable(d)?;
    }
    room_to_grow(d)?;
    let _stop = Bound::stop();
    let by_handle = handles_of(&a);
    let alone = alone(&a.edits, a.companion.as_ref());
    let run = || {
        let (cmd, did) = command(d.state(), a.edits, a.companion, a.label, a.follow, a.listed == Some(true))?;
        Ok((d.apply(&cmd, a.who, &mut Cx::default())?, did))
    };
    let (moved, did) = run().map_err(|e| of_alone(alone, e))?;
    let mut out = answer(d, &moved, None, a.send)?;
    out.keep.whole = by_handle;
    out.followed = did;
    Ok(out)
}

/// The last step made again with these edits, in its place; follow looks at the state before that step, on which they run.
/// Refused when there is no step to amend. `changed` is false when they lead to the very state shown: the step has their
/// label then, and nothing else is new.
pub fn amend(d: &mut DesignDocument, a: EditAsk) -> Result<Option<Answer>, SohError> {
    if a.edits.is_empty() && a.companion.is_none() {
        return Err(SohError::new("amend: edits must be a list of one or more edits, or none with a companion edit"));
    }
    if a.companion.is_some() {
        readable(d)?;
    }
    room_to_grow(d)?;
    let _stop = Bound::stop();
    let by_handle = handles_of(&a);
    let at = d.history_states().1;
    let base = at.checked_sub(1).and_then(|i| d.state_at(i)).unwrap_or_else(|| d.state().clone());
    let alone = alone(&a.edits, a.companion.as_ref());
    let run = || {
        let (cmd, did) = command(&base, a.edits, a.companion, a.label, a.follow, a.listed == Some(true))?;
        Ok((d.amend_last(&cmd, a.who, &mut Cx::default())?, did))
    };
    let (moved, did) = run().map_err(|e| of_alone(alone, e))?;
    let moved = moved.unwrap_or_else(|| still(d, How::Amend, a.who));
    let mut out = answer(d, &moved, None, a.send)?;
    // The step has a new label even where no state is new.
    out.keep = Keep { ask: true, whole: by_handle };
    out.followed = did;
    Ok(Some(out))
}

/// A move that left the state shown as it was.
fn still(d: &DesignDocument, how: How, who: Who) -> Moved {
    Moved { how, who, event: Arc::new(ChangeEvent::companion(vec![])), before: d.state().clone(), after: d.state().clone() }
}

/// Not held back by the stop: a save settles, and a design at the stop must still be saved.
pub fn settle(d: &mut DesignDocument, a: SettleAsk) -> Result<SettleOut, SohError> {
    let (cmd, sheets) = match a.what {
        Settling::CommitSheets(only) => {
            let only: Option<JsSet<Text>> = only.map(|l| l.into_iter().collect());
            let said = committed_sheets(d.design(), d.companion(), only.as_ref())?;
            let uncommitted = said.uncommitted.into_iter().map(|u| Uncommitted { texture: u.texture, name: u.name, why: u.why }).collect();
            (Edit::internal(Arc::new(CommitSheets { only })), SheetNotes { notes: said.notes, uncommitted })
        }
        Settling::HullVolume => (Edit::internal(Arc::new(SettleHullVolume)), SheetNotes::default()),
    };
    let were = marks(d);
    let moved = d.settle(&Command::one(cmd), a.who, &mut Cx::default())?;
    Ok(SettleOut { answer: moved.map(|m| answer(d, &m, Some(&were), a.send)).transpose()?, sheets })
}

/// None when there is nothing to undo.
pub fn undo(d: &mut DesignDocument, a: MoveAsk) -> Result<Option<Answer>, SohError> {
    d.undo().map(|m| answer(d, &m, None, a.send)).transpose()
}

pub fn redo(d: &mut DesignDocument, a: MoveAsk) -> Result<Option<Answer>, SohError> {
    d.redo().map(|m| answer(d, &m, None, a.send)).transpose()
}

/// The last step taken back as if never made: no redo for it, and the redo it cleared is back.
pub fn take_back(d: &mut DesignDocument, a: MoveAsk) -> Result<Option<Answer>, SohError> {
    d.take_back()?.map(|m| answer(d, &m, None, a.send)).transpose()
}

pub fn history(d: &mut DesignDocument, _: Only) -> Result<HistoryOut, SohError> {
    let (states, at) = d.history_states();
    let steps = states.iter().filter_map(|s| Some(HistoryStep { label: s.label.clone()?, who: s.who? })).collect();
    Ok(HistoryOut { steps, at: at as u32, marks: marks(d) })
}

/// The state at a place of `history().marks`; None past the last.
pub fn state_at(d: &mut DesignDocument, a: StateAtAsk) -> Result<Option<StateOut>, SohError> {
    Ok(d.state_at(a.index as usize).map(|s| StateOut::of(&s)))
}

pub fn state(d: &mut DesignDocument, _: Only) -> Result<StateOut, SohError> {
    Ok(StateOut::of(d.state()))
}

pub fn cursor(d: &mut DesignDocument, a: CursorAsk) -> Result<CursorOut, SohError> {
    let moved = a.at.map_or(Ok(false), |at| d.set_cursor(at))?;
    Ok(CursorOut { at: d.cursor(), moved })
}

/// `{ file, sha256? }` or `{ file, png }`, by name.
fn files_in<T>(v: &Value, each: impl Fn(&crate::js::json::Map) -> Res<T>) -> Res<Rec<T>> {
    map(v)?.iter().map(|(k, v)| Ok((k.clone(), each(map(v)?)?))).collect()
}

/// None when no state changed. `changed` is false when only states that aren't shown did: `became` has them.
pub fn in_place(d: &mut DesignDocument, a: InPlaceAsk) -> Result<Option<Answer>, SohError> {
    readable(d)?;
    let given = |what: &str| SohError::arg(format!("{}: give {what}", a.kind.name()));
    if let Some(p) = &a.pixels {
        whole_rasters(p)?;
    }
    let were = marks(d);
    let moved = match a.kind {
        InPlaceKind::RenameReferences => d.rename_reference_files(a.renamed.as_ref().ok_or_else(|| given("renamed"))?)?,
        InPlaceKind::RenameLibraryPaths => d.rename_library_paths(a.renamed.as_ref().ok_or_else(|| given("renamed"))?)?,
        InPlaceKind::DropSavedSources => {
            let saved = a.saved.as_ref().ok_or_else(|| given("saved"))?;
            d.drop_saved_sources(&files_in(saved, |m| Ok(SavedSource { file: Plain::read(field(m, "file"))?, png: Plain::read(field(m, "png"))? }))?)?
        }
        InPlaceKind::LoadPixels => {
            let (Some(pixels), Some(hashes)) = (&a.pixels, &a.hashes) else { return Err(given("pixels and hashes")) };
            d.load_pixels(pixels, hashes)?
        }
        InPlaceKind::SavedPixels => {
            let files = a.files.as_ref().ok_or_else(|| given("files"))?;
            let files = files_in(files, |m| Ok(RenameLayerFilesFiles { file: Plain::read(field(m, "file"))?, sha256: Plain::read(field(m, "sha256"))? }))?;
            let wrote: Option<JsMap<Text, Arc<Raster>>> = a.pixels.as_ref().map(|p| p.iter().map(|(f, r)| (f.clone(), r.clone())).collect());
            d.saved_pixels(&files, &SavedPixelsO { wrote: wrote.as_ref(), moved: a.moved == Some(true), sources: a.sources.as_ref() })?
        }
    };
    in_place_answer(d, moved, &were, a.send)
}

/// The answer of a change in place, for save.rs too: also where only states that aren't shown changed, which `moved` doesn't
/// tell. None when none did.
pub fn in_place_answer(d: &DesignDocument, moved: Option<Moved>, were: &[Mark], send: bool) -> Result<Option<Answer>, SohError> {
    if moved.is_none() && marks(d) == were {
        return Ok(None);
    }
    answer(d, &moved.unwrap_or_else(|| still(d, How::InPlace, Who::default())), Some(were), send).map(Some)
}

pub fn files(d: &mut DesignDocument, _: Only) -> Result<FilesOut, SohError> {
    let layers = d.layer_states().into_iter().map(|l| LayerStateOut { file: l.file, sha256: l.sha256, loaded: l.loaded, changed: l.changed }).collect();
    Ok(FilesOut { layers, off_record: d.layers_off_record(), layer_files: d.layer_files_in_history(), source_files: d.source_files_in_history(), library_paths: d.library_paths_in_history() })
}

pub fn tidy(d: &mut DesignDocument, _: Only) -> Result<TidyOut, SohError> {
    let t = d.tidy();
    Ok(TidyOut { dropped: t.dropped, more: t.more })
}

/// A move of the document as its answer: what every op above ends in, and save.rs and host/outside.rs too. `were`: the
/// marks of the history's states before it, for a settle or a change in place, which `became` is made from.
///
/// The change is made by now, so nothing here refuses it: when there is no room for what the other copies need, `sent` is
/// None though it was asked for, and they load the whole again.
pub fn answer(d: &DesignDocument, moved: &Moved, were: Option<&[Mark]>, send: bool) -> Result<Answer, SohError> {
    let changed = moved.changed();
    let mut became: Vec<(Mark, Mark)> = vec![];
    if let Some(were) = were {
        // Neither move adds or takes a state, so each is where it was. One the history holds twice is told once.
        let mut told = HashSet::new();
        became.extend(were.iter().copied().zip(marks(d)).filter(|(a, b)| a != b && told.insert(*a)));
    }
    Ok(Answer {
        changed,
        record: moved.record(),
        event: moved.event.clone(),
        mark: Mark::of(d.state()),
        undo: d.undo_label().cloned(),
        redo: d.redo_label().cloned(),
        sent: if send && changed { sent(&moved.before, &moved.after).ok() } else { None },
        keep: Keep { ask: changed || !became.is_empty(), whole: vec![] },
        became,
        followed: None,
    })
}

/// The marks of the history's states, oldest first.
pub fn marks(d: &DesignDocument) -> Vec<Mark> {
    d.history_states().0.iter().map(|s| Mark { design: s.design, companion: handles::companion_rev(&s.companion) }).collect()
}
