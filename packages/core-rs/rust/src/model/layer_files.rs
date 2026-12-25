// SPDX-License-Identifier: MIT
//! What a document knows of the files its companion names (model/document.ts, the part about files on disk). The paint layers'
//! are kept beside the history, as that says what is on disk and not what a state holds. The host reads and writes the files and says so here.
//! Pixels are the same when they are one object, by their `Rev`, as the original's `===` has them.

use crate::companion::placed_props::{library_path_problem, library_paths_of, rename_library_paths_in};
use crate::companion::rec::{Rec, Text};
use crate::companion::references::{rename_reference_files_in, rename_sources};
use crate::companion::surface::with_source_hashes;
use crate::companion::surface_paint::{layer_records, rename_layer_files, stack_files, RenameLayerFilesFiles};
use crate::companion::{Companion, CompanionKey, Raster, SurfaceEntry, TextureSource};
use crate::format::errors::SohError;
use crate::js::map::{JsMap, JsSet};
use crate::model::change::ChangeEvent;
use crate::model::document::{DesignDocument, Moved};
use crate::model::args::quoted;
use crate::model::edit::State;
use crate::rev::Rev;
use crate::wire::Value;
use crate::format::binary::Bytes;
use crate::format::container::KeptChunks;
use crate::vec3::Vec3;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Weak};

/// A layer file as it was read: its hash and pixels.
#[derive(Clone)]
pub struct FileAsRead {
    pub sha256: Text,
    pub raster: Arc<Raster>,
}

/// What is known of the files beside a document, and its saves under way.
#[derive(Default)]
pub(crate) struct LayerFiles {
    known: Known,
    /// The saves begun and not yet done or dropped, oldest first.
    under_way: VecDeque<SaveUnderWay>,
    saves: u32,
    /// The compressed pieces of the last file made, for the next.
    pub chunks: KeptChunks,
}

#[derive(Clone, Default)]
struct Known {
    /// Each paint layer file as last read or written: its pixels then.
    on_disk: JsMap<Text, Arc<Raster>>,
    /// Each layer file as read, where that isn't what the design records for it.
    read_as: JsMap<Text, FileAsRead>,
    /// The hashes of the files each raster was read from or written to: what tells a layer painted on from one that holds
    /// an earlier version of its file.
    hashes: HashMap<Rev, (Weak<Raster>, HashSet<Text>)>,
}

/// A save between its calls (api/ops/save.rs): the state it is of, as the host was given it.
#[derive(Clone)]
pub(crate) struct SaveUnderWay {
    pub number: u32,
    pub state: State,
    pub cursor: Vec3,
    /// It writes a companion of its own where the design's couldn't be read (api/ops/save.rs SaveAsk::anew).
    pub anew: bool,
    /// The pixels of each layer it gave, by file.
    pub pixels: JsMap<Text, Arc<Raster>>,
    /// The PNGs made for it, so that a save begun again over the same layers doesn't make them twice (`layer_png`
    /// finds them while something holds them).
    #[expect(dead_code, reason = "held, not read")]
    pub pngs: Vec<Bytes>,
}

/// A save that is never answered for holds what it is of, so only the last few are kept.
const UNDER_WAY: usize = 4;

/// What a save wrote, by the name each file had in it.
pub(crate) struct Wrote<'a> {
    pub renamed: &'a Rec<String>,
    pub images: &'a Rec<SavedSource>,
    pub layers: &'a Rec<RenameLayerFilesFiles>,
    pub sources: &'a Rec<String>,
    pub library_paths: &'a Rec<String>,
    pub moved: bool,
}

impl Wrote<'_> {
    /// A companion with all of it in: the renames first, as a state that has an unsaved image of a renamed file's name keeps
    /// that name for the image, then the images, the layers, the sources' hashes and the library paths. `library`: told when
    /// a library path was another. `c` itself when nothing of it is in there.
    pub fn put_in(&self, c: &Arc<Companion>, library: &mut bool) -> Result<Arc<Companion>, SohError> {
        let mut out = rename_reference_files_in(c, self.renamed);
        if let Some(was) = &out.surface {
            let s = with_source_hashes(&rename_layer_files(&without_saved(was, self.images), self.layers), self.sources);
            if !Arc::ptr_eq(was, &s) {
                out = Arc::new(Companion { surface: Some(s), ..(*out).clone() });
            }
        }
        let last = rename_library_paths_in(&out, self.library_paths)?;
        *library = !Arc::ptr_eq(&last, &out);
        Ok(last)
    }
}

