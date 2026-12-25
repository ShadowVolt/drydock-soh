// SPDX-License-Identifier: MIT
//! Committing a paint stack: the layers are drawn to one picture, reduced to the depth the texture is stored at, and
//! written on its slot or its piece of a sheet, which is what the game gets. What its colors become there is reduce.rs's
//! one rule.

use crate::checks::blueprint_v2::{compressed_size_check, CompressedSizeOptions};
use crate::checks::memory::{palette_image_bytes, png_q_image_depth};
use crate::companion::surface::{misplaced_stacks, surface_of};
use crate::companion::surface_paint::stack_at;
use crate::companion::{Companion, CompanionKey, Depth, PaintLayer, PaintStack, SurfaceEntry, SurfaceTexture, Text, TextureSource};
use crate::format::design::Design;
use crate::format::errors::{guarded, SohError};
use crate::js::json::string_value;
use crate::js::jsnum::{js_max, js_round, to_fixed, to_js_string};
use crate::js::map::{JsMap, JsSet};
use crate::model::args::{quoted, FromValue};
use crate::model::change::{ChangeEvent, PartIds};
use crate::model::edit::{Cx, Made, Op, State};
use crate::planned::Makers;
use crate::texture::atlas_sheet::option_depth;
use crate::texture::auto_density::thousands;
use crate::texture::image::{Image, PngOptions};
use crate::texture::pack_islands::recording_entry;
use crate::texture::paint::flatten::{drawn, lost_mask_faces, mask_is_shared, shared_mask_note, stack_image, stack_trouble, StackImageO};
use crate::texture::paint::reduce::{owned_by, reduce_stack, same_image, ReduceStackO, Shown};
use crate::texture::paint::stamp::{commit_mark, mark_committed, needs_commit};
use crate::texture::preview::{game_compressor, PREVIEW_ZSTD_LEVEL};
use crate::texture::slots::{redraw_texture, RedrawTextureO};
use crate::texture::source_crop::{repacked, Part, RepackedPlaces};
use crate::texture::surface_state::{piece_of, SurfaceSources};
use crate::wire::Value;
use std::fmt::Write;
use std::sync::{Arc, Mutex, PoisonError};

const COMMIT: &str = "can't commit the layers";

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.add("commitTexture", |a, _| {
        let texture = a.typed(0, "texture")?;
        Ok(Arc::new(CommitTexture { texture, o: a.typed_or_default(1, "opts")? }))
    });
    makers.add("commitTextures", |_, _| Ok(Arc::new(CommitTextures)));
}

// ------------------------------------------------------------------ the sheet from the layers' picture

/// What drawing a texture's sheet from its layers' picture made.
#[derive(Clone)]
pub struct DrawnSheet {
    pub design: Arc<Design>,
    pub places: JsMap<String, Option<RepackedPlaces>>,
    /// The part of its source each other piece of a sheet packed again holds (slots.rs redraw_texture).
    pub parts: JsMap<String, Part>,
    /// The textures of a shared sheet drawn from their layers along with this one (redraw_texture).
    pub from_layers: Vec<String>,
    pub notes: Vec<String>,
    /// The picture as stored, and how far it is from the layers'.
    pub img: Image,
    pub error: Shown,
}

#[derive(Default)]
pub struct DrawSheetO<'a> {
    pub what: &'a str,
    pub depth: Option<Depth>,
    pub dither: Option<bool>,
    /// The picture the sheet was drawn from, when known.
    pub prior: Option<Image>,
    /// What the slot holds is no earlier commit of this texture, so its palette isn't kept.
    pub fresh: bool,
    pub sources: Option<&'a SurfaceSources>,
}

/// The depth of so many bits.
fn depth_of(bits: f64) -> Depth {
    match bits {
        1.0 => Depth::One,
        8.0 => Depth::Eight,
        _ => Depth::ThirtyTwo,
    }
}

/// The PNG a slot holds.
fn png_on(d: &Design, slot: usize) -> Option<&[u8]> {
    d.head.header.slots.get(slot)?.image.as_ref().map(|i| &i.png.bytes[..])
}

