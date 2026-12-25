// SPDX-License-Identifier: MIT
//! A save as one thing in three calls, and the files a host reads for a document.
//!
//! 1. `save.begin` settles what a save settles (the sheets committed, the hull volume stored; no step, redo kept), and
//!    gives the bytes, the companion's text and every file to write. It is refused whole or done whole.
//! 2. The host writes the pictures, layers and images, then asks `save.text` for the companion's text with the names and
//!    hashes they got, and writes the design and that text. Main no longer edits the text itself.
//! 3. `save.done` says what was written: every state of the history takes the new names, hashes and pixels in one change in
//!    place, all or none of it. A write that failed says `save.drop`: the settling stays, as a design's own, and nothing
//!    counts as saved.
//!
//! What a save holds between the calls is kept here by its document's handle and its number, and goes with `save.done`,
//! `save.drop` or the document. Compared with `check-host.ts` (save, savedLayers, dropSavedSources, renameReferences,
//! renameLibraryPaths, in the order `renderer/document.ts` `saved` calls them) and `tools/src/tools/file.ts`.

use super::doc::{answer, in_place_answer, marks, readable, Answer, Only, SheetNotes, Uncommitted};
use super::inside::{left_out, recovery_options};
use super::ops;
use crate::api::plain_in::wrong;
use crate::api::plain_out::{plain, Plain};
use crate::build::systems_edits::SettleHullVolume;
use crate::companion::inside::text_of;
use crate::companion::rec::{Rec, Text};
use crate::companion::surface_paint::{pixels_at, RenameLayerFilesFiles};
use crate::companion::text::write_companion;
use crate::companion::{empty_companion, Companion, Raster};
use crate::format::binary::Bytes;
use crate::format::container::FileVersion;
use crate::format::design::{save_soh_kept, Design};
use crate::format::view::{self, object, or_undef};
use crate::handles::Mark;
use crate::host::outside::take_outside;
use crate::js::map::JsMap;
use crate::model::change::{respanned, Who};
use crate::model::document::{CameWith, DesignDocument, Moved};
use crate::model::edit::{Command, Cx, Edit};
use crate::model::layer_files::{SavedSource, Wrote};
use crate::ops::Ops;
use crate::texture::paint::commit::{committed_sheets, CommitSheets};
use crate::texture::paint::files::{layer_png, older_sheets, read_layers, LayerBytes, LayerTrouble, ReadLayersO, ReadLayersOf};
use crate::vec3::{Vec2, Vec3};
use crate::wire::{SohError, Value};
use std::sync::Arc;

pub fn register(ops: &mut Ops) {
    ops!(ops,
        "save.begin" => doc begin,
        "save.text" => doc text,
        "save.done" => doc done,
        "save.drop" => doc drop_save,
        "save.bytes" => doc bytes,
        "save.loadLayers" => doc load_layers,
        "save.takeOutside" => doc take_outside,
        "save.recovery" => doc recovery,
    );
}

