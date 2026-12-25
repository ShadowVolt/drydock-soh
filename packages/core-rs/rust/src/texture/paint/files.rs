// SPDX-License-Identifier: MIT
//! Paint layers as their PNG files (texture/paint/files.ts): the bytes a host read from the textures folder to the pixels
//! the design holds, and back. A file that can't be used is left out and named, so its texture keeps its last committed
//! sheet. Each size is read from the PNG's header and held to the layers' before anything is decoded. The host reads and
//! writes the files.

use crate::companion::surface_paint::{layer_records, stack_files, stack_of};
use crate::companion::{PaintStack, Raster, SurfaceEntry, Text, Tile, TILE_BYTES};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::header::IMAGE_WRITE_LIMIT_PX;
use crate::geometry::png::decode_png;
use crate::geometry::png_encode::{encode_png_rgba, EncodePngRgbaO};
use crate::js::jsnum::to_js_string;
use crate::js::map::{JsMap, JsSet};
use crate::ops::ARG_ERROR;
use crate::planned::Makers;
use crate::texture::image::{png_size, thousands, Image};
use crate::texture::paint::raster::{image_of, raster, raster_of};
use crate::texture::paint::sha256::{digest, sha256};
use crate::texture::paint::stamp::needs_commit;
use crate::vec3::Vec2;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError, Weak};

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// The most layer pixels a host loads for one design, as much as the undo history and a recovery copy hold: past it a layer stays unread, and says so.
pub const MAX_LAYER_PIXELS: f64 = 512.0 * 1024.0 * 1024.0;

/// The most layer files a host reads for one design, and the most bytes of them, one file after another.
pub const MAX_LAYER_FILES: f64 = 512.0;

pub const MAX_LAYER_FILE_BYTES: f64 = 1024.0 * 1024.0 * 1024.0;

/// What a host gives for a layer's file: its bytes, 'missing' when it isn't there or can't be read, or 'many' when it wasn't read as the design has too many.
#[derive(Clone)]
pub enum LayerBytes {
    U8s(Vec<u8>),
    Missing,
    Many,
}

/// A layer file the user should know of, and the texture that shows it. 'changed' and 'unrecorded' load: their bytes aren't
/// those the design recorded, or it recorded none. The others don't: the file is missing, isn't a picture, has another size
/// than its layers (`size`, then `layers`), or is past what is read or held at once.
#[derive(Clone)]
pub struct LayerTrouble {
    pub file: String,
    pub texture: String,
    pub why: LayerTroubleWhy,
    pub size: Option<Vec2>,
    pub layers: Option<Vec2>,
    /// Only another state of the history uses the file, so the user meets it with Undo or Redo.
    pub past: Option<bool>,
}

named! {
    /// A layer file the user should know of, and the texture that shows it. 'changed' and 'unrecorded' load: their bytes aren't those the design recorded, or it recorded none.
    pub enum LayerTroubleWhy {
        Changed = "changed",
        Unrecorded = "unrecorded",
        Missing = "missing",
        Unreadable = "unreadable",
        Size = "size",
        Cap = "cap",
        Many = "many",
    }
}

/// What readLayers makes of the files: the pixels and the hash of each it could use, and those the user should know of.
#[derive(Clone)]
pub struct LayersRead {
    pub pixels: JsMap<String, Arc<Raster>>,
    pub hashes: JsMap<String, String>,
    pub trouble: Vec<LayerTrouble>,
}

/// A texture list, or those of every state of a history, the one shown first.
#[derive(Clone)]
pub enum ReadLayersOf {
    SurfaceEntry(Arc<SurfaceEntry>),
    Options(Vec<Option<Arc<SurfaceEntry>>>),
}

#[derive(Clone, Default)]
pub struct ReadLayersO {
    /// The most the loaded layers take, each file's own tiles counted once; MAX_LAYER_PIXELS when left out.
    pub max_bytes: Option<f64>,
}

/// The files made that a caller still holds, by raster.
static ENCODED: Mutex<Vec<(Weak<Raster>, Weak<[u8]>)>> = Mutex::new(Vec::new());

/// A layer's file: full color with its see-through texels' color kept, packed quickly (zlib level 1), as it is written often.
pub fn layer_png(r: &Arc<Raster>) -> Result<Arc<[u8]>, SohError> {
    let lock = || ENCODED.lock().unwrap_or_else(PoisonError::into_inner);
    let this = Arc::downgrade(r);
    if let Some(png) = lock().iter().find(|(of, _)| of.ptr_eq(&this)).and_then(|(_, png)| png.upgrade()) {
        return Ok(png);
    }
    let png: Arc<[u8]> = encode_png_rgba(r.w, r.h, &image_of(r)?.data, &EncodePngRgbaO { level: Some(1.0) })?.into();
    let mut held = lock();
    held.retain(|(_, png)| png.strong_count() > 0);
    held.push((this, Arc::downgrade(&png)));
    Ok(png)
}

