// SPDX-License-Identifier: MIT
//! Painting a texture in layers: the edits (texture/paint/stack.ts). startStack turns a texture's picture into a stack;
//! addLayer and the edits below it change the layers. Each is one undo step, and changes the companion only: the sheet in the
//! slot stays as it is until a commit draws it (commit.rs). An edit that would lose a layer this version can't use is refused.

use crate::render::library::library_texture_rule;
use crate::companion::surface::surface_of;
use crate::companion::surface_sheets::{fonts_of, read_screen_recipe, read_text_recipe, write_recipe, FontName, PxRect, Recipe};
use crate::companion::surface_paint::{files_named, lower, new_layer_file, pixels_at, read_fill, read_mask, stack_at, stack_of, with_stack, write_layer, BLENDS, LAYER_KINDS};
use crate::companion::{Blend, Companion, CompanionKey, LayerFill, LayerKind, LayerMask, PaintLayer, PaintStack, Rec, SurfaceEntry, SurfaceTexture, Text, TextureSource};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::geometry::png::{decode_png, pixel_rgba};
use crate::format::header::{IMAGE_WRITE_LIMIT_PX, LIBRARY_TEXTURE_COUNT};
use crate::js::json::{string_value, stringify, Map};
use crate::js::jsnum::{is_js_whitespace, js_max, js_round, to_js_string};
use crate::js::map::JsSet;
use crate::model::args::{field, is_int, units_of, FromValue};
use crate::model::change::{ChangeEvent, PartIds};
use crate::model::edit::{Cx, Made, Op, State};
use crate::planned::Makers;
use crate::texture::fonts::own_font;
use crate::texture::image::{png_size, resize_to_limit, thousands, Image, PngOptions, RESIZE_SOURCE_LIMIT_PX};
use crate::texture::look::resized;
use crate::texture::paint::commit::{after_drawing, draw_sheet, planned_share, DrawSheetO};
use crate::texture::paint::flatten::{color_names_in, mask_is_shared, pixel_trouble, rasters_of, shared_mask_note, stack_image, StackImageO};
use crate::texture::paint::fresh::{fresh_stack, next_stack_id};
use crate::texture::paint::raster::{clear_raster, image_of, raster_of};
use crate::texture::paint::relay::each_raster;
use crate::texture::paint::shape_mask::{mask_seen, shape_mask_notes};
use crate::texture::paint::stamp::mark_committed;
use crate::texture::preview::{stored_image, visible_error};
use crate::texture::sheets::draw::check_recipe;
use crate::texture::sheets::steps::Steps;
use crate::texture::sheets::strips_edit::keep_wide;
use crate::texture::sheets::trim::strips_of;
use crate::texture::surface_state::{has_image, lost_note, option_sources, picture_of, piece_of, placed_on, with_entry, PictureFrom, SurfaceSources};
use crate::vec3::Vec2;
use crate::wire::Value;
use std::collections::HashSet;
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.add("startStack", |a, _| Ok(Arc::new(StartStack { texture: a.typed(0, "texture")?, o: a.typed_or_default(1, "opts")? })));
    makers.add("addLayer", |a, _| Ok(Arc::new(AddLayer { layer: a.typed(1, "layer")?, texture: a.typed(0, "texture")? })));
    makers.add("setLayer", |a, _| Ok(Arc::new(SetLayer { texture: a.typed(0, "texture")?, layer: a.typed(1, "layer")?, patch: a.typed(2, "patch")? })));
    makers.add("removeLayer", |a, _| Ok(Arc::new(RemoveLayer { texture: a.typed(0, "texture")?, layer: a.typed(1, "layer")? })));
    makers.add("moveLayer", |a, _| Ok(Arc::new(MoveLayer { texture: a.typed(0, "texture")?, layer: a.typed(1, "layer")?, to: a.number(2)? })));
    makers.add("resizeStack", |a, _| Ok(Arc::new(ResizeStack { texture: a.typed(0, "texture")?, size: read_size(&a.typed(1, "size")?)? })));
    makers.add("setLayerImage", |a, _| {
        let o = a.typed_or_default(3, "opts")?;
        let Value::Bytes(png) = a.typed(2, "png")? else { return Err(refuse(REPLACE, "png is the picture's PNG bytes")) };
        Ok(Arc::new(SetLayerImage { texture: a.typed(0, "texture")?, layer: a.typed(1, "layer")?, png: png.to_vec(), o }))
    });
}

const START: &str = "can't start layers";
const ADD: &str = "can't add the layer";
const CHANGE: &str = "can't change the layer";
const REMOVE: &str = "can't remove the layer";
const MOVE: &str = "can't move the layer";
const RESIZE: &str = "can't resize the layers";
const REPLACE: &str = "can't replace the layer's picture";
const SAME: &str = "Nothing was changed.";

/// The refusal of `what`, with `why` a sentence without its full stop.
fn refuse(what: &str, why: impl std::fmt::Display) -> SohError {
    SohError::new(format!("{what}: {why}. {SAME}"))
}

/// A text as a refusal quotes it.
fn quote(t: &Text) -> String {
    stringify(&string_value(&t.to_units()), None)
}

fn is_blank(t: &Text) -> bool {
    t.as_str().is_some_and(|s| s.chars().all(is_js_whitespace))
}

/// `t` with `more` after it.
fn with_end(t: &Text, more: &str) -> Text {
    Text::from_units(&t.to_units().into_iter().chain(more.encode_utf16()).collect::<Vec<_>>())
}

/// Texture `id` of the list, or a refusal naming it.
fn listed<'a>(entry: &'a SurfaceEntry, id: &Text, what: &str) -> Result<&'a SurfaceTexture, SohError> {
    entry.textures.iter().find(|x| x.id == *id).ok_or_else(|| refuse(what, format_args!("there is no texture {}", quote(id))))
}

/// What an edit of a layer stack starts from.
#[derive(Clone, Copy)]
pub struct StackNow<'a> {
    pub d: &'a Arc<Design>,
    pub entry: &'a Arc<SurfaceEntry>,
    pub t: &'a SurfaceTexture,
    pub id: &'a Text,
    pub s: &'a Arc<PaintStack>,
}

/// The list after a change to a stack, and its notes; None when nothing changes.
pub type StackAfter = Option<(Arc<SurfaceEntry>, Vec<String>)>;

/// The one way an op changes a layer stack: finds the texture and its stack, and runs `make` for the list after. `what`
/// starts the refusals. Nothing but the texture list changes.
pub fn stack_edit<'a>(before: &State, what: &str, texture: &Text, make: impl FnOnce(&StackNow<'_>) -> Result<StackAfter, SohError>) -> Result<Made<'a>, SohError> {
    let (d, c) = (before.design(), before.companion());
    // The list as stored: a place that can't be the texture's own stays on it, so the save can say that the layers aren't shown.
    let entry = c.surface.as_ref().map_or_else(|| surface_of(d, c), |s| Ok(s.clone()))?;
    let t = listed(&entry, texture, what)?;
    let TextureSource::Stack(id) = &t.source else { return Err(refuse(what, format_args!("{} isn't painted in layers yet; start its layers first", t.name))) };
    let Some(s) = stack_at(&entry, id) else { return Err(refuse(what, format_args!("the layers of {} aren't in the companion file", t.name))) };
    if s.as_read.is_some() {
        return Err(refuse(what, format_args!("{} has layers this version of Drydock can't use, so they are kept as they are", t.name)));
    }
    let told = ChangeEvent::companion(vec![CompanionKey::Surface]);
    Ok(match make(&StackNow { d, entry: &entry, t, id, s: &s })? {
        None => Made::new(d.clone(), told),
        Some((after, notes)) => Made::new(d.clone(), told.with_notes(notes)).recording(move |c, _| Ok(with_entry(&c, &after))),
    })
}

/// `s` with other layers.
fn with_layers(s: &PaintStack, layers: Vec<PaintLayer>) -> Arc<PaintStack> {
    Arc::new(PaintStack { layers, ..s.clone() })
}

