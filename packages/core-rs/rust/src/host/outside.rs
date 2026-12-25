// SPDX-License-Identifier: MIT
//! What to do with a picture file another program changed while the design is open (core/src/host/outside.ts). Job 3.
//!
//! The original runs its steps through the host, which may put a second load of the same file in the last one's place
//! within a moment. Here the host says so (`amend`), and the steps are made on the document itself.

use crate::api::ops::doc::{answer, in_place_answer, marks, readable, Answer};
use crate::api::plain_in::raw;
use crate::api::plain_out::{plain, plain_names};
use crate::boundary::within_stop;
use crate::companion::rec::{Rec, Text};
use crate::companion::shown::by_another;
use crate::companion::surface_paint::{layer_file_of, pixels_at, stack_of, RenameLayerFilesFiles};
use crate::companion::{LayerMask, PaintStack, Raster, SurfaceEntry, SurfaceTexture, TextureSource};
use crate::format::binary::Bytes;
use crate::geometry::png::decode_png;
use crate::model::change::{ChangeEvent, Who};
use crate::model::document::{DesignDocument, Moved};
use crate::model::edit::{Command, Cx, Edit};
use crate::model::layer_files::{FileAsRead, SavedPixelsO};
use crate::texture::image::png_size;
use crate::texture::paint::files::{read_layers, LayerBytes, LayerTroubleWhy, ReadLayersO, ReadLayersOf};
use crate::texture::paint::outside::TakeLayerFile;
use crate::texture::paint::raster::{raster_of, shared_raster};
use crate::texture::paint::stack::{layer_pixels, LayerFit};
use crate::texture::paint::stamp::needs_commit;
use crate::texture::slots::{changed_uses, compared_uses, source_uses, RedrawSource, SourceUse};
use crate::texture::surface_state::SurfaceSources;
use crate::wire::{SohError, Value};
use std::sync::Arc;

named! {
    /// `Auto` only where nothing of the user's is in the way; the others once the user said so.
    pub enum OutsideHow { Auto = "auto", Use = "use", Resample = "resample" }
}
named! {
    pub enum OutsideCheck { Load = "load", Tell = "tell", Doubt = "doubt" }
}
named! {
    /// What became of the file for one layer, or for one texture that shows it (host/protocol.ts OutsideResult).
    pub enum OutsideWhat {
        Loaded = "loaded",
        Same = "same",
        Conflict = "conflict",
        Differs = "differs",
        Unsure = "unsure",
        Size = "size",
        Unreadable = "unreadable",
        Unloaded = "unloaded",
    }
}
named! {
    pub enum OutsideBecause { Redo = "redo", Undone = "undone", Moved = "moved", Part = "part", Ship = "ship" }
}
plain_names!(OutsideHow, OutsideCheck, OutsideWhat, OutsideBecause);

pub struct OutsideAsk {
    pub file: Text,
    pub png: Bytes,
    pub how: OutsideHow,
    pub label: String,
    /// The layer, or its painted mask, that had this file before a save gave it another.
    pub into: Option<OutsideInto>,
    pub check: Option<OutsideCheck>,
    /// The one texture to look at.
    pub only: Option<Text>,
    /// The other textures' source files, by the texture's id.
    pub sources: Option<Rec<Value>>,
    /// The last step took this same file in a moment ago: a new step takes its place.
    pub amend: bool,
    pub send: bool,
}
pub struct OutsideInto {
    pub texture: Text,
    pub layer: Text,
    pub mask: Option<bool>,
}
pub struct OutsideResult {
    pub texture: Text,
    pub layer: Option<Text>,
    pub done: OutsideWhat,
    pub because: Option<OutsideBecause>,
    pub size: Option<[u32; 2]>,
    /// The layer was changed here too, so resampling the file replaces that.
    pub mine: Option<bool>,
    /// The end of a sentence about the file.
    pub reason: Option<String>,
    /// The texture's sheet showed its layers until then, so it is out of date by this alone.
    pub commit: Option<bool>,
}
pub struct OutsideOut {
    /// The step made. None when none was.
    pub answer: Option<Answer>,
    /// The file's new hash recorded in every state, before or without a step. None when it wasn't.
    pub in_place: Option<Answer>,
    pub outside: Vec<OutsideResult>,
}
plain! {
    OutsideAsk { file, png, how, label, into, check, only, sources, amend, send }
    OutsideInto { texture, layer, mask }
    OutsideResult { texture, layer, done, because[?], size[?], mine[?], reason[?], commit[?] }
    OutsideOut { answer, in_place, outside }
}