/// Texture `t`'s slot (or piece of a sheet) drawn from `flat`, its layers' picture, as reduce_stack stores it at `o.depth`
/// or the texture's own setting. Nothing is written when the sheet already shows just that; the notes still say what of
/// the layers it can't show.
pub fn draw_sheet(d: &Arc<Design>, entry: &Arc<SurfaceEntry>, t: &SurfaceTexture, flat: &Image, o: &DrawSheetO<'_>) -> Result<DrawnSheet, SohError> {
    let r = reduce_stack(entry, t, &d.head.header.slots, flat, &ReduceStackO { depth: o.depth, dither: o.dither, prior: o.prior.clone(), fresh: Some(o.fresh) })?;
    if let Some(held) = &r.held {
        if same_image(&r.img, &held.img)? && (o.depth.is_none() || (r.stored_at)(&r.img) == held.depth) {
            let (notes, error) = ((r.stored)(&r.img).notes, (r.error)(&r.img));
            return Ok(DrawnSheet { design: d.clone(), places: JsMap::new(), parts: JsMap::new(), from_layers: vec![], notes, img: r.img, error });
        }
    }
    let draw = |img: &Image| {
        let png = img.to_png(&PngOptions { depth: Some(depth_of((r.stored_at)(img))), ..PngOptions::default() })?;
        redraw_texture(d, entry, t, img, &RedrawTextureO { png: Some(png), sources: o.sources, stored: Some(&*r.stored), what: o.what })
    };
    let (out, mut img) = match (draw(&r.img), &r.kept) {
        // A shared sheet with no room for the new colors beside its other pieces': the palette it has does, as best it can.
        (Err(e), Some(kept)) if e.kind != crate::ops::ARG_ERROR => (draw(kept)?, kept.clone()),
        (out, _) => (out?, r.img.clone()),
    };
    // A shared sheet packed again may have reduced its pieces together: what it holds then is what counts.
    if let Some(Some(place)) = out.places.get(&t.id.to_string()) {
        if let Some(png) = png_on(&out.design, usize::from(place.slot)) {
            let now = piece_of(&Image::from_png(png)?, place.rect.as_ref())?;
            if now.width == img.width && now.height == img.height && !same_image(&now, &img)? {
                img = now;
            }
        }
    }
    let notes = out.notes.into_iter().filter(|n| !n.ends_with("no UV changed.")).chain((r.stored)(&img).notes).collect();
    let error = (r.error)(&img);
    Ok(DrawnSheet { design: out.design, places: out.places, parts: out.parts, from_layers: out.from_layers, notes, img, error })
}

/// `entry` after texture `id`'s sheet was drawn (draw_sheet): the new places, and every stack drawn marked.
pub fn after_drawing(entry: &Arc<SurfaceEntry>, id: &Text, drew: &DrawnSheet) -> Result<Arc<SurfaceEntry>, SohError> {
    let entry = if drew.places.is_empty() {
        entry.clone()
    } else {
        Arc::new(SurfaceEntry { textures: Arc::new(repacked(&entry.textures, &drew.places, &drew.parts)), ..(**entry).clone() })
    };
    let ids: Vec<String> = std::iter::once(id.to_string()).chain(drew.from_layers.iter().cloned()).collect();
    mark_committed(&drew.design, &entry, &ids)
}

/// The compressed bytes a sheet may take: what it takes now (`png`), and half of what the design has left. None for a design whose size can't be worked out.
pub fn planned_share(d: &Arc<Design>, png: Option<&[u8]>) -> Result<Option<f64>, SohError> {
    let quick = CompressedSizeOptions { rule: None, zlib: None, exact: Some(false) };
    let Some(k) = guarded(|| compressed_size_check(d, &quick).map(Some), None)? else { return Ok(None) };
    let now = png.filter(|p| !p.is_empty()).map_or(0, |p| game_compressor(p, PREVIEW_ZSTD_LEVEL).len());
    Ok(Some(js_round(now as f64 + js_max(0.0, k.shown_limit - k.shown) / 2.0)))
}