named! {
    /// What becomes of a picture that isn't the layers' size: 'resample' stretches it over all of them; 'middle' keeps its pixels as they are, centered, cut at the layers' edges and clear round it.
    pub enum LayerFit {
        Resample = "resample",
        Middle = "middle",
    }
}

fn read_fit(m: &Map, what: &str) -> Result<Option<LayerFit>, SohError> {
    match field(m, "fit") {
        None => Ok(None),
        Some(Value::Str(s)) if LayerFit::from_name(s).is_some() => Ok(LayerFit::from_name(s)),
        Some(_) => Err(refuse(what, "fit is 'resample' or 'middle'")),
    }
}

/// A PNG's picture, at most IMAGE_WRITE_LIMIT_PX a side.
fn within_limit(png: &[u8]) -> Result<Image, SohError> {
    let [w, h] = png_size(png)?;
    if js_max(w, h) > f64::from(IMAGE_WRITE_LIMIT_PX) { Image::from_png(&resize_to_limit(png, None)?.png) } else { Image::from_png(png) }
}

/// `img` at `w` x `h`: what a side loses is averaged over the pixels it covers, and what a side gains is mixed between the pixels round
/// each new one (bilinear, by their alpha), so a small picture made larger has no hard blocks.
pub(crate) fn smooth(img: &Image, w: f64, h: f64) -> Result<Image, SohError> {
    let (sw, sh) = (f64::from(img.width), f64::from(img.height));
    let less;
    let img = if w < sw || h < sh {
        less = resized(img, w.min(sw), h.min(sh))?;
        &less
    } else {
        img
    };
    if f64::from(img.width) == w && f64::from(img.height) == h {
        return Ok(img.clone());
    }
    let mut out = Image::new(w, h, None)?;
    let (iw, ih) = (img.width as usize, img.height as usize);
    // Each new column's two pixels and how far it lies from the first toward the second.
    let along = |n: usize, m: usize| -> Vec<(usize, usize, f64)> {
        (0..m).map(|i| (((i as f64 + 0.5) * n as f64 / m as f64 - 0.5).max(0.0), n - 1)).map(|(at, last)| ((at as usize).min(last), (at as usize + 1).min(last), at.fract())).collect()
    };
    let (xs, ys) = (along(iw, out.width as usize), along(ih, out.height as usize));
    for (i, px) in out.data.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let ((x0, x1, fx), (y0, y1, fy)) = (xs[i % xs.len()], ys[i / xs.len()]);
        let (mut sum, mut a) = ([0.0; 3], 0.0);
        for (x, y, k) in [(x0, y0, (1.0 - fx) * (1.0 - fy)), (x1, y0, fx * (1.0 - fy)), (x0, y1, (1.0 - fx) * fy), (x1, y1, fx * fy)] {
            let p = &img.data[(y * iw + x) * 4..][..4];
            let pa = f64::from(p[3]) * k;
            (0..3).for_each(|c| sum[c] += f64::from(p[c]) * pa);
            a += pa;
        }
        if a > 0.0 {
            (0..3).for_each(|c| px[c] = js_round(sum[c] / a) as u8);
        }
        px[3] = js_round(a) as u8;
    }
    Ok(out)
}

/// A PNG's pixels for a layer of `size`, or a refusal saying both sizes when they differ and `fit` isn't given.
pub fn layer_pixels(png: &[u8], size: [u16; 2], what: &str, fit: Option<LayerFit>) -> Result<Image, SohError> {
    let [w, h] = png_size(png)?;
    let [sw, sh] = size.map(f64::from);
    if w == sw && h == sh {
        return Image::from_png(png);
    }
    let Some(fit) = fit else {
        let [w, h, sw, sh] = [w, h, sw, sh].map(thousands);
        return Err(refuse(what, format_args!("the picture is {w} x {h} px, and the layers are {sw} x {sh}. Resize one to fit the other first")));
    };
    if fit == LayerFit::Resample {
        return smooth(&within_limit(png)?, sw, sh);
    }
    // The middle is cut from the picture as it is, however large: its pixels are never scaled.
    if js_max(w, h) > RESIZE_SOURCE_LIMIT_PX {
        let [w, h, most] = [w, h, RESIZE_SOURCE_LIMIT_PX].map(thousands);
        return Err(refuse(what, format_args!("the picture is {w} x {h} px, and Drydock reads one of up to {most} px a side")));
    }
    let picture = decode_png(png, Some(RESIZE_SOURCE_LIMIT_PX * RESIZE_SOURCE_LIMIT_PX))?;
    let mut out = Image::new(sw, sh, None)?;
    let (iw, ih, ow, oh) = (picture.width as usize, picture.height as usize, usize::from(size[0]), usize::from(size[1]));
    // How far in each begins: the one that is smaller, on the other.
    let in_layer = |layer: usize, picture: usize| layer.saturating_sub(picture) / 2;
    let in_picture = |layer: usize, picture: usize| picture.saturating_sub(layer).div_ceil(2);
    let (dx, dy, from, first) = (in_layer(ow, iw), in_layer(oh, ih), in_picture(ow, iw), in_picture(oh, ih));
    let (cols, rows) = (iw.min(ow), ih.min(oh));
    for y in 0..rows {
        for x in 0..cols {
            let px = pixel_rgba(&picture, (from + x) as u32, (first + y) as u32).map(|v| js_round(v * 255.0) as u8);
            out.data[((dy + y) * ow + dx + x) * 4..][..4].copy_from_slice(&px);
        }
    }
    Ok(out)
}

/// Refuses a fill that names a design color the list doesn't have.
pub fn check_colors(entry: &SurfaceEntry, fill: Option<&LayerFill>, what: &str) -> Result<(), SohError> {
    let has = |n: &Text| entry.colors.as_ref().is_some_and(|c| c.get(n).is_some());
    match color_names_in(fill).into_iter().find(|n| !has(n)) {
        Some(lost) => Err(refuse(what, format_args!("there is no design color {}", quote(&lost)))),
        None => Ok(()),
    }
}

/// The first field of `m` that isn't one of these.
fn other_field(m: &Map, known: &[&str]) -> Option<String> {
    m.iter().map(|(k, _)| k).find(|k| !known.iter().any(|n| *k == n)).map(quote)
}

/// The name a caller gives a layer.
fn read_name(m: &Map, what: &str) -> Result<Option<Text>, SohError> {
    let Some(v) = field(m, "name") else { return Ok(None) };
    let name = units_of(v).map(|u| Text::from_units(&u)).filter(|t| !is_blank(t));
    name.map(Some).ok_or_else(|| refuse(what, "a name is text that isn't empty"))
}

fn read_layer_fill(m: &Map, what: &str) -> Result<Option<LayerFill>, SohError> {
    field(m, "fill").map(|v| read_fill(Some(v)).map_err(|why| refuse(what, why))).transpose()
}

// ------------------------------------------------------------------ startStack

#[derive(Clone, Default)]
pub struct StartStackO {
    pub sources: Option<SurfaceSources>,
}

