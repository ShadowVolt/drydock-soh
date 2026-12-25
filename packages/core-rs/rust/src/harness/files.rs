// SPDX-License-Identifier: MIT
//! `harness.fileSteps`: `[design, companion, maxPixels, [step, ..], came?]`, the steps a save is made of on one document, as its hosts
//! take them, among edits, undo and redo; and what is seen of the document after each. The steps and what is seen are
//! the comparison with an older core, which runs the same ones in the oracle.
//!
//! Pixels and tiles are numbered by their `Rev`, companions by their address, each when it is first met: where the oracle has
//! one object and Rust two, or the other way round, the numbers differ. Two objects alive under one `Rev` fail the call: what
//! is known of a file goes by it. `begin`, `text`, `done`, `drop`, `loadLayers`, `outside` and `recovery` are the ops of
//! api/ops/save.rs as a host calls them, and what they send for the other copies of the state is put on a copy here. A state's design is told by the hash of its file (corpus/file-steps.ts says why).

use crate::api::bind::h_ops;
use crate::api::ops::{doc, mirror, save};
use crate::api::plain_out::Plain;
use crate::handles::Mark;
use crate::host::outside;
use crate::api::bind::common::design;
use crate::api::plain_companion::{companion, Js};
use crate::api::plain_in::{at, field, flag, float, int, list, map, raw, word, wrong, Res};
use crate::api::plain_out::event;
use super::session::settling;
use crate::companion::cursor::with_cursor;
use crate::companion::rec::{Rec, Text};
use crate::companion::surface_paint::{layer_file_of, pixels_at, stack_of, RenameLayerFilesFiles};
use crate::companion::text::{read_companion, write_companion};
use crate::companion::{Companion, Raster, SurfaceEntry, Tile};
use crate::format::container::{unpack_file, FileVersion};
use crate::format::design::{load_soh, save_soh};
use crate::format::view::{num, object, or_null, or_undef, text, whole_design};
use crate::js::json::Map;
use crate::js::map::JsMap;
use crate::model::change::{ChangeEvent, Who};
use crate::model::document::{CameWith, DesignDocument, Moved};
use crate::model::edit::{Budget, Command, Cx, Edit, State};
use crate::model::history::Limits;
use crate::model::layer_files::{SavedPixelsO, SavedSource};
use crate::model::op_table::Side;
use crate::ops::Ops;
use crate::rev::Rev;
use crate::texture::paint::files::{read_layers, LayerBytes, ReadLayersO, ReadLayersOf};
use crate::texture::paint::outside::TakeLayerFile;
use crate::texture::paint::raster::shared_raster;
use crate::texture::paint::sha256::sha256;
use crate::wire::{SohError, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, OnceLock, Weak};

type Pixels = Rec<Arc<Raster>>;
type Told = Option<Arc<ChangeEvent>>;

/// Objects with a `Rev` by the number of their first meeting.
struct Numbers<T> {
    of: HashMap<Rev, (usize, Weak<T>)>,
    fresh: Vec<(usize, Arc<T>)>,
}
impl<T> Default for Numbers<T> {
    fn default() -> Self {
        Numbers { of: HashMap::new(), fresh: vec![] }
    }
}
impl<T> Numbers<T> {
    fn at(&mut self, rev: Rev, x: &Arc<T>) -> Res<usize> {
        let next = self.of.len();
        let (n, had) = self.of.entry(rev).or_insert_with(|| (next, Arc::downgrade(x)));
        if !had.ptr_eq(&Arc::downgrade(x)) {
            return wrong("one object for each number: two have the same");
        }
        if *n == next {
            self.fresh.push((next, x.clone()));
        }
        Ok(*n)
    }
}

/// What a step said: a change, or an op's answer.
enum Said {
    Change(Told),
    Answer(Value),
}

struct Taken {
    pixels: JsMap<Text, Arc<Raster>>,
}