impl LayerFiles {
    pub fn begin(&mut self, state: State, cursor: Vec3, anew: bool, pixels: JsMap<Text, Arc<Raster>>, pngs: Vec<Bytes>) -> u32 {
        self.saves += 1;
        self.under_way.push_back(SaveUnderWay { number: self.saves, state, cursor, anew, pixels, pngs });
        while self.under_way.len() > UNDER_WAY {
            self.under_way.pop_front();
        }
        self.saves
    }

    pub fn under_way(&self, number: u32) -> Result<&SaveUnderWay, SohError> {
        self.under_way.iter().find(|s| s.number == number).ok_or_else(|| SohError::new(format!("there is no save {number} under way: it was finished or dropped, or later ones took its place")))
    }

    /// Lets a save go. One that isn't there is gone already.
    pub fn end(&mut self, number: u32) {
        self.under_way.retain(|s| s.number != number);
    }
}

impl Known {
    fn renamed(&mut self, renamed: &Rec<String>) {
        self.on_disk = moved(std::mem::take(&mut self.on_disk), renamed);
        self.read_as = moved(std::mem::take(&mut self.read_as), renamed);
    }

    /// The files in `files` hold the pixels `wrote` gives for the name each had; none there, none of the design's.
    fn saved<'a>(&mut self, files: &Rec<RenameLayerFilesFiles>, elsewhere: bool, wrote: impl Fn(&Text) -> Option<&'a Arc<Raster>>) {
        let stays = |f: &Text| !elsewhere && files.get(f).is_none();
        self.on_disk = kept(std::mem::take(&mut self.on_disk), stays);
        self.read_as = kept(std::mem::take(&mut self.read_as), stays);
        for (f, to) in files.iter() {
            self.read_as.delete(&to.file);
            let Some(raster) = wrote(f) else { continue };
            self.on_disk.set(to.file.clone(), raster.clone());
            if let Some(sha256) = &to.sha256 {
                self.held_by(raster, sha256);
            }
        }
    }

    fn held_by(&mut self, raster: &Arc<Raster>, sha256: &Text) {
        if !self.hashes.contains_key(&raster.rev) {
            // Rasters nobody holds anymore can't be asked about.
            self.hashes.retain(|_, (r, _)| r.strong_count() > 0);
        }
        self.hashes.entry(raster.rev).or_insert_with(|| (Arc::downgrade(raster), HashSet::new())).1.insert(sha256.clone());
    }
}

/// The entries of `m` that `keep` keeps.
fn kept<V>(m: JsMap<Text, V>, keep: impl Fn(&Text) -> bool) -> JsMap<Text, V> {
    let mut out = JsMap::new();
    m.into_entries().filter(|(f, _)| keep(f)).for_each(|(f, v)| drop(out.set(f, v)));
    out
}
fn moved<V>(m: JsMap<Text, V>, renamed: &Rec<String>) -> JsMap<Text, V> {
    let mut out = JsMap::new();
    m.into_entries().for_each(|(f, v)| drop(out.set(renamed.get(&f).map_or(f.clone(), |to| to.as_str().into()), v)));
    out
}

/// A paint layer's file as the disk has it.
#[derive(Clone)]
pub struct LayerState {
    pub file: Text,
    pub sha256: Option<Text>,
    /// Whether its pixels are here, and whether they aren't the file's.
    pub loaded: bool,
    pub changed: bool,
}

/// An image a save wrote: the file it is in now, and the bytes written (base64).
pub struct SavedSource {
    pub file: Text,
    pub png: Arc<str>,
}

/// What `saved_pixels` may be told besides.
#[derive(Default)]
pub struct SavedPixelsO<'a> {
    /// The pixels each file was given, by the name it had, when they may not be the ones shown now (an edit during the
    /// save). A file it leaves out counts as holding none of the design's.
    pub wrote: Option<&'a JsMap<Text, Arc<Raster>>>,
    /// The design is in another folder now, so no other file is known there.
    pub moved: bool,
    /// The hash of each source file as the save left it on record.
    pub sources: Option<&'a Rec<String>>,
}