/// Why texture `t` can't start layers whatever pictures the host can read, as a sentence: it has them already, the file holds
/// layers this version can't read, its slot is another texture's too, or it shows the hull material or nothing. When it can,
/// the game's own texture it shows, whose picture the host has to give.
fn no_start(d: &Design, c: &Companion, entry: &SurfaceEntry, t: &SurfaceTexture) -> Result<Option<u16>, String> {
    if matches!(t.source, TextureSource::Stack(_)) {
        return Err(format!("{} is painted in layers already.", t.name));
    }
    if c.unused.as_ref().and_then(|u| u.surface_keys.as_ref()).is_some_and(|k| k.get("stacks").is_some()) {
        return Err("the companion file holds paint layers this version of Drydock can't read, and new ones would take their place.".to_owned());
    }
    if let Some(place) = t.place.filter(|p| p.rect.is_none()) {
        let whole: Vec<String> = placed_on(entry, place.slot).filter(|x| x.place.is_some_and(|p| p.rect.is_none())).map(|x| format!("{} ({})", x.name, x.id)).collect();
        if whole.len() > 1 {
            return Err(format!("slot {} holds {} as one image, so painting one would change the faces of both.", place.slot, whole.join(" and ")));
        }
    }
    let own = match t.source {
        TextureSource::Library(id) => return Ok(Some(id)),
        TextureSource::Slot(s) => s,
        _ => return Ok(None),
    };
    let slot = t.place.map_or(own, |p| p.slot);
    let Some(s) = d.head.header.slots.get(usize::from(slot)).filter(|s| !has_image(s)) else { return Ok(None) };
    if slot == 1 {
        return Err("slot 1 shows the hull material, which has no picture to paint on. Put a texture of your own there first.".to_owned());
    }
    if s.tex_lib_id >= LIBRARY_TEXTURE_COUNT {
        return Err(format!("{} has no picture to start from (no source and no stored image).", t.name));
    }
    Ok(Some(s.tex_lib_id))
}

/// Why texture `texture` can't start layers, as startStack would refuse it, or None when it can. Reads no picture.
pub fn why_no_layers(d: &Arc<Design>, c: &Arc<Companion>, texture: &str) -> Result<Option<String>, SohError> {
    let entry = surface_of(d, c)?;
    let id = Text::from(texture);
    Ok(match entry.textures.iter().find(|x| x.id == id) {
        Some(t) => no_start(d, c, &entry, t).err(),
        None => Some(format!("there is no texture {}.", quote(&id))),
    })
}

/// startStack(texture, { sources? }): texture `texture` is painted in layers from now on: its picture is the bottom image
/// layer, at its own size, with an empty paint layer above. The picture is its source in full color when the sheet was made
/// from it, else the stored sheet. No slot and no shown texel changes. One of the game's library textures (its PNG given in
/// `sources` by the texture's id) becomes the design's own image on its slot, at its own size, 2048 px a side at most: the ship
/// looks the same but for colors the sheet can't hold.
#[derive(Clone)]
pub struct StartStack {
    pub texture: Text,
    pub o: StartStackO,
}

impl StartStack {
    /// The game's own texture `t` shows, as the picture its layers start from.
    fn library_picture(&self, t: &SurfaceTexture, notes: &mut Vec<String>) -> Result<Image, SohError> {
        let png = self.o.sources.as_ref().and_then(|s| s.get(&t.id.to_string()));
        let Some(png) = png else { return Err(refuse(START, format_args!("{} is one of the game's own textures, and its picture couldn't be read", t.name))) };
        let [w, h] = png_size(png)?;
        // At its own size, so a small repeat keeps its detail and a large one gains no pixels that hold none.
        let img = within_limit(png)?;
        let (iw, ih) = (f64::from(img.width), f64::from(img.height));
        let was = if iw == w && ih == h { String::new() } else { format!(" (the game's is {} x {})", thousands(w), thousands(h)) };
        notes.push(format!("{} was one of the game's own textures; it is the design's own image now, {} x {} px{was}.", t.name, thousands(iw), thousands(ih)));
        Ok(img)
    }

    /// The picture the layers of `t`, a texture of the design's own, start from.
    fn own_picture(&self, d: &Arc<Design>, entry: &Arc<SurfaceEntry>, t: &SurfaceTexture, notes: &mut Vec<String>) -> Result<Image, SohError> {
        let palette = &d.head.header.slots;
        let none = SurfaceSources::new();
        let Some(pic) = picture_of(t, palette, self.o.sources.as_ref().unwrap_or(&none), entry, d)? else {
            return Err(refuse(START, format_args!("{} has no picture to start from (no source and no stored image)", t.name)));
        };
        let png = t.place.and_then(|p| palette.get(usize::from(p.slot))).filter(|s| has_image(s)).and_then(|s| s.image.as_ref());
        let rect = t.place.and_then(|p| p.rect).map(|r| r.map(f64::from));
        let stored = png.map(|i| piece_of(&Image::from_png(&i.png.bytes)?, rect.as_ref())).transpose()?;
        // The source only when the sheet was made from it as it is: an edit may have drawn the slot anew.
        let fits = match &stored {
            None => true,
            Some(s) => pic.img.width == s.width && pic.img.height == s.height && !visible_error(&pic.img, s)?.visible,
        };
        if let TextureSource::File { file, .. } = &t.source {
            let name = &t.name;
            if pic.lost == Some(true) {
                notes.push(lost_note(&[name.to_string()]));
            } else if pic.several == Some(true) {
                notes.push(format!("Drydock can't tell which part of its source file {name} shows, so its layers start from the stored image."));
            } else if pic.from == PictureFrom::Stored {
                notes.push(format!("The source file of {name} couldn't be read, so its layers start from the stored image."));
            } else if !fits {
                notes.push(format!("The source file of {name} isn't what its slot shows, so its layers start from the stored image."));
            }
            notes.push(format!("{name} no longer reads {file}; the file stays where it is."));
        }
        Ok(match stored {
            Some(s) if !fits => s,
            _ => pic.raw.unwrap_or(pic.img),
        })
    }
}

impl Op for StartStack {
    fn label(&self) -> String {
        "Start layers".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let (d, c) = (before.design(), before.companion());
        let entry = surface_of(d, c)?;
        let t = listed(&entry, &self.texture, START)?;
        let library = no_start(d, c, &entry, t).map_err(|why| SohError::new(format!("{START}: {why} {SAME}")))?;
        let mut more = vec![];
        let img = if library.is_some() { self.library_picture(t, &mut more)? } else { self.own_picture(d, &entry, t, &mut more)? };
        let id = Text::from(next_stack_id(&entry));
        let slot = t.place.filter(|_| library.is_none()).and_then(|p| d.head.header.slots.get(usize::from(p.slot)));
        let png = slot.and_then(|s| s.image.as_ref()).map(|i| &i.png.bytes[..]);
        let piece = match png {
            Some(_) if t.place.is_some_and(|p| p.rect.is_some()) => {
                Some(stored_image(&img, t.depth, t.dither)?.to_png(&PngOptions { depth: Some(crate::companion::Depth::Auto), ..PngOptions::default() })?)
            }
            _ => None,
        };
        let fresh = fresh_stack(&entry, &t.name, &img, planned_share(d, piece.as_deref().or(png))?);
        let now = SurfaceTexture { source: TextureSource::Stack(id.clone()), crop: None, pictures: None, game: library.map(|n| Arc::new(vec![library_texture_rule(n).shown_id])).or_else(|| t.game.clone()), no_source: false, ..t.clone() };
        let textures = entry.textures.iter().map(|x| if x.id == t.id { now.clone() } else { x.clone() }).collect();
        let list = Arc::new(SurfaceEntry { textures: Arc::new(textures), ..(*entry).clone() });
        let next = with_stack(&list, &id, &fresh.stack, Some(&fresh.pixels));
        let size = [img.width, img.height].map(|x| thousands(f64::from(x)));
        let mut notes = vec![format!("{} is painted in layers now: its picture, {} x {} px, and an empty paint layer above it.", t.name, size[0], size[1])];
        notes.append(&mut more);
        if library.is_some() && t.place.is_some() {
            let flat = stack_image(&next, &id.to_string(), &StackImageO { design: Some(d.clone()), ..StackImageO::default() })?;
            let flat = flat.ok_or_else(|| SohError::arg("new layers that can't be drawn"))?;
            let drew = draw_sheet(d, &next, &now, &flat, &DrawSheetO { what: START, fresh: true, depth: None, dither: None, prior: None, sources: None })?;
            let after = after_drawing(&next, &t.id, &drew)?;
            notes.extend(drew.notes);
            return Ok(Made::new(drew.design, ChangeEvent::design(PartIds::default()).with_notes(notes)).recording(move |c, _| Ok(with_entry(&c, &after))));
        }
        // The sheet is what these layers show: the next commit has nothing to do until one changes.
        let after = mark_committed(d, &next, &[t.id.to_string()])?;
        let told = ChangeEvent::companion(vec![CompanionKey::Surface]).with_notes(notes);
        Ok(Made::new(d.clone(), told).recording(move |c, _| Ok(with_entry(&c, &after))))
    }
}