/// A refusal as a value, for the places that answer with it; a fault of the call, or of the memory, is passed on.
fn heard<T>(r: Result<T, SohError>) -> Result<Result<T, SohError>, SohError> {
    match r {
        Err(e) if e.kind != "SohError" => Err(e),
        r => Ok(r),
    }
}

/// Why a picture can't be read, as the end of a sentence about its file.
fn why_unreadable(png: &[u8]) -> String {
    let said = decode_png(png, None).err().map(|e| e.message).unwrap_or_default();
    let over = said.match_indices("over ").any(|(i, w)| said[i + w.len()..].starts_with(|c: char| c.is_ascii_digit()));
    let why = if said.contains("interlaced") {
        "it is saved interlaced, which Drydock can't read"
    } else if said.contains("too large") || over {
        "it has more pixels than Drydock reads"
    } else {
        "it isn't a whole PNG that Drydock can read"
    };
    why.to_owned()
}

/// A layer, or its painted mask, of a texture list, and the file it has.
struct LayerAt<'a> {
    t: &'a SurfaceTexture,
    s: Arc<PaintStack>,
    layer: usize,
    mask: bool,
    own: Text,
}

impl LayerAt<'_> {
    fn id(&self) -> &Text {
        &self.s.layers[self.layer].id
    }
}

/// The layer (or painted mask) of the state shown whose file is `file`, or the one `into` names, whose file is another now.
fn layer_at<'a>(entry: &'a Arc<SurfaceEntry>, file: &Text, into: Option<&OutsideInto>) -> Option<LayerAt<'a>> {
    for t in entry.textures.iter() {
        let Some(s) = stack_of(entry, t).filter(|s| s.as_read.is_none()) else { continue };
        for (layer, l) in s.layers.iter().enumerate() {
            for mask in [false, true] {
                let Some(own) = layer_file_of(l, mask) else { continue };
                let it = into.map_or(own == *file, |i| mask == (i.mask == Some(true)) && t.id == i.texture && l.id == i.layer);
                if it {
                    return Some(LayerAt { t, layer, mask, own, s: s.clone() });
                }
            }
        }
    }
    None
}

/// The op `save.takeOutside`: takes a file into the document, or says what stands in the way: one result for a layer, one
/// for each texture that shows a source file, none when nothing names it. A refusal leaves the document as it was.
pub fn take_outside(d: &mut DesignDocument, a: OutsideAsk) -> Result<OutsideOut, SohError> {
    readable(d)?;
    let nothing = OutsideOut { answer: None, in_place: None, outside: vec![] };
    let Some(entry) = d.companion().surface.clone() else { return Ok(nothing) };
    match layer_at(&entry, &a.file, a.into.as_ref()) {
        Some(at) => take_layer(d, &entry, &at, &a),
        None if a.into.is_some() => Ok(nothing),
        None => take_source(d, &a, a.check, a.only.as_ref()),
    }
}

/// The step a file taken in is, or None when it changed nothing. Where the host says so it takes the last step's place, if
/// it can: not where the picture is the one from before that step, or it is refused, which a step of its own says again.
fn step(d: &mut DesignDocument, cmd: &Command, a: &OutsideAsk) -> Result<Option<Answer>, SohError> {
    let at = d.history_states().1;
    let base = at.checked_sub(1).filter(|_| a.amend && a.how == OutsideHow::Auto && d.redo_label().is_none()).and_then(|i| d.state_at(i));
    if let Some(base) = base {
        if let Ok(moved) = heard(d.amend_last(cmd, Who::USER, &mut Cx::default()))? {
            let Some(mut m) = moved.filter(Moved::changed) else { return Ok(None) };
            // The change is measured from the state shown before, so it may lack what the load has to say.
            if m.event.notes.is_empty() {
                let notes = cmd.run(&base, &mut Cx::default())?.told.notes;
                m.event = Arc::new(ChangeEvent { notes, ..(*m.event).clone() });
            }
            return answer(d, &m, None, a.send).map(Some);
        }
    }
    let moved = d.apply(cmd, Who::USER, &mut Cx::default())?;
    moved.changed().then(|| answer(d, &moved, None, a.send)).transpose()
}

/// Records in every state, with no step, that `file` holds `raster` under this hash.
fn record(d: &mut DesignDocument, file: &Text, sha256: &Text, raster: &Arc<Raster>, send: bool) -> Result<Option<Answer>, SohError> {
    let files = [(file.clone(), RenameLayerFilesFiles { file: file.clone(), sha256: Some(sha256.clone()) })].into_iter().collect();
    let wrote = [(file.clone(), raster.clone())].into_iter().collect();
    let were = marks(d);
    let moved = d.saved_pixels(&files, &SavedPixelsO { wrote: Some(&wrote), ..SavedPixelsO::default() })?;
    in_place_answer(d, moved, &were, send)
}