pub struct SaveAsk {
    /// For the file on disk: settle first, and give the layers. False for a snapshot or the page's whole copy.
    pub for_disk: bool,
    /// Layer files to give the PNG of though the disk holds them.
    pub include: Vec<Text>,
    /// Where the design's companion couldn't be read: write one of the session's own, at a path that has none. `done` then
    /// makes the document readable; a save that is dropped leaves it as it was.
    pub anew: Option<bool>,
    /// Give `pixels` too, for a page that lost its place.
    pub whole: bool,
    pub send: bool,
}
pub struct SaveOut {
    /// This save's number, for the calls after; 0 for one not for the disk, which has none.
    pub save: u32,
    pub bytes: Bytes,
    /// The state the bytes are of: the one that counts as saved, whatever is shown when the write ends.
    pub mark: Mark,
    /// False where the companion couldn't be read and none is begun anew: no text is given then, and no file is named.
    pub readable: bool,
    /// The companion's text with the 3D cursor. None for a design that has none and never had.
    pub companion_text: Option<String>,
    /// The same, or the empty companion's text: what goes over another file at the companion's path.
    pub companion_text_over_existing: String,
    pub library_refs: Vec<Text>,
    /// The source files any state of the history names.
    pub source_names: Vec<Text>,
    /// The unsaved images, base64 PNGs by file.
    pub unsaved: Rec<Arc<str>>,
    pub layers: Vec<LayerToSave>,
    /// The layer files any state of the history names, which no other layer may be given.
    pub layer_names: Vec<Text>,
    /// What the commit had to say; None when nothing was committed (not `for_disk`).
    pub sheets: Option<SheetNotes>,
    pub pixels: Option<Rec<Arc<Raster>>>,
    /// The settling, when it changed something.
    pub answer: Option<Answer>,
}
pub struct LayerToSave {
    pub file: Text,
    /// As recorded; None for one never saved.
    pub sha256: Option<Text>,
    /// None when the file on disk holds its pixels.
    pub png: Option<Bytes>,
}
/// What a host wrote for a save, by the name each file had in it. Every map may be empty.
pub struct SaveDone {
    pub save: u32,
    /// To another folder: a file not named in `layers` is not there.
    pub moved: bool,
    /// Pictures and source files copied under a new name.
    pub renamed: Rec<String>,
    /// The unsaved images written: the file each is in now.
    pub written: Rec<String>,
    pub layers: Rec<LayerWritten>,
    /// The hash of each source file.
    pub sources: Rec<String>,
    pub library_paths: Rec<String>,
    pub send: bool,
}
pub struct LayerWritten {
    pub file: Text,
    pub sha256: Text,
}
pub struct TextOut {
    pub companion_text: Option<String>,
    pub companion_text_over_existing: String,
}
pub struct DropAsk {
    pub save: u32,
}
/// A file version: 1 plain, 2 compressed.
pub struct BytesAsk {
    pub version: u8,
}
/// By layer file: its PNG, or `'missing'` or `'many'` (texture/paint/files.rs LayerBytes).
pub struct LoadLayersAsk {
    pub files: Rec<Value>,
    pub send: bool,
}
pub struct LoadLayersOut {
    /// None when no state changed.
    pub answer: Option<Answer>,
    /// Each a LayerTrouble, as the api gives it.
    pub trouble: Vec<Value>,
    pub loaded: Vec<Text>,
    /// The textures whose sheet is older than its layers' files (`olderSheets`).
    pub older: Vec<Text>,
}
/// The recovery copy: the text with the unsaved images and the paint the disk lacks in it, and what it had to leave out.
pub struct RecoveryOut {
    pub bytes: Bytes,
    pub companion_text: Option<String>,
    pub left_out: Vec<String>,
}
plain! {
    SaveAsk { for_disk, include, anew, whole, send }
    SaveOut { save, bytes, mark, readable, companion_text, companion_text_over_existing, library_refs, source_names, unsaved, layers, layer_names, sheets, pixels, answer }
    LayerToSave { file, sha256, png }
    SaveDone { save, moved, renamed, written, layers, sources, library_paths, send }
    LayerWritten { file, sha256 }
    TextOut { companion_text, companion_text_over_existing }
    DropAsk { save }
    BytesAsk { version }
    LoadLayersAsk { files, send }
    LoadLayersOut { answer, trouble, loaded, older }
    RecoveryOut { bytes, companion_text, left_out }
}
macro_rules! by_name {
    ($($t:ty),*) => { $(
        impl Plain for Rec<$t> {
            fn out(&self) -> Value {
                let mut m = crate::js::json::Map::new();
                for (k, v) in self.iter() {
                    m.insert_key(k.clone(), v.out());
                }
                Value::Obj(m)
            }
            fn read(v: &Value) -> Result<Self, SohError> {
                let Value::Obj(m) = v else { return wrong("an object by file") };
                let mut out = Rec::new();
                for (k, v) in m.iter() {
                    out.insert(k.clone(), Plain::read(v)?);
                }
                Ok(out)
            }
        }
    )* };
}
by_name!(LayerWritten, Value, Arc<str>);

