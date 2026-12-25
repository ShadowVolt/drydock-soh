// SPDX-License-Identifier: MIT
//! The edit that makes a trim sheet or changes its strips. The sheet, the layers above the strips and every face on it change as one
//! step, all by the strips' ids.

use super::draw::check_recipe;
use super::new_sheet::{new_sheet_beside, NewSheet};
use super::steps::Steps;
use super::trim::{laid_out, relay_faces, short, strips_of, trim_layout, ways, written, TrimLayout, Way, EDGE};
use crate::companion::game_textures::GameIds;
use crate::companion::surface::surface_of;
use crate::companion::surface_paint::{files_named, new_layer_file, read_layer_color, stack_at, with_stack};
use crate::companion::surface_sheets::{read_auto, read_picture_width, read_strip_height, read_strip_kind, read_trim_lines, read_trim_pattern, Recipe, StripKind, StripPicture, TrimLine, TrimPattern, TrimRecipe, TrimStrip};
use crate::companion::{Blend, Companion, Depth, LayerColor, LayerKind, PaintLayer, PaintStack, Raster, Rec, SurfaceEntry, SurfaceTexture, Text, TextureSource};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::header::{IMAGE_WRITE_LIMIT_PX, LIBRARY_TEXTURE_COUNT};
use crate::format::parts::PartId;
use crate::given::{plural, OrAuto};
use crate::js::json::Map;
use crate::js::jsnum::{is_js_whitespace, js_max, js_min, js_round};
use crate::js::map::JsSet;
use crate::model::args::{field, units_of, FromValue};
use crate::model::change::ChangeEvent;
use crate::model::edit::{Cx, Made, Op, State};
use crate::planned::Makers;
use crate::render::library::library_texture_rule;
use crate::texture::auto_density::{auto_density, thousands, DensityRole};
use crate::texture::image::{resize_to_limit, Image};
use crate::texture::paint::stack::smooth;
use crate::texture::paint::commit::{CommitTexture, CommitTextureO};
use crate::texture::paint::flatten::pixel_trouble;
use crate::texture::paint::raster::raster_of;
use crate::texture::paint::relay::each_raster;
use crate::texture::surface_state::{has_image, option_sources, picture_of, place_is_stale, with_entry, SurfaceSources, WriteFacesChange};
use crate::wire::Value;
use std::collections::{BTreeSet, HashSet};
use std::sync::Arc;

pub(super) fn register(makers: &mut Makers) {
    makers.own("setTrimSheet", |a, _| {
        let texture = match a.value(0)? {
            None | Some(Value::Null) => None,
            Some(v) => Some(read_text(&v).ok_or_else(|| refuse("the sheet is its id, like tex-3, or null for a new one"))?),
        };
        Ok(Arc::new(SetTrimSheet { texture, o: a.typed(1, "o")? }))
    });
}

const SET: &str = "can't set the trim sheet";

/// `why` without its full stop.
fn refuse(why: impl std::fmt::Display) -> SohError {
    SohError::new(format!("{SET}: {why}. Nothing was changed."))
}

fn read_text(v: &Value) -> Option<Text> {
    let units = units_of(v)?;
    (!String::from_utf16_lossy(&units).trim_matches(is_js_whitespace).is_empty()).then(|| Text::from_units(&units))
}

// ------------------------------------------------------------------ what a caller gives

#[derive(Clone)]
pub enum PictureInput {
    /// The picture of a texture of the list, copied in.
    Of { texture: Text, width_ft: f64 },
    /// The one the strip has.
    Keep { width_ft: Option<f64> },
}

/// A strip as setTrimSheet takes it: whole, but for its id.
#[derive(Clone)]
pub struct StripInput {
    pub id: Option<Text>,
    pub name: Text,
    pub kind: StripKind,
    pub height_ft: f64,
    pub color: LayerColor,
    pub picture: Option<PictureInput>,
    pub lines: Vec<TrimLine>,
    pub pattern: Option<TrimPattern>,
}

#[derive(Clone)]
pub struct TrimSheetInput {
    pub name: Option<Text>,
    pub strips: Vec<StripInput>,
    pub density: Option<OrAuto>,
    pub width_ft: Option<OrAuto>,
    pub into: Rec<Text>,
    /// Pictures the host read, by texture id: a strip then gets a texture's own colors, and may show one of the game's library.
    pub sources: Option<SurfaceSources>,
}