/// What a drawn sheet costs and how far it is from its layers, and a warning when that is over the share planned for it.
fn cost_of(t: &SurfaceTexture, s: &PaintStack, flat: &Image, drew: &DrawnSheet) -> Result<(String, Option<String>), SohError> {
    let (slot, rect) = match (drew.places.get(&t.id.to_string()), &t.place) {
        (Some(Some(p)), _) => (usize::from(p.slot), p.rect.is_some()),
        (_, Some(p)) => (usize::from(p.slot), p.rect.is_some()),
        _ => return Err(SohError::arg("a sheet drawn for a texture with no place")),
    };
    let own;
    let png = if rect {
        own = drew.img.to_png(&PngOptions { depth: Some(Depth::Auto), ..PngOptions::default() })?;
        &own[..]
    } else {
        png_on(&drew.design, slot).unwrap_or(&[])
    };
    let depth = match png_q_image_depth(png) {
        1.0 => "at 1 bit",
        8.0 => "indexed",
        _ => "in full color",
    };
    let bytes = game_compressor(png, PREVIEW_ZSTD_LEVEL).len() as f64;
    let (full, colors) = (flat.color_count(), drew.img.color_count());
    let of = if full > colors { format!(" of the layers' {}", thousands(full as f64)) } else { String::new() };
    let planned = s.planned_bytes.map_or(String::new(), |p| format!(", of {} planned for it", thousands(p)));
    let cost = format!(
        "{} layers are on slot {slot} now: {} x {} px {depth}, {} {}{of} (worst error {} of 255, mean {}); {} bytes decoded, about {} compressed{planned}.",
        owned_by(&t.name.to_string()), thousands(f64::from(flat.width)), thousands(f64::from(flat.height)), thousands(colors as f64), if colors == 1 { "color" } else { "colors" },
        to_js_string(drew.error.worst), to_fixed(drew.error.mean, 3), thousands(palette_image_bytes(Some(png))), thousands(bytes)
    );
    let over = s.planned_bytes.filter(|p| bytes > *p).map(|p| {
        format!("{} is {} bytes over the compressed size planned for it. Less noise in the paint, fewer colors or a smaller size brings it back under.", t.name, thousands(bytes - p))
    });
    Ok((cost, over))
}

/// The id of the stack a texture is painted in.
fn stack_id(t: &SurfaceTexture) -> Option<&Text> {
    if let TextureSource::Stack(id) = &t.source { Some(id) } else { None }
}

/// Texture `texture` of the list and its stack, or a refusal: there must be one, painted in layers this version can draw.
fn painted_texture<'a>(d: &Arc<Design>, entry: &'a Arc<SurfaceEntry>, texture: &Text) -> Result<(&'a SurfaceTexture, Arc<PaintStack>, &'a Text), SohError> {
    let refuse = |m: String| SohError::new(format!("{COMMIT}: {m}. Nothing was changed."));
    let Some(t) = entry.textures.iter().find(|x| x.id == *texture) else { return Err(refuse(format!("there is no texture {}", quoted(Some(&string_value(&texture.to_units())))))) };
    let Some(id) = stack_id(t) else { return Err(refuse(format!("{} isn't painted in layers", t.name))) };
    let why = match stack_trouble(entry, &id.to_string()) {
        Some(why) => Some(why),
        None => misplaced_stacks(d, entry)?.into_iter().find(|x| x.texture == *texture).map(|x| x.why),
    };
    match (why, stack_at(entry, id)) {
        (None, Some(s)) => Ok((t, s, id)),
        (why, _) => Err(refuse(format!("{} can't be drawn from its layers, as {}", t.name, why.unwrap_or_default()))),
    }
}

/// A sheet drawn from its stack: what it costs, and what the user should know.
struct Committed {
    drew: DrawnSheet,
    cost: String,
    warnings: Vec<String>,
}