const COMPRESSED: FileVersion = FileVersion::Compressed;

/// The companion's texts as a save gives them. None for the first where the design came with no companion and has
/// nothing to keep, so its file gets none; and where the companion couldn't be read, which is then never written over.
fn texts(came_with: CameWith, d: &Arc<Design>, companion: &Arc<Companion>, cursor: &Vec3) -> Result<TextOut, SohError> {
    let empty = write_companion(&empty_companion())?;
    if came_with == CameWith::Unreadable {
        return Ok(TextOut { companion_text: None, companion_text_over_existing: empty });
    }
    let text = text_of(d, companion, cursor, None);
    if came_with == CameWith::NoCompanion && text == empty {
        return Ok(TextOut { companion_text: None, companion_text_over_existing: empty });
    }
    Ok(TextOut { companion_text: Some(text.clone()), companion_text_over_existing: text })
}

/// What a save goes by: one that begins a companion anew is of a design that came with none.
fn came_with(d: &DesignDocument, anew: bool) -> CameWith {
    if anew && d.came_with == CameWith::Unreadable { CameWith::NoCompanion } else { d.came_with }
}

/// All that may be refused is done on a copy of the state first, the bytes, the PNGs and the texts too, so a refusal leaves
/// the document as it was. The settling then does the same again on the document itself, which can't fail; the sheets
/// drawn are kept with the design (`committed_sheets`), so they aren't drawn twice.
pub fn begin(d: &mut DesignDocument, a: SaveAsk) -> Result<SaveOut, SohError> {
    let commit = Command::one(Edit::internal(Arc::new(CommitSheets { only: None })));
    let volume = Command::one(Edit::internal(Arc::new(SettleHullVolume)));
    let shown = d.state().clone();
    let (settled, sheets) = if a.for_disk {
        let said = committed_sheets(shown.design(), shown.companion(), None)?;
        let uncommitted = said.uncommitted.into_iter().map(|u| Uncommitted { texture: u.texture, name: u.name, why: u.why }).collect();
        let drawn = commit.run(&shown, &mut Cx::default())?.state;
        (volume.run(&drawn, &mut Cx::default())?.state, Some(SheetNotes { notes: said.notes, uncommitted }))
    } else {
        (shown.clone(), None)
    };
    let (anew, came) = (a.anew == Some(true), came_with(d, a.anew == Some(true)));
    let bytes: Bytes = save_soh_kept(settled.design(), COMPRESSED, &mut d.layer_files().chunks)?.into();
    let TextOut { companion_text, companion_text_over_existing } = texts(came, settled.design(), settled.companion(), &d.cursor())?;
    // A companion that couldn't be read is never written, so nothing it would name is either.
    let named = came != CameWith::Unreadable;
    let surface = settled.companion().surface.clone().filter(|_| named);
    let (mut layers, mut pixels, mut pngs) = (vec![], JsMap::new(), vec![]);
    if a.for_disk {
        // Neither settling touches a layer's file or its pixels, so the states are those before it.
        for l in d.layer_states().into_iter().filter(|l| l.loaded) {
            let Some(raster) = surface.as_ref().and_then(|s| pixels_at(s, &l.file)) else { continue };
            // Made side by side here, if ever by threads: no PNG needs another.
            let png = if l.changed || a.include.contains(&l.file) { Some(layer_png(&raster)?) } else { None };
            pngs.extend(png.clone());
            pixels.set(l.file.clone(), raster);
            layers.push(LayerToSave { file: l.file, sha256: l.sha256, png });
        }
    }

    let mut answered = None;
    if !settled.same(&shown) {
        let were = marks(d);
        let (drawn, stored) = (d.settle(&commit, Who::default(), &mut Cx::default())?, d.settle(&volume, Who::default(), &mut Cx::default())?);
        let moved = match (drawn, stored) {
            (Some(a), Some(b)) => Some(Moved { event: Arc::new(respanned(&a.event, &b.event, &a.before, &b.after)), before: a.before, ..b }),
            (a, b) => a.or(b),
        };
        answered = moved.map(|m| answer(d, &m, Some(&were), a.send)).transpose()?;
    }
    let (state, cursor) = (d.state().clone(), d.cursor());
    Ok(SaveOut {
        save: if a.for_disk { d.layer_files().begin(state, cursor, anew, pixels, pngs) } else { 0 },
        bytes,
        mark: Mark::of(d.state()),
        readable: named,
        companion_text,
        companion_text_over_existing,
        library_refs: if named { d.library_paths_in_history() } else { vec![] },
        source_names: if named { d.source_files_in_history() } else { vec![] },
        unsaved: surface.as_ref().and_then(|s| s.unsaved.as_deref().cloned()).unwrap_or_default(),
        layers,
        layer_names: if a.for_disk && named { d.layer_files_in_history() } else { vec![] },
        sheets,
        pixels: a.whole.then(|| surface.as_ref().and_then(|s| s.pixels.as_deref().cloned()).unwrap_or_default()),
        answer: answered,
    })
}