/// `v` as an object with none but `keys`.
fn only<'a>(v: &'a Value, keys: &[&str], form: &str) -> Result<&'a Map, SohError> {
    let Value::Obj(m) = v else { return Err(refuse(form)) };
    match m.iter().find(|(k, v)| **v != Value::Undef && !keys.iter().any(|n| k == n)) {
        Some((k, _)) => Err(refuse(format_args!("{form}, with no {k}"))),
        None => Ok(m),
    }
}

/// A field that may be left out, or null.
fn given<'a>(m: &'a Map, k: &str) -> Option<&'a Value> {
    field(m, k).filter(|v| **v != Value::Null)
}

impl PictureInput {
    fn read(v: &Value) -> Result<PictureInput, SohError> {
        const FORM: &str = "a strip's picture is { texture, widthFt }, or { keep: true, widthFt? } for the one it has";
        let m = only(v, &["texture", "keep", "widthFt"], FORM)?;
        let width = |m| read_picture_width(m).map_err(refuse);
        match (given(m, "texture"), given(m, "keep")) {
            (Some(t), None) => Ok(PictureInput::Of { texture: read_text(t).ok_or_else(|| refuse(FORM))?, width_ft: width(m.get("widthFt"))? }),
            (None, Some(Value::Bool(true))) => Ok(PictureInput::Keep { width_ft: given(m, "widthFt").map(|v| width(Some(v))).transpose()? }),
            _ => Err(refuse(FORM)),
        }
    }
}

impl StripInput {
    fn read(v: &Value) -> Result<StripInput, SohError> {
        let m = only(v, &["id", "name", "kind", "heightFt", "color", "picture", "lines", "pattern"], "a strip is { id?, name, heightFt, color, picture?, lines?, pattern?, kind? }")?;
        Ok(StripInput {
            id: given(m, "id").map(|v| read_text(v).ok_or_else(|| refuse("a strip's id is text, like strip-2"))).transpose()?,
            name: m.get("name").and_then(read_text).ok_or_else(|| refuse("each strip has a name, text that isn't empty"))?,
            kind: given(m, "kind").map_or(Ok(StripKind::Band), |v| read_strip_kind(Some(v))).map_err(refuse)?,
            height_ft: read_strip_height(m.get("heightFt")).map_err(refuse)?,
            color: read_layer_color(m.get("color")).map_err(refuse)?,
            picture: given(m, "picture").map(PictureInput::read).transpose()?,
            lines: given(m, "lines").map_or(Ok(vec![]), |v| read_trim_lines(Some(v))).map_err(refuse)?,
            pattern: given(m, "pattern").map(read_trim_pattern).transpose().map_err(refuse)?,
        })
    }
}

impl FromValue for TrimSheetInput {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        let m = only(v, &["name", "strips", "density", "widthFt", "into", "sources"], "the sheet is { name?, strips, density?, widthFt?, into? }")?;
        let Some(Value::List(strips)) = given(m, "strips") else { return Err(refuse("strips is the list of the sheet's strips, top to bottom")) };
        let into = match given(m, "into") {
            None => Rec::new(),
            Some(Value::Obj(all)) => all.iter().map(|(k, v)| Some((k.clone(), read_text(v)?))).collect::<Option<_>>().ok_or_else(|| refuse("into gives strips by id, like { \"strip-2\": \"strip-1\" }"))?,
            Some(_) => return Err(refuse("into gives strips by id, like { \"strip-2\": \"strip-1\" }")),
        };
        let auto = |k: &str, why: &str| given(m, k).map(|v| read_auto(Some(v), why).map_err(refuse)).transpose();
        Ok(TrimSheetInput {
            name: given(m, "name").map(|v| read_text(v).ok_or_else(|| refuse("a name is text that isn't empty"))).transpose()?,
            strips: strips.iter().map(StripInput::read).collect::<Result<_, _>>()?,
            density: auto("density", "the density is 'auto' or px per foot above 0")?,
            width_ft: auto("widthFt", "widthFt is 'auto' or feet above 0")?,
            into,
            sources: option_sources(m, place)?,
        })
    }
}

// ------------------------------------------------------------------ the faces, as a step

/// Faces rewritten, with their UV pins: for an edit made of steps.
pub(crate) struct PutFaces(pub Vec<WriteFacesChange>);

impl Op for PutFaces {
    fn label(&self) -> String {
        "Lay faces".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let entry = surface_of(before.design(), before.companion())?;
        let (design, after) = written(before.design(), &entry, &self.0)?;
        let parts: BTreeSet<PartId> = self.0.iter().map(|c| c.at.part).collect();
        // Faces on another slot: the view asks for their textures anew.
        let told = if self.0.iter().any(|c| c.slot.is_some()) { ChangeEvent::unknown() } else { ChangeEvent::parts(vec![], vec![], parts.into_iter().collect()) };
        let made = Made::new(design, told);
        Ok(if Arc::ptr_eq(&entry, &after) { made } else { made.recording(move |c, _| Ok(with_entry(&c, &after))) })
    }
}