impl FromValue for StartStackO {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        let Value::Obj(m) = v else { return Err(refuse(START, "the options are { sources? }")) };
        Ok(StartStackO { sources: option_sources(m, place)? })
    }
}

// ------------------------------------------------------------------ texts and displays

/// What a new text or display has where its caller says nothing. A display on a door's panel is read from a little farther off.
fn recipe_defaults(kind: LayerKind, size: [u16; 2], given: &Map) -> Vec<(&'static str, Value)> {
    let word = |s: &str| Value::Str(s.to_owned());
    let nums = |l: &[f64]| Value::List(l.iter().map(|x| Value::Num(*x)).collect());
    let whole = nums(&[0.0, 0.0, size[0].into(), size[1].into()]);
    if kind == LayerKind::Text {
        let mut white = Map::new();
        white.insert("rgba".to_owned(), nums(&[255.0; 4]));
        return vec![("font", word("sans")), ("color", Value::Obj(white)), ("rect", whole), ("align", word("center")), ("hard", Value::Bool(false))];
    }
    let far = if matches!(field(given, "layout"), Some(Value::Str(s)) if s == "doorPanel") { 5.0 } else { 3.5 };
    vec![("rect", whole), ("style", word("lcars")), ("seed", Value::Num(1.0)), ("panelFt", Value::Num(0.75)), ("distanceFt", Value::Num(far))]
}

/// The text or display of a layer of kind `kind`: the fields `given` over those of `was`, or over the defaults for a new one. A field given
/// as null is taken off, or goes back to its default where it has one.
pub(crate) fn recipe_from(kind: LayerKind, was: Option<&Recipe>, given: &Map, size: [u16; 2], what: &str) -> Result<Recipe, SohError> {
    let was = if let Some((_, Value::Obj(m))) = was.map(write_recipe) { m } else { Map::new() };
    let mut all = Map::new();
    was.iter().filter(|(k, _)| k.as_str().is_none_or(|k| field(given, k).is_none())).for_each(|(k, v)| drop(all.insert_key(k.clone(), v.clone())));
    given.iter().filter(|(_, v)| !matches!(v, Value::Undef | Value::Null)).for_each(|(k, v)| drop(all.insert_key(k.clone(), v.clone())));
    for (k, v) in recipe_defaults(kind, size, &all) {
        if field(&all, k).is_none() {
            all.insert(k.to_owned(), v);
        }
    }
    let all = Value::Obj(all);
    let read = if kind == LayerKind::Text { read_text_recipe(&all, Some(size)).map(Recipe::Text) } else { read_screen_recipe(&all, Some(size)).map(Recipe::Screen) };
    read.map_err(|why| refuse(what, why))
}

/// The fields a caller gives of a text (`text`) or a display (`screen`).
fn read_recipe_fields(m: &Map, k: &str, what: &str) -> Result<Option<Map>, SohError> {
    match field(m, k) {
        None => Ok(None),
        Some(Value::Obj(m)) => Ok(Some(m.clone())),
        Some(_) if k == "text" => Err(refuse(what, "text is an object, { text, font?, color?, rect?, align?, hard? }")),
        Some(_) => Err(refuse(what, "screen is an object, { layout, style?, rect?, palette?, title?, labels?, values?, seed?, panelFt?, distanceFt?, silhouette? }")),
    }
}

/// The file of the font layer `l` is drawn with, when that font isn't given (texture/fonts.rs).
fn missing_font(entry: &SurfaceEntry, l: &PaintLayer) -> Option<Text> {
    match fonts_of(entry, l)? {
        FontName::File { file, sha256 } if own_font(&sha256.to_string()).is_none() => Some(file.clone()),
        _ => None,
    }
}

// ------------------------------------------------------------------ addLayer

/// The id a new layer takes: 'layer-' and one above the highest number in the stack.
pub fn next_layer_id(s: &PaintStack) -> String {
    let number = |id: &Text| {
        let n = id.as_str().and_then(|s| s.strip_prefix("layer-")).unwrap_or("");
        let good = (1..=15).contains(&n.len()) && !n.starts_with('0') && n.bytes().all(|b| b.is_ascii_digit());
        if good { n.parse().unwrap_or(0.0) } else { 0.0 }
    };
    format!("layer-{}", to_js_string(1.0 + s.layers.iter().map(|l| number(&l.id)).fold(0.0, js_max)))
}

/// `recipe`: the fields given of a text or a display.
#[derive(Clone)]
pub enum AddLayerLayer {
    Kind { kind: LayerKind, name: Option<Text>, fill: Option<LayerFill>, mask: Option<LayerMask>, png: Option<Vec<u8>>, fit: Option<LayerFit>, recipe: Option<Map>, at: Option<f64> },
    Like { like: Text, name: Option<Text>, at: Option<f64> },
}

/// addLayer(texture, { kind, name?, fill?, mask?, png?, fit?, text?, screen?, at? }): a new layer on texture `texture`'s stack, as one step: 'paint' (empty),
/// 'fill' (a color or a gradient, over the whole sheet until it has a mask) or 'image' (`png`, at the layers' size, or of
/// another with `fit`: LayerFit), 'text' (`text`) or 'screen' (`screen`, a display), drawn from their fields whenever the sheet is.
/// `mask` is a set of faces or a mask by shape, as setLayer takes it. It goes on top, or at place `at` from the bottom.
///
/// addLayer(texture, { like, name?, at? }): a copy of layer `like` (its id, like layer-2): its kind, pixels, fill, text or display and its
/// settings (shown or hidden, opacity, blend and a mask of faces), the pixels shared with the original until either is changed,
/// so a copy costs no time or memory. A layer with a painted mask can't be copied.
#[derive(Clone)]
pub struct AddLayer {
    pub texture: Text,
    pub layer: AddLayerLayer,
}