/// The picture in a layer's file. Full-color PNGs, which Drydock writes, are taken row by row; others go the long way.
fn layer_image(png: &[u8], [w, h]: Vec2) -> Result<Image, SohError> {
    if png.get(24..26) != Some(&[8, 6]) {
        return Image::from_png(png);
    }
    let d = decode_png(png, None)?;
    if f64::from(d.width) != w || f64::from(d.height) != h {
        return Err(SohError::new("the PNG does not match its own IHDR header"));
    }
    let mut img = Image::new(w, h, None)?;
    for (to, row) in img.data.chunks_exact_mut(d.width as usize * 4).zip(&d.rows) {
        to.copy_from_slice(row);
    }
    Ok(img)
}

/// The bytes a raster's tiles take, each object once.
fn held_bytes(r: &Raster) -> f64 {
    let each: HashSet<*const Tile> = r.tiles.iter().flatten().map(Arc::as_ptr).collect();
    (each.len() * TILE_BYTES) as f64
}

/// Tiles by their hash, which each keeps, so that those of the same bytes become one.
#[derive(Default)]
struct Shared(HashMap<[u8; 32], Arc<Tile>>);

impl Shared {
    /// The first tile met with the bytes of `t`.
    fn one(&mut self, t: &Arc<Tile>) -> Arc<Tile> {
        self.0.entry(*t.sha256.get_or_init(|| digest(&t.px))).or_insert_with(|| t.clone()).clone()
    }
}

/// The texture that shows a file, and what is on record of it.
struct Owner {
    name: Text,
    s: Arc<PaintStack>,
    recorded: Option<Text>,
    past: bool,
}

/// The pixels of the layers of `of` that aren't loaded, from `files`: what the host read for each, by the path the list names;
/// a file it doesn't name is passed over, so a host can read them one at a time. `of`: a texture list, or those of every state
/// of a history, the one shown first, where a file is read when any of them still needs it. One whose bytes aren't those the
/// list recorded is used as it is now, and is in `trouble`. Tiles of the same bytes are one object, those loaded before among
/// them.
pub fn read_layers(of: Option<&ReadLayersOf>, files: &JsMap<String, LayerBytes>, o: &ReadLayersO) -> Result<LayersRead, SohError> {
    let mut out = LayersRead { pixels: JsMap::new(), hashes: JsMap::new(), trouble: vec![] };
    let mut entries: Vec<&Arc<SurfaceEntry>> = vec![];
    let given: Vec<Option<&Arc<SurfaceEntry>>> = match of {
        None => vec![],
        Some(ReadLayersOf::SurfaceEntry(e)) => vec![Some(e)],
        Some(ReadLayersOf::Options(l)) => l.iter().map(Option::as_ref).collect(),
    };
    for e in given.into_iter().flatten() {
        if !entries.iter().any(|x| Arc::ptr_eq(x, e)) {
            entries.push(e);
        }
    }
    // Each file's texture, the first that shows it in the first list that has no pixels for it; a stack no texture shows needs none.
    let mut owners: JsMap<String, Owner> = JsMap::new();
    for (i, entry) in entries.iter().enumerate() {
        let mut records: Option<HashMap<Text, Option<Text>>> = None;
        for t in entry.textures.iter() {
            let Some(s) = stack_of(entry, t).filter(|s| s.as_read.is_none()) else { continue };
            for f in stack_files(&s) {
                let file = f.to_string();
                if !files.has(&file) || owners.has(&file) || entry.pixels.as_ref().is_some_and(|p| p.get(&f).is_some()) {
                    continue;
                }
                let records = records.get_or_insert_with(|| layer_records(Some(entry)).into_iter().map(|l| (l.file, l.sha256)).collect());
                if let Some(recorded) = records.get(&f) {
                    owners.set(file, Owner { name: t.name.clone(), s: s.clone(), recorded: recorded.clone(), past: i > 0 });
                }
            }
        }
    }
    if owners.is_empty() {
        return Ok(out);
    }
    let mut tiles = Shared::default();
    // What is held already, each file once, as the first list that has it shows it.
    let mut held: JsMap<&Text, &Arc<Raster>> = JsMap::new();
    for (f, r) in entries.iter().filter_map(|e| e.pixels.as_ref()).flat_map(|p| p.iter()) {
        held.get_or_set(f, || r);
    }
    let mut bytes = 0.0;
    let mut met = HashSet::new();
    for r in held.values().filter(|r| met.insert(Arc::as_ptr(r))) {
        bytes += held_bytes(r);
        r.tiles.iter().flatten().for_each(|t| drop(tiles.one(t)));
    }
    let most = o.max_bytes.unwrap_or(MAX_LAYER_PIXELS);
    for (file, owner) in owners.iter() {
        let trouble = |why| LayerTrouble { file: file.clone(), texture: owner.name.to_string(), why, size: None, layers: None, past: owner.past.then_some(true) };
        let png = match files.get(file) {
            Some(LayerBytes::U8s(b)) => b,
            Some(LayerBytes::Many) => {
                out.trouble.push(trouble(LayerTroubleWhy::Many));
                continue;
            }
            _ => {
                out.trouble.push(trouble(LayerTroubleWhy::Missing));
                continue;
            }
        };
        // A strip's picture has a size of its own; every other file is of its layers' size.
        let strip = owner.s.layers.iter().flat_map(|l| l.recipe.iter().flat_map(|r| r.pictures())).any(|p| p.file.to_string() == *file);
        let size = (!strip).then_some(owner.s.size);
        match read_one(png, size, &mut tiles, most - bytes) {
            Ok(Read::Raster(r)) => {
                bytes += held_bytes(&r);
                let hash = sha256(png);
                if !owner.recorded.as_ref().is_some_and(|h| *h == *hash) {
                    out.trouble.push(trouble(if owner.recorded.is_none() { LayerTroubleWhy::Unrecorded } else { LayerTroubleWhy::Changed }));
                }
                out.pixels.set(file.clone(), r);
                out.hashes.set(file.clone(), hash);
            }
            Ok(Read::Size(size)) => out.trouble.push(LayerTrouble { size: Some(size), layers: Some(owner.s.size.map(f64::from)), ..trouble(LayerTroubleWhy::Size) }),
            Ok(Read::Cap) => out.trouble.push(trouble(LayerTroubleWhy::Cap)),
            Err(e) if e.kind == ARG_ERROR => return Err(e),
            Err(_) => out.trouble.push(trouble(LayerTroubleWhy::Unreadable)),
        }
    }
    Ok(out)
}