// ------------------------------------------------------------------ a trim sheet of the list

/// A trim sheet of the list, as an edit finds it.
pub(super) struct Sheet {
    /// With no place when its slot holds something else by now.
    pub t: SurfaceTexture,
    pub stack: Arc<PaintStack>,
    pub stack_id: Text,
    /// Its strips' layer, from the bottom.
    pub layer: usize,
    pub recipe: TrimRecipe,
}

/// Texture `id` as a trim sheet; Err with why it is none, without a full stop.
pub(super) fn sheet_of(d: &Design, entry: &Arc<SurfaceEntry>, id: &Text) -> Result<Sheet, String> {
    let Some(t) = entry.textures.iter().find(|t| t.id == *id) else { return Err(format!("there is no texture {id}")) };
    let TextureSource::Stack(stack_id) = &t.source else { return Err(format!("{} ({id}) isn't a trim sheet", t.name)) };
    let Some(stack) = stack_at(entry, stack_id) else { return Err(format!("the layers of {} aren't in the companion file", t.name)) };
    if stack.as_read.is_some() {
        return Err(format!("{} has layers this version of Drydock can't use, so they are kept as they are", t.name));
    }
    let Some((layer, recipe)) = strips_of(&stack).map(|(i, r)| (i, r.clone())) else { return Err(format!("{} ({id}) isn't a trim sheet", t.name)) };
    let place = t.place.filter(|_| !place_is_stale(t, &d.head.header.slots));
    Ok(Sheet { t: SurfaceTexture { place, ..t.clone() }, stack: stack.clone(), stack_id: stack_id.clone(), layer, recipe })
}

/// Auto's px a foot for a sheet of these strips: as for what is seen standing by it.
fn auto_px(d: &Arc<Design>, c: &Arc<Companion>, strips: &[TrimStrip]) -> Result<f64, SohError> {
    let along = strips.iter().map(|s| js_max(s.pattern.as_ref().map_or(0.0, |p| p.spacing_ft), s.picture.as_ref().map_or(0.0, |p| p.width_ft))).fold(1.0, js_max);
    let area = strips.iter().map(|s| s.height_ft).sum::<f64>() * along;
    Ok(auto_density(d, c, area, DensityRole::Kit, 8.0, None)?.px_per_ft)
}

/// The recipe with its density and width settled, and where its strips lie. `above`: something lies over the strips, or is about to, and
/// would come again every few px on a sheet as narrow as its patterns allow.
fn settled(mut to: TrimRecipe, auto: f64, above: bool) -> Result<(TrimRecipe, TrimLayout, bool), String> {
    let mut l = laid_out(&to, auto)?;
    let widen = to.width_ft == OrAuto::Auto && (above || to.strips.iter().any(|s| s.kind == StripKind::Pictures));
    if widen {
        let tallest = to.strips.iter().map(|s| s.height_ft).fold(0.0, js_max);
        to.width_ft = OrAuto::Is(js_min(4.0 * tallest, f64::from(IMAGE_WRITE_LIMIT_PX) / l.px_per_ft));
        l = laid_out(&to, auto)?;
    }
    to.px_per_ft = l.px_per_ft;
    Ok((to, l, widen))
}

/// What becomes of a trim sheet.
struct Change<'a> {
    to: TrimRecipe,
    /// Px a foot for a density of 'auto'.
    auto: f64,
    into: &'a Rec<Text>,
    /// The pixels of new strip pictures.
    pixels: Rec<Arc<Raster>>,
    /// A layer is about to be put over the strips.
    above: bool,
    name: Option<Text>,
    game: Option<GameIds>,
}