/// Texture `t`'s sheet drawn from its stack `s`.
fn committed(d: &Arc<Design>, entry: &Arc<SurfaceEntry>, t: &SurfaceTexture, s: &PaintStack, id: &Text, o: &CommitTextureO) -> Result<Committed, SohError> {
    let Some(flat) = stack_image(entry, &id.to_string(), &StackImageO { tiles: None, design: Some(d.clone()) })? else { return Err(SohError::arg("a stack with no picture to commit")) };
    let drew = draw_sheet(d, entry, t, &flat, &DrawSheetO { what: COMMIT, depth: o.depth, dither: o.dither, ..DrawSheetO::default() })?;
    let (cost, over) = cost_of(t, s, &flat, &drew)?;
    let size = s.size.map(f64::from);
    let shown: Vec<&PaintLayer> = s.layers.iter().filter(|l| drawn(l)).collect();
    let mut lost = vec![];
    for l in &shown {
        let n = lost_mask_faces(d, t, &size, l)?;
        if n != 0.0 {
            lost.push(format!("{}: {}", l.name, to_js_string(n)));
        }
    }
    let mut warnings: Vec<String> = over.into_iter().chain(drew.notes.iter().cloned()).collect();
    if !lost.is_empty() {
        warnings.push(format!("Some faces a layer's mask names are gone from {}, so the layer doesn't show there ({}).", t.name, lost.join("; ")));
    }
    for l in shown {
        if mask_is_shared(d, t, &size, l)? {
            warnings.push(shared_mask_note(t, l));
        }
    }
    Ok(Committed { drew, cost, warnings })
}

#[derive(Clone, Copy, Default)]
pub struct CommitTextureO {
    pub depth: Option<Depth>,
    pub dither: Option<bool>,
}

/// What a commit says: nothing of the design when only the list changed. Only a shared sheet packed again moves faces;
/// which parts then isn't said.
fn told(design_changed: bool, faces_moved: bool, notes: Vec<String>) -> ChangeEvent {
    let e = match (design_changed, faces_moved) {
        (false, _) => ChangeEvent::companion(vec![CompanionKey::Surface]),
        (true, true) => ChangeEvent::unknown(),
        (true, false) => ChangeEvent::design(PartIds::default()),
    };
    e.with_notes(notes)
}

/// commitTexture(texture, { depth?, dither? }): the layers of `texture` drawn to its sheet, as the game will show it, in
/// one step. `depth` and `dither` change how it is stored from now on; left out, it stays as it is set: 'auto' is 1 bit
/// for two tones, else indexed. The sheet keeps its palette unless that would show. A sheet already drawn from its layers
/// as they are is left alone, byte for byte. The notes give the colors, the error, what it costs and its planned share.
#[derive(Clone)]
pub struct CommitTexture {
    pub texture: Text,
    pub o: CommitTextureO,
}

impl Op for CommitTexture {
    fn label(&self) -> String {
        "Commit layers".to_string()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let (d, c, o) = (before.design(), before.companion(), &self.o);
        let entry = surface_of(d, c)?;
        // Looked for in the list as stored, so a place that can't be its own is refused as that, not as no place.
        let (t, s, id) = painted_texture(d, c.surface.as_ref().unwrap_or(&entry), &self.texture)?;
        if t.place.is_none() {
            return Err(SohError::new(format!("{COMMIT}: {} isn't on any faces, so it has no sheet. Put it on faces first. Nothing was changed.", t.name)));
        }
        if o.depth.is_none() && o.dither.is_none() && !needs_commit(d, &entry, t)? {
            return Ok(Made::new(d.clone(), told(false, false, vec![format!("{} sheet already shows its layers as they are.", owned_by(&t.name.to_string()))])));
        }
        let r = committed(d, &entry, t, &s, id, o)?;
        let mut textures = (*entry.textures).clone();
        for x in textures.iter_mut().filter(|x| x.id == t.id) {
            x.depth = o.depth.unwrap_or(x.depth);
            x.dither = o.dither.unwrap_or(x.dither);
        }
        let set = Arc::new(SurfaceEntry { textures: Arc::new(textures), ..(*entry).clone() });
        let after = after_drawing(&set, &t.id, &r.drew)?;
        let notes = std::iter::once(r.cost).chain(r.warnings).collect();
        let changed = !Arc::ptr_eq(&r.drew.design, d);
        Ok(recording_entry(Made::new(r.drew.design, told(changed, !r.drew.places.is_empty(), notes)), Some(after)))
    }
}

/// What committed_sheets answers.
#[derive(Clone)]
pub struct CommittedSheets {
    /// The design with the sheets committed, on a copy; the one given when none was out of date.
    pub design: Arc<Design>,
    /// What the user should know of the sheets just drawn: colors that moved, paint the sheet can't hold, masks that lost their faces. Empty when all is well.
    pub notes: Vec<String>,
    /// The textures on a slot whose sheet stays as it was, as their layers can't be drawn or their sheet can't hold them, and why, as the end of a sentence.
    pub uncommitted: Vec<CommittedSheetsUncommitted>,
}