/// What reading one file came to.
enum Read {
    Raster(Arc<Raster>),
    /// Of another size than its layers.
    Size(Vec2),
    /// More than may still be held.
    Cap,
}

/// `of`: the size the picture has to have, when it has to have one.
fn read_one(png: &[u8], of: Option<[u16; 2]>, tiles: &mut Shared, room: f64) -> Result<Read, SohError> {
    let size = png_size(png)?;
    if of.is_some_and(|s| size != s.map(f64::from)) || size.iter().any(|x| *x > f64::from(IMAGE_WRITE_LIMIT_PX)) {
        return Ok(Read::Size(size));
    }
    if room <= 0.0 {
        return Ok(Read::Cap);
    }
    let read = raster_of(&layer_image(png, size)?, None);
    let r = raster(read.w, read.h, read.tiles.iter().map(|t| t.as_ref().map(|t| tiles.one(t))).collect());
    Ok(if held_bytes(&r) > room { Read::Cap } else { Read::Raster(r) })
}

const NAMED: usize = 3;

/// The names, each once.
fn once<'a>(names: impl Iterator<Item = &'a str>) -> Vec<&'a str> {
    names.collect::<JsSet<&str>>().iter().copied().collect()
}

/// The first few of `names`, and how many more there are.
fn some(names: &[&str]) -> String {
    let shown = &names[..names.len().min(NAMED)];
    match (names.len() - shown.len(), shown) {
        (0, []) => String::new(),
        (0, [one]) => (*one).to_owned(),
        (0, [first @ .., last]) => format!("{} and {last}", first.join(", ")),
        (more, _) => format!("{} and {} more", shown.join(", "), thousands(more as f64)),
    }
}