/// The one way a trim sheet's strips change: the recipe, the layers above it, the faces and their pins, and the sheet drawn on its slot.
fn change(steps: &mut Steps, sheet: &Sheet, x: Change<'_>) -> Result<TrimLayout, SohError> {
    let entry = steps.entry()?;
    let from = &sheet.recipe;
    let was = trim_layout(from, from.px_per_ft)?;
    let above = x.above || sheet.stack.layers.len() > sheet.layer + 1;
    let (to, l, widened) = settled(x.to, x.auto, above).map_err(refuse)?;
    let ways = ways(from, x.into, &was, &l);
    // First, as it refuses when faces would lose their strip.
    let relaid = relay_faces(steps.state().design(), &sheet.t, from, &to, x.into, &HashSet::new())?;
    let name = x.name.unwrap_or_else(|| sheet.t.name.clone());
    // ---- the layers
    let mut layers = sheet.stack.layers.clone();
    layers[sheet.layer].recipe = Some(Recipe::Strips(to.clone()));
    let mut pixels = x.pixels;
    // A file may hold them so, and what lies over the strips would be cut past its edge.
    if layers.len() > 1 && sheet.stack.size != was.size {
        let [a, b, w, h] = [sheet.stack.size, was.size].concat()[..] else { return Err(refuse("the layers have no size")) };
        return Err(refuse(format_args!("its layers are {a} x {b} px, and its strips make a sheet of {w} x {h}, so what lies over the strips can't move with them")));
    }
    let moves = l.size != was.size || !ways.iter().all(|w| w.as_ref().is_some_and(|w| w.from == w.to));
    if moves && layers.len() > 1 {
        if let Some(why) = pixel_trouble(&entry, &sheet.stack, None) {
            return Err(refuse(format_args!("the layers over the strips can't move with them, as {why}")));
        }
        let over = Over::new(from, &ways, &l, was.size);
        let mut lost = false;
        each_raster(&entry, &sheet.stack, &l.size.map(f64::from), &mut |img| over.image(img, &mut lost))?.iter().for_each(|(k, r)| pixels.insert(k.clone(), r.clone()));
        let mut gone = vec![];
        layers.retain_mut(|p| {
            let Some(rect) = p.recipe.as_ref().and_then(Recipe::rect) else { return true };
            let to = over.rect(rect);
            match to {
                Some(to) => p.recipe = p.recipe.as_ref().map(|r| r.at_rect(to)),
                None => gone.push(p.name.to_string()),
            }
            to.is_some()
        });
        if !gone.is_empty() {
            steps.note(format!("{} went with the strip under {}.", gone.join(", "), if gone.len() == 1 { "it" } else { "them" }));
        }
        if lost {
            steps.note("What was painted over a strip that is gone went with it.");
        }
    }
    // ---- the list
    let next = Arc::new(PaintStack { size: l.size, layers, ..(*sheet.stack).clone() });
    let mut list = (*with_stack(&entry, &sheet.stack_id, &next, Some(&pixels))).clone();
    let textures = entry.textures.iter().map(|t| if t.id == sheet.t.id { SurfaceTexture { name: name.clone(), game: x.game.clone().or_else(|| t.game.clone()), ..t.clone() } } else { t.clone() });
    list.textures = Arc::new(textures.collect());
    let list = Arc::new(list);
    for p in next.layers.iter().filter(|p| p.recipe.is_some()) {
        check_recipe(&list, &next, p, SET)?;
    }
    steps.set_entry(&list);
    // ---- the faces, and then the sheet they lie on, as a mask by faces is drawn where they lie now
    let (moved, between) = (relaid.changes.len(), relaid.between);
    if moved > 0 {
        steps.run(Arc::new(PutFaces(relaid.changes)))?;
        steps.note(format!("{} moved with {} strips.", plural(moved as f64, "face", "faces"), if moved == 1 { "its" } else { "their" }));
    }
    if between > 0 {
        let one = between == 1;
        steps.note(format!("{} across two strips. {} went with the strip under {} middle, as large as {} before.", plural(between as f64, "face lies", "faces lie"), if one { "It" } else { "They" }, if one { "its" } else { "their" }, if one { "it was" } else { "they were" }));
    }
    if widened {
        let ft = if let OrAuto::Is(ft) = to.width_ft { short(ft) } else { String::new() };
        steps.note(format!("The sheet covers {ft} ft along the strips now. As narrow as its patterns allow, it would repeat what lies over them every few inches."));
    }
    l.notes.iter().for_each(|n| steps.note(n.clone()));
    let slot = sheet.t.place.and_then(|p| steps.state().design().head.header.slots.get(usize::from(p.slot)).map(has_image));
    if slot == Some(true) {
        steps.run(Arc::new(CommitTexture { texture: sheet.t.id.clone(), o: CommitTextureO::default() }))?;
    }
    Ok(l)
}

/// Before a layer is put over the strips of texture `texture`: a trim sheet as narrow as its patterns allow is made wide enough to hold
/// something, with its faces. Nothing for any other texture. For every edit that adds a layer (addLayer, addScreen).
pub fn keep_wide(steps: &mut Steps, texture: &Text) -> Result<(), SohError> {
    let entry = steps.entry()?;
    let Ok(sheet) = sheet_of(steps.state().design(), &entry, texture) else { return Ok(()) };
    if sheet.recipe.width_ft != OrAuto::Auto {
        return Ok(());
    }
    let (to, auto) = (sheet.recipe.clone(), sheet.recipe.px_per_ft);
    change(steps, &sheet, Change { to, auto, into: &Rec::new(), pixels: Rec::new(), above: true, name: None, game: None }).map(|_| ())
}