#[derive(Clone, Debug)]
pub struct CommittedSheetsUncommitted {
    pub texture: Text,
    pub name: Text,
    pub why: String,
}

/// The last answer for a design, kept on it, with what it was made from.
#[derive(Default)]
pub struct CommittedHeld(Mutex<Option<Held>>);

#[derive(Clone)]
struct Held {
    key: String,
    /// None for the design it is kept on.
    design: Option<Arc<Design>>,
    notes: Vec<String>,
    uncommitted: Vec<CommittedSheetsUncommitted>,
    list: Arc<SurfaceEntry>,
    drew: Vec<String>,
}

/// committed_sheets' answer, the texture list it leaves (the new places, and the stacks drawn marked), and the names of
/// the textures that were drawn.
struct Sheets {
    out: CommittedSheets,
    list: Option<Arc<SurfaceEntry>>,
    drew: Vec<String>,
}

/// `d` with every sheet that is out of date with its layers committed, on a copy, with what to tell the user: what a save
/// writes and says, and what a render in the game's look shows. Neither `d` nor `c` changes. A texture whose layers can't
/// be drawn, or whose shared sheet can't hold them, keeps the sheet it has and is listed in `uncommitted`. The last answer
/// for a design is kept. `only`: the ids of the textures to look at; the others stay as they are, unsaid.
pub fn committed_sheets(d: &Arc<Design>, c: &Companion, only: Option<&JsSet<Text>>) -> Result<CommittedSheets, SohError> {
    sheets_of(d, c, only).map(|s| s.out)
}

/// A planner's or a commit's refusal as the end of a sentence, without the words round it.
fn reason(e: &SohError) -> String {
    let m = e.message.replacen(&format!("{COMMIT}: "), "", 1);
    match m.find("Nothing was changed.") {
        Some(at) => {
            let before = m[..at].strip_suffix(' ');
            before.map_or(m.clone(), |b| b.strip_suffix('.').unwrap_or(b).to_string())
        }
        None => m,
    }
}