/// What the user reads of `trouble`: a line for a file alone, one line for all the files in the same trouble. `older`: the
/// textures whose sheet wasn't drawn from the layers as they were loaded (none when left out).
pub fn layer_notes(trouble: &[LayerTrouble], older: Option<&[String]>) -> Vec<String> {
    use LayerTroubleWhy::*;
    let mut kinds: JsMap<(&'static str, bool), Vec<&LayerTrouble>> = JsMap::new();
    for t in trouble {
        kinds.get_or_set((t.why.name(), t.past == Some(true)), Vec::new).push(t);
    }
    let mut out: Vec<String> = kinds.iter().filter_map(|((_, past), list)| Some(note_of(list.first()?, list, *past))).collect();
    fn note_of(f: &LayerTrouble, list: &[&LayerTrouble], past: bool) -> String {
        let one = list.len() == 1;
        let (files, names) = (format!("{} layer files", thousands(list.len() as f64)), some(&once(list.iter().map(|t| &*t.file))));
        let shows = once(list.iter().map(|t| &*t.texture));
        let (single, textures) = (shows.len() == 1, some(&shows));
        if matches!(f.why, Changed | Unrecorded) {
            let lead = match (f.why == Changed, one) {
                (true, true) => format!("{} doesn't match the design's record of it", f.file),
                (true, false) => format!("{files} don't match the design's record of them ({names})"),
                (false, true) => format!("The design has no record of what {} held", f.file),
                (false, false) => format!("The design has no record of what {files} held ({names})"),
            };
            return match (past, one) {
                (true, true) => format!("{lead}, so if you bring the layer back with Undo, it shows the file as it is now. When you then save, the layer goes into a new file and this one stays as it is."),
                (true, false) => format!("{lead}, so if you bring the layers that use them back with Undo, they show the files as they are now. When you then save, those layers go into new files and these stay as they are."),
                (false, true) => format!("{lead}, so {}'s layer shows the file as it is now. When you save, the layer goes into a new file and this one stays as it is.", f.texture),
                (false, false) => format!("{lead}, so the layers that use them show the files as they are now. When you save, those layers go into new files and these stay as they are."),
            };
        }
        let is = if one { "is" } else { "are" };
        let what = match (f.why, f.size.zip(f.layers)) {
            (Missing, _) => format!("{is}n't in the textures folder or can't be read"),
            (Unreadable, _) => if one { "isn't a picture Drydock can read" } else { "aren't pictures Drydock can read" }.to_owned(),
            (Size, Some((size, layers))) if one => {
                let [w, h, lw, lh] = [size[0], size[1], layers[0], layers[1]].map(to_js_string);
                format!("is {w} x {h} px and its layers are {lw} x {lh}")
            }
            (Size, _) => "aren't the size of their layers".to_owned(),
            (Cap, _) => format!("{is} past the 512 MB of paint Drydock loads for one design"),
            _ => format!("{is} past the number or size of layer files Drydock reads for one design"),
        };
        let kept = match (matches!(f.why, Cap | Many), one) {
            (false, _) => "",
            (true, true) => " The file stays part of the design.",
            (true, false) => " The files stay part of the design.",
        };
        let back = if past { format!("If you bring the {} back with Undo, ", if one { "layer" } else { "layers" }) } else { String::new() };
        let which = if one { format!("{} layer file {}", if single { "its" } else { "their" }, f.file) } else { files };
        let named = if one { String::new() } else { format!(" ({names})") };
        format!("{back}{textures} {} last committed sheet and can't be painted on, as {which} {what}{named}.{kept}", if single { "shows its" } else { "show their" })
    }
    let older = once(older.unwrap_or(&[]).iter().map(String::as_str));
    if !older.is_empty() {
        let (sheets, their, them) = if older.len() > 1 { ("sheets", "their", "them") } else { ("sheet", "its", "it") };
        out.push(format!("The {sheets} the design holds for {} may be older than {their} layers until a save draws {them} again.", some(&older)));
    }
    out
}

/// Of the textures that show one of `loaded`, the layer files just given their pixels: the names of those whose sheet wasn't
/// drawn from their layers, when one of these is in `changed` (a file that isn't the one on record). A texture is looked at once
/// all its layers are loaded.
pub fn older_sheets(d: &Arc<Design>, entry: Option<&Arc<SurfaceEntry>>, loaded: &[String], changed: &JsSet<String>) -> Result<Vec<String>, SohError> {
    let Some(entry) = entry.filter(|_| !loaded.is_empty() && !changed.is_empty()) else { return Ok(vec![]) };
    let mut out = vec![];
    for t in entry.textures.iter() {
        let Some(s) = stack_of(entry, t).filter(|s| s.as_read.is_none()) else { continue };
        let files: Vec<String> = stack_files(&s).iter().map(Text::to_string).collect();
        if loaded.iter().any(|f| files.contains(f)) && files.iter().any(|f| changed.has(f)) && needs_commit(d, entry, t)? {
            out.push(t.name.to_string());
        }
    }
    Ok(out)
}