/// `s` without the unsaved images of `saved` that hold the bytes written, their textures under the names those files have.
fn without_saved(s: &Arc<SurfaceEntry>, saved: &Rec<SavedSource>) -> Arc<SurfaceEntry> {
    let Some(unsaved) = &s.unsaved else { return s.clone() };
    let (mut to, mut left) = (Rec::new(), Rec::new());
    for (f, png) in unsaved.iter() {
        match saved.get(f).filter(|x| x.png == *png) {
            Some(x) => to.insert(f.clone(), x.file.to_string()),
            None => left.insert(f.clone(), png.clone()),
        }
    }
    if to.is_empty() {
        return s.clone();
    }
    let unsaved = (!left.is_empty()).then(|| Arc::new(left));
    Arc::new(SurfaceEntry { unsaved, ..(*rename_sources(s, &to)).clone() })
}

/// Refuses a library path that can't be kept.
fn library_paths_fit(renamed: &Rec<String>) -> Result<(), SohError> {
    for to in renamed.values() {
        let to = Value::Str(to.clone());
        if let Some(why) = library_path_problem(&to) {
            return Err(SohError::new(format!("the library path {} can't be kept: {why}", quoted(Some(&to)))));
        }
    }
    Ok(())
}

fn pixels_of<'a>(s: &'a SurfaceEntry, file: &Text) -> Option<&'a Arc<Raster>> {
    s.pixels.as_ref()?.get(file)
}

impl DesignDocument {
    /// `f` on the texture list of every state undo and redo reach.
    fn surface_in_every_state(&mut self, f: impl Fn(&Arc<SurfaceEntry>) -> Arc<SurfaceEntry>) -> Result<Option<Moved>, SohError> {
        self.in_every_state(|c| {
            let Some(was) = &c.surface else { return Ok(c.clone()) };
            let s = f(was);
            Ok(if Arc::ptr_eq(was, &s) { c.clone() } else { Arc::new(Companion { surface: Some(s), ..(**c).clone() }) })
        })
    }

    /// Renames reference pictures, texture sources and layer files (old relative path to new) in the companion now and in
    /// every state undo and redo reach, as a save that stored them under new names does: no undo step.
    pub fn rename_reference_files(&mut self, renamed: &Rec<String>) -> Result<Option<Moved>, SohError> {
        self.layer_files().known.renamed(renamed);
        self.in_every_state(|c| Ok(rename_reference_files_in(c, renamed)))
    }

    /// Takes the images a save wrote into the textures folder out of the texture list's unsaved ones, now and in every state
    /// undo and redo reach, so an undo past the save never brings back an image already on disk. `saved`: by the name each
    /// had. A state that holds other bytes under that name (an undo and a new image during the save) keeps them unsaved, name
    /// and all.
    pub fn drop_saved_sources(&mut self, saved: &Rec<SavedSource>) -> Result<Option<Moved>, SohError> {
        self.surface_in_every_state(|s| without_saved(s, saved))
    }

    /// Gives the paint layers' pixels, by layer file, to every state undo and redo reach, as a host that read the files does:
    /// no undo step. A state takes a file only when one of its stacks names it and it has no pixels for it yet. `hashes`: the
    /// hash of each file as read. Only a file that is the one the design recorded counts as holding its layer; another's
    /// pixels show all the same, the record stays as it was, and the next save writes them somewhere (`layer_states`'
    /// `changed`): reading a file never makes it the design's own.
    pub fn load_pixels(&mut self, pixels: &Rec<Arc<Raster>>, hashes: &Rec<Text>) -> Result<Option<Moved>, SohError> {
        let mut recorded: HashMap<Text, Option<Text>> = HashMap::new();
        for s in self.history_states().0 {
            for l in layer_records(s.companion.surface.as_ref()) {
                if l.sha256.is_some() || !recorded.contains_key(&l.file) {
                    recorded.insert(l.file, l.sha256);
                }
            }
        }
        let files = &mut self.layer_files().known;
        for (f, raster) in pixels.iter() {
            let Some(sha256) = hashes.get(f) else { continue };
            files.held_by(raster, sha256);
            if recorded.get(f).is_some_and(|h| h.as_ref() == Some(sha256)) {
                files.on_disk.set(f.clone(), raster.clone());
            } else {
                files.read_as.set(f.clone(), FileAsRead { sha256: sha256.clone(), raster: raster.clone() });
            }
        }
        self.surface_in_every_state(|s| {
            let named = s.stacks.iter().flat_map(|l| l.values()).flat_map(stack_files);
            let add: Vec<(Text, Arc<Raster>)> = named.filter(|f| pixels_of(s, f).is_none()).filter_map(|f| pixels.get(&f).map(|r| (f.clone(), r.clone()))).collect();
            if add.is_empty() {
                return s.clone();
            }
            let mut all = s.pixels.as_deref().cloned().unwrap_or_else(Rec::new);
            add.into_iter().for_each(|(f, r)| all.insert(f, r));
            Arc::new(SurfaceEntry { pixels: Some(Arc::new(all)), ..(**s).clone() })
        })
    }