// ------------------------------------------------------------------ what lies over the strips

/// The layers over the strips on their way to the new sheet: each strip's rows with what lies on them, so that the faces show it where
/// they did. Up a strip it goes by the strip's rows, along it by the feet a px covers.
struct Over<'a> {
    /// The strips whose rows go along, the others' content is gone.
    ways: Vec<(&'a Way, bool)>,
    was: [f64; 2],
    size: [f64; 2],
}

impl<'a> Over<'a> {
    fn new(from: &TrimRecipe, ways: &'a [Option<Way>], l: &TrimLayout, was: [u16; 2]) -> Over<'a> {
        // A strip that others go into keeps its own; a new one has what lay over the first that goes into it.
        let mut taken: Vec<u16> = from.strips.iter().filter_map(|s| l.rows.get(&s.id)).map(|r| r.y).collect();
        let mut one = |s: &TrimStrip, w: &'a Way| {
            let own = l.rows.get(&s.id).is_some();
            let goes = own || !taken.contains(&w.to.y);
            if goes && !own {
                taken.push(w.to.y);
            }
            (w, goes)
        };
        let ways = from.strips.iter().zip(ways).filter_map(|(s, w)| Some(one(s, w.as_ref()?))).collect();
        Over { ways, was: was.map(f64::from), size: l.size.map(f64::from) }
    }

    /// How much wider a px of the old sheet is on the new.
    fn wider(&self, w: &Way) -> f64 {
        self.size[0] / self.was[0] * (w.from.repeat_ft / w.to.repeat_ft)
    }

    fn image(&self, img: &Image, lost: &mut bool) -> Result<Image, SohError> {
        let mut out = Image::new(self.size[0], self.size[1], None)?;
        let edge = EDGE as usize;
        let mut kept = vec![false; img.height as usize];
        for (w, _) in self.ways.iter().filter(|x| x.1) {
            let k = self.wider(w);
            let (y, h, ty, th) = (usize::from(w.from.y), usize::from(w.from.h), usize::from(w.to.y), usize::from(w.to.h));
            kept[y - edge..y + h + edge].fill(true);
            for (y, h, ty, th) in [(y - edge, edge, ty - edge, edge), (y, h, ty, th), (y + h, edge, ty + th, edge)] {
                // No more of it than the new sheet has room for.
                let cols = js_min(self.was[0], (self.size[0] / k).ceil());
                let wide = js_min(js_max(1.0, js_round(cols * k)), 2.0 * self.size[0]);
                let mut piece = cut(img, cols as usize, y, h)?;
                if wide != cols || th != h {
                    piece = smooth(&piece, wide, th as f64)?;
                }
                // Once, or as often as it goes in whole: then it repeats on the faces as before.
                let times = js_max(1.0, js_round(self.size[0] / wide));
                let times = if cols == self.was[0] && (times * wide - self.size[0]).abs() <= times { times as usize } else { 1 };
                (0..times).for_each(|i| paste(&mut out, &piece, i * piece.width as usize, ty));
            }
        }
        *lost |= img.data.chunks_exact(img.width as usize * 4).zip(kept).any(|(row, kept)| !kept && row.as_chunks::<4>().0.iter().any(|p| p[3] != 0));
        Ok(out)
    }

    /// A text's or display's box, by the strip under its middle; None when that strip is gone.
    fn rect(&self, [x, y, w, h]: [u16; 4]) -> Option<[u16; 4]> {
        let [x, y, w, h] = [x, y, w, h].map(f64::from);
        let mid = y + h / 2.0;
        let on = |w: &Way| mid >= f64::from(w.from.y) - EDGE && mid <= f64::from(w.from.y) + f64::from(w.from.h) + EDGE;
        let (way, _) = self.ways.iter().find(|(w, goes)| *goes && on(w))?;
        let (k, up) = (self.wider(way), f64::from(way.to.h) / f64::from(way.from.h));
        let side = |from: f64, len: f64, all: f64| {
            let len = js_round(len).clamp(1.0, all);
            [js_round(from).clamp(0.0, all - len), len]
        };
        let [x, w] = side(x * k, w * k, self.size[0]);
        let [y, h] = side(f64::from(way.to.y) + (y - f64::from(way.from.y)) * up, h * up, self.size[1]);
        Some([x, y, w, h].map(|v| v as u16))
    }
}