impl AddLayer {
    fn make(&self, x: &StackNow<'_>) -> Result<StackAfter, SohError> {
        let StackNow { d, entry, t, s, .. } = *x;
        let (AddLayerLayer::Kind { name, at, .. } | AddLayerLayer::Like { name, at, .. }) = &self.layer;
        let n = s.layers.len();
        if at.is_some_and(|at| is_int(Some(&Value::Num(at)), 0.0, n as f64).is_none()) {
            return Err(refuse(ADD, format_args!("{} has {n} layers, so the place is 0 (the bottom) to {n} (the top)", t.name)));
        }
        let from = if let AddLayerLayer::Like { like, .. } = &self.layer { Some(layer_of(t, s, like, ADD)?.1) } else { None };
        if let Some(l) = from.filter(|l| matches!(l.mask, Some(LayerMask::File { .. }))) {
            return Err(refuse(ADD, format_args!("{} has a painted mask, which belongs to it, so it can't be copied", l.name)));
        }
        if let Some(l) = from.filter(|l| l.kind == LayerKind::Strips) {
            return Err(refuse(ADD, format_args!("{} holds the strips of a trim sheet, which has them once, so it can't be copied", l.name)));
        }
        let (kind, fill) = match (&self.layer, from) {
            (AddLayerLayer::Kind { kind, fill, .. }, _) => (*kind, fill),
            (_, Some(l)) => (l.kind, &l.fill),
            _ => return Err(SohError::arg("a copy of no layer")),
        };
        check_colors(entry, fill.as_ref(), ADD)?;
        let names: HashSet<&Text> = s.layers.iter().map(|l| &l.name).collect();
        let base = from.map_or_else(|| Text::from(kind_name(kind)), |l| with_end(&l.name, " copy"));
        let called = name.clone().unwrap_or_else(|| {
            let mut called = base.clone();
            let mut n = 2;
            while names.contains(&called) {
                called = with_end(&base, &format!(" {n}"));
                n += 1;
            }
            called
        });
        let mut pixels = Rec::new();
        let mut file = None;
        if matches!(kind, LayerKind::Paint | LayerKind::Image) {
            let mut taken: JsSet<String> = files_named(entry).iter().map(Text::to_string).collect();
            let new = new_layer_file(&mut taken, &t.name);
            let raster = match (&self.layer, from) {
                // A copy takes the original's tiles as they are: they are never changed in place, so nothing is read or written.
                (_, Some(l)) => {
                    let had = l.file.as_ref().and_then(|f| pixels_at(entry, f));
                    had.ok_or_else(|| refuse(ADD, format_args!("the pixels of {} aren't loaded", l.name)))?
                }
                (AddLayerLayer::Kind { png: Some(png), fit, .. }, _) => raster_of(&layer_pixels(png, s.size, ADD, *fit)?, None),
                _ => clear_raster(s.size[0].into(), s.size[1].into()),
            };
            pixels.insert(new.clone(), raster);
            file = Some(new);
        }
        let recipe = match &self.layer {
            AddLayerLayer::Kind { recipe: Some(given), .. } => Some(recipe_from(kind, None, given, s.size, ADD)?),
            _ => from.and_then(|l| l.recipe.clone()),
        };
        let l = PaintLayer {
            id: Text::from(next_layer_id(s)),
            name: called.clone(),
            kind,
            visible: from.is_none_or(|l| l.visible),
            opacity: from.map_or(1.0, |l| l.opacity),
            blend: from.map_or(Blend::Normal, |l| l.blend),
            mask: if let AddLayerLayer::Kind { mask, .. } = &self.layer { mask.clone() } else { from.and_then(|l| l.mask.clone()) },
            file,
            sha256: None,
            fill: fill.clone(),
            recipe,
            extra: None,
        };
        if from.is_none() && l.recipe.is_some() {
            check_recipe(entry, s, &l, ADD)?;
        }
        let place = at.map_or(n, |at| at as usize);
        let note = format!("{called} ({}) is a new layer of {}, {}.", l.id, t.name, if place == n { "on top".to_owned() } else { format!("at place {place}") });
        let mut notes = vec![note];
        if from.is_none() {
            notes.extend(mask_notes(d, entry, t, s, &l)?);
        }
        let mut layers = s.layers.clone();
        layers.insert(place, l);
        Ok(Some((with_stack(entry, x.id, &with_layers(s, layers), Some(&pixels)), notes)))
    }
}

fn kind_name(k: LayerKind) -> &'static str {
    match k {
        LayerKind::Paint => "Paint",
        LayerKind::Fill => "Fill",
        LayerKind::Image => "Image",
        LayerKind::Strips => "Strips",
        LayerKind::Text => "Text",
        LayerKind::Screen => "Display",
    }
}

/// A layer's kind, as a refusal names it.
fn a_kind(k: LayerKind) -> &'static str {
    match k {
        LayerKind::Paint => "a paint",
        LayerKind::Image => "an image",
        LayerKind::Fill => "a fill",
        LayerKind::Strips => "a trim strips",
        LayerKind::Text => "a text",
        LayerKind::Screen => "a display",
    }
}

impl Op for AddLayer {
    fn label(&self) -> String {
        "Add layer".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        if !is_trim_sheet(before, &self.texture)? {
            return stack_edit(before, ADD, &self.texture, |x| self.make(x));
        }
        // A layer over a trim sheet's strips: the sheet is made wide enough to hold it first.
        let mut steps = Steps::begin(before);
        keep_wide(&mut steps, &self.texture)?;
        steps.run(Arc::new(AddOverStrips(AddLayer { texture: self.texture.clone(), layer: self.layer.clone() })))?;
        Ok(steps.finish())
    }
}

/// Whether the texture is painted in layers with strips among them.
fn is_trim_sheet(before: &State, texture: &Text) -> Result<bool, SohError> {
    let entry = surface_of(before.design(), before.companion())?;
    let stack = entry.textures.iter().find(|t| t.id == *texture).and_then(|t| stack_of(&entry, t));
    Ok(stack.is_some_and(|s| strips_of(&s).is_some()))
}

/// addLayer's own step on a trim sheet that is wide enough.
struct AddOverStrips(AddLayer);

impl Op for AddOverStrips {
    fn label(&self) -> String {
        self.0.label()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        stack_edit(before, ADD, &self.0.texture, |x| self.0.make(x))
    }
}

impl FromValue for AddLayerLayer {
    fn from_value(v: &Value, _: &str) -> Result<Self, SohError> {
        let Value::Obj(m) = v else { return Err(refuse(ADD, "a layer is { kind, name?, fill?, mask?, png?, fit?, text?, screen?, at? }, or { like, name?, at? } for a copy")) };
        let like = field(m, "like");
        let (known, form): (&[&str], _) = if like.is_some() { (&["like", "name", "at"], "{ like, name?, at? }") } else { (&["kind", "name", "fill", "mask", "png", "fit", "text", "screen", "at"], "{ kind, name?, fill?, mask?, png?, fit?, text?, screen?, at? }") };
        if let Some(extra) = other_field(m, known) {
            return Err(refuse(ADD, format_args!("a layer has no field {extra}; it is {form}")));
        }
        // No number is no place, which the edit refuses with how many layers there are.
        let at = field(m, "at").map(|v| if let Value::Num(x) = v { *x } else { f64::NAN });
        if let Some(like) = like {
            let like = read_id(like, ADD)?;
            return Ok(AddLayerLayer::Like { like, name: read_name(m, ADD)?, at });
        }
        let Some(kind) = word_of(m.get("kind"), &LAYER_KINDS) else { return Err(refuse(ADD, "the kind is 'paint', 'fill', 'image', 'text' or 'screen'")) };
        if kind == LayerKind::Strips {
            return Err(refuse(ADD, "the strips of a trim sheet are made with setTrimSheet"));
        }
        let name = read_name(m, ADD)?;
        if (kind == LayerKind::Fill) != field(m, "fill").is_some() {
            return Err(if kind == LayerKind::Fill { refuse(ADD, "a fill layer needs its fill, a color or a gradient") } else { refuse(ADD, format_args!("{} layer has no fill", a_kind(kind))) });
        }
        let png = field(m, "png");
        if (kind == LayerKind::Image) != png.is_some() {
            return Err(if kind == LayerKind::Image { refuse(ADD, "an image layer needs its picture, a PNG") } else { refuse(ADD, format_args!("{} layer has no picture", a_kind(kind))) });
        }
        let png = match png {
            None => None,
            Some(Value::Bytes(b)) => Some(b.to_vec()),
            Some(_) => return Err(refuse(ADD, "png is the picture's PNG bytes")),
        };
        let (text, screen) = (read_recipe_fields(m, "text", ADD)?, read_recipe_fields(m, "screen", ADD)?);
        for (of, given, needs, word) in [
            (LayerKind::Text, &text, "a text layer needs its text: { text, font?, color?, rect?, align?, hard? }", "text"),
            (LayerKind::Screen, &screen, "a display needs its screen: { layout, style?, rect?, palette?, title?, labels?, values?, seed?, panelFt?, distanceFt?, silhouette? }", "display"),
        ] {
            if (kind == of) != given.is_some() {
                return Err(if kind == of { refuse(ADD, needs) } else { refuse(ADD, format_args!("{} layer has no {word}", a_kind(kind))) });
            }
        }
        let fit = read_fit(m, ADD)?;
        if fit.is_some() && png.is_none() {
            return Err(refuse(ADD, "fit is for an image layer's picture"));
        }
        let mask = match field(m, "mask") {
            None | Some(Value::Null) => None,
            Some(v) => Some(read_mask(v).map_err(|why| refuse(ADD, why))?),
        };
        if matches!(mask, Some(LayerMask::File { .. })) {
            return Err(refuse(ADD, "a new layer has no painted mask; its mask is { faces } or { rules, noise?, faces? }"));
        }
        if mask.as_ref().is_some_and(names_no_face) {
            return Err(refuse(ADD, NO_FACE));
        }
        Ok(AddLayerLayer::Kind { kind, name, fill: read_layer_fill(m, ADD)?, mask, png, fit, recipe: text.or(screen), at })
    }
}