    /// Records what a save wrote for the paint layers: by the name each had, its file now and the hash of the bytes on disk
    /// there. Every state undo and redo reach takes the name and the hash, which say what the file holds and not what the
    /// state's own pixels are, so the next save knows the file as its own. No undo step.
    pub fn saved_pixels(&mut self, files: &Rec<RenameLayerFilesFiles>, o: &SavedPixelsO<'_>) -> Result<Option<Moved>, SohError> {
        let now = self.companion().surface.clone();
        self.layer_files().known.saved(files, o.moved, |f| if let Some(wrote) = o.wrote { wrote.get(f) } else { now.as_ref().and_then(|s| pixels_of(s, f)) });
        self.surface_in_every_state(|s| {
            let s = rename_layer_files(s, files);
            o.sources.map_or_else(|| s.clone(), |h| with_source_hashes(&s, h))
        })
    }

    /// What save `number`'s own companion becomes with all it wrote in it, and its 3D cursor. Refused where `saved` would be,
    /// so a host hears of it before it writes the companion that names the files.
    pub(crate) fn as_saved(&self, number: u32, wrote: &Wrote<'_>) -> Result<(Arc<Companion>, Vec3), SohError> {
        library_paths_fit(wrote.library_paths)?;
        let save = self.files().under_way(number)?;
        let mut met = HashSet::new();
        for c in self.reachable_companions().filter(|c| met.insert(Arc::as_ptr(c))) {
            wrote.put_in(c, &mut false)?;
        }
        Ok((wrote.put_in(save.state.companion(), &mut false)?, save.cursor))
    }

    /// All that save `number` wrote, in every state undo and redo reach, as one change with no undo step: what
    /// `rename_reference_files`, `drop_saved_sources`, `saved_pixels` and `rename_library_paths` do one after another. A
    /// refusal leaves every state, and what is known of the files, as they were, and the save under way.
    pub(crate) fn saved(&mut self, number: u32, wrote: &Wrote<'_>) -> Result<Option<Moved>, SohError> {
        library_paths_fit(wrote.library_paths)?;
        let of = self.files().under_way(number)?.pixels.clone();
        let mut known = self.files().known.clone();
        known.renamed(wrote.renamed);
        known.saved(wrote.layers, wrote.moved, |f| of.get(f));
        let shown = self.companion().clone();
        let mut library = false;
        let moved = self.in_every_state(|c| {
            let mut any = false;
            let out = wrote.put_in(c, &mut any)?;
            library |= any && Arc::ptr_eq(c, &shown);
            Ok(out)
        })?;
        let files = self.layer_files();
        files.known = known;
        files.end(number);
        // As rename_library_paths says it.
        Ok(moved.map(|m| {
            let mut event = (*m.event).clone();
            if library && !event.companion.contains(&CompanionKey::Props) {
                event.companion.push(CompanionKey::Props);
            }
            Moved { event: Arc::new(event), ..m }
        }))
    }

    /// A host gave the layer of `file` the pixels another program wrote there (a step of its own, which records their hash):
    /// the file holds them.
    pub fn took_file(&mut self, file: &Text, raster: &Arc<Raster>, sha256: &Text) {
        let files = &mut self.layer_files().known;
        files.on_disk.set(file.clone(), raster.clone());
        files.read_as.delete(file);
        files.held_by(raster, sha256);
    }