/// The first `w` px of `h` rows from row `y` on.
fn cut(img: &Image, w: usize, y: usize, h: usize) -> Result<Image, SohError> {
    let mut out = Image::new(w as f64, h as f64, None)?;
    let across = img.width as usize * 4;
    for (row, to) in out.data.chunks_exact_mut(w * 4).enumerate() {
        let from = (y + row) * across;
        to.copy_from_slice(&img.data[from..from + w * 4]);
    }
    Ok(out)
}

fn paste(out: &mut Image, piece: &Image, x: usize, y: usize) {
    let (ow, pw) = (out.width as usize, piece.width as usize);
    let n = pw.min(ow.saturating_sub(x)) * 4;
    for (row, from) in piece.data.chunks_exact(pw * 4).enumerate() {
        let at = ((y + row) * ow + x) * 4;
        out.data[at..at + n].copy_from_slice(&from[..n]);
    }
}

// ------------------------------------------------------------------ setTrimSheet

/// setTrimSheet(texture, { name?, strips, density?, widthFt?, into? }): the strips of a trim sheet, top to bottom, as one step; with
/// null, a new sheet. The list is the whole of it: a strip with an id is that strip changed, one without is new, one that is left out is
/// gone. Every face shows the strip it did, whatever its height and place now, and what lies over the strips goes along. A strip that
/// faces show can only be left out when `into` says which strip they go to.
#[derive(Clone)]
pub struct SetTrimSheet {
    pub texture: Option<Text>,
    pub o: TrimSheetInput,
}

/// New pictures for strips, as one edit brings them.
struct Pictures<'a> {
    d: &'a Arc<Design>,
    entry: &'a Arc<SurfaceEntry>,
    sources: SurfaceSources,
    sheet: Text,
    taken: JsSet<String>,
    /// By texture: strips that ask for the same one share a file.
    files: Rec<Text>,
    pixels: Rec<Arc<Raster>>,
    game: BTreeSet<u16>,
    notes: Vec<String>,
}

impl Pictures<'_> {
    fn file_of(&mut self, texture: &Text) -> Result<Text, SohError> {
        if let Some(f) = self.files.get(texture) {
            return Ok(f.clone());
        }
        let palette = &self.d.head.header.slots;
        let Some(t) = self.entry.textures.iter().find(|t| t.id == *texture) else { return Err(refuse(format_args!("there is no texture {texture} for a strip's picture"))) };
        // One of the game's own textures: it is in no file of the ship, so the host gives its picture.
        let library = match t.source {
            TextureSource::Library(n) => Some(n),
            TextureSource::Slot(s) => {
                let slot = t.place.map_or(s, |p| p.slot);
                palette.get(usize::from(slot)).filter(|p| slot != 1 && !has_image(p) && p.tex_lib_id < LIBRARY_TEXTURE_COUNT).map(|p| p.tex_lib_id)
            }
            _ => None,
        };
        let img = if let Some(n) = library {
            let Some(png) = self.sources.get(&t.id.to_string()) else {
                return Err(refuse(format_args!("{} is one of the game's own textures, and its picture isn't at hand. Start its layers first (startStack), which copies the picture into the ship", t.name)));
            };
            self.game.insert(library_texture_rule(n).shown_id);
            Image::from_png(&resize_to_limit(png, None)?.png)?
        } else {
            let pic = picture_of(t, palette, &self.sources, self.entry, self.d)?;
            let Some(pic) = pic else { return Err(refuse(format_args!("{} has no picture for a strip (no source and no stored image)", t.name))) };
            pic.raw.unwrap_or(pic.img)
        };
        self.game.extend(t.game.iter().flat_map(|g| g.iter().copied()));
        let file = new_layer_file(&mut self.taken, &self.sheet);
        self.notes.push(format!("The picture of {} was copied into {}, {} x {} px. Changing {} later doesn't change the strip.", t.name, self.sheet, thousands(f64::from(img.width)), thousands(f64::from(img.height)), t.name));
        self.pixels.insert(file.clone(), raster_of(&img, None));
        self.files.insert(texture.clone(), file.clone());
        Ok(file)
    }
}

/// The number of an id like strip-3; 0 for any other.
fn number_of(id: &Text) -> u32 {
    id.as_str().and_then(|s| s.strip_prefix("strip-")).and_then(|n| n.parse().ok()).filter(|n| *n < 1_000_000_000).unwrap_or(0)
}

/// Strips as a note lists them, each with the id the edits know it by.
fn listed<'a>(strips: impl Iterator<Item = &'a TrimStrip>) -> String {
    strips.map(|s| format!("{} ({})", s.name, s.id)).collect::<Vec<_>>().join(", ")
}