const NO_FACE: &str = "the mask names no face, so the layer would show nowhere. Hide the layer instead";

/// Whether a mask of a set of faces alone, or one that has such a rule, names none.
fn names_no_face(m: &LayerMask) -> bool {
    m.faces().is_some_and(Vec::is_empty)
}

/// What to tell of the mask that was just put on layer `l`: whom it shares texels with, and, for one by shape, how much it covers.
fn mask_notes(d: &Arc<Design>, entry: &Arc<SurfaceEntry>, t: &SurfaceTexture, s: &PaintStack, l: &PaintLayer) -> Result<Vec<String>, SohError> {
    Ok(match &l.mask {
        Some(LayerMask::Shape(m)) => shape_mask_notes(&mask_seen(d, entry, t, s.size.map(u32::from), m)?, &t.name.to_string(), &l.name.to_string()),
        Some(LayerMask::Faces(_)) if mask_is_shared(d, t, &s.size.map(f64::from), l)? => vec![shared_mask_note(t, l)],
        _ => vec![],
    })
}

/// The value of one of these words.
fn word_of<T: Copy>(v: Option<&Value>, words: &[(&str, T)]) -> Option<T> {
    let Some(Value::Str(s)) = v else { return None };
    words.iter().find(|(w, _)| w == s).map(|(_, t)| *t)
}

// ------------------------------------------------------------------ changing the layers

/// What setLayer changes: each field left out stays; a mask of null is taken off.
#[derive(Clone, Default)]
pub struct LayerPatch {
    pub name: Option<Text>,
    pub visible: Option<bool>,
    pub opacity: Option<f64>,
    pub blend: Option<Blend>,
    pub mask: Option<Option<LayerMask>>,
    pub fill: Option<LayerFill>,
    /// The fields of a text to change: one that is null is taken off, or goes back to what a new text has.
    pub text: Option<Map>,
    /// The same of a display.
    pub screen: Option<Map>,
}

/// Layer `layer` of texture `t`'s stack, with its place from the bottom, or a refusal naming the ones there are.
fn layer_of<'a>(t: &SurfaceTexture, s: &'a PaintStack, layer: &Text, what: &str) -> Result<(usize, &'a PaintLayer), SohError> {
    s.layers.iter().enumerate().find(|(_, l)| l.id == *layer).ok_or_else(|| {
        let ids: Vec<String> = s.layers.iter().map(|l| l.id.to_string()).collect();
        let ids = if ids.is_empty() { "none".to_owned() } else { ids.join(", ") };
        refuse(what, format_args!("{} has no layer {}; its layers are {ids}", t.name, quote(layer)))
    })
}

fn read_id(v: &Value, what: &str) -> Result<Text, SohError> {
    units_of(v).map(|u| Text::from_units(&u)).ok_or_else(|| refuse(what, "the layer is its id, like layer-2"))
}

/// setLayer(texture, layer, patch): a layer's name, whether it shows, its opacity (0 to 1), blend, mask, fill, text or display, as one step.
#[derive(Clone)]
pub struct SetLayer {
    pub texture: Text,
    pub layer: Text,
    pub patch: LayerPatch,
}

impl SetLayer {
    fn make(&self, x: &StackNow<'_>) -> Result<StackAfter, SohError> {
        let (StackNow { d, entry, t, id, s }, p) = (*x, &self.patch);
        let (at, l) = layer_of(t, s, &self.layer, CHANGE)?;
        if p.fill.is_some() && l.kind != LayerKind::Fill {
            return Err(refuse(CHANGE, format_args!("{} is {} layer, which has no fill", l.name, a_kind(l.kind))));
        }
        for (kind, given, word) in [(LayerKind::Text, &p.text, "text"), (LayerKind::Screen, &p.screen, "display")] {
            if given.is_some() && l.kind != kind {
                return Err(refuse(CHANGE, format_args!("{} is {} layer, which has no {word}", l.name, a_kind(l.kind))));
            }
        }
        // Its sheet stays as it was last drawn until the font is there, so no edit may ask for another; naming another font does away with it.
        let names_another = p.text.as_ref().is_some_and(|m| field(m, "font").is_some()) || p.screen.as_ref().is_some_and(|m| field(m, "style").is_some());
        if let Some(file) = missing_font(entry, l).filter(|_| !names_another) {
            let other = if l.kind == LayerKind::Text { "font" } else { "style" };
            return Err(refuse(CHANGE, format_args!("the font of {}, {file}, isn't there. Put that file back in the design's textures folder, or give the layer another {other}", l.name)));
        }
        check_colors(entry, p.fill.as_ref(), CHANGE)?;
        let put = |new: PaintLayer| with_layers(s, s.layers.iter().enumerate().map(|(i, x)| if i == at { new.clone() } else { x.clone() }).collect());
        if let Some(Some(LayerMask::File { file, .. })) = &p.mask {
            if !matches!(&l.mask, Some(LayerMask::File { file: was, .. }) if was == file) {
                let [w, h] = s.size;
                if pixels_at(entry, file).is_none_or(|r| r.w != u32::from(w) || r.h != u32::from(h)) {
                    return Err(refuse(CHANGE, format_args!("the mask {file} isn't loaded at the layers' size, {w} x {h} px")));
                }
                // A file belongs to one layer or mask of the whole list: two would make the stack unreadable when the design is opened again.
                let bare = with_stack(entry, id, &put(PaintLayer { mask: None, ..l.clone() }), None);
                let owned = files_named(&Arc::new(SurfaceEntry { pixels: None, ..(*bare).clone() }));
                if owned.has(&lower(file)) {
                    return Err(refuse(CHANGE, format_args!("{file} belongs to another layer")));
                }
            }
        }
        let next = PaintLayer {
            name: p.name.clone().unwrap_or_else(|| l.name.clone()),
            visible: p.visible.unwrap_or(l.visible),
            opacity: p.opacity.unwrap_or(l.opacity),
            blend: p.blend.unwrap_or(l.blend),
            mask: p.mask.clone().unwrap_or_else(|| l.mask.clone()),
            fill: p.fill.clone().or_else(|| l.fill.clone()),
            recipe: match p.text.as_ref().or(p.screen.as_ref()) {
                Some(given) => Some(recipe_from(l.kind, l.recipe.as_ref(), given, s.size, CHANGE)?),
                None => l.recipe.clone(),
            },
            ..l.clone()
        };
        if same_layer(&next, l) {
            return Ok(None);
        }
        if next.recipe != l.recipe {
            check_recipe(entry, s, &next, CHANGE)?;
        }
        let notes = if matches!(p.mask, Some(Some(_))) { mask_notes(d, entry, t, s, &next)? } else { vec![] };
        Ok(Some((with_stack(entry, id, &put(next), None), notes)))
    }
}

/// Whether two layers are written to the file as the same.
pub(super) fn same_layer(a: &PaintLayer, b: &PaintLayer) -> bool {
    stringify(&write_layer(a), None) == stringify(&write_layer(b), None)
}

impl Op for SetLayer {
    fn label(&self) -> String {
        "Change layer".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        stack_edit(before, CHANGE, &self.texture, |x| self.make(x))
    }
}