fn take_layer(d: &mut DesignDocument, entry: &Arc<SurfaceEntry>, at: &LayerAt<'_>, a: &OutsideAsk) -> Result<OutsideOut, SohError> {
    let (own, l) = (&at.own, &at.s.layers[at.layer]);
    let elsewhere = *own != a.file;
    let result = |done: OutsideWhat| OutsideResult { texture: at.t.id.clone(), layer: Some(at.id().clone()), done, because: None, size: None, mine: None, reason: None, commit: None };
    let said = |r: OutsideResult| Ok(OutsideOut { answer: None, in_place: None, outside: vec![r] });
    let unreadable = |reason: String| said(OutsideResult { reason: Some(reason), ..result(OutsideWhat::Unreadable) });
    let conflict = |because: Option<OutsideBecause>| said(OutsideResult { because, ..result(OutsideWhat::Conflict) });
    let Some(now) = pixels_at(entry, own) else { return said(result(OutsideWhat::Unloaded)) };
    let recorded = match &l.mask {
        Some(LayerMask::File { sha256, .. }) if at.mask => sha256.as_ref(),
        _ => l.sha256.as_ref(),
    };
    // Read at the open as another program had left it: the layer shows that file, whatever the design has on record.
    let off = d.file_off_record(own).filter(|_| !elsewhere).cloned();
    // The pixels the file held when it was last read or written.
    let held = d.file_pixels(own).cloned().or_else(|| off.as_ref().map(|o| o.raster.clone())).filter(|_| !elsewhere);
    let changed_here = held.as_ref().is_none_or(|h| h.rev != now.rev);
    // Not what the file held last, but what it held before: a load of it was undone, and nothing was changed here.
    let undone = !elsewhere && changed_here && recorded.is_some_and(|h| d.is_file(&now, h));
    // The file without its pixels, so it is read as at an open: its header, its size and the paint held altogether are
    // checked first.
    let mut others = entry.pixels.as_deref().cloned().unwrap_or_default();
    others.remove(own);
    let without = Arc::new(SurfaceEntry { pixels: Some(Arc::new(others)), ..(**entry).clone() });
    let files = [(own.to_string(), LayerBytes::U8s(a.png.to_vec()))].into_iter().collect();
    let read = read_layers(Some(&ReadLayersOf::SurfaceEntry(without)), &files, &ReadLayersO::default())?;
    let key = own.to_string();
    let (Some(raster), Some(sha256)) = (read.pixels.get(&key), read.hashes.get(&key)) else {
        let why = read.trouble.first();
        return match why.map(|t| t.why) {
            Some(LayerTroubleWhy::Cap) => unreadable("it is past the 512 MB of paint Drydock loads for one design".to_owned()),
            Some(LayerTroubleWhy::Size) if a.how == OutsideHow::Resample => match heard(layer_pixels(&a.png, at.s.size, "", Some(LayerFit::Resample)))? {
                Ok(fitted) => taken(d, entry, at, a, raster_of(&fitted, Some(&now)), None, None),
                Err(_) => unreadable(why_unreadable(&a.png)),
            },
            Some(LayerTroubleWhy::Size) => {
                let size = why.and_then(|t| t.size).map(|s| s.map(|x| x as u32));
                said(OutsideResult { size, mine: (!elsewhere && !undone && changed_here).then_some(true), ..result(OutsideWhat::Size) })
            }
            _ => unreadable(why_unreadable(&a.png)),
        };
    };
    let sha256: Text = sha256.as_str().into();
    let same = |d: &mut DesignDocument, holds: &Arc<Raster>| {
        let on_record = d.layer_states().into_iter().find(|x| x.file == *own).is_some_and(|x| x.sha256.as_ref() == Some(&sha256));
        let known = on_record && d.file_pixels(own).is_some_and(|r| r.rev == holds.rev);
        let in_place = if elsewhere || known { None } else { record(d, own, &sha256, holds, a.send)? };
        Ok(OutsideOut { answer: None, in_place, outside: vec![result(OutsideWhat::Same)] })
    };
    let next = shared_raster(raster, Some(&now));
    // The very pixels it has. With the user's yes a layer in another file goes back to this one all the same.
    if next.rev == now.rev && !(elsewhere && a.how == OutsideHow::Use) {
        return same(d, &now);
    }
    // The pixels the file had already, in new bytes: the other program changed nothing a layer holds.
    if let Some(held) = held.filter(|h| changed_here && shared_raster(raster, Some(h)).rev == h.rev) {
        return same(d, &held);
    }
    if a.how == OutsideHow::Auto {
        if elsewhere {
            return conflict(Some(OutsideBecause::Moved));
        }
        if undone {
            return conflict(Some(OutsideBecause::Undone));
        }
        if changed_here {
            return conflict(None);
        }
        if d.redo_label().is_some() {
            return conflict(Some(OutsideBecause::Redo));
        }
    }
    taken(d, entry, at, a, next, Some(sha256), off)
}