impl SetTrimSheet {
    /// The strips as asked, on those there were.
    fn strips(&self, old: &[TrimStrip], new_sheet: bool, pictures: &mut Pictures<'_>) -> Result<Vec<TrimStrip>, SohError> {
        let mut ids: HashSet<Text> = HashSet::new();
        for id in self.o.strips.iter().filter_map(|s| s.id.as_ref()) {
            if !ids.insert(id.clone()) {
                return Err(refuse(format_args!("two strips have the id {id}")));
            }
            if !new_sheet && !old.iter().any(|s| s.id == *id) {
                return Err(refuse(format_args!("the sheet has no strip {id}. Its strips are {}. Leave the id out for a new strip", listed(old.iter()))));
            }
        }
        let mut last = ids.iter().chain(old.iter().map(|s| &s.id)).map(number_of).max().unwrap_or(0);
        let mut out = vec![];
        for s in &self.o.strips {
            let was = s.id.as_ref().and_then(|id| old.iter().find(|o| o.id == *id));
            let had = was.and_then(|w| w.picture.as_ref());
            let picture = match &s.picture {
                None => None,
                Some(PictureInput::Of { texture, width_ft }) => Some(StripPicture { file: pictures.file_of(texture)?, sha256: None, width_ft: *width_ft }),
                Some(PictureInput::Keep { width_ft }) => {
                    let Some(had) = had else { return Err(refuse(format_args!("the strip {} has no picture to keep. Give one as {{ texture, widthFt }}", s.name))) };
                    Some(StripPicture { width_ft: width_ft.unwrap_or(had.width_ft), ..had.clone() })
                }
            };
            if picture.is_none() && had.is_some() {
                pictures.notes.push(format!("{} has no picture any more. A strip keeps the one it has with picture {{ keep: true }}.", s.name));
            }
            let id = s.id.clone().unwrap_or_else(|| {
                last += 1;
                Text::from(format!("strip-{last}"))
            });
            out.push(TrimStrip { id, name: s.name.clone(), kind: s.kind, height_ft: s.height_ft, color: s.color.clone(), picture, lines: s.lines.clone(), pattern: s.pattern });
        }
        for (gone, to) in self.o.into.iter() {
            if out.iter().any(|s| s.id == *gone) {
                return Err(refuse(format_args!("into names {gone}, which is still among the strips")));
            }
            if !old.iter().any(|s| s.id == *gone) {
                return Err(refuse(format_args!("into names {gone}, and the sheet has no such strip. Its strips are {}", listed(old.iter()))));
            }
            if !out.iter().any(|s| s.id == *to) {
                return Err(refuse(format_args!("into sends the faces of {gone} to {to}, which isn't among the strips given")));
            }
        }
        Ok(out)
    }