fn sheets_of(d: &Arc<Design>, c: &Companion, only: Option<&JsSet<Text>>) -> Result<Sheets, SohError> {
    let same = |uncommitted| CommittedSheets { design: d.clone(), notes: vec![], uncommitted };
    let Some(entry) = c.surface.as_ref().filter(|e| e.stacks.is_some()) else { return Ok(Sheets { out: same(vec![]), list: c.surface.clone(), drew: vec![] }) };
    let misplaced = misplaced_stacks(d, entry)?;
    let wanted: Vec<&SurfaceTexture> = entry.textures.iter().filter(|t| only.is_none_or(|o| o.has(&t.id))).collect();
    let undrawn: Vec<CommittedSheetsUncommitted> = wanted
        .iter()
        .filter(|t| t.place.is_some())
        .filter_map(|t| {
            let trouble = stack_trouble(entry, &stack_id(t)?.to_string());
            let why = trouble.or_else(|| misplaced.iter().rfind(|x| x.texture == t.id).map(|x| x.why.clone()))?;
            Some(CommittedSheetsUncommitted { texture: t.id.clone(), name: t.name.clone(), why })
        })
        .collect();
    let mut due: Vec<&SurfaceTexture> = vec![];
    for t in wanted {
        if needs_commit(d, entry, t)? {
            due.push(t);
        }
    }
    if due.is_empty() {
        return Ok(Sheets { out: same(undrawn), list: Some(entry.clone()), drew: vec![] });
    }
    // The names too: the notes say them.
    let mut key = format!("{undrawn:?}");
    for t in entry.textures.iter() {
        let _ = write!(key, "{:?}", t.name);
    }
    for t in &due {
        let names: Vec<Text> = stack_id(t).and_then(|id| stack_at(entry, id)).iter().flat_map(|s| s.layers.iter().map(|l| l.name.clone())).collect();
        let _ = write!(key, "{:?}", (&t.id, t.place.as_ref().map(|p| (p.slot, p.rect)), t.depth, t.dither, commit_mark(d, entry, t)?, names));
    }
    let memo = &d.memo.get_or_init(Box::default).committed.0;
    if let Some(h) = memo.lock().unwrap_or_else(PoisonError::into_inner).clone().filter(|h| h.key == key) {
        // The stacks as they are now, with the marks and places the held answer gave: a layer's hash may have been recorded since.
        let list = if h.drew.is_empty() { entry.clone() } else { marks_of(entry, &h.list) };
        let out = CommittedSheets { design: h.design.unwrap_or_else(|| d.clone()), notes: h.notes, uncommitted: h.uncommitted };
        return Ok(Sheets { out, list: Some(list), drew: h.drew });
    }
    let mut out = same(undrawn);
    // Drawn on the list without the places that can't be their textures' own: a sheet packed again never takes one in.
    let mut list = surface_of(d, &Arc::new(c.clone()))?;
    let mut drew: Vec<String> = vec![];
    for due in due {
        let Some(t) = list.textures.iter().find(|x| x.id == due.id).cloned() else { continue };
        let Some((id, s)) = stack_id(&t).and_then(|id| Some((id, stack_at(&list, id)?))) else { continue };
        // A shared sheet drawn for another piece may have drawn this one from its layers already.
        if needs_commit(&out.design, &list, &t)? {
            let made = committed(&out.design, &list, &t, &s, id, &CommitTextureO::default()).and_then(|r| Ok((after_drawing(&list, &t.id, &r.drew)?, r)));
            match made {
                Ok((after, r)) => {
                    list = after;
                    out.design = r.drew.design;
                    out.notes.extend(r.warnings);
                }
                Err(e) if e.kind == crate::ops::ARG_ERROR || e.kind == crate::model::op_table::NOT_PORTED => return Err(e),
                Err(e) => {
                    // The planner's own words are about pins and free slots, for who plans a palette; to a save it is only room.
                    let shared = t.place.as_ref().filter(|p| p.rect.is_some() && e.message.starts_with("can't plan the palette"));
                    let why = match shared {
                        Some(p) => format!("the sheet it shares in slot {} has no room for it at {} x {} px", p.slot, thousands(f64::from(s.size[0])), thousands(f64::from(s.size[1]))),
                        None => reason(&e),
                    };
                    out.uncommitted.push(CommittedSheetsUncommitted { texture: t.id.clone(), name: t.name.clone(), why });
                    continue;
                }
            }
        }
        if !out.uncommitted.iter().any(|u| u.texture == due.id) {
            drew.push(due.name.to_string());
        }
    }
    let design = (!Arc::ptr_eq(&out.design, d)).then(|| out.design.clone());
    let held = Held { key, design, notes: out.notes.clone(), uncommitted: out.uncommitted.clone(), list: list.clone(), drew: drew.clone() };
    *memo.lock().unwrap_or_else(PoisonError::into_inner) = Some(held);
    Ok(Sheets { out, list: Some(list), drew })
}

/// `entry` with the places, parts and commit marks `from` (a list of the same textures and stacks) has.
fn marks_of(entry: &SurfaceEntry, from: &Arc<SurfaceEntry>) -> Arc<SurfaceEntry> {
    let mut textures = (*entry.textures).clone();
    for t in &mut textures {
        if let Some(x) = from.textures.iter().find(|x| x.id == t.id) {
            t.place.clone_from(&x.place);
            t.crop.clone_from(&x.crop);
        }
    }
    let marked = |(id, s): (&Text, &Arc<PaintStack>)| {
        let new = stack_at(from, id).and_then(|s| s.committed.clone()).filter(|c| s.committed.as_ref() != Some(c));
        (id.clone(), new.map_or_else(|| s.clone(), |c| Arc::new(PaintStack { committed: Some(c), ..(**s).clone() })))
    };
    let stacks = entry.stacks.iter().flat_map(|s| s.iter()).map(marked).collect();
    Arc::new(SurfaceEntry { textures: Arc::new(textures), stacks: Some(Arc::new(stacks)), ..entry.clone() })
}