/// The layer takes these pixels. `sha256`: the file's hash, None when they were fitted to the layer and so aren't the
/// file's. `off`: the file as it was read, where the design has another on record.
fn taken(d: &mut DesignDocument, entry: &Arc<SurfaceEntry>, at: &LayerAt<'_>, a: &OutsideAsk, raster: Arc<Raster>, sha256: Option<Text>, off: Option<FileAsRead>) -> Result<OutsideOut, SohError> {
    let commit = at.t.place.is_some() && !needs_commit(d.design(), entry, at.t)?;
    let take = TakeLayerFile { texture: at.t.id.clone(), layer: at.id().clone(), mask: at.mask, file: a.file.clone(), raster, sha256: sha256.clone() };
    let cmd = Command::one(Edit::internal(Arc::new(take))).named(a.label.as_str());
    // The states before this step show what the file held until now, or paint over that: on record, an undo is told from paint.
    let mut in_place = None;
    if let Some(off) = off.filter(|_| sha256.is_some()) {
        // Whatever refuses the step refuses it before anything is recorded.
        cmd.run(d.state(), &mut Cx::default())?;
        within_stop()?;
        in_place = record(d, &at.own, &off.sha256, &off.raster, a.send)?;
    }
    let answer = step(d, &cmd, a)?;
    let into = OutsideInto { texture: at.t.id.clone(), layer: at.id().clone(), mask: Some(at.mask) };
    let after = d.companion().surface.clone();
    let holds = after.as_ref().filter(|s| layer_at(s, &a.file, Some(&into)).is_some_and(|x| x.own == a.file)).and_then(|s| pixels_at(s, &a.file));
    if let Some((sha256, holds)) = sha256.zip(holds) {
        d.took_file(&a.file, &holds, &sha256);
    }
    let done = if answer.is_some() { OutsideWhat::Loaded } else { OutsideWhat::Same };
    let commit = (answer.is_some() && commit).then_some(true);
    Ok(OutsideOut { answer, in_place, outside: vec![OutsideResult { texture: into.texture, layer: Some(into.layer), done, because: None, size: None, mine: None, reason: None, commit }] })
}