impl FromValue for LayerPatch {
    fn from_value(v: &Value, _: &str) -> Result<Self, SohError> {
        let Value::Obj(m) = v else { return Err(refuse(CHANGE, "the change is { name?, visible?, opacity?, blend?, mask?, fill?, text?, screen? }")) };
        if let Some(extra) = other_field(m, &["name", "visible", "opacity", "blend", "mask", "fill", "text", "screen"]) {
            return Err(refuse(CHANGE, format_args!("a layer has no field {extra} to set; they are name, visible, opacity, blend, mask, fill, text and screen")));
        }
        let name = read_name(m, CHANGE)?;
        let visible = match field(m, "visible") {
            None => None,
            Some(Value::Bool(b)) => Some(*b),
            Some(_) => return Err(refuse(CHANGE, "visible is true or false")),
        };
        let opacity = match field(m, "opacity") {
            None => None,
            Some(Value::Num(x)) if (0.0..=1.0).contains(x) => Some(*x + 0.0),
            Some(_) => return Err(refuse(CHANGE, "opacity is a number from 0 to 1")),
        };
        let blend = field(m, "blend").map(|v| word_of(Some(v), &BLENDS).ok_or_else(|| refuse(CHANGE, "blend is 'normal', 'multiply', 'screen' or 'overlay'"))).transpose()?;
        let mask = match field(m, "mask") {
            Some(Value::Null) => Some(None),
            // What JavaScript takes for false goes for a mask left out, as in the original.
            None | Some(Value::Bool(false)) => None,
            Some(Value::Str(s)) if s.is_empty() => None,
            Some(Value::Num(x)) if *x == 0.0 || x.is_nan() => None,
            Some(v) => Some(Some(read_mask(v).map_err(|why| refuse(CHANGE, why))?)),
        };
        let fill = read_layer_fill(m, CHANGE)?;
        if matches!(&mask, Some(Some(m)) if names_no_face(m)) {
            return Err(refuse(CHANGE, NO_FACE));
        }
        Ok(LayerPatch { name, visible, opacity, blend, mask, fill, text: read_recipe_fields(m, "text", CHANGE)?, screen: read_recipe_fields(m, "screen", CHANGE)? })
    }
}

/// removeLayer(texture, layer): takes a layer off, as one step. The last one stays: a sheet needs something to show.
#[derive(Clone)]
pub struct RemoveLayer {
    pub texture: Text,
    pub layer: Text,
}

impl Op for RemoveLayer {
    fn label(&self) -> String {
        "Remove layer".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        stack_edit(before, REMOVE, &self.texture, |x| {
            let (_, l) = layer_of(x.t, x.s, &self.layer, REMOVE)?;
            if x.s.layers.len() == 1 {
                return Err(refuse(REMOVE, format_args!("{} is the only layer of {}. Add another first", l.name, x.t.name)));
            }
            let layers = x.s.layers.iter().filter(|x| x.id != l.id).cloned().collect();
            Ok(Some((with_stack(x.entry, x.id, &with_layers(x.s, layers), None), vec![format!("{} was removed from {}.", l.name, x.t.name)])))
        })
    }
}

/// moveLayer(texture, layer, to): puts a layer at place `to`, counted from the bottom (0), as one step.
#[derive(Clone)]
pub struct MoveLayer {
    pub texture: Text,
    pub layer: Text,
    pub to: f64,
}

impl Op for MoveLayer {
    fn label(&self) -> String {
        "Move layer".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        stack_edit(before, MOVE, &self.texture, |x| {
            let (at, l) = layer_of(x.t, x.s, &self.layer, MOVE)?;
            let n = x.s.layers.len();
            if is_int(Some(&Value::Num(self.to)), 0.0, n as f64 - 1.0).is_none() {
                let layers = if n == 1 { "layer" } else { "layers" };
                return Err(refuse(MOVE, format_args!("{} has {n} {layers}, so the place is 0 (the bottom) to {} (the top)", x.t.name, n - 1)));
            }
            let to = self.to as usize;
            if to == at {
                return Ok(None);
            }
            let mut layers: Vec<PaintLayer> = x.s.layers.iter().filter(|x| x.id != l.id).cloned().collect();
            layers.insert(to.min(layers.len()), l.clone());
            Ok(Some((with_stack(x.entry, x.id, &with_layers(x.s, layers), None), vec![])))
        })
    }
}

/// resizeStack(texture, [w, h]): every layer and painted mask resampled once to a new size, 1 to 2048 px a side, in any shape, as one step.
#[derive(Clone)]
pub struct ResizeStack {
    pub texture: Text,
    /// Whole numbers from 1 to IMAGE_WRITE_LIMIT_PX.
    pub size: Vec2,
}

fn read_size(v: &Value) -> Result<Vec2, SohError> {
    let most = f64::from(IMAGE_WRITE_LIMIT_PX);
    let side = |v: &Value| is_int(Some(v), 1.0, most);
    let size = if let Value::List(l) = v { if let [w, h] = &l[..] { side(w).zip(side(h)) } else { None } } else { None };
    size.map(|(w, h)| [w, h]).ok_or_else(|| refuse(RESIZE, format_args!("the size is [width, height], whole numbers of px from 1 to {IMAGE_WRITE_LIMIT_PX}")))
}

impl Op for ResizeStack {
    fn label(&self) -> String {
        "Resize layers".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        stack_edit(before, RESIZE, &self.texture, |x| {
            if strips_of(x.s).is_some() {
                return Err(refuse(RESIZE, format_args!("{} is a trim sheet, and its size comes from its strips. Change its density or widthFt with setTrimSheet", x.t.name)));
            }
            let ([w, h], was) = (self.size, x.s.size.map(f64::from));
            if self.size == was {
                return Ok(None);
            }
            if let Some(why) = pixel_trouble(x.entry, x.s, None) {
                return Err(refuse(RESIZE, why));
            }
            let pixels = each_raster(x.entry, x.s, &self.size, &mut |img| smooth(img, w, h))?;
            let more = if w < was[0] || h < was[1] { "Undo brings the detail back; making them larger again would not." } else { "Larger layers hold no more detail until they are painted on." };
            let [a, b, w, h] = [was[0], was[1], w, h].map(thousands);
            let note = format!("Every layer of {} was resampled once, from {a} x {b} px to {w} x {h}. {more}", x.t.name);
            let size = self.size.map(|v| v as u16);
            // A text's or a display's box is scaled with the sheet, so it keeps its place on the faces; each has to draw there.
            let scaled = |l: &PaintLayer| PaintLayer { recipe: l.recipe.as_ref().map(|r| r.rect().map_or_else(|| r.clone(), |b| r.at_rect(scaled_rect(b, x.s.size, size)))), ..l.clone() };
            let s = Arc::new(PaintStack { size, layers: x.s.layers.iter().map(scaled).collect(), ..(**x.s).clone() });
            for l in s.layers.iter().filter(|l| l.recipe.as_ref().is_some_and(|r| r.rect().is_some())) {
                check_recipe(x.entry, &s, l, RESIZE)?;
            }
            Ok(Some((with_stack(x.entry, x.id, &s, Some(&pixels)), vec![note])))
        })
    }
}

/// Box `r` of a sheet of `from` px on one of `to`: its edges scaled and rounded, at least 1 px, inside the sheet.
fn scaled_rect(r: PxRect, from: [u16; 2], to: [u16; 2]) -> PxRect {
    let side = |a: u16, n: u16, k: usize| {
        let at = |v: u32| js_round(f64::from(v) * f64::from(to[k]) / f64::from(from[k]));
        let (lo, hi) = (at(u32::from(a)), at(u32::from(a) + u32::from(n)));
        let len = (hi - lo).clamp(1.0, f64::from(to[k]));
        (lo.clamp(0.0, f64::from(to[k]) - len) as u16, len as u16)
    };
    let ((x, w), (y, h)) = (side(r[0], r[2], 0), side(r[1], r[3], 1));
    [x, y, w, h]
}

// ------------------------------------------------------------------ layers laid anew, box by box