    fn make(&self, steps: &mut Steps, c: &Arc<Companion>) -> Result<(), SohError> {
        let (d, entry) = (steps.state().design().clone(), steps.entry()?);
        let mut sheet = match &self.texture {
            Some(id) => Some(sheet_of(&d, &entry, id).map_err(|why| refuse(format_args!("{why}. With null, setTrimSheet makes a new sheet")))?),
            None => None,
        };
        let name = self.o.name.clone().or_else(|| sheet.as_ref().map(|s| s.t.name.clone())).unwrap_or_else(|| {
            let taken = |n: &str| entry.textures.iter().any(|t| t.name == n);
            let more = (2..).map(|n| format!("Trim sheet {n}"));
            Text::from(std::iter::once("Trim sheet".to_owned()).chain(more).find(|n| !taken(n)).unwrap_or_default())
        });
        let mut pictures = Pictures {
            d: &d,
            entry: &entry,
            sources: self.o.sources.clone().unwrap_or_default(),
            sheet: name.clone(),
            taken: files_named(&entry).iter().map(Text::to_string).collect(),
            files: Rec::new(),
            pixels: Rec::new(),
            game: sheet.as_ref().and_then(|s| s.t.game.as_ref()).iter().flat_map(|g| g.iter().copied()).collect(),
            notes: vec![],
        };
        let old = sheet.as_ref().map_or(&[][..], |s| &s.recipe.strips);
        let strips = self.strips(old, sheet.is_none(), &mut pictures)?;
        let Pictures { pixels, game, notes, .. } = pictures;
        let game: Option<GameIds> = (!game.is_empty()).then(|| Arc::new(game.into_iter().collect()));
        let density = self.o.density.or(sheet.as_ref().map(|s| s.recipe.density)).unwrap_or(OrAuto::Auto);
        let width_ft = self.o.width_ft.or(sheet.as_ref().map(|s| s.recipe.width_ft)).unwrap_or(OrAuto::Auto);
        // Auto looks again only when it is new here or the strips take other room: a new color or line leaves every row where it is, whether
        // the caller names the density the sheet has or not.
        let room = |l: &[TrimStrip]| l.iter().map(|s| (s.height_ft, s.pattern.as_ref().map(|p| p.spacing_ft), s.picture.as_ref().map(|p| p.width_ft))).collect::<Vec<_>>();
        let same = sheet.as_ref().filter(|s| s.recipe.density == density && room(&s.recipe.strips) == room(&strips));
        let auto = match (density, same) {
            (OrAuto::Is(x), _) => x,
            (_, Some(s)) => s.recipe.px_per_ft,
            _ => auto_px(&d, c, &strips)?,
        };
        let to = TrimRecipe { strips, density, width_ft, px_per_ft: auto };
        notes.into_iter().for_each(|n| steps.note(n));
        let Some(sheet) = &mut sheet else { return self.begin(steps, name, to, auto, pixels, game) };
        let was = sheet.stack.size;
        let new: Vec<TrimStrip> = to.strips.iter().filter(|s| !sheet.recipe.strips.iter().any(|o| o.id == s.id)).cloned().collect();
        let l = change(steps, sheet, Change { to, auto, into: &self.o.into, pixels, above: false, name: Some(name.clone()), game })?;
        if !new.is_empty() {
            steps.note(format!("New in {name}: {}.", listed(new.iter())));
        }
        if was != l.size {
            let [a, b, w, h] = [was[0], was[1], l.size[0], l.size[1]].map(|x| thousands(f64::from(x)));
            steps.note(format!("{name} is {w} x {h} px now, at {} px a foot. It was {a} x {b}.", short(l.px_per_ft)));
        }
        Ok(())
    }

    /// A new sheet, on no slot until faces are put on a strip.
    fn begin(&self, steps: &mut Steps, name: Text, to: TrimRecipe, auto: f64, pixels: Rec<Arc<Raster>>, game: Option<GameIds>) -> Result<(), SohError> {
        let unread = steps.state().companion().unused.as_ref().and_then(|u| u.surface_keys.as_ref()).is_some_and(|k| k.get("stacks").is_some());
        if unread {
            return Err(refuse("the companion file holds paint layers this version of Drydock can't read, and new ones would take their place"));
        }
        let (to, l, _) = settled(to, auto, false).map_err(refuse)?;
        let layer = PaintLayer {
            id: Text::from("layer-1"), name: Text::from("Strips"), kind: LayerKind::Strips, visible: true, opacity: 1.0, blend: Blend::Normal, mask: None,
            file: None, sha256: None, fill: None, recipe: Some(Recipe::Strips(to.clone())), extra: None,
        };
        let entry = steps.entry()?;
        let c = steps.state().companion().clone();
        let (list, id) = new_sheet_beside(&entry, c.unused.as_ref().and_then(|u| u.surface.as_deref()), NewSheet { name: name.clone(), size: l.size, repeats: true, depth: Depth::Auto, layers: vec![layer] })?;
        let fresh = sheet_of(steps.state().design(), &list, &id).map_err(refuse)?;
        let mut list = (*with_stack(&list, &fresh.stack_id, &fresh.stack, Some(&pixels))).clone();
        if game.is_some() {
            let textures = list.textures.iter().map(|t| if t.id == id { SurfaceTexture { game: game.clone(), ..t.clone() } } else { t.clone() });
            list.textures = Arc::new(textures.collect());
        }
        let list = Arc::new(list);
        check_recipe(&list, &fresh.stack, &fresh.stack.layers[fresh.layer], SET)?;
        steps.set_entry(&list);
        let [w, h] = l.size.map(|x| thousands(f64::from(x)));
        steps.note(format!("{name} ({id}) is a trim sheet of {w} x {h} px at {} px a foot. Its strips are {}. It goes on a slot of its own when the first faces are put on a strip.", short(l.px_per_ft), listed(to.strips.iter())));
        if to.width_ft == OrAuto::Auto {
            steps.note(format!("It repeats along the strips, so {w} px is all the width it needs."));
        }
        l.notes.iter().for_each(|n| steps.note(n.clone()));
        Ok(())
    }
}

impl Op for SetTrimSheet {
    fn label(&self) -> String {
        if self.texture.is_some() { "Change trim sheet" } else { "New trim sheet" }.to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let mut steps = Steps::begin(before);
        self.make(&mut steps, before.companion())?;
        Ok(steps.finish())
    }
}