fn take_source(d: &mut DesignDocument, a: &OutsideAsk, check: Option<OutsideCheck>, only: Option<&Text>) -> Result<OutsideOut, SohError> {
    let one = |id: &Text, done: OutsideWhat| OutsideResult { texture: id.clone(), layer: None, done, because: None, size: None, mine: None, reason: None, commit: None };
    let unreadable = |ids: &[Text], reason: &str| ids.iter().map(|id| OutsideResult { reason: Some(reason.to_owned()), ..one(id, OutsideWhat::Unreadable) }).collect::<Vec<_>>();
    let conflict = |ids: &[Text], because: OutsideBecause| ids.iter().map(|id| OutsideResult { because: Some(because), ..one(id, OutsideWhat::Conflict) }).collect::<Vec<_>>();
    let said = |outside: Vec<OutsideResult>| Ok(OutsideOut { answer: None, in_place: None, outside });
    let shows = |t: &&SurfaceTexture| matches!(&t.source, TextureSource::File { file, .. } if *file == a.file) && t.place.is_some() && only.is_none_or(|o| t.id == *o);
    let named: Vec<Text> = d.companion().surface.iter().flat_map(|s| s.textures.iter()).filter(shows).map(|t| t.id.clone()).collect();
    if named.is_empty() {
        return said(vec![]);
    }
    let may_redo = d.redo_label().is_some();
    match check {
        // The file has changed, and the design may have too: each place that doesn't plainly show the file is told of.
        Some(OutsideCheck::Doubt) => {
            let Ok(uses) = heard(compared_uses(d.design(), d.companion(), &a.file, &a.png))? else { return said(unreadable(&named, &why_unreadable(&a.png))) };
            let what = |another: Option<bool>| match another {
                None => OutsideWhat::Unsure,
                Some(true) => OutsideWhat::Differs,
                Some(false) => OutsideWhat::Same,
            };
            return said(uses.iter().filter(|(u, _)| named.contains(&u.id)).map(|(u, another)| one(&u.id, what(*another))).collect());
        }
        // Only a picture that is another for certain, and no word of any other.
        Some(check) => {
            let sure = if may_redo { vec![] } else { heard(changed_uses(d.design(), d.companion(), &a.file, &a.png))?.unwrap_or_default() };
            return match &sure[..] {
                [] => said(vec![]),
                _ if check == OutsideCheck::Tell => said(sure.iter().map(|u| one(&u.id, OutsideWhat::Differs)).collect()),
                [u] => take_source(d, a, None, Some(&u.id)),
                _ => take_source(d, a, None, only),
            };
        }
        None => {}
    }
    let Ok(size) = png_size(&a.png) else { return said(unreadable(&named, &why_unreadable(&a.png))) };
    let uses = source_uses(d.design(), d.companion(), &a.file, &size)?;
    let (go, left): (Vec<_>, Vec<_>) = uses.into_iter().filter(|u| named.contains(&u.id)).partition(|u| !u.ask || a.how == OutsideHow::Use);
    let ids = |l: Vec<SourceUse>| l.into_iter().map(|u| u.id).collect::<Vec<Text>>();
    let (mut go, mut waiting) = (ids(go), conflict(&ids(left), OutsideBecause::Part));
    // Nor over a picture another program put in the ship since the last save, unless it is the file's.
    let entry = d.companion().surface.clone().filter(|_| a.how == OutsideHow::Auto);
    let theirs = |id: &Text| entry.as_ref().is_some_and(|e| e.textures.iter().find(|t| t.id == *id).is_some_and(|t| by_another(d.design(), e, t)));
    let theirs: Vec<Text> = go.iter().filter(|id| theirs(id)).cloned().collect();
    if !theirs.is_empty() {
        go.retain(|id| !theirs.contains(id));
        waiting.extend(match heard(compared_uses(d.design(), d.companion(), &a.file, &a.png))? {
            Ok(uses) => {
                let same = |id: &Text| uses.iter().any(|(u, another)| u.id == *id && *another == Some(false));
                theirs.iter().flat_map(|id| if same(id) { vec![one(id, OutsideWhat::Same)] } else { conflict(std::slice::from_ref(id), OutsideBecause::Ship) }).collect()
            }
            Err(_) => unreadable(&theirs, &why_unreadable(&a.png)),
        });
    }
    let with_waiting = |mut l: Vec<OutsideResult>| {
        l.extend(waiting);
        l
    };
    if go.is_empty() {
        return said(with_waiting(vec![]));
    }
    let mut sources = SurfaceSources::new();
    for (id, png) in a.sources.iter().flat_map(|s| s.iter()) {
        sources.set(id.to_string(), raw(png)?.to_vec());
    }
    let redraw = RedrawSource { file: a.file.clone(), png: a.png.to_vec(), only: Some(go.clone()), sources: Some(sources) };
    let cmd = Command::one(Edit::internal(Arc::new(redraw))).named(a.label.as_str());
    let made = if a.how == OutsideHow::Auto && may_redo {
        // Asked only when the picture is another: run on the state shown, and nothing kept of it.
        heard(cmd.run(d.state(), &mut Cx::default()))?.map(|would| {
            let same = would.state.design().rev == d.design().rev;
            (None, if same { go.iter().map(|id| one(id, OutsideWhat::Same)).collect() } else { conflict(&go, OutsideBecause::Redo) })
        })
    } else {
        heard(step(d, &cmd, a))?.map(|answer| {
            let done = if answer.is_some() { OutsideWhat::Loaded } else { OutsideWhat::Same };
            (answer, go.iter().map(|id| one(id, done)).collect())
        })
    };
    match made {
        Ok((answer, outside)) => Ok(OutsideOut { answer, in_place: None, outside: with_waiting(outside) }),
        Err(e) => {
            // Core's own words when the picture can be read and the sheet can't take it.
            let reason = if decode_png(&a.png, None).is_ok() { bare(&e.message).to_owned() } else { why_unreadable(&a.png) };
            said(with_waiting(unreadable(&go, &reason)))
        }
    }
}

/// A refusal without the name of what was refused in front and what follows its reason.
fn bare(m: &str) -> &str {
    let m = m.find(':').and_then(|i| m[i + 1..].strip_prefix(' ')).unwrap_or(m);
    let m = m.find(" Nothing was changed.").map_or(m, |i| m[..i].strip_suffix('.').unwrap_or(&m[..i]));
    m.strip_suffix('.').unwrap_or(m)
}