    /// Whether a file of that hash was read as `raster`, or written from it, since the design was opened.
    pub fn is_file(&self, raster: &Raster, sha256: &Text) -> bool {
        self.files().known.hashes.get(&raster.rev).is_some_and(|(_, h)| h.contains(sha256))
    }

    /// The pixels a layer file held when it was last read or written; None when that isn't known.
    pub fn file_pixels(&self, file: &Text) -> Option<&Arc<Raster>> {
        self.files().known.on_disk.get(file)
    }

    /// A layer file as it was read, where that isn't the one the design has on record, until a save or a step records it.
    pub fn file_off_record(&self, file: &Text) -> Option<&FileAsRead> {
        self.files().known.read_as.get(file)
    }

    /// The layer files read that aren't the ones the design has on record, until a save writes their layers.
    pub fn layers_off_record(&self) -> Vec<Text> {
        self.files().known.read_as.keys().cloned().collect()
    }

    /// The paint layers' files the design names now (of the stacks this version can use), each with how the disk has it.
    pub fn layer_states(&self) -> Vec<LayerState> {
        let s = self.companion().surface.as_ref();
        let state = |file: Text, sha256: Option<Text>| {
            let shown = s.and_then(|s| pixels_of(s, &file));
            let sha256 = self.file_off_record(&file).map(|r| r.sha256.clone()).or(sha256);
            let changed = shown.is_some_and(|r| self.file_pixels(&file).is_none_or(|d| d.rev != r.rev));
            LayerState { sha256, loaded: shown.is_some(), changed, file }
        };
        layer_records(s).into_iter().map(|l| state(l.file, l.sha256)).collect()
    }

    /// The layer files named now or in any state undo and redo reach, each once: names a save may not give another layer.
    pub fn layer_files_in_history(&self) -> Vec<Text> {
        let (mut seen, mut out) = (HashSet::new(), JsSet::new());
        for s in self.reachable_companions().filter_map(|c| c.surface.as_ref()?.stacks.as_ref()).flat_map(|l| l.values()) {
            if seen.insert(Arc::as_ptr(s)) {
                for f in stack_files(s) {
                    out.add(f);
                }
            }
        }
        out.iter().cloned().collect()
    }

    /// The files the texture list's sources name now or in any state undo and redo reach, each once: what a save to another
    /// folder takes along, so an undo past it finds them. An image a state still holds itself (unsaved) is no file of it.
    pub fn source_files_in_history(&self) -> Vec<Text> {
        let (mut seen, mut out) = (HashSet::new(), JsSet::new());
        for s in self.reachable_companions().filter_map(|c| c.surface.as_ref()).filter(|s| seen.insert(Arc::as_ptr(s))) {
            let unsaved = |f: &Text| s.unsaved.as_ref().is_some_and(|u| u.get(f).is_some());
            for t in s.textures.iter() {
                let TextureSource::File { file, original } = &t.source else { continue };
                for f in [Some(file), original.as_ref()].into_iter().flatten().filter(|f| !unsaved(f)) {
                    out.add(f.clone());
                }
            }
        }
        out.iter().cloned().collect()
    }

    /// Renames the library files props came from (old path to new), now and in every state undo and redo reach. A path that
    /// can't be kept, or two libraries brought to one, is refused, and nothing changed.
    pub fn rename_library_paths(&mut self, renamed: &Rec<String>) -> Result<Option<Moved>, SohError> {
        library_paths_fit(renamed)?;
        let moved = self.in_every_state(|c| rename_library_paths_in(c, renamed))?;
        // It says the props changed also where only a library kept unread was renamed, which is in no section of its own.
        Ok(moved.map(|m| Moved { event: Arc::new(ChangeEvent::companion(vec![CompanionKey::Props])), ..m }))
    }

    /// The library files' paths the companion holds now or in any state undo and redo reach (those kept unread too), each
    /// once: what a save to another folder has to rebase, so a redo never brings back one measured from the old folder.
    pub fn library_paths_in_history(&self) -> Vec<Text> {
        let mut out = JsSet::new();
        for p in self.reachable_companions().flat_map(library_paths_of) {
            out.add(p);
        }
        out.iter().cloned().collect()
    }
}