/// Every layer of stack `id` laid on a sheet of `size`, box by box: the texels of each `from` box of every raster (paint, image,
/// painted mask) go to its `to` box, of the same size, and what lies in no box is cleared. A text or a display whose box lies inside a
/// `from` box moves with it. One in no `from` box stays where it is, moved and cut only as far as the new sheet needs, and a note names
/// it. Fills lie by the faces and strips by their recipe, and both stay; so do the pictures of strips, which have their own sizes.
/// Nothing is resampled. Refused when a box reaches past its sheet, when two boxes' sizes differ, or when pixels aren't loaded.
pub fn move_stack(entry: &Arc<SurfaceEntry>, id: &Text, size: [u16; 2], boxes: &[(PxRect, PxRect)]) -> Result<(Arc<SurfaceEntry>, Vec<String>), SohError> {
    const MOVING: &str = "can't move the layers";
    let s = stack_at(entry, id).filter(|s| s.as_read.is_none()).ok_or_else(|| refuse(MOVING, "they aren't there, or hold something this version of Drydock can't use"))?;
    if size.iter().any(|x| *x < 1 || u32::from(*x) > IMAGE_WRITE_LIMIT_PX) {
        return Err(refuse(MOVING, format_args!("a sheet is 1 to {IMAGE_WRITE_LIMIT_PX} px a side")));
    }
    let past = |b: &PxRect, s: [u16; 2]| u32::from(b[0]) + u32::from(b[2]) > u32::from(s[0]) || u32::from(b[1]) + u32::from(b[3]) > u32::from(s[1]);
    if boxes.iter().any(|(from, to)| past(from, s.size) || past(to, size) || from[2..] != to[2..]) {
        return Err(refuse(MOVING, "a box moves as it is, from inside one sheet to inside the other"));
    }
    if let Some(why) = pixel_trouble(entry, &s, None) {
        return Err(refuse(MOVING, why));
    }
    let mut pixels = Rec::new();
    for file in s.layers.iter().flat_map(rasters_of) {
        let file = Text::from(file.as_str());
        let had = pixels_at(entry, &file).ok_or_else(|| refuse(MOVING, format_args!("the pixels of {file} aren't loaded")))?;
        let was = image_of(&had)?;
        let mut out = Image::new(size[0].into(), size[1].into(), None)?;
        for (from, to) in boxes {
            let [fx, fy, w, h] = from.map(usize::from);
            let [tx, ty] = [usize::from(to[0]), usize::from(to[1])];
            for y in 0..h {
                let (a, b) = (((fy + y) * was.width as usize + fx) * 4, ((ty + y) * usize::from(size[0]) + tx) * 4);
                out.data[b..b + w * 4].copy_from_slice(&was.data[a..a + w * 4]);
            }
        }
        pixels.insert(file, raster_of(&out, None));
    }
    let mut notes = vec![];
    let layers = s.layers.iter().map(|l| {
        let Some((recipe, r)) = l.recipe.as_ref().and_then(|x| x.rect().map(|r| (x, r))) else { return l.clone() };
        let inside = |b: &PxRect| r[0] >= b[0] && r[1] >= b[1] && u32::from(r[0]) + u32::from(r[2]) <= u32::from(b[0]) + u32::from(b[2]) && u32::from(r[1]) + u32::from(r[3]) <= u32::from(b[1]) + u32::from(b[3]);
        let at = if let Some((from, to)) = boxes.iter().find(|(from, _)| inside(from)) {
            [r[0] - from[0] + to[0], r[1] - from[1] + to[1], r[2], r[3]]
        } else {
            let (w, h) = (r[2].min(size[0]), r[3].min(size[1]));
            let at = [r[0].min(size[0] - w), r[1].min(size[1] - h), w, h];
            if at != r {
                notes.push(format!("The box of {} was moved inside the sheet.", l.name));
            }
            at
        };
        PaintLayer { recipe: Some(recipe.at_rect(at)), ..l.clone() }
    });
    let next = Arc::new(PaintStack { size, layers: layers.collect(), ..(*s).clone() });
    Ok((with_stack(entry, id, &next, Some(&pixels)), notes))
}

#[derive(Clone, Default)]
pub struct SetLayerImageO {
    pub fit: Option<LayerFit>,
}

/// setLayerImage(texture, layer, png, { fit? }): the pixels of a paint or image layer replaced by a picture of the layers' size, or of another with `fit` (LayerFit), as one step.
#[derive(Clone)]
pub struct SetLayerImage {
    pub texture: Text,
    pub layer: Text,
    pub png: Vec<u8>,
    pub o: SetLayerImageO,
}

impl Op for SetLayerImage {
    fn label(&self) -> String {
        "Replace layer picture".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        stack_edit(before, REPLACE, &self.texture, |x| {
            let (_, l) = layer_of(x.t, x.s, &self.layer, REPLACE)?;
            let Some(file) = &l.file else { return Err(refuse(REPLACE, format_args!("{} is {} layer, which has no picture of its own", l.name, a_kind(l.kind)))) };
            let was = pixels_at(x.entry, file);
            let r = raster_of(&layer_pixels(&self.png, x.s.size, REPLACE, self.o.fit)?, was.as_ref());
            if was.is_some_and(|was| Arc::ptr_eq(&was, &r)) {
                return Ok(None);
            }
            let pixels = [(file.clone(), r)].into_iter().collect();
            Ok(Some((with_stack(x.entry, x.id, x.s, Some(&pixels)), vec![format!("{} of {} has a new picture.", l.name, x.t.name)])))
        })
    }
}

impl FromValue for SetLayerImageO {
    fn from_value(v: &Value, _: &str) -> Result<Self, SohError> {
        let Value::Obj(m) = v else { return Err(refuse(REPLACE, "the options are { fit? }")) };
        Ok(SetLayerImageO { fit: read_fit(m, REPLACE)? })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::companion::surface_sheets::StyleName;

    fn fields(l: &[(&str, Value)]) -> Map {
        let mut m = Map::new();
        l.iter().for_each(|(k, v)| drop(m.insert((*k).to_owned(), v.clone())));
        m
    }
    fn word(s: &str) -> Value {
        Value::Str(s.to_owned())
    }

    #[test]
    fn a_text_takes_the_defaults_keeps_what_isnt_given_and_goes_back_with_null() {
        let first = recipe_from(LayerKind::Text, None, &fields(&[("text", word("DECK 2")), ("align", word("left"))]), [300, 700], ADD).unwrap();
        let Recipe::Text(t) = &first else { panic!("a text") };
        assert_eq!((&t.font, t.rect, t.align.name(), t.hard), (&FontName::Sans, [0, 0, 300, 700], "left", false));
        let next = recipe_from(LayerKind::Text, Some(&first), &fields(&[("text", word("DECK 3")), ("align", Value::Null)]), [300, 700], CHANGE).unwrap();
        let Recipe::Text(n) = &next else { panic!("a text") };
        assert_eq!((n.text.to_string(), n.align.name(), &n.color), ("DECK 3".to_owned(), "center", &t.color));
        let why = recipe_from(LayerKind::Text, Some(&first), &fields(&[("size", Value::Num(9.0))]), [300, 700], CHANGE).unwrap_err().message;
        assert!(why.starts_with(CHANGE) && why.contains("\"size\"") && why.ends_with(SAME), "{why}");
    }

    #[test]
    fn a_display_loses_its_title_by_null_and_a_door_panel_is_read_from_5_ft() {
        let first = recipe_from(LayerKind::Screen, None, &fields(&[("layout", word("doorPanel")), ("title", word("Deck 2"))]), [256, 256], ADD).unwrap();
        let Recipe::Screen(a) = &first else { panic!("a display") };
        assert_eq!((a.distance_ft, a.panel_ft, a.seed, &a.style), (5.0, 0.75, 1.0, &StyleName::Lcars));
        let next = recipe_from(LayerKind::Screen, Some(&first), &fields(&[("title", Value::Null)]), [256, 256], CHANGE).unwrap();
        let Recipe::Screen(b) = &next else { panic!("a display") };
        assert_eq!((&b.title, b.distance_ft), (&None, 5.0));
        assert!(recipe_from(LayerKind::Screen, None, &fields(&[]), [256, 256], ADD).is_err());
    }
}