struct Host {
    doc: DesignDocument,
    limits: Limits,
    taken: HashMap<u64, Taken>,
    /// The number Rust gave each save, by the steps' own.
    saves: HashMap<u64, u32>,
    companions: Vec<Arc<Companion>>,
    /// The hash of each design's file, uncompressed.
    designs: HashMap<Rev, String>,
    rasters: Numbers<Raster>,
    tiles: Numbers<Tile>,
    shown: String,
}

struct LayerAt {
    texture: Text,
    layer: Text,
    mask: bool,
}

/// The answer of a change in place: its event where the state shown changed, and which states of the history have others now.
fn in_place(were: &[Mark], a: Option<&doc::Answer>, more: Vec<(&'static str, Value)>) -> Res<Value> {
    let mut became = vec![];
    for (from, _) in a.iter().flat_map(|a| &a.became) {
        let Some(i) = were.iter().position(|m| m == from) else { return wrong("a mark that a state had") };
        became.push(num(i as f64));
    }
    let shown = a.filter(|a| a.changed);
    Ok(object([("event", or_null(shown, |a| event(&a.event))), ("became", Value::List(became))].into_iter().chain(more)))
}
fn told(m: Option<Moved>) -> Told {
    m.map(|m| m.event)
}
fn renamed(step: &Map) -> Res<Rec<String>> {
    Js::of(field(step, "renamed"))
}
fn layer_files(v: &Value) -> Res<Rec<RenameLayerFilesFiles>> {
    let one = |v: &Value| -> Res<RenameLayerFilesFiles> {
        let m = map(v)?;
        Ok(RenameLayerFilesFiles { file: Js::of(field(m, "file"))?, sha256: Some(Js::of(field(m, "sha256"))?) })
    };
    map(v)?.iter().map(|(k, v)| Ok((k.clone(), one(v)?))).collect()
}
fn file_as(file: &Text, sha256: &Text) -> Rec<RenameLayerFilesFiles> {
    [(file.clone(), RenameLayerFilesFiles { file: file.clone(), sha256: Some(sha256.clone()) })].into_iter().collect()
}
fn holding(file: &Text, raster: &Arc<Raster>) -> JsMap<Text, Arc<Raster>> {
    [(file.clone(), raster.clone())].into_iter().collect()
}

/// A design's file as it is compared: its head, and the hash of what it holds.
fn soh(file: &[u8]) -> Res<Value> {
    Ok(object([("header", crate::format::view::bytes(&file[..2])), ("payload", text(sha256(&unpack_file(file)?.0)))]))
}

impl Host {
    /// The steps that are ops of a host's: None for every other.
    fn asked(&mut self, s: &Map) -> Res<Option<Value>> {
        let send = |m: &Map, more: &[(&str, Value)]| {
            let mut m = m.clone();
            m.insert("send".to_owned(), Value::Bool(true));
            more.iter().for_each(|(k, v)| drop(m.insert((*k).to_owned(), v.clone())));
            Value::Obj(m)
        };
        let before = self.doc.state().clone();
        Ok(Some(match word(field(s, "do"))? {
            "begin" => {
                let out = save::begin(&mut self.doc, Plain::read(&send(s, &[]))?)?;
                self.sent(&before, &[out.answer.as_ref()])?;
                if out.save > 0 {
                    self.saves.insert(int(field(s, "id"))?, out.save);
                }
                if out.mark != Mark::of(self.doc.state()) {
                    return wrong("the mark of the state shown");
                }
                // The pieces kept of the last file give the very file that none kept would.
                if *out.bytes != *save_soh(self.doc.design(), FileVersion::Compressed)? {
                    return wrong("the same file with pieces of the last one kept as without");
                }
                let layers = out.layers.iter().map(|l| object([("file", l.file.js()), ("sha256", l.sha256.js()), ("png", or_null(l.png.as_ref(), |p| text(sha256(p))))])).collect();
                let pixels = out.pixels.as_ref().map(|p| p.iter().map(|(f, r)| Ok(Value::List(vec![f.js(), num(self.rasters.at(r.rev, r)? as f64)]))).collect::<Res<_>>()).transpose()?;
                object([
                    ("underWay", Value::Bool(out.save > 0)),
                    ("soh", soh(&out.bytes)?),
                    ("companionText", out.companion_text.out()),
                    ("companionTextOverExisting", out.companion_text_over_existing.out()),
                    ("libraryRefs", out.library_refs.out()),
                    ("sourceNames", out.source_names.out()),
                    ("unsaved", out.unsaved.out()),
                    ("layers", Value::List(layers)),
                    ("layerNames", out.layer_names.out()),
                    ("sheets", out.sheets.out()),
                    ("pixels", pixels.map_or(Value::Null, Value::List)),
                ])
            }
            what @ ("text" | "done") => {
                // One never begun has a number none has.
                let id: u64 = int(field(s, "id"))?;
                let number = self.saves.get(&id).copied().unwrap_or(u32::MAX);
                let ask = Plain::read(&send(map(field(s, "wrote"))?, &[("save", num(f64::from(number)))]))?;
                let named = |e: SohError| SohError { message: e.message.replace(&format!("no save {number} under"), &format!("no save {id} under")), ..e };
                if what == "text" {
                    save::text(&mut self.doc, ask).map_err(named)?.out()
                } else {
                    let were = doc::marks(&self.doc);
                    let answer = save::done(&mut self.doc, ask).map_err(named)?;
                    self.sent(&before, &[answer.as_ref()])?;
                    in_place(&were, answer.as_ref(), vec![])?
                }
            }
            "drop" => {
                let number = self.saves.get(&int(field(s, "id"))?).copied().unwrap_or(u32::MAX);
                save::drop_save(&mut self.doc, save::DropAsk { save: number })?;
                object([])
            }
            "loadLayers" => {
                let were = doc::marks(&self.doc);
                let out = save::load_layers(&mut self.doc, Plain::read(&send(s, &[]))?)?;
                self.sent(&before, &[out.answer.as_ref()])?;
                in_place(&were, out.answer.as_ref(), vec![("trouble", out.trouble.out()), ("loaded", out.loaded.out()), ("older", out.older.out())])?
            }
            "outside" => {
                let out = outside::take_outside(&mut self.doc, Plain::read(&send(s, &[]))?)?;
                self.sent(&before, &[out.in_place.as_ref(), out.answer.as_ref()])?;
                object([("event", or_null(out.answer.as_ref(), |a| event(&a.event))), ("outside", out.outside.out())])
            }
            "recovery" => {
                let out = save::recovery(&mut self.doc, doc::Only {})?;
                object([("soh", soh(&out.bytes)?), ("companionText", out.companion_text.out()), ("leftOut", out.left_out.out())])
            }
            "cursor" => object([("moved", doc::cursor(&mut self.doc, doc::CursorAsk { at: Plain::read(field(s, "at"))? })?.moved.out())]),
            _ => return Ok(None),
        }))
    }

    /// Another copy of the state, `before`, comes to the state shown with what these answers send, one after another.
    fn sent(&self, before: &State, answers: &[Option<&doc::Answer>]) -> Res<()> {
        let mut copy = before.clone();
        for a in answers.iter().flatten().filter(|a| a.changed) {
            let Some(sent) = &a.sent else { return wrong("an answer with what it sends") };
            copy = mirror::after(&copy, sent)?;
        }
        let shown = self.doc.state();
        let pixels = |s: &State| s.companion().surface.as_ref().and_then(|s| s.pixels.as_ref()).map(|p| p.iter().map(|(f, r)| (f.clone(), r.w, r.h, r.tiles.iter().map(|t| t.as_ref().map(|t| t.px)).collect::<Vec<_>>())).collect::<Vec<_>>());
        let unsaved = |s: &State| s.companion().surface.as_ref().and_then(|s| s.unsaved.clone());
        let sorted = |s: &State| pixels(s).map(|mut p| (p.sort_by_key(|x| x.0.to_string()), p).1);
        let same_design = Arc::ptr_eq(copy.design(), shown.design()) || save_soh(copy.design(), FileVersion::Plain)? == save_soh(shown.design(), FileVersion::Plain)?;
        let (a, b) = (write_companion(copy.companion())?, write_companion(shown.companion())?);
        let line = a.lines().zip(b.lines()).find(|(a, b)| a != b);
        let files = |s: &State| pixels(s).map(|p| p.iter().map(|x| format!("{} {}x{}", x.0, x.1, x.2)).collect::<Vec<_>>());
        let images = |s: &State| unsaved(s).map(|u| u.iter().map(|(f, p)| format!("{f} {}", p.len())).collect::<Vec<_>>());
        let what = if !same_design {
            "the design".to_owned()
        } else if a != b {
            format!("the companion's text, {line:?}")
        } else if sorted(&copy) != sorted(shown) {
            format!("the pixels, {:?} for {:?}", files(&copy), files(shown))
        } else if unsaved(&copy) != unsaved(shown) {
            format!("the unsaved images, {:?} for {:?}", images(&copy), images(shown))
        } else {
            return Ok(());
        };
        Err(SohError::arg(format!("what was sent brings a copy to another state: {what}")))
    }

    fn entry(&self) -> Option<&Arc<SurfaceEntry>> {
        self.doc.companion().surface.as_ref()
    }

    /// A layer of the state shown: the file it has now, and its pixels.
    fn layer(&self, at: &LayerAt) -> Option<(Text, Option<Arc<Raster>>)> {
        let e = self.entry()?;
        let s = stack_of(e, e.textures.iter().find(|t| t.id == at.texture)?).filter(|s| s.as_read.is_none())?;
        let own = layer_file_of(s.layers.iter().find(|l| l.id == at.layer)?, at.mask)?;
        let now = pixels_at(e, &own);
        Some((own, now))
    }

    fn run(&mut self, s: &Map) -> Res<Told> {
        let (who, cx) = (Who::USER, &mut Cx::default());
        let edit = |side: Side| Edit::read(field(s, "edit").clone(), side, &mut Budget::default()).map(Command::one);
        Ok(match word(field(s, "do"))? {
            "edit" => Some(self.doc.apply(&edit(Side::Design)?, who, cx)?.event),
            "companionEdit" => Some(self.doc.apply(&edit(Side::Companion)?, who, cx)?.event),
            "amend" => told(self.doc.amend_last(&edit(Side::Design)?, who, cx)?),
            "commit" => self.commit()?,
            "undo" => told(self.doc.undo()),
            "redo" => told(self.doc.redo()),
            "takeBack" => told(self.doc.take_back()?),
            "save" => {
                let change = self.commit()?;
                let loaded = self.doc.layer_states().into_iter().filter(|l| l.loaded);
                let pixels = loaded.filter_map(|l| Some((l.file.clone(), pixels_at(self.entry()?, &l.file)?))).collect();
                self.taken.insert(int(field(s, "id"))?, Taken { pixels });
                change
            }
            "savedPixels" => {
                let wrote = match field(s, "of") {
                    Value::Null => None,
                    of => Some(self.taken.remove(&int(of)?).map(|t| t.pixels).unwrap_or_default()),
                };
                let sources: Rec<String> = Js::of(field(s, "sources"))?;
                let o = SavedPixelsO { wrote: wrote.as_ref(), moved: flag(field(s, "moved"))?, sources: Some(&sources) };
                told(self.doc.saved_pixels(&layer_files(field(s, "files"))?, &o)?)
            }
            "dropSavedSources" => {
                let one = |v: &Value| -> Res<SavedSource> {
                    let m = map(v)?;
                    Ok(SavedSource { file: Js::of(field(m, "file"))?, png: Js::of(field(m, "png"))? })
                };
                let saved = map(field(s, "saved"))?.iter().map(|(k, v)| Ok((k.clone(), one(v)?))).collect::<Res<Rec<_>>>()?;
                told(self.doc.drop_saved_sources(&saved)?)
            }
            "renameReferenceFiles" => told(self.doc.rename_reference_files(&renamed(s)?)?),
            "renameLibraryPaths" => told(self.doc.rename_library_paths(&renamed(s)?)?),
            "load" => {
                let files = map(field(s, "files"))?.iter().map(|(k, v)| {
                    let bytes = match v {
                        Value::Str(w) if w == "missing" => LayerBytes::Missing,
                        Value::Str(w) if w == "many" => LayerBytes::Many,
                        v => LayerBytes::U8s(raw(v)?.to_vec()),
                    };
                    Ok((k.to_string(), bytes))
                });
                let files = files.collect::<Res<JsMap<String, LayerBytes>>>()?;
                let states = self.doc.history_states().0;
                let of = [self.entry().cloned()].into_iter().chain(states.iter().map(|s| s.companion.surface.clone())).collect();
                let read = read_layers(Some(&ReadLayersOf::Options(of)), &files, &ReadLayersO::default())?;
                let pixels = read.pixels.iter().map(|(f, r)| (f.as_str().into(), r.clone())).collect();
                let hashes = read.hashes.iter().map(|(f, h)| (f.as_str().into(), h.as_str().into())).collect();
                told(self.doc.load_pixels(&pixels, &hashes)?)
            }
            "loadPixels" => told(self.doc.load_pixels(&Js::of(field(s, "pixels"))?, &Js::of(field(s, "hashes"))?)?),
            "takeOutside" => self.take_outside(s)?,
            "record" => {
                let (file, sha256): (Text, Text) = (Js::of(field(s, "file"))?, Js::of(field(s, "sha256"))?);
                let holds = if word(field(s, "holds"))? == "shown" {
                    self.entry().and_then(|e| pixels_at(e, &file))
                } else {
                    self.doc.file_pixels(&file).or_else(|| self.doc.file_off_record(&file).map(|r| &r.raster)).cloned()
                };
                let Some(holds) = holds else { return Ok(None) };
                self.record(&file, &sha256, &holds)?
            }
            "open" => {
                self.open(flag(field(s, "paint"))?)?;
                None
            }
            what => return Err(SohError::arg(format!("no step is a {what}"))),
        })
    }

    fn commit(&mut self) -> Res<Told> {
        if self.entry().is_none_or(|s| s.stacks.is_none()) {
            return Ok(None);
        }
        Ok(told(self.doc.settle(&settling("commitSheets"), Who::USER, &mut Cx::default())?))
    }

    fn record(&mut self, file: &Text, sha256: &Text, holds: &Arc<Raster>) -> Res<Told> {
        let wrote = holding(file, holds);
        Ok(told(self.doc.saved_pixels(&file_as(file, sha256), &SavedPixelsO { wrote: Some(&wrote), ..Default::default() })?))
    }

    fn take_outside(&mut self, s: &Map) -> Res<Told> {
        let m = map(field(s, "at"))?;
        let at = LayerAt { texture: Js::of(field(m, "texture"))?, layer: Js::of(field(m, "layer"))?, mask: flag(field(m, "mask"))? };
        let (file, sha256): (Text, Option<Text>) = (Js::of(field(s, "file"))?, Js::of(field(s, "sha256"))?);
        let Some((own, Some(now))) = self.layer(&at) else { return Ok(None) };
        let Some(e) = self.entry() else { return Ok(None) };
        let mut others: Pixels = e.pixels.as_deref().cloned().unwrap_or_default();
        others.remove(&own);
        let without = Arc::new(SurfaceEntry { pixels: Some(Arc::new(others)), ..(**e).clone() });
        let files = [(own.to_string(), LayerBytes::U8s(raw(field(s, "png"))?.to_vec()))].into_iter().collect();
        let read = read_layers(Some(&ReadLayersOf::SurfaceEntry(without)), &files, &ReadLayersO::default())?;
        let Some(raster) = read.pixels.get(&own.to_string()) else { return Ok(None) };
        let off = self.doc.file_off_record(&own).filter(|_| own == file && sha256.is_some()).cloned();
        if let Some(off) = off {
            self.record(&own, &off.sha256, &off.raster)?;
        }
        let op = TakeLayerFile { texture: at.texture.clone(), layer: at.layer.clone(), mask: at.mask, file: file.clone(), raster: shared_raster(raster, Some(&now)), sha256: sha256.clone() };
        let (cmd, cx) = (Command::one(Edit::internal(Arc::new(op))), &mut Cx::default());
        let change = if flag(field(s, "amend"))? { told(self.doc.amend_last(&cmd, Who::USER, cx)?) } else { Some(self.doc.apply(&cmd, Who::USER, cx)?.event) };
        if let (Some(sha256), Some((own, Some(now)))) = (&sha256, self.layer(&at)) {
            if own == file {
                self.doc.took_file(&file, &now, sha256);
            }
        }
        Ok(change)
    }

    /// The design opened again from its companion's text: with the paint a recovery copy has, or with none.
    fn open(&mut self, paint: bool) -> Res<()> {
        let on_disk: HashSet<Text> = self.doc.layer_states().into_iter().filter(|l| l.loaded && !l.changed).map(|l| l.file).collect();
        let read = read_companion(&write_companion(&with_cursor(self.doc.companion(), &self.doc.cursor()))?)?;
        let was = self.entry().cloned();
        let mut c = (*read).clone();
        if let Some(s) = &c.surface {
            // Objects of their own, what was one still one.
            let (mut tiles, mut rasters): (HashMap<Rev, Arc<Tile>>, HashMap<Rev, Arc<Raster>>) = Default::default();
            let mut tile = |t: &Arc<Tile>| tiles.entry(t.rev).or_insert_with(|| Arc::new(Tile { rev: Rev::mint(), px: t.px, sha256: OnceLock::new() })).clone();
            let mut raster = |r: &Arc<Raster>| {
                rasters.entry(r.rev).or_insert_with(|| Arc::new(Raster { rev: Rev::mint(), w: r.w, h: r.h, tiles: r.tiles.iter().map(|t| t.as_ref().map(&mut tile)).collect() })).clone()
            };
            let pixels: Option<Pixels> = was.as_ref().and_then(|s| s.pixels.as_ref()).filter(|p| paint && !p.is_empty()).map(|p| p.iter().map(|(f, r)| (f.clone(), raster(r))).collect());
            let unsaved = was.as_ref().and_then(|s| s.unsaved.clone()).filter(|u| paint && !u.is_empty());
            c.surface = Some(Arc::new(SurfaceEntry { pixels: pixels.map(Arc::new), unsaved, ..(**s).clone() }));
        }
        self.doc = DesignDocument::with_limits(self.doc.design().clone(), Some(Arc::new(c)), self.limits)?;
        if paint {
            let known = self.doc.layer_states().into_iter().filter(|l| l.loaded && on_disk.contains(&l.file));
            let files = known.filter_map(|l| Some((l.file.clone(), RenameLayerFilesFiles { file: l.file, sha256: Some(l.sha256?) }))).collect();
            self.doc.saved_pixels(&files, &SavedPixelsO::default())?;
        }
        self.taken.clear();
        self.saves.clear();
        self.doc.came_with = CameWith::Companion;
        Ok(())
    }

    fn step(&mut self, v: &Value) -> Res<Value> {
        let s = map(v)?;
        let run = match self.asked(s) {
            Ok(Some(a)) => Ok(Said::Answer(a)),
            Ok(None) => self.run(s).map(Said::Change),
            Err(e) => Err(e),
        };
        let said = match run {
            Ok(Said::Answer(a)) => ("answer", a),
            Ok(Said::Change(change)) => ("change", or_null(change.as_deref(), event)),
            Err(e) if e.kind == "SohError" => ("refusal", text(e.message)),
            Err(e) => return Err(e),
        };
        // The host's quiet moment, so a history never depends on timing.
        while self.doc.tidy().more {}
        let Value::Obj(mut out) = self.seen(map(field(s, "ask"))?)? else { return wrong("an object") };
        out.insert(said.0.to_owned(), said.1);
        Ok(Value::Obj(out))
    }

    /// The hash of the design of state `i` of the history, whose number is `d`.
    fn design_at(&mut self, i: usize, d: Rev) -> Res<String> {
        if let Some(h) = self.designs.get(&d) {
            return Ok(h.clone());
        }
        let Some(s) = self.doc.state_at(i) else { return wrong("a state of the history") };
        if s.design().rev != d {
            return wrong("the design that the history says the state has");
        }
        let h = sha256(&save_soh(s.design(), FileVersion::Plain)?);
        self.designs.insert(d, h.clone());
        Ok(h)
    }
    fn companion_at(&mut self, c: &Arc<Companion>) -> usize {
        // Every one is kept, so an address stands for it.
        self.companions.iter().position(|x| Arc::ptr_eq(x, c)).unwrap_or_else(|| {
            self.companions.push(c.clone());
            self.companions.len() - 1
        })
    }

    fn seen(&mut self, ask: &Map) -> Res<Value> {
        let (asked, hashes): (Vec<Text>, Vec<Text>) = (Js::of(field(ask, "files"))?, Js::of(field(ask, "hashes"))?);
        let (history, place) = self.doc.history_states();
        let had = self.companions.len();
        let mut states = vec![];
        for (i, x) in history.iter().enumerate() {
            let (d, c) = (self.design_at(i, x.design)?, self.companion_at(&x.companion));
            states.push(object([("design", text(d)), ("companion", num(c as f64)), ("label", or_null(x.label.as_deref(), text))]));
        }
        let shown = self.doc.companion().clone();
        let (d, c) = (self.design_at(place, self.doc.design().rev)?, self.companion_at(&shown));
        let mut companions = vec![];
        for (n, c) in self.companions.iter().enumerate().skip(had) {
            let s = c.surface.as_ref();
            let pixels = s.and_then(|s| s.pixels.as_ref()).into_iter().flat_map(|p| p.iter()).map(|(f, r)| Ok(Value::List(vec![f.js(), num(self.rasters.at(r.rev, r)? as f64)])));
            companions.push(object([("n", num(n as f64)), ("text", text(write_companion(c)?)), ("unsaved", or_undef(s.and_then(|s| s.unsaved.as_ref()), Js::js)), ("pixels", Value::List(pixels.collect::<Res<_>>()?))]));
        }
        let mut every: BTreeMap<usize, Arc<Raster>> = BTreeMap::new();
        let mut files = vec![];
        for f in &asked {
            let (held, off) = (self.doc.file_pixels(f).cloned(), self.doc.file_off_record(f).cloned());
            let mut number = |r: Option<&Arc<Raster>>| -> Res<Value> {
                let Some(r) = r else { return Ok(Value::Null) };
                let n = self.rasters.at(r.rev, r)?;
                every.insert(n, r.clone());
                Ok(num(n as f64))
            };
            let (a, b) = (number(held.as_ref())?, number(off.as_ref().map(|o| &o.raster))?);
            files.push(Value::List(vec![f.js(), a, or_null(off.as_ref(), |o| o.sha256.js()), b]));
        }
        for r in history.iter().map(|x| &x.companion).chain([&shown]).filter_map(|c| c.surface.as_ref()?.pixels.as_ref()).flat_map(|p| p.values()) {
            every.insert(self.rasters.at(r.rev, r)?, r.clone());
        }
        let is_file = every.iter().map(|(n, r)| Value::List(vec![num(*n as f64), Value::List(hashes.iter().enumerate().filter(|(_, h)| self.doc.is_file(r, h)).map(|(i, _)| num(i as f64)).collect())])).collect();
        let mut rasters = vec![];
        for (n, r) in std::mem::take(&mut self.rasters.fresh) {
            let tiles = r.tiles.iter().map(|t| t.as_ref().map_or(Ok(Value::Null), |t| Ok(num(self.tiles.at(t.rev, t)? as f64)))).collect::<Res<_>>()?;
            rasters.push(object([("n", num(n as f64)), ("w", num(r.w)), ("h", num(r.h)), ("tiles", Value::List(tiles))]));
        }
        let tiles = std::mem::take(&mut self.tiles.fresh).iter().map(|(n, t)| Value::List(vec![num(*n as f64), text(sha256(&t.px))])).collect();
        let layers = self.doc.layer_states().iter().map(|l| object([("file", l.file.js()), ("sha256", l.sha256.js()), ("loaded", Value::Bool(l.loaded)), ("changed", Value::Bool(l.changed))])).collect();
        let fresh = std::mem::replace(&mut self.shown, d.clone()) != d;
        let label = |l: Option<&Arc<str>>| or_null(l, |l| text(&**l));
        Ok(object([
            ("undo", label(self.doc.undo_label())),
            ("redo", label(self.doc.redo_label())),
            ("at", num(place as f64)),
            ("states", Value::List(states)),
            ("shown", object([("design", text(d)), ("companion", num(c as f64))])),
            ("companions", Value::List(companions)),
            ("rasters", Value::List(rasters)),
            ("tiles", Value::List(tiles)),
            ("files", Value::List(files)),
            ("isFile", Value::List(is_file)),
            ("layers", Value::List(layers)),
            ("offRecord", self.doc.layers_off_record().js()),
            ("layerFiles", self.doc.layer_files_in_history().js()),
            ("sourceFiles", self.doc.source_files_in_history().js()),
            ("libraryPaths", self.doc.library_paths_in_history().js()),
            ("design", if fresh && !matches!(field(ask, "brief"), Value::Bool(true)) { whole_design(self.doc.design())? } else { Value::Undef }),
        ]))
    }
}

fn file_steps(a: &[Value]) -> Res<Value> {
    let limits = Limits { pixels: float(at(a, 2))? as u64, ..Limits::default() };
    let of = match at(a, 0) {
        // A ship of real size comes as its file.
        Value::Bytes(file) => load_soh(file)?,
        _ => design(a, 0)?,
    };
    let mut doc = DesignDocument::with_limits(of, Some(companion(a, 1)?), limits)?;
    doc.came_with = match at(a, 4) {
        Value::Str(s) if s == "none" => CameWith::NoCompanion,
        Value::Str(s) if s == "unreadable" => CameWith::Unreadable,
        _ => CameWith::Companion,
    };
    let mut host = Host { doc, limits, taken: HashMap::new(), saves: HashMap::new(), companions: vec![], designs: HashMap::new(), rasters: Numbers::default(), tiles: Numbers::default(), shown: String::new() };
    let steps = list(at(a, 3))?.iter().enumerate();
    steps.map(|(i, s)| host.step(s).map_err(|e| SohError { message: format!("step {i}: {}", e.message), ..e })).collect::<Res<_>>().map(Value::List)
}

pub(super) fn register(ops: &mut Ops) {
    h_ops!(ops, "harness.fileSteps" => |a| file_steps(a));
}