/// Runs `f` on what a host says it wrote, checked and put as the document takes it. An image the save didn't have is passed
/// over: it was made since, and isn't on disk.
fn with_wrote<T>(d: &mut DesignDocument, a: &SaveDone, f: impl FnOnce(&mut DesignDocument, &Wrote<'_>) -> Result<T, SohError>) -> Result<T, SohError> {
    let is_hash = |h: &[u8]| h.len() == 64 && h.iter().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'));
    if !a.sources.values().all(|h| is_hash(h.as_bytes())) || !a.layers.values().all(|l| l.sha256.as_str().is_some_and(|h| is_hash(h.as_bytes()))) {
        return wrong("the SHA-256 of each source and layer file, in small hexadecimal letters");
    }
    let unsaved = d.files().under_way(a.save)?.state.companion().surface.as_ref().and_then(|s| s.unsaved.clone());
    let had = |f: &Text| unsaved.as_ref().and_then(|u| u.get(f)).cloned();
    let images = a.written.iter().filter_map(|(f, to)| Some((f.clone(), SavedSource { file: to.as_str().into(), png: had(f)? }))).collect();
    let layers = a.layers.iter().map(|(f, l)| (f.clone(), RenameLayerFilesFiles { file: l.file.clone(), sha256: Some(l.sha256.clone()) })).collect();
    f(d, &Wrote { renamed: &a.renamed, images: &images, layers: &layers, sources: &a.sources, library_paths: &a.library_paths, moved: a.moved })
}

/// The text of the companion as `save.done` will leave the state saved. It changes nothing. What `save.done` would refuse
/// in the history as it is now is refused here, before the companion is written.
pub fn text(d: &mut DesignDocument, a: SaveDone) -> Result<TextOut, SohError> {
    with_wrote(d, &a, |d, w| {
        let (companion, cursor) = d.as_saved(a.save, w)?;
        let save = d.files().under_way(a.save)?;
        texts(came_with(d, save.anew), save.state.design(), &companion, &cursor)
    })
}

/// None when no state changed (a plain save over its own files). Refused, nothing has changed, and the save is still to be
/// done or dropped.
pub fn done(d: &mut DesignDocument, a: SaveDone) -> Result<Option<Answer>, SohError> {
    let were = marks(d);
    let came = came_with(d, d.files().under_way(a.save)?.anew);
    let moved = with_wrote(d, &a, |d, w| d.saved(a.save, w))?;
    d.came_with = came;
    in_place_answer(d, moved, &were, a.send)
}

/// A save that isn't there anymore is no fault: a host may drop one whatever became of it.
pub fn drop_save(d: &mut DesignDocument, a: DropAsk) -> Result<(), SohError> {
    d.layer_files().end(a.save);
    Ok(())
}

pub(super) fn file_version(n: u8) -> Result<FileVersion, SohError> {
    match n {
        1 => Ok(FileVersion::Plain),
        2 => Ok(COMPRESSED),
        _ => wrong("a file version, 1 or 2"),
    }
}

/// The shown design's bytes with nothing settled (`DesignDocument.save`).
pub fn bytes(d: &mut DesignDocument, a: BytesAsk) -> Result<Bytes, SohError> {
    let version = file_version(a.version)?;
    let design = d.design().clone();
    Ok(save_soh_kept(&design, version, &mut d.layer_files().chunks)?.into())
}

pub fn load_layers(d: &mut DesignDocument, a: LoadLayersAsk) -> Result<LoadLayersOut, SohError> {
    readable(d)?;
    let files = a.files.iter().map(|(f, v)| {
        let bytes = match v {
            Value::Bytes(b) => LayerBytes::U8s(b.to_vec()),
            Value::Str(s) if s == "missing" => LayerBytes::Missing,
            Value::Str(s) if s == "many" => LayerBytes::Many,
            _ => return wrong("each layer's PNG, or 'missing' or 'many'"),
        };
        Ok((f.to_string(), bytes))
    });
    let files = files.collect::<Result<JsMap<String, LayerBytes>, SohError>>()?;
    // Every state of the history, the one shown first: a layer an edit took off since the files were asked for comes back
    // with Undo.
    let (states, were) = (d.history_states().0, marks(d));
    let of = std::iter::once(d.companion()).chain(states.iter().map(|s| &s.companion)).map(|c| c.surface.clone()).collect();
    let read = read_layers(Some(&ReadLayersOf::Options(of)), &files, &ReadLayersO::default())?;
    let pixels = read.pixels.iter().map(|(f, r)| (f.as_str().into(), r.clone())).collect();
    let hashes = read.hashes.iter().map(|(f, h)| (f.as_str().into(), h.as_str().into())).collect();
    let moved = d.load_pixels(&pixels, &hashes)?;
    let loaded: Vec<String> = read.pixels.keys().cloned().collect();
    let off = d.layers_off_record().iter().map(Text::to_string).collect();
    // The pixels are in by now, so what can't be worked out here is no refusal of the load: the commit of a save says it.
    let older = older_sheets(d.design(), d.companion().surface.as_ref(), &loaded, &off).unwrap_or_default();
    let texts = |l: &[String]| l.iter().map(|f| f.as_str().into()).collect();
    Ok(LoadLayersOut { answer: in_place_answer(d, moved, &were, a.send)?, trouble: read.trouble.iter().map(trouble).collect(), loaded: texts(&loaded), older: texts(&older) })
}

/// A LayerTrouble as the api gives it.
fn trouble(t: &LayerTrouble) -> Value {
    let size = |s: Option<Vec2>| or_undef(s, |s| Value::List(s.map(Value::Num).to_vec()));
    object([
        ("file", t.file.out()),
        ("texture", t.texture.out()),
        ("why", view::text(t.why.name())),
        ("size", size(t.size)),
        ("layers", size(t.layers)),
        ("past", or_undef(t.past, Value::Bool)),
    ])
}

pub fn recovery(d: &mut DesignDocument, _: Only) -> Result<RecoveryOut, SohError> {
    let mut left = vec![];
    let companion_text = (d.came_with != CameWith::Unreadable).then(|| {
        let layers = d.layer_states().into_iter().filter(|l| l.changed).map(|l| l.file.to_string()).collect();
        let mut o = recovery_options(layers);
        let text = text_of(d.design(), d.companion(), &d.cursor(), Some(&mut o));
        left = left_out(o);
        text
    });
    Ok(RecoveryOut { bytes: bytes(d, BytesAsk { version: 2 })?, companion_text, left_out: left })
}