/// The step that commits sheets: its design, its list, and what it says.
fn commit_made<'a>(before: &State, made: Sheets, notes: Vec<String>) -> Made<'a> {
    let (d, was) = (before.design(), &before.companion().surface);
    let changed = !Arc::ptr_eq(&made.out.design, d);
    let told = told(changed, !made.out.design.parts.same(&d.parts), notes);
    let list = made.list.filter(|l| !was.as_ref().is_some_and(|w| Arc::ptr_eq(w, l)));
    recording_entry(Made::new(made.out.design, told), list)
}

/// Every sheet that is out of date with its layers committed, as one command that says nothing in its change: for a save to
/// settle (the document's), which says committed_sheets' notes itself. One that can't be committed stays as it was.
/// `only`: as committed_sheets'.
#[derive(Clone)]
pub struct CommitSheets {
    pub only: Option<JsSet<Text>>,
}

impl Op for CommitSheets {
    fn label(&self) -> String {
        "Commit layers".to_string()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let made = sheets_of(before.design(), before.companion(), self.only.as_ref())?;
        Ok(commit_made(before, made, vec![]))
    }
}

/// Names as a sentence lists them.
fn listed(names: &[String]) -> String {
    match names {
        [first @ .., last] if !first.is_empty() => format!("{} and {last}", first.join(", ")),
        _ => names.concat(),
    }
}

/// commitTextures(): every sheet that is out of date with its layers drawn, in one step, each on the design and the list the
/// one before it left, so sheets that share a slot or have to be packed again come out as they would one at a time. A
/// texture whose layers can't be drawn, or whose shared sheet can't hold them, keeps the sheet it has and stops no other.
/// The notes name the textures drawn first, then say what committed_sheets would.
#[derive(Clone)]
pub struct CommitTextures;

impl Op for CommitTextures {
    fn label(&self) -> String {
        "Commit layers".to_string()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let mut made = sheets_of(before.design(), before.companion(), None)?;
        let mut notes = match &made.drew[..] {
            [] if made.out.uncommitted.is_empty() => vec!["Every sheet already shows its layers as they are.".to_string()],
            [] => vec![],
            [one] => vec![format!("The sheet of {one} shows its layers now.")],
            many => vec![format!("The sheets of {} show their layers now.", listed(many))],
        };
        notes.append(&mut made.out.notes);
        notes.extend(made.out.uncommitted.iter().map(|u| format!("{} keeps the sheet it had, as {}.", u.name, u.why)));
        Ok(commit_made(before, made, notes))
    }
}

/// The textures whose sheet is out of date and can be committed, in the list's order: one whose sheet can't take its layers is left out, as committed_sheets lists it.
pub fn due_commits(d: &Arc<Design>, c: &Companion) -> Result<Vec<Text>, SohError> {
    let Some(entry) = c.surface.as_ref().filter(|e| e.stacks.is_some()) else { return Ok(vec![]) };
    let mut due = vec![];
    for t in entry.textures.iter() {
        if needs_commit(d, entry, t)? {
            due.push(t.id.clone());
        }
    }
    if !due.is_empty() {
        let not = committed_sheets(d, c, None)?.uncommitted;
        due.retain(|id| !not.iter().any(|u| u.texture == *id));
    }
    Ok(due)
}

/// committed_sheets' design alone. `d` itself when every sheet is up to date.
pub fn committed_design(d: &Arc<Design>, c: &Companion) -> Result<Arc<Design>, SohError> {
    committed_sheets(d, c, None).map(|s| s.design)
}

impl FromValue for CommitTextureO {
    fn from_value(v: &Value, _: &str) -> Result<Self, SohError> {
        let refuse = |m: &str| SohError::new(format!("{COMMIT}: {m}. Nothing was changed."));
        let Value::Obj(m) = v else { return Err(refuse("the options are { depth?, dither? }")) };
        let depth = option_depth(m.get("depth")).map_err(|()| refuse("depth is 'auto', 1, 8 or 32"))?;
        let dither = match m.get("dither") {
            None | Some(Value::Undef) => None,
            Some(Value::Bool(b)) => Some(*b),
            Some(_) => return Err(refuse("dither is true or false")),
        };
        Ok(CommitTextureO { depth, dither })
    }
}
