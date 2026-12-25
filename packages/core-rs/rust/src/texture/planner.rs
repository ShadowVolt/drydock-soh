// SPDX-License-Identifier: MIT
//! The palette planner (texture/planner.ts). A design has 15 palette slots, so a detailed replica runs out of slots long
//! before it runs out of memory. plan_palette packs a whole design's textures into them: each tiling texture takes a slot of its
//! own (repeat-wrap needs the whole image), and every non-tiling one (screens, signs, decals, glow images, atlas pieces) is
//! packed into shared sheets by color depth: 1-bit, indexed and, only when something needs it, RGBA. Each piece starts on an 8 px
//! grid (a finer one for pieces of a few texels: piece_gutter) inside a gutter of its own edge texels, so on mip levels 0 to 3
//! (full size down to an eighth) the game's mipmaps (glGenerateMipmap, OpenShoresMain@5972fc2
//! src/lib/graphics/augleffects.cpp:3894-3895) and bilinear sampling never reach a neighbor; where the game blends level 3 into
//! 4, and smaller, pieces do mix. The faces using a piece have their UVs moved onto its place in the sheet. A slot is kept when
//! faces outside the requests use it (states included) or it is pinned (slots 0 and 1 by default); a slot no face uses is free
//! whatever it holds. A state part that doesn't decode makes every slot count as used: the plan is refused unless replaceSlots
//! names the slots it may take. A plan over 15 slots or a budget is refused with concrete suggestions; nothing is downgraded or
//! quantized without being asked, and what is asked for is noted with its cost; with the error limit's `visible`, pieces whose
//! shared colors would show a change are left apart instead. Deterministic.
//!
//! Wanted difference from the original: tiling textures of one size are named in plain code-unit order, not by localeCompare.

#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::checks::blueprint_v2::{compressed_size_check, CompressedSizeOptions};
use crate::checks::data::{MAX_COMPRESSED_BYTES, MAX_MEMORY_BYTES};
use crate::checks::memory::{decoded_image_bytes, memory_breakdown, palette_image_bytes, png_q_image_depth, qimage_size_in_bytes};
use crate::companion::surface::DEFAULT_PINS;
use crate::companion::Depth as CompanionDepth;
use crate::format::clamp::clamp_note_for;
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::header::{with_header, Header, Slot, Stored, IMAGE_LIMIT_WHY, IMAGE_WRITE_LIMIT_PX, LIBRARY_TEXTURE_COUNT, PALETTE_SIZE};
use crate::format::parts::{PartId, StateId};
use crate::given::{plural, FacesOrAll, MeshFace, StateOrAll};
use crate::js::jsmath::{log2, pow};
use crate::js::json::Map;
use crate::js::jsnum::{js_max, js_min, js_round, to_fixed, to_js_string};
use crate::js::jsstr::{cmp_utf16, to_lower_case};
use crate::js::map::{JsMap, JsSet};
use crate::knowledge::textures::texture_library;
use crate::model::args::{field, is_int, FromValue};
use crate::model::commands::FaceRef;
use crate::ops::ARG_ERROR;
use crate::planned::Makers;
use crate::texture::image::{color_histogram_of, error_between, png_size, quantise_refs, thousands, ColorError, Image, ImageBudget, PngOptions, PLANNER_CALL_PIXELS};
use crate::texture::image_size::{image_size_of, library_size};
use crate::texture::preview::visible_error;
use crate::texture::source_crop::crop_box;
use crate::texture::surface_state::{has_image, meshes_of, slot_of_face, write_each};
use crate::texture::uv::{resolve_selection, UvSelection, UvSelectionInclude};
use crate::vec3::Vec2;
use crate::wire::Value;
use std::cmp::Ordering;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// The default largest sheet side: the game's limit for a palette image (IMAGE_WRITE_LIMIT_PX).
pub const PLANNER_SHEET_PX: f64 = 2048.0;

/// Empty pixels round a piece: 2 to the power of PLANNER_CLEAN_MIP, so no smaller copy up to that one mixes two pieces.
pub const PLANNER_GUTTER_PX: f64 = 8.0;

/// The last mip level (0 is full size) on which a sheet piece shows only its own texels.
pub const PLANNER_CLEAN_MIP: f64 = 3.0;

/// The names a request may have; any other is refused.
pub const REQUEST_NAMES: &[&str] = &["name", "image", "tiles", "faces", "uvRegion", "depth", "shareColours", "library"];

/// An edit a plan is carried out with.
#[derive(Clone)]
pub enum PlannedEdit {
    SetPaletteSlot { index: u8, slot: Slot },
    /// Puts faces on another slot.
    SetFaceAttributes { part: PartId, faces: Vec<u32>, tex_index: u8, state: Option<StateId> },
    SetUvs { face: FaceRef, uvs: Vec<Vec2> },
}

/// One texture to place: its image, whether it tiles, and the faces that use it.
#[derive(Clone)]
pub struct TextureRequest {
    pub name: String,
    pub image: TextureRequestImage,
    pub tiles: bool,
    /// The faces using it, as UV selections or single faces; their UVs are retargeted onto its place in a sheet.
    pub faces: Vec<TextureRequestFace>,
    /// The part of the image [u0, v0, u1, v1] (v up from the bottom row) the faces use now; the whole image by default.
    pub uv_region: Option<[f64; 4]>,
    /// 'auto' (the default) keeps every color: 1-bit for two, indexed for 256, else RGBA. 1 or 8 quantise when asked.
    pub depth: Option<CompanionDepth>,
    /// A name shared by images that may be quantised together so they fit one indexed sheet (several screens, signs or decals of a kind, whose antialiased edges give each its own couple of hundred colors).
    pub share_colors: Option<String>,
    /// Use this library texture (0-128) instead of the image: a slot that stores no image.
    pub library: Option<f64>,
}

/// One texture to place: its image, whether it tiles, and the faces that use it.
#[derive(Clone)]
pub enum TextureRequestImage {
    Image(Image),
    U8s(Vec<u8>),
}

/// One texture to place: its image, whether it tiles, and the faces that use it.
#[derive(Clone)]
pub enum TextureRequestFace {
    UvSelection { part: PartId, faces: Option<FacesOrAll>, state: Option<StateOrAll>, include: Option<TextureRequestFaceInclude> },
    FaceRef { part: PartId, state: Option<StateId>, face: u32 },
}

named! {
    /// One texture to place: its image, whether it tiles, and the faces that use it.
    pub enum TextureRequestFaceInclude {
        Default = "default",
        All = "all",
    }
}

#[derive(Clone, Default)]
pub struct PlanOptions {
    /// Leave alone the slots faces use (default true): a slot is kept when faces outside the requests use it, in any state, or it is pinned; a slot no face uses is free whatever it holds (an image or a library texture).
    pub keep_existing: Option<bool>,
    /// Slots (0-14) the plan may take whatever they hold, taken first; a pinned slot named here may be taken too.
    pub replace_slots: Option<Vec<f64>>,
    /// Slots (0-14) never chosen, used or not, unless replaceSlots names them.
    pub pins: Option<Vec<u32>>,
    /// The largest sheet side in pixels (default 2048, PLANNER_SHEET_PX, the game's limit for a palette image).
    pub max_sheet_px: Option<f64>,
    /// The largest color error any quantising this plan was asked to do (shareColours, depth 1 or 8) may cause, or it is refused.
    pub color_error_limit: Option<PlanOptionsColorErrorLimit>,
    /// The most of each game limit the plan may take, 0-1 (default 1 each): memoryShare caps the whole design's memory (designMemoryShare), compressedShare the whole design's compressed size, as checkDesign and Finalize count them.
    pub budget: Option<PlanOptionsBudget>,
}

#[derive(Clone, Default)]
pub struct PlanOptionsColorErrorLimit {
    pub worst: Option<f64>,
    pub mean: Option<f64>,
    pub visible: Option<bool>,
}

#[derive(Clone, Default)]
pub struct PlanOptionsBudget {
    pub memory_share: Option<f64>,
    pub compressed_share: Option<f64>,
}

#[derive(Clone)]
pub struct PlannedSlot {
    pub slot: u8,
    pub kind: PlannedSlotKind,
    /// Request names (a sheet's in packing order), or what a kept slot holds.
    pub contents: Vec<String>,
    /// The stored image's color depth; null for a library texture (the slot stores no image).
    pub depth: Option<f64>,
    /// The image's size, or a library texture's own.
    pub size: Vec2,
    /// The stored image's decoded bytes: 0 for a library texture, which the game loads from its own library.
    pub memory_bytes: f64,
    /// The library texture id, for a slot that holds one.
    pub lib_id: Option<u16>,
}

named! {
    pub enum PlannedSlotKind {
        Tiling = "tiling",
        Sheet = "sheet",
        Library = "library",
        Kept = "kept",
    }
}

#[derive(Clone)]
pub struct PalettePlan {
    pub edits: Vec<PlannedEdit>,
    pub slots: Vec<PlannedSlot>,
    pub used_slots: f64,
    /// The whole palette's decoded memory after the plan, as a share of the 120,000,000-byte limit (slotReport's sum).
    pub memory_share: f64,
    /// The whole design's decoded memory after the plan (palette, parts, geometry, thumbnail; memoryBreakdown's total), as a share of the same limit; budget.memoryShare caps it.
    pub design_memory_share: Option<f64>,
    /// The whole design's compressed size after the plan, as the game's check shows it: compressedSizeCheck's `shown` over its `shownLimit` (checks/blueprint-v2.ts), the figure checkDesign's compressed-size problem gives; ...
    pub compressed_share: f64,
    pub notes: Vec<String>,
    /// The sheets' images by slot, to look at (the PNGs are in the edits), with each piece's request name and rect [x, y, w, h] in px.
    pub sheets: Vec<PalettePlanSheet>,
    /// Each quantising of several pieces together, by the requests' names, with its error (the notes say it in words).
    pub reductions: Vec<PalettePlanReduction>,
    /// Pieces colorErrorLimit.visible left apart, and why.
    pub apart: Vec<PalettePlanApart>,
}

#[derive(Clone)]
pub struct PalettePlanSheet {
    pub slot: u8,
    pub image: Image,
    pub pieces: Vec<PalettePlanSheetPiece>,
}

#[derive(Clone)]
pub struct PalettePlanSheetPiece {
    pub name: String,
    pub rect: [f64; 4],
}

#[derive(Clone)]
pub struct PalettePlanReduction {
    pub names: Vec<String>,
    pub error: ColorError,
}

#[derive(Clone)]
pub struct PalettePlanApart {
    pub names: Vec<String>,
    pub why: String,
}

/// What core's own callers may add to a plan: the slot each request name would rather take when it is free (packPalette's).
#[derive(Clone, Default)]
pub struct PlanInternals {
    pub prefer: Option<JsMap<String, f64>>,
    /// Refuse for want of slots alone, whatever the ship weighs.
    pub any_size: bool,
    /// Set by a plan that has too few slots: how many it is short of.
    pub short: std::cell::Cell<Option<usize>>,
}

/// The gutter a sheet of pieces at most `longest` px a side needs: an image n texels long is drawn one screen pixel long at
/// mip log2(n), so no coarser level of it ever shows, and the gutter is the power of two that covers that level's texel, at
/// most PLANNER_GUTTER_PX.
pub fn piece_gutter(longest: f64) -> f64 {
    js_min(PLANNER_GUTTER_PX, pow(2.0, log2(js_max(1.0, longest)).ceil()))
}

/// The gutter of the sheet that holds pieces of these sizes ([w, h] each): its longest piece's.
pub fn sheet_gutter(sizes: &[Vec2]) -> f64 {
    piece_gutter(sizes.iter().flatten().fold(1.0, |most, x| js_max(most, *x)))
}

/// The px from a piece's start to the end of its box, for `len` px of piece and gutter `g` (PLANNER_GUTTER_PX when left
/// out): the furthest texel sampled at its far edge.
pub fn far_side(len: f64, g: Option<f64>) -> f64 {
    let g = g.unwrap_or(PLANNER_GUTTER_PX);
    g * ((len / g - 0.5).floor() + 2.0)
}

/// The box a piece at `rect` is drawn in on a sheet of pieces of these sizes, its gutters included: [x0, y0, x1, y1], the
/// ends not in it, not cut at the sheet's edges.
pub fn piece_box(&[x, y, w, h]: &[f64; 4], sizes: &[Vec2]) -> [f64; 4] {
    let g = sheet_gutter(sizes);
    [x - g, y - g, x + far_side(w, Some(g)), y + far_side(h, Some(g))]
}

const WHAT: &str = "can't plan the palette";

fn refuse(why: impl std::fmt::Display) -> SohError {
    SohError::new(format!("{WHAT}: {why}"))
}

/// The slot whose library id the game ignores when it holds no image: it shows the hull material's plating.
const MATERIAL_SLOT: usize = 1;
/// The most colors one indexed image holds.
const INDEXED: usize = 256;

/// A piece's box along one side: how long it is, and where the piece starts in it.
#[derive(Clone, Copy)]
struct Span {
    size: f64,
    lead: f64,
}

/// The box of `len` px of piece along one side of a sheet at most `max` px, gutter `g`; None when it is longer than the sheet.
/// A piece that fits only without full gutters takes the whole side to itself: no other piece lies beside it there, so only
/// its own opposite edge can show at its edges, as on a slot of its own, and what is left is split between them.
fn span_of(len: f64, g: f64, max: f64) -> Option<Span> {
    let size = g + far_side(len, Some(g));
    if size <= max {
        Some(Span { size, lead: g })
    } else {
        (len <= max).then(|| Span { size: max, lead: ((max - len) / 2.0).floor() })
    }
}

/// How a sheet's pieces are boxed: its gutter, its largest side, and whether it holds one piece alone.
struct Boxing {
    g: f64,
    max: f64,
    alone: bool,
}

/// A piece's whole box, across and up, with its gutters; None when it is larger than the sheet. One texel alone across a sheet needs none: it wraps onto itself.
fn box_of(it: &Item, b: &Boxing) -> Option<[Span; 2]> {
    let [w, h] = it.size().map(|len| if b.alone && len == 1.0 { Some(Span { size: 1.0, lead: 0.0 }) } else { span_of(len, b.g, b.max) });
    Some([w?, h?])
}

/// One face of a request, as it is now.
struct ItemFace {
    part: PartId,
    state: Option<StateId>,
    f: MeshFace,
}

type Colors = HashSet<u32>;

/// A request ready to place: its image (quantized when its depth asks), depth class, crop and faces.
struct Item<'a> {
    req: &'a TextureRequest,
    img: Image,
    /// 1, 8 or 32.
    depth: u8,
    colors: Colors,
    /// x0, y0, x1, y1 in px, rows top first.
    crop: [f64; 4],
    faces: Vec<ItemFace>,
}

impl Item<'_> {
    fn size(&self) -> Vec2 {
        [self.crop[2] - self.crop[0], self.crop[3] - self.crop[1]]
    }

    fn name(&self) -> &str {
        &self.req.name
    }
}

/// Where a piece lies on its sheet.
#[derive(Clone, Copy)]
struct Placed {
    x: f64,
    y: f64,
    span: [Span; 2],
}

/// Pieces, by their places in the list, that are to stay together on one sheet (usually just one) or are on it, with their depth class and colors.
struct Unit {
    depth: u8,
    items: Vec<usize>,
    colors: Colors,
}

fn unit(items: &[Item], i: usize) -> Unit {
    Unit { depth: items[i].depth, items: vec![i], colors: items[i].colors.clone() }
}

fn depth_name(depth: u8) -> &'static str {
    match depth {
        1 => "1-bit",
        8 => "indexed",
        _ => "RGBA",
    }
}

fn depth_of(depth: u8) -> CompanionDepth {
    match depth {
        1 => CompanionDepth::One,
        8 => CompanionDepth::Eight,
        _ => CompanionDepth::ThirtyTwo,
    }
}

fn png_of(img: &Image, depth: u8) -> Result<Stored, SohError> {
    Ok(Stored::new(&img.to_png(&PngOptions { depth: Some(depth_of(depth)), ..PngOptions::default() })?))
}

fn quoted_names<'a>(names: impl Iterator<Item = &'a str>) -> String {
    names.map(|n| format!("\"{n}\"")).collect::<Vec<_>>().join(", ")
}

fn quoted(items: &[Item], of: &[usize]) -> String {
    quoted_names(of.iter().map(|i| items[*i].name()))
}

fn names_of(items: &[Item], of: &[usize]) -> Vec<String> {
    of.iter().map(|i| items[*i].name().to_owned()).collect()
}

/// A color error in words.
fn error_text(e: &ColorError) -> String {
    format!("worst {} of 255 on any channel, mean {}", to_js_string(e.worst), to_fixed(e.mean, 3))
}

/// What such an error covers.
const FROM_GIVEN: &str = "counted from the images as given to the plan: one already quantized before, as renderScreen notes when it does, has that error besides";

/// A change of memory in words.
fn change(from: f64, to: f64) -> String {
    let k = js_round((to / from - 1.0) * 100.0);
    format!("{}% {}", to_js_string(k.abs()), if to >= from { "more" } else { "less" })
}

fn sheets_text(n: usize) -> String {
    plural(n as f64, "sheet", "sheets")
}

fn percent(x: f64) -> String {
    to_fixed(x * 100.0, 1)
}

/// The part of an image a request's faces use, as an image.
fn cropped(it: &Item) -> Result<Image, SohError> {
    crate::texture::source_crop::cut(&it.img, &[it.crop[0], it.crop[1], it.size()[0], it.size()[1]])
}

/// An image with `im` put back where cropped took it from.
fn with_crop(it: &Item, im: &Image) -> Image {
    let mut out = it.img.clone();
    let (x, y, across, row) = (it.crop[0] as usize, it.crop[1] as usize, out.width as usize, im.width as usize * 4);
    for (k, from) in im.data.chunks_exact(row).enumerate() {
        out.data[((y + k) * across + x) * 4..][..row].copy_from_slice(from);
    }
    out
}

/// The distinct RGBA colors of an image, or None past `max`.
fn colors_of(img: &Image, max: usize) -> Option<Colors> {
    let mut out = Colors::new();
    let mut last = None;
    for p in img.data.as_chunks::<4>().0 {
        if last == Some(p) {
            continue;
        }
        last = Some(p);
        out.insert(u32::from_be_bytes(*p));
        if out.len() > max {
            return None;
        }
    }
    Some(out)
}

/// The distinct colors of some images together, ascending.
fn all_colors(images: &[&Image]) -> Vec<u32> {
    color_histogram_of(images).keys
}

/// Shelf-packs `order` at width `w`, telling `put` where each lies; the height used, or None when one is too wide.
fn shelf(items: &[Item], order: &[usize], w: f64, max: f64, mut put: impl FnMut(Placed)) -> Option<f64> {
    let b = boxing(items, order, max);
    let (mut x, mut y, mut row) = (0.0, 0.0, 0.0);
    for i in order {
        let span = box_of(&items[*i], &b).filter(|s| s[0].size <= w)?;
        if x + span[0].size > w {
            (x, y, row) = (0.0, y + row, 0.0);
        }
        put(Placed { x: x + span[0].lead, y: y + span[1].lead, span });
        x += span[0].size;
        row = js_max(row, span[1].size);
    }
    Some(y + row)
}

fn boxing(items: &[Item], of: &[usize], max: f64) -> Boxing {
    Boxing { g: sheet_gutter(&of.iter().map(|i| items[*i].size()).collect::<Vec<_>>()), max, alone: of.len() == 1 }
}

/// The smallest sheet (by area, then longest side) the pieces pack into, or None past `max` px a side: powers of two and the
/// widest piece's box first, then, where that saves texels, the width of every run of pieces from the first (what a row of them
/// needs) and the largest the sheet may be. With `any` the first that holds them will do.
fn sheet_size(items: &[Item], order: &[usize], max: f64, any: bool) -> Option<Vec2> {
    let b = boxing(items, order, max);
    let across: Vec<f64> = order.iter().map(|i| Some(box_of(&items[*i], &b)?[0].size)).collect::<Option<_>>()?;
    let widest = across.iter().copied().fold(f64::NEG_INFINITY, js_max);
    if widest > max {
        return None;
    }
    let mut widths: Vec<f64> = std::iter::successors(Some(1.0), |w| Some(w * 2.0)).take_while(|w| *w <= max).collect();
    if !widths.contains(&widest) {
        widths.push(widest);
    }
    widths.sort_by(f64::total_cmp);
    let mut rows = vec![max];
    let mut run = 0.0;
    for a in &across {
        run += a;
        if run > max {
            break;
        }
        rows.push(run);
    }
    rows.retain(|x| !widths.contains(x) && *x >= widest);
    rows.sort_by(f64::total_cmp);
    rows.dedup();
    let mut best: Option<Vec2> = None;
    for (w, row) in widths.iter().map(|w| (*w, false)).chain(rows.iter().map(|w| (*w, true))) {
        let Some(h) = shelf(items, order, w, max, |_| {}).filter(|h| *h <= max) else { continue };
        let better = best.is_none_or(|[bw, bh]| w * h < bw * bh || (!row && w * h == bw * bh && js_max(w, h) < js_max(bw, bh)));
        if better {
            best = Some([w, h]);
        }
        if any {
            return best;
        }
    }
    best
}

/// Pieces in packing order: tallest first, then widest, then as given.
fn pack_order(items: &[Item], of: &[usize]) -> Vec<usize> {
    let mut out = of.to_vec();
    let by = |a: f64, b: f64| b.partial_cmp(&a).unwrap_or(Ordering::Equal);
    out.sort_by(|a, b| {
        let (p, q) = (items[*a].size(), items[*b].size());
        by(p[1], q[1]).then(by(p[0], q[0])).then(a.cmp(b))
    });
    out
}

/// Whether some pieces fit one sheet by size.
fn fit_together(items: &[Item], a: &[usize], b: &[usize], max: f64) -> bool {
    sheet_size(items, &pack_order(items, &[a, b].concat()), max, true).is_some()
}

/// Packs units into sheets, greedy by depth class: each as large as `max_px` and its class's colors; a unit never splits.
fn pack_sheets(items: &[Item], units: &[Unit], max_px: f64) -> Vec<Unit> {
    let mut sheets: Vec<Unit> = vec![];
    for u in units {
        let most = if u.depth == 1 { 2 } else { INDEXED };
        let full = u.depth == 32;
        let holds = |sh: &&mut Unit| {
            sh.depth == u.depth && (full || sh.colors.len() + u.colors.iter().filter(|c| !sh.colors.contains(c)).count() <= most) && fit_together(items, &sh.items, &u.items, max_px)
        };
        if let Some(sh) = sheets.iter_mut().find(holds) {
            sh.items.extend(&u.items);
            if !full {
                sh.colors.extend(&u.colors);
            }
        } else {
            sheets.push(Unit { depth: u.depth, items: u.items.clone(), colors: if full { Colors::new() } else { u.colors.clone() } });
        }
    }
    sheets.sort_by_key(|s| (s.depth, s.items[0]));
    sheets
}

/// The pieces that fit sheets together by size alone, first fit in the order given.
fn by_size(items: &[Item], of: &[usize], max_px: f64) -> Vec<Vec<usize>> {
    let mut bins: Vec<Vec<usize>> = vec![];
    for i in of {
        match bins.iter_mut().find(|b| fit_together(items, b, &[*i], max_px)) {
            Some(b) => b.push(*i),
            None => bins.push(vec![*i]),
        }
    }
    bins
}

/// The size of the sheet pieces known to fit one take.
fn size_of(items: &[Item], of: &[usize], max_px: f64) -> Result<Vec2, SohError> {
    sheet_size(items, &pack_order(items, of), max_px, false).ok_or_else(|| SohError::arg("pieces that fit no sheet"))
}

/// The bytes sheets cost against the memory limit (QImage::sizeInBytes).
fn bytes_of<'a>(items: &[Item], sheets: impl Iterator<Item = (u8, &'a [usize])>, max_px: f64) -> Result<f64, SohError> {
    let mut sum = 0.0;
    for (depth, of) in sheets {
        let [w, h] = size_of(items, of, max_px)?;
        sum += qimage_size_in_bytes(w, h, &f64::from(depth));
    }
    Ok(sum)
}

/// The options, checked, and what a plan says besides its slots.
struct Work<'a> {
    limit: Option<&'a PlanOptionsColorErrorLimit>,
    max_px: f64,
    notes: Vec<String>,
    reductions: Vec<PalettePlanReduction>,
    apart: Vec<PalettePlanApart>,
}

impl Work<'_> {
    /// Refuses a quantizing over the caller's limit.
    fn check_error(&self, who: &str, e: &ColorError) -> Result<(), SohError> {
        let (worst, mean) = self.limit.map_or((None, None), |l| (l.worst, l.mean));
        if worst.unwrap_or(255.0) >= e.worst && mean.unwrap_or(255.0) >= e.mean {
            return Ok(());
        }
        let limits: Vec<String> = [worst.map(|x| format!("worst {}", to_js_string(x))), mean.map(|x| format!("mean {}", to_js_string(x)))].into_iter().flatten().collect();
        Err(refuse(format_args!(
            "{who} would be changed by {}, over colourErrorLimit's limit ({}). Nothing was changed. Suggestions: raise the limit; share or quantize fewer images; or leave them RGBA (depth: 32)",
            error_text(e),
            limits.join(", ")
        )))
    }

    /// A request's image reduced to what its depth (1 or 8) holds, as it asked, with a note unless nothing anyone sees changed.
    fn quantised_alone(&mut self, name: &str, img: &Image, depth: u8) -> Result<Image, SohError> {
        let q = img.quantised(if depth == 1 { 2.0 } else { 256.0 }, None)?;
        let e = error_between([(img, &q)].into_iter());
        self.check_error(&format!("\"{name}\""), &e)?;
        if e.worst > 0.0 {
            let [from, to] = [img, &q].map(|i| i.color_count() as f64);
            self.notes.push(format!("\"{name}\" was quantized as asked (depth: {depth}): {} colors to {} ({}, {FROM_GIVEN})", thousands(from), to_js_string(to), error_text(&e)));
            self.reductions.push(PalettePlanReduction { names: vec![name.to_owned()], error: e });
        }
        Ok(q)
    }
}

type FaceKey = (PartId, Option<StateId>, u32);

/// A request read: its image, depth class, crop and faces. `taken` holds the faces of the requests before it, by request.
fn read_request<'a>(d: &Arc<Design>, requests: &'a [TextureRequest], idx: usize, taken: &mut HashMap<FaceKey, usize>, work: &mut Work) -> Result<Item<'a>, SohError> {
    let req = &requests[idx];
    let name = &req.name;
    if name.is_empty() {
        return Err(refuse(format_args!("request {idx}: name must be text")));
    }
    if requests[..idx].iter().any(|r| r.name == *name) {
        return Err(refuse(format_args!("request {idx}: two requests are named \"{name}\"")));
    }
    let w = format!("{WHAT}: \"{name}\"");
    let refuse = |why: String| SohError::new(format!("{w}: {why}"));
    let last = LIBRARY_TEXTURE_COUNT - 1;
    if req.library.is_some_and(|l| is_int(Some(&Value::Num(l)), 0.0, f64::from(last)).is_none()) {
        return Err(refuse(format!("library must be a library texture id, 0 to {last}")));
    }
    let asked = req.depth.unwrap_or(CompanionDepth::Auto);
    let mut img = match &req.image {
        TextureRequestImage::Image(i) => i.clone(),
        TextureRequestImage::U8s(png) => Image::from_png(png)?,
    };
    if let Some(group) = &req.share_colors {
        if group.is_empty() {
            return Err(refuse("shareColours must be the name of the group of images that share their colors".to_owned()));
        }
        if req.tiles || req.library.is_some() {
            return Err(refuse(format!("shareColours is for pieces of a sheet; {}", if req.tiles { "a tiling texture has a slot of its own" } else { "a library texture has no image" })));
        }
        if matches!(asked, CompanionDepth::One | CompanionDepth::ThirtyTwo) {
            return Err(refuse(format!("shareColours puts the image on an indexed sheet; its depth must be 'auto' or 8, not {}", if asked == CompanionDepth::One { 1 } else { 32 })));
        }
    }
    // Quantize only when the request's depth asks for it (a group's images together, below), and say so.
    if req.share_colors.is_none() && req.library.is_none() {
        let to = match asked {
            CompanionDepth::One => Some((1, 2)),
            CompanionDepth::Eight => Some((8, INDEXED)),
            _ => None,
        };
        if let Some((depth, _)) = to.filter(|(_, most)| colors_of(&img, *most).is_none()) {
            img = work.quantised_alone(name, &img, depth)?;
        }
    }
    let colors = colors_of(&img, INDEXED);
    let depth = match (&colors, asked) {
        (_, CompanionDepth::ThirtyTwo) | (None, _) => 32,
        (_, CompanionDepth::Eight) => 8,
        (Some(c), _) => if c.len() <= 2 { 1 } else { 8 },
    };
    let region = req.uv_region.unwrap_or([0.0, 0.0, 1.0, 1.0]);
    if !region.iter().all(|v| (0.0..=1.0).contains(v)) || !(region[0] < region[2] && region[1] < region[3]) {
        return Err(refuse("uvRegion must be [u0, v0, u1, v1], each 0 to 1, with u0 < u1 and v0 < v1".to_owned()));
    }
    let sel: Vec<UvSelection> = req.faces.iter().map(selection).collect();
    let mut faces = vec![];
    let mut left: JsMap<String, usize> = JsMap::new();
    for m in resolve_selection(d, &sel, &w)? {
        for s in &m.skipped {
            *left.get_or_set(s.why.clone(), || 0) += 1;
        }
        for i in &m.picked {
            match taken.get(&(m.part, m.state, *i)) {
                Some(other) if *other != idx => {
                    let state = m.state.map_or_else(String::new, |s| format!(" state {s}"));
                    return Err(refuse(format!("face {i} of part {}{state} is also in \"{}\"", m.part, requests[*other].name)));
                }
                Some(_) => {}
                None => {
                    taken.insert((m.part, m.state, *i), idx);
                    faces.push(ItemFace { part: m.part, state: m.state, f: MeshFace { mesh: m.faces.clone(), face: *i } });
                }
            }
        }
    }
    let n: usize = left.values().sum();
    if n > 0 {
        let one = n == 1;
        let why: Vec<String> = left.iter().map(|(why, n)| format!("{n} ({why})")).collect();
        work.notes.push(format!(
            "\"{name}\": {} of its selection {} left alone, on {} present slot: {}",
            plural(n as f64, "face", "faces"),
            if one { "was" } else { "were" },
            if one { "its" } else { "their" },
            why.join("; ")
        ));
    }
    Ok(Item { req, crop: crop_box(&region, img.width, img.height), img, depth, colors: colors.unwrap_or_default(), faces })
}

pub(crate) fn selection(f: &TextureRequestFace) -> UvSelection {
    match f {
        TextureRequestFace::FaceRef { part, state, face } => UvSelection { part: *part, faces: FacesOrAll::These(vec![*face]), state: state.map(StateOrAll::One), include: None, fault: None },
        TextureRequestFace::UvSelection { part, faces, state, include } => {
            let include = include.map(|i| if i == TextureRequestFaceInclude::All { UvSelectionInclude::All } else { UvSelectionInclude::Default });
            UvSelection { part: *part, faces: faces.clone().unwrap_or(FacesOrAll::All), state: *state, include, fault: None }
        }
    }
}

/// The images of one shareColours group. Packed by size first: only pieces that then share a sheet are quantized, together,
/// and only past 256 colors; they stay on that sheet. One that fits with no other is as if it weren't in the group.
fn share(items: &mut [Item], name: &str, its: &[usize], work: &mut Work, units: &mut Vec<Unit>) -> Result<(), SohError> {
    let max_px = work.max_px;
    // Each as it is by itself: what it costs unshared, and what it stays as when it shares no sheet.
    let mut crops: HashMap<usize, Image> = HashMap::new();
    for i in its {
        let it = &mut items[*i];
        let crop = cropped(it)?;
        let asked = it.req.depth == Some(CompanionDepth::Eight);
        let c = colors_of(&crop, INDEXED);
        it.depth = match &c {
            None => if asked { 8 } else { 32 },
            Some(c) => if c.len() <= 2 && !asked { 1 } else { 8 },
        };
        it.colors = c.unwrap_or_default();
        crops.insert(*i, crop);
    }
    let over_alone = |it: &Item| it.depth == 8 && it.colors.is_empty();
    // Each piece by itself; one over 256 colors on an indexed sheet (depth: 8) with the colors it would be quantized to.
    let mut each = vec![];
    for i in its {
        let mut u = unit(items, *i);
        if over_alone(&items[*i]) {
            u.colors = colors_of(&crops[i].quantised(256.0, None)?, INDEXED).unwrap_or_default();
        }
        each.push(u);
    }
    let unshared = pack_sheets(items, &each, max_px);
    let mut mine: Vec<Unit> = vec![];
    let mut said: Vec<String> = vec![];
    let mut left: Vec<usize> = vec![];
    let lone = |items: &mut [Item], work: &mut Work, mine: &mut Vec<Unit>, i: usize| -> Result<(), SohError> {
        if over_alone(&items[i]) {
            let q = work.quantised_alone(&items[i].req.name, &crops[&i], 8)?;
            items[i].img = with_crop(&items[i], &q);
            items[i].colors = colors_of(&q, INDEXED).unwrap_or_default();
        }
        mine.push(unit(items, i));
        Ok(())
    };
    for mut bin in by_size(items, its, max_px) {
        if let [one] = bin[..] {
            left.push(one);
            lone(items, work, &mut mine, one)?;
            continue;
        }
        let from_of = |bin: &[usize]| -> Vec<&Image> { bin.iter().map(|i| &crops[i]).collect() };
        let mut from = from_of(&bin);
        let mut before = all_colors(&from).len();
        let mut to: Option<Vec<Image>> = None;
        // With the limit's `visible`, the pieces whose shared colors would show a change are left apart, and the rest tried
        // again, until what is left shares with nothing visible (or one piece is left, as if not in the group).
        let mut kept_apart: Vec<usize> = vec![];
        let mut gradients = false;
        while work.limit.is_some_and(|l| l.visible == Some(true)) && before > INDEXED && bin.len() > 1 {
            let tried = quantise_refs(&from, 256.0, false)?;
            let seen = from.iter().zip(&tried).map(|(a, b)| visible_error(a, b)).collect::<Result<Vec<_>, _>>()?;
            if !seen.iter().any(|s| s.visible) {
                to = Some(tried);
                break;
            }
            let mut stay = vec![];
            for (i, s) in bin.iter().zip(&seen) {
                if s.visible {
                    gradients |= s.smooth_gradients;
                    kept_apart.push(*i);
                } else {
                    stay.push(*i);
                }
            }
            bin = stay;
            from = from_of(&bin);
            before = all_colors(&from).len();
        }
        // One left with nothing to share is apart too: its partners' change would have shown.
        if !kept_apart.is_empty() && bin.len() == 1 {
            kept_apart.append(&mut bin);
        }
        if !kept_apart.is_empty() {
            let why = if gradients { "smooth gradients would show banding" } else { "the color change would show" };
            work.apart.push(PalettePlanApart { names: names_of(items, &kept_apart), why: why.to_owned() });
            work.notes.push(format!(
                "{} {} kept apart in the shareColours group \"{name}\": sharing one indexed sheet would reduce their colors where it shows ({why})",
                quoted(items, &kept_apart),
                if kept_apart.len() == 1 { "was" } else { "were" }
            ));
            for i in kept_apart {
                lone(items, work, &mut mine, i)?;
            }
        }
        if bin.is_empty() {
            continue;
        }
        let mut how = "which an indexed sheet holds as they are; nothing was quantized".to_owned();
        if before > INDEXED {
            let to = match &mut to {
                Some(to) => to,
                None => to.insert(quantise_refs(&from, 256.0, false)?),
            };
            let e = error_between(from.iter().copied().zip(&*to));
            work.check_error(&format!("the shareColours group \"{name}\" ({})", quoted(items, &bin)), &e)?;
            let after = all_colors(&to.iter().collect::<Vec<_>>()).len();
            how = if e.worst > 0.0 {
                format!("and were quantized together to {after}, as asked, to share an indexed sheet ({}, {FROM_GIVEN})", error_text(&e))
            } else {
                format!("no more than {after} of them seen (the rest are clear pixels'), so nothing was quantized that shows")
            };
            if e.worst > 0.0 {
                work.reductions.push(PalettePlanReduction { names: names_of(items, &bin), error: e });
            }
        }
        said.push(format!("{} hold {} colors between them, {how}", quoted(items, &bin), thousands(before as f64)));
        let depth = if before <= 2 { 1 } else { 8 };
        let mut all = Colors::new();
        for (k, i) in bin.iter().enumerate() {
            let new = to.as_ref().map_or(from[k], |to| &to[k]);
            let it = &mut items[*i];
            it.img = with_crop(it, new);
            it.colors = colors_of(new, INDEXED).unwrap_or_default();
            it.depth = depth;
            all.extend(&it.colors);
        }
        mine.push(Unit { depth, items: bin, colors: all });
    }
    let shared = pack_sheets(items, &mine, max_px);
    if !left.is_empty() {
        let one = left.len() == 1;
        said.push(format!(
            "{} {} no sheet with another of the group, so {} as if not in it{}",
            quoted(items, &left),
            if one { "fits" } else { "fit" },
            if one { "it is" } else { "they are" },
            if left.len() == its.len() { ": nothing was quantized to share and nothing is shared" } else { "" }
        ));
    }
    if left.len() < its.len() {
        let bytes = |sheets: &[Unit]| bytes_of(items, sheets.iter().map(|s| (s.depth, &s.items[..])), max_px);
        let (a, b) = (bytes(&shared)?, bytes(&unshared)?);
        said.push(format!("the group's pieces by themselves: memory {} bytes on {}, against {} on {} unshared ({})", thousands(a), sheets_text(shared.len()), thousands(b), unshared.len(), change(b, a)));
    }
    work.notes.push(format!("the shareColours group \"{name}\": {}", said.join("; ")));
    units.append(&mut mine);
    Ok(())
}

/// How many faces show each slot, those the requests name apart.
struct SlotUse {
    outside: [usize; PALETTE_SIZE],
    inside: [usize; PALETTE_SIZE],
    /// The state parts that don't decode.
    undecoded: Vec<PartId>,
}

fn slot_use(d: &Design, taken: &HashMap<FaceKey, usize>) -> Result<SlotUse, SohError> {
    let mut out = SlotUse { outside: [0; PALETTE_SIZE], inside: [0; PALETTE_SIZE], undecoded: vec![] };
    let named: HashSet<PartId> = taken.keys().map(|k| k.0).collect();
    for (at, p) in d.parts.iter().enumerate() {
        let Some(meshes) = meshes_of(p) else {
            out.undecoded.push(p.id);
            continue;
        };
        // The part an id names is the one the edits change; another part of the same id (an earlier one the game replaces, or
        // a spot) is outside the requests whatever its faces' numbers.
        let mine = named.contains(&p.id) && d.parts.place_of(p.id) == Some(at as u32);
        for (state, m) in meshes {
            for f in 0..m.faces() {
                let slot = usize::from(slot_of_face((m, f))?);
                if mine && taken.contains_key(&(p.id, state, f)) {
                    out.inside[slot] += 1;
                } else {
                    out.outside[slot] += 1;
                }
            }
        }
    }
    Ok(out)
}

/// What a slot is to hold.
struct Want {
    kind: PlannedSlotKind,
    contents: Vec<String>,
    png: Option<Stored>,
    lib_id: u16,
    depth: Option<u8>,
    size: Vec2,
    image: Option<Image>,
    items: Vec<usize>,
    /// Where each of the items lies, on a sheet.
    at: Vec<Placed>,
}

/// Finalize's size checks divide by a hundredth of the limit and drop the fraction: they block from 101 whole percent
/// (OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:469-477, 491-499).
fn finalize_blocks_from(limit: f64) -> f64 {
    101.0 * (limit / 100.0).trunc()
}

fn slot_list(l: Option<&Vec<f64>>, name: &str) -> Result<BTreeSet<usize>, SohError> {
    let last = PALETTE_SIZE - 1;
    let read = |s: &f64| is_int(Some(&Value::Num(*s)), 0.0, last as f64).map(|s| s as usize);
    l.into_iter().flatten().map(read).collect::<Option<_>>().ok_or_else(|| refuse(format_args!("{name} must be a list of slots, 0 to {last}")))
}

fn has_shape(png: &Stored) -> bool {
    png.png.bytes.len() >= 24
}

/// plan_palette(d, requests, options): packs the requests' textures into the palette. Gives the edits (palette slots, face
/// slots and UVs), each slot planned or kept, the palette's memory and compressed shares after the plan, notes, and the sheet
/// images. Refuses a plan over 15 slots or a budget with concrete suggestions. Refuses, before decoding any, PNGs whose headers
/// come to more than `pixel_budget` pixels (PLANNER_CALL_PIXELS when left out), and sheets that would take them over it, before
/// drawing any. `internals` is for core's own callers (pack.rs): the slot each request would rather take.
pub fn plan_palette(d: &Arc<Design>, requests: &[TextureRequest], opts: &PlanOptions, pixel_budget: Option<f64>, internals: &PlanInternals) -> Result<PalettePlan, SohError> {
    if requests.is_empty() {
        return Err(refuse("requests lists at least one texture"));
    }
    let keep = opts.keep_existing.unwrap_or(true);
    let replace = slot_list(opts.replace_slots.as_ref(), "replaceSlots")?;
    let pins = opts.pins.as_ref().map_or_else(|| DEFAULT_PINS.to_vec(), |p| p.iter().map(|s| f64::from(*s)).collect());
    // A slot replaceSlots names may be taken though it is pinned: the caller named it.
    let pinned: BTreeSet<usize> = slot_list(Some(&pins), "pins")?.difference(&replace).copied().collect();
    let max_px = opts.max_sheet_px.unwrap_or(PLANNER_SHEET_PX);
    if is_int(Some(&Value::Num(max_px)), 1.0, f64::from(IMAGE_WRITE_LIMIT_PX)).is_none() {
        return Err(refuse(format_args!("maxSheetPx must be a whole number of pixels from 1 to {IMAGE_WRITE_LIMIT_PX} ({IMAGE_LIMIT_WHY})")));
    }
    let share_of = |f: fn(&PlanOptionsBudget) -> Option<f64>| opts.budget.as_ref().and_then(f).unwrap_or(1.0);
    let (mem_budget, cmp_budget) = (share_of(|b| b.memory_share), share_of(|b| b.compressed_share));
    for (k, v) in [("memoryShare", mem_budget), ("compressedShare", cmp_budget)] {
        if !(v > 0.0 && v <= 1.0) {
            return Err(refuse(format_args!("budget.{k} must be a share above 0 and at most 1")));
        }
    }
    let limit = opts.color_error_limit.as_ref();
    if limit.is_some_and(|l| [l.worst, l.mean].iter().flatten().any(|v| !(0.0..=255.0).contains(v))) {
        return Err(refuse("colourErrorLimit must be { worst?, mean?, visible? }, worst and mean each a number from 0 to 255"));
    }
    if limit.is_some_and(|l| l.visible == Some(false)) {
        return Err(refuse("colourErrorLimit.visible is true or left out"));
    }
    let mut work = Work { limit, max_px, notes: vec![], reductions: vec![], apart: vec![] };
    // The requests' PNGs by their headers, before any is decoded, and later the sheets before any is drawn.
    let mut budget = ImageBudget::new(WHAT, Some(pixel_budget.unwrap_or(PLANNER_CALL_PIXELS)));
    let pngs: Vec<&[u8]> = requests.iter().filter_map(|r| if let TextureRequestImage::U8s(b) = &r.image { Some(&b[..]) } else { None }).collect();
    budget.pngs(&pngs)?;

    // ---- the requests: images, depth classes, crops and faces
    let mut taken: HashMap<FaceKey, usize> = HashMap::new();
    let mut items: Vec<Item> = vec![];
    for idx in 0..requests.len() {
        items.push(read_request(d, requests, idx, &mut taken, &mut work)?);
    }
    let faceless: Vec<usize> = (0..items.len()).filter(|i| items[*i].faces.is_empty()).collect();
    if !faceless.is_empty() {
        let what = if faceless.len() == 1 { "has no faces to texture; it is" } else { "have no faces to texture; they are" };
        work.notes.push(format!("{} {what} placed all the same", quoted(&items, &faceless)));
    }

    // ---- pieces: every one fits a sheet
    let pieces: Vec<usize> = (0..items.len()).filter(|i| !items[*i].req.tiles && items[*i].req.library.is_none()).collect();
    for i in &pieces {
        let [w, h] = items[*i].size();
        if w > max_px || h > max_px {
            let max = to_js_string(max_px);
            let raise = if max_px < f64::from(IMAGE_WRITE_LIMIT_PX) { format!("; or raise maxSheetPx (at most {IMAGE_WRITE_LIMIT_PX})") } else { String::new() };
            return Err(refuse(format_args!("\"{}\" is {}x{} px, too large for a {max} px sheet. Suggestions: draw it at most {max} px each way{raise}.", items[*i].name(), to_js_string(w), to_js_string(h))));
        }
    }

    // ---- images that share their colors
    let mut groups: JsMap<&str, Vec<usize>> = JsMap::new();
    for i in &pieces {
        if let Some(g) = &items[*i].req.share_colors {
            groups.get_or_set(g, Vec::new).push(*i);
        }
    }
    let mut units: Vec<Unit> = vec![];
    for (name, its) in groups.iter() {
        share(&mut items, name, its, &mut work, &mut units)?;
    }
    let items = items;

    // ---- the slots in use outside the requests
    let palette = &d.head.header.slots;
    let SlotUse { outside, inside, undecoded } = slot_use(d, &taken)?;
    let undecoded_parts = format!("{} {}", if undecoded.len() == 1 { "part" } else { "parts" }, undecoded.iter().map(PartId::to_string).collect::<Vec<_>>().join(", "));
    if !undecoded.is_empty() {
        if keep && replace.is_empty() {
            return Err(refuse(format_args!(
                "the state meshes of {undecoded_parts} don't decode, so the slots their faces use can't be known and kept. Nothing was changed. Suggestions: repair or remove {}; or name the slots the plan may take in replaceSlots.",
                if undecoded.len() == 1 { "that part" } else { "those parts" }
            )));
        }
        work.notes.push(format!("the state meshes of {undecoded_parts} don't decode; their faces weren't counted and could use any slot, so only the slots replaceSlots names were taken"));
    }
    // Slot 1 with no image shows the hull material's plating whatever its library id (SCTEXI_Material; see checks/textures.rs
    // and render/sampler.rs): it is never a library slot, so never reused or chosen for one.
    let image_on = |s: usize| has_image(&palette[s]);
    let is_plating = |s: usize| s == MATERIAL_SLOT && !image_on(s);
    let is_library = |s: usize| s != MATERIAL_SLOT && !image_on(s) && palette[s].tex_lib_id < LIBRARY_TEXTURE_COUNT;
    let faces_text = |n: usize| plural(n as f64, "face", "faces");
    // A slot faces outside the requests use is kept, and a pinned one; a slot no face uses is free whatever it holds. When
    // some faces can't be read, every slot unnamed is kept. replaceSlots overrides a pin, and with keepExisting off a slot
    // outside faces use too.
    if let Some(s) = replace.iter().find(|s| keep && outside[**s] > 0) {
        return Err(refuse(format_args!("replaceSlots names slot {s}, which {} outside the requests use; leave it out, or pass keepExisting: false", faces_text(outside[*s]))));
    }
    let kept: BTreeSet<usize> = (0..PALETTE_SIZE).filter(|s| !replace.contains(s) && (outside[*s] > 0 || pinned.contains(s) || !undecoded.is_empty())).collect();

    // ---- sheets, the groups that share their colors first, so each finds its sheet empty
    units.extend(pieces.iter().filter(|i| items[**i].req.share_colors.is_none()).map(|i| unit(&items, *i)));
    let sheets = pack_sheets(&items, &units, max_px);
    let mut sizes = vec![];
    for sh in &sheets {
        sizes.push(size_of(&items, &sh.items, max_px)?);
    }
    budget.sheets(sheets.len() as f64, sizes.iter().fold(0.0, |a, [w, h]| a + w * h))?;
    let notes = &mut work.notes;
    let rgba: Vec<usize> = pieces.iter().copied().filter(|i| items[*i].depth == 32 && matches!(items[*i].req.depth, None | Some(CompanionDepth::Auto))).collect();
    if !rgba.is_empty() {
        let [has, goes, it, more] = if rgba.len() == 1 { ["has", "it goes", "it", ""] } else { ["have", "they go", "each", ", and one shareColours name would quantize together those that fit a sheet together"] };
        notes.push(format!("{} {has} over 256 colors, so {goes} on the RGBA sheet (4 bytes a pixel); depth: 8 would quantize {it} for an indexed sheet (1 byte a pixel){more}. Not done unless asked.", quoted(&items, &rgba)));
    }
    // Indexed sheets that only their colors keep apart: sharing them is an option, never done unasked.
    let mut share_tip = None;
    let indexed: Vec<&Unit> = sheets.iter().filter(|s| s.depth == 8).collect();
    let bins = by_size(&items, &pieces.iter().copied().filter(|i| items[*i].depth == 8).collect::<Vec<_>>(), max_px);
    if indexed.len() > bins.len() {
        let b = bytes_of(&items, indexed.iter().map(|s| (8, &s.items[..])), max_px)?;
        let a = bytes_of(&items, bins.iter().map(|b| (8, &b[..])), max_px)?;
        let all: Vec<usize> = indexed.iter().flat_map(|s| s.items.iter().copied()).collect();
        let tip = format!(
            "the indexed pieces {} take {} sheets because together they hold over 256 colors; given one shareColours name (shareColours: 'screens', say) those that fit a sheet together would be quantized together to 256, and they would take {}: that frees {}, and their memory goes from {} to {} bytes ({}). Not done unless asked; the note then gives the error, and colourErrorLimit can refuse it",
            quoted(&items, &all),
            indexed.len(),
            sheets_text(bins.len()),
            plural((indexed.len() - bins.len()) as f64, "slot", "slots"),
            thousands(b),
            thousands(a),
            change(b, a)
        );
        notes.push(tip.clone());
        share_tip = Some(tip);
    }
    for depth in [1, 8, 32] {
        let n = sheets.iter().filter(|s| s.depth == depth).count();
        if n > 1 {
            notes.push(format!("the {} pieces take {n} sheets: {} ran out in one", depth_name(depth), if depth == 32 { "space" } else { "their colors or space" }));
        }
    }

    // ---- slots
    // Named slots no outside face uses first, then those holding nothing, a library texture, slot 1's hull plating, an image,
    // and last (keepExisting off) a named slot outside faces use.
    let rank = |s: usize| match s {
        s if outside[s] > 0 => 5,
        s if replace.contains(&s) => 0,
        s if is_plating(s) => 3,
        s if image_on(s) => 4,
        s if is_library(s) => 2,
        _ => 1,
    };
    let mut free: Vec<usize> = (0..PALETTE_SIZE).filter(|s| !kept.contains(s)).collect();
    free.sort_by_key(|s| (rank(*s), *s));
    // The kept slot that shows a library texture already.
    let reuse = |id: u16| kept.iter().copied().find(|s| is_library(*s) && palette[*s].tex_lib_id == id);
    let mut want: Vec<Want> = vec![];
    for (i, it) in items.iter().enumerate().filter(|(_, it)| it.req.tiles && it.req.library.is_none()) {
        want.push(Want {
            kind: PlannedSlotKind::Tiling,
            contents: vec![it.name().to_owned()],
            png: Some(png_of(&it.img, it.depth)?),
            lib_id: 0,
            depth: Some(it.depth),
            size: [f64::from(it.img.width), f64::from(it.img.height)],
            image: None,
            items: vec![i],
            at: vec![],
        });
    }
    for (sh, size) in sheets.iter().zip(&sizes) {
        let order = pack_order(&items, &sh.items);
        let mut at = vec![];
        shelf(&items, &order, size[0], max_px, |p| at.push(p));
        let image = draw_sheet(&items, &order, &at, size)?;
        want.push(Want { kind: PlannedSlotKind::Sheet, contents: names_of(&items, &order), png: Some(png_of(&image, sh.depth)?), lib_id: 0, depth: Some(sh.depth), size: *size, image: Some(image), items: order, at });
    }
    let mut libraries: JsMap<u16, Vec<usize>> = JsMap::new();
    for (i, it) in items.iter().enumerate() {
        if let Some(id) = it.req.library {
            libraries.get_or_set(id as u16, Vec::new).push(i);
        }
    }
    for (id, its) in libraries.into_entries() {
        want.push(Want { kind: PlannedSlotKind::Library, contents: names_of(&items, &its), png: None, lib_id: id, depth: None, size: library_size(PartId(id)), image: None, items: its, at: vec![] });
    }
    let reused = |p: &Want| if p.kind == PlannedSlotKind::Library { reuse(p.lib_id) } else { None };
    let need_slots = want.iter().filter(|p| reused(p).is_none()).count();

    // ---- the palette after the plan, and its costs
    let mut final_png: Vec<Option<Stored>> = palette.iter().map(|s| s.image.clone().filter(|_| has_image(s))).collect();
    let mut open = free.clone();
    // The slot a want would rather take (pack.rs keeps each texture where it was when it can), when it is free here; a library
    // texture, the free slot holding it already.
    let preferred = |p: &Want, open: &[usize]| {
        let library = p.kind == PlannedSlotKind::Library;
        let same = open.iter().copied().find(|s| library && is_library(*s) && palette[*s].tex_lib_id == p.lib_id);
        same.or_else(|| {
            let rather = p.contents.iter().filter_map(|name| internals.prefer.as_ref()?.get(name));
            rather.filter_map(|s| open.iter().copied().find(|o| *o as f64 == *s)).find(|s| !(library && *s == MATERIAL_SLOT))
        })
    };
    let (first, rest): (Vec<usize>, Vec<usize>) = (0..want.len()).partition(|i| preferred(&want[*i], &open).is_some());
    let mut planned: Vec<(usize, &Want)> = vec![];
    let mut unplaced = 0;
    for p in first.iter().chain(&rest).map(|i| &want[*i]) {
        let slot = reused(p).or_else(|| {
            let k = match preferred(p, &open) {
                Some(best) => open.iter().position(|s| *s == best),
                // A library texture never goes on slot 1 (its plating shows instead); an image may.
                None if p.kind == PlannedSlotKind::Library => open.iter().position(|s| *s != MATERIAL_SLOT),
                None => (!open.is_empty()).then_some(0),
            };
            k.map(|k| open.remove(k))
        });
        let Some(slot) = slot else {
            unplaced += 1;
            continue;
        };
        planned.push((slot, p));
        final_png[slot] = p.png.clone();
    }
    let hit: Vec<String> = planned.iter().filter(|(slot, p)| outside[*slot] > 0 && reused(p) != Some(*slot)).map(|(slot, _)| format!("slot {slot} ({})", faces_text(outside[*slot]))).collect();
    if !hit.is_empty() {
        notes.push(format!("keepExisting is off and replaceSlots names {}, which faces outside the requests use: they now show what the plan puts there", hit.join(", ")));
    }
    // As memory_breakdown charges them: a kept image past 2048 px at the size Finalize scales it to (palette_image_bytes).
    let shaped = || final_png.iter().flatten().filter(|p| has_shape(p));
    let mem_bytes = shaped().fold(0.0, |a, p| a + palette_image_bytes(Some(&p.png.bytes)));
    let cmp_bytes = shaped().fold(0.0, |a, p| a + p.png.bytes.len() as f64);
    let memory_share = mem_bytes / MAX_MEMORY_BYTES;
    // The rest of the design (parts, geometry, thumbnail) counts toward the same memory limit: the budget is the whole
    // design's. None when it can't be estimated here; then the palette's share alone is held to the budget.
    let thumb = d.head.header.thumb.as_ref().map(|t| &t.png.bytes[..]);
    let other_bytes = memory_breakdown(d, None).ok().map(|m| m.total - m.images + decoded_image_bytes(thumb));
    let design_memory_share = other_bytes.map(|o| memory_share + o / MAX_MEMORY_BYTES);
    let over_memory = design_memory_share.unwrap_or(memory_share) > mem_budget;
    let over_slots = need_slots > free.len() || unplaced > 0;

    // ---- edits, and the compressed size of the design they make (there is none when the slots don't hold it)
    let mut by_slot = planned.clone();
    by_slot.sort_by_key(|(slot, _)| *slot);
    let mut edits: Vec<PlannedEdit> = vec![];
    let mut slots: Vec<PlannedSlot> = vec![];
    let mut compressed_share = cmp_bytes / MAX_COMPRESSED_BYTES;
    let mut cmp_limit = MAX_COMPRESSED_BYTES;
    let mut whole_compressed = false;
    if !over_slots {
        for (at, p) in by_slot {
            let slot = at as u8;
            if reused(p) != Some(at) {
                let named = if let [one] = &p.contents[..] { one.clone() } else { format!("sheet: {}", p.contents.join(", ")) };
                let named = p.png.as_ref().map(|_| named.encode_utf16().collect());
                edits.push(PlannedEdit::SetPaletteSlot { index: slot, slot: Slot { tex_lib_id: p.lib_id, image: p.png.clone(), name: named } });
            }
            for (k, i) in p.items.iter().enumerate() {
                retarget(&items[*i], p, p.at.get(k), slot, &mut edits)?;
            }
            slots.push(PlannedSlot {
                slot,
                kind: p.kind,
                contents: p.contents.clone(),
                depth: p.depth.map(f64::from),
                size: p.size,
                memory_bytes: p.png.as_ref().map_or(0.0, |s| decoded_image_bytes(Some(&s.png.bytes))),
                lib_id: p.png.is_none().then_some(p.lib_id),
            });
        }
        match apply_planned_edits(d, &edits).and_then(|d| compressed_size_check(&d, &CompressedSizeOptions::default())) {
            Ok(c) => {
                compressed_share = c.shown / c.shown_limit;
                cmp_limit = c.shown_limit;
                whole_compressed = true;
            }
            Err(e) if e.kind == ARG_ERROR => return Err(e),
            Err(e) => notes.push(format!("compressedShare counts the palette's PNGs only: the whole design can't be written ({})", e.message)),
        }
    }
    if over_slots {
        internals.short.set(Some(need_slots.saturating_sub(free.len()).max(unplaced)));
    }
    if over_slots || !internals.any_size && (over_memory || compressed_share > cmp_budget) {
        let mut why: Vec<String> = vec![];
        if over_slots {
            let which = if undecoded.is_empty() {
                let spare: Vec<String> = kept.iter().filter(|s| pinned.contains(s) && outside[**s] == 0).map(usize::to_string).collect();
                let one = spare.len() == 1;
                let [slot, is, it] = if one { ["slot", "is", "it"] } else { ["slots", "are", "them"] };
                let more = if spare.is_empty() { String::new() } else { format!("; {slot} {} {is} pinned and no face outside the requests uses {it}, so pins can leave {it} out", spare.join(", ")) };
                format!("the slots faces outside the requests use, and the pinned ones{more}")
            } else {
                format!("the state meshes of {undecoded_parts} don't decode, so only slots named in replaceSlots are taken")
            };
            let one = if need_slots <= free.len() { "; a library texture can't take slot 1, whose hull plating shows whatever its id" } else { "" };
            why.push(format!("it needs {need_slots} slots and {} are free ({} kept: {which}){one}", free.len(), kept.len()));
        }
        if over_memory {
            why.push(match design_memory_share {
                None => format!("memory would be {}% of the limit, over the {}% budget", percent(memory_share), percent(mem_budget)),
                Some(all) => format!(
                    "the whole design's memory would be {}% of the limit ({}% the palette's images, {}% parts, geometry and thumbnail), over the {}% budget",
                    percent(all),
                    percent(memory_share),
                    percent(all - memory_share),
                    percent(mem_budget)
                ),
            });
            let blocks = finalize_blocks_from(MAX_MEMORY_BYTES);
            if mem_budget == 1.0 && design_memory_share.unwrap_or(memory_share) * MAX_MEMORY_BYTES < blocks {
                why.push(format!("that is over the {}-byte limit, though Finalize, which drops the fraction of a percent, blocks only from {} bytes", thousands(MAX_MEMORY_BYTES), thousands(blocks)));
            }
        }
        if compressed_share > cmp_budget {
            let images = if whole_compressed { format!(" ({}% the palette's images)", percent(cmp_bytes / cmp_limit)) } else { String::new() };
            why.push(format!(
                "{} compressed size would be {}% of the {}-byte limit{images}, over the {}% budget",
                if whole_compressed { "the whole design's" } else { "the palette's" },
                percent(compressed_share),
                thousands(cmp_limit),
                percent(cmp_budget)
            ));
        }
        let ways: Vec<String> = suggestions(&items, &want, over_slots, share_tip, &pieces)?.iter().map(|s| format!("- {s}")).collect();
        let e = refuse(format_args!("{}. Nothing was changed. Suggestions:\n{}", why.join("; "), ways.join("\n")));
        return Err(internals.short.get().map_or(e.clone(), |n| e.for_room(n)));
    }

    for s in kept.iter().copied().filter(|s| !planned.iter().any(|(slot, _)| slot == s)) {
        let png = final_png[s].as_ref().map(|i| &i.png.bytes[..]);
        let users = if outside[s] > 0 {
            format!("{} faces outside the requests", outside[s])
        } else if inside[s] > 0 {
            format!("only faces in the requests ({}), which move off it", inside[s])
        } else {
            "no face".to_owned()
        };
        let held = if png.is_some() {
            format!("an image ({})", palette[s].name.as_ref().map_or_else(|| "unnamed".to_owned(), |n| String::from_utf16_lossy(n)))
        } else if is_plating(s) {
            "the hull material's plating".to_owned()
        } else if is_library(s) {
            format!("library texture {}", palette[s].tex_lib_id)
        } else {
            "nothing".to_owned()
        };
        slots.push(PlannedSlot {
            slot: s as u8,
            kind: PlannedSlotKind::Kept,
            contents: vec![format!("{held}, used by {users}")],
            depth: png.map(|p| Some(png_q_image_depth(p)).filter(|q| *q == 1.0 || *q == 8.0).unwrap_or(32.0)),
            size: png.map_or_else(|| image_size_of(d, s as u8), png_size)?,
            memory_bytes: png.map_or(0.0, |p| palette_image_bytes(Some(p))),
            lib_id: (png.is_none() && is_library(s)).then(|| palette[s].tex_lib_id),
        });
    }
    slots.sort_by_key(|s| s.slot);
    for (slot, p) in planned.iter().filter(|(_, p)| p.kind == PlannedSlotKind::Library) {
        let Some(lib) = texture_library().get(usize::from(p.lib_id)).filter(|l| l.client_only == Some(true)) else { continue };
        let faces = p.items.iter().flat_map(|i| &items[*i].faces).map(|f| (&*f.f.mesh, f.f.face));
        notes.push(format!("library texture {} ({}) on slot {slot} is one only the current client has; {}", lib.id, lib.label, clamp_note_for(p.lib_id, *slot, faces)));
    }
    let limit = thousands(MAX_MEMORY_BYTES);
    notes.push(match other_bytes {
        Some(o) => format!("memoryShare counts the palette's images only; the rest of the design (parts, geometry, thumbnail) takes about {}% more of the same {limit}-byte limit (designMemoryShare is the sum)", percent(o / MAX_MEMORY_BYTES)),
        None => format!("memoryShare counts the palette's images only; the rest of the design (parts, geometry, thumbnail) counts toward the same {limit}-byte limit too, and couldn't be estimated here, so the budget held the palette alone"),
    });
    let sheet = |(slot, p): &(usize, &Want)| {
        let rect = |i: usize, at: &Placed| [at.x, at.y, items[i].size()[0], items[i].size()[1]];
        let pieces = p.items.iter().zip(&p.at).map(|(i, at)| PalettePlanSheetPiece { name: items[*i].name().to_owned(), rect: rect(*i, at) }).collect();
        Some(PalettePlanSheet { slot: *slot as u8, image: p.image.clone()?, pieces })
    };
    let sheets = planned.iter().filter_map(sheet).collect();
    let notes = work.notes.iter().cloned().collect::<JsSet<String>>().iter().cloned().collect();
    Ok(PalettePlan { edits, used_slots: slots.len() as f64, slots, memory_share, design_memory_share, compressed_share, notes, sheets, reductions: work.reductions, apart: work.apart })
}

/// The edits that put a request's faces on its slot, and on a sheet their UVs onto its place there.
fn retarget(it: &Item, p: &Want, at: Option<&Placed>, slot: u8, out: &mut Vec<PlannedEdit>) -> Result<(), SohError> {
    let mut by_mesh: JsMap<(PartId, Option<StateId>), Vec<u32>> = JsMap::new();
    let (w, h) = (f64::from(it.img.width), f64::from(it.img.height));
    let lo = [it.crop[0] / w, 1.0 - it.crop[3] / h];
    let hi = [it.crop[2] / w, 1.0 - it.crop[1] / h];
    for ItemFace { part, state, f } in &it.faces {
        if let Some(at) = at {
            let mut uvs = vec![];
            for c in f.mesh.corners(f.face) {
                let [u, v] = f.mesh.uv.at(c);
                if u < lo[0] - 1e-4 || u > hi[0] + 1e-4 || v < lo[1] - 1e-4 || v > hi[1] + 1e-4 {
                    return Err(refuse(format_args!(
                        "\"{}\": face {} of part {part} has UV [{}, {}] outside its uvRegion; a sheet piece doesn't repeat (give the request tiles: true, or its uvRegion)",
                        it.name(),
                        f.face,
                        to_js_string(u),
                        to_js_string(v)
                    )));
                }
                uvs.push([(at.x + u * w - it.crop[0]) / p.size[0], 1.0 - (at.y + (1.0 - v) * h - it.crop[1]) / p.size[1]]);
            }
            out.push(PlannedEdit::SetUvs { face: FaceRef { part: *part, state: *state, face: f.face }, uvs });
        }
        if slot_of_face((&f.mesh, f.face))? != slot {
            by_mesh.get_or_set((*part, *state), Vec::new).push(f.face);
        }
    }
    out.extend(by_mesh.into_entries().map(|((part, state), faces)| PlannedEdit::SetFaceAttributes { part, faces, tex_index: slot, state }));
    Ok(())
}

/// The design with a plan's edits made, as applying them one by one makes it, but each mesh's faces written once.
pub fn apply_planned_edits(d: &Arc<Design>, edits: &[PlannedEdit]) -> Result<Arc<Design>, SohError> {
    let mut slots = d.head.header.slots.clone();
    for e in edits {
        if let PlannedEdit::SetPaletteSlot { index, slot } = e {
            slots[usize::from(*index)] = slot.clone();
        }
    }
    let uvs = edits.iter().filter_map(|e| if let PlannedEdit::SetUvs { face, uvs } = e { Some((face.part, face.state, face.face, None, Some(&uvs[..]))) } else { None });
    let on_slots = edits.iter().flat_map(|e| {
        let of = if let PlannedEdit::SetFaceAttributes { part, faces, tex_index, state } = e { Some((part, faces, tex_index, state)) } else { None };
        of.into_iter().flat_map(|(part, faces, slot, state)| faces.iter().map(|f| (*part, *state, *f, Some(*slot), None)))
    });
    let written = write_each(d, uvs.chain(on_slots))?;
    with_header(&written, Header { slots, ..(*d.head.header).clone() })
}

/// The sheet: each piece's crop at its place, its gutters its own edge texels, the rest the first piece's corner color.
fn draw_sheet(items: &[Item], order: &[usize], at: &[Placed], &[w, h]: &Vec2) -> Result<Image, SohError> {
    let mut img = Image::new(w, h, None)?;
    let first = &items[order[0]];
    let bg = first.img.get(first.crop[0], first.crop[1]);
    img.data.as_chunks_mut::<4>().0.fill(bg);
    let across = w as usize;
    for (i, at) in order.iter().zip(at) {
        let (it, [cw, ch]) = (&items[*i], items[*i].size());
        let [sx, sy] = at.span;
        // The part of a span that is on the sheet, from the piece's start.
        let on = |s: Span, start: f64, side: f64| (js_max(-s.lead, -start) as i64, js_min(s.size - s.lead, side - start) as i64);
        let ((x0, x1), (y0, y1)) = (on(sx, at.x, w), on(sy, at.y, h));
        for y in y0..y1 {
            let from = (it.crop[1] as usize + y.clamp(0, ch as i64 - 1) as usize) * it.img.width as usize + it.crop[0] as usize;
            let to = (at.y as i64 + y) as usize * across;
            for x in x0..x1 {
                let (s, t) = ((from + x.clamp(0, cw as i64 - 1) as usize) * 4, (to + (at.x as i64 + x) as usize) * 4);
                img.data[t..t + 4].copy_from_slice(&it.img.data[s..s + 4]);
            }
        }
    }
    Ok(img)
}

/// Concrete ways to make a plan fit, library textures last and optional.
fn suggestions(items: &[Item], want: &[Want], over_slots: bool, share_tip: Option<String>, pieces: &[usize]) -> Result<Vec<String>, SohError> {
    // Sharing colors frees whole slots and keeps the images' size.
    let mut out: Vec<String> = share_tip.into_iter().filter(|_| over_slots).collect();
    // Drop to 1-bit: the costliest images not already 1-bit.
    let area = |s: &Vec2| s[0] * s[1];
    let bytes = |it: &Item| f64::from(it.img.width) * f64::from(it.img.height) * (f64::from(it.depth) / 8.0);
    let mut deeper: Vec<usize> = want.iter().flat_map(|p| &p.items).copied().filter(|i| items[*i].depth != 1 && items[*i].req.library.is_none()).collect();
    deeper.sort_by(|a, b| bytes(&items[*b]).total_cmp(&bytes(&items[*a])).then(a.cmp(b)));
    for it in deeper.iter().take(3).map(|i| &items[*i]) {
        let colors = if it.colors.is_empty() { "many".to_owned() } else { it.colors.len().to_string() };
        let to = it.img.width.div_ceil(8) * it.img.height;
        let moves = if it.req.tiles { "" } else { ", and it moves to the 1-bit sheet" };
        out.push(format!("drop \"{}\" to 1-bit (depth: 1 quantizes its {colors} colors to 2): about {} bytes down to {to}{moves}", it.name(), to_js_string(js_round(bytes(it)))));
    }
    // Halve a sheet: the largest.
    let mut sheets: Vec<&Want> = want.iter().filter(|p| p.kind == PlannedSlotKind::Sheet).collect();
    let cost = |p: &Want| area(&p.size) * f64::from(p.depth.unwrap_or(0));
    sheets.sort_by(|a, b| cost(b).total_cmp(&cost(a)));
    if let Some(big) = sheets.first() {
        // The least maxSheetPx every piece still fits, when it would split this sheet.
        let b = Boxing { g: PLANNER_GUTTER_PX, max: f64::from(IMAGE_WRITE_LIMIT_PX), alone: false };
        let boxes = pieces.iter().map(|i| box_of(&items[*i], &b)).collect::<Option<Vec<_>>>().ok_or_else(|| SohError::arg("a piece larger than any sheet"))?;
        let lower = boxes.iter().flatten().fold(f64::NEG_INFINITY, |m, s| js_max(m, s.size));
        let split = if by_size(items, &big.items, lower).len() > 1 { format!("; or lower maxSheetPx to {} to split it, which takes more slots", to_js_string(lower)) } else { String::new() };
        out.push(format!(
            "halve the {} sheet ({}x{}, holding {}): draw its pieces at half size, about a quarter of its memory{split}",
            depth_name(big.depth.unwrap_or(32)),
            to_js_string(big.size[0]),
            to_js_string(big.size[1]),
            quoted_names(big.contents.iter().map(String::as_str))
        ));
    }
    // Merge two tiling textures: the two smallest.
    let mut tiling: Vec<&Want> = want.iter().filter(|p| p.kind == PlannedSlotKind::Tiling).collect();
    tiling.sort_by(|a, b| area(&a.size).total_cmp(&area(&b.size)).then_with(|| cmp_utf16(&a.contents[0], &b.contents[0])));
    if let [a, b, ..] = tiling[..] {
        out.push(format!("merge the tiling textures \"{}\" and \"{}\" into one (both drawn in one image, the faces' UVs on its halves): frees one slot", a.contents[0], b.contents[0]));
    } else if over_slots {
        out.push("fewer tiling textures: each takes a slot of its own".to_owned());
    }
    // Library textures: last, and only an option.
    if let Some(lib) = tiling.first() {
        out.push(format!("optional, only if you want one: give \"{}\" a library texture (library: an id from 0 to {}); a library slot stores no image, so it costs no memory. Generated textures stay the default.", lib.contents[0], LIBRARY_TEXTURE_COUNT - 1));
    }
    Ok(out)
}

// ------------------------------------------------------------------ what a caller gives

/// Refuses a name `m` has that isn't in `names`, with the one it is like when there is one: a misspelt limit would not apply.
fn check_names(m: &Map, names: &[&str], place: &str) -> Result<(), SohError> {
    let plain = |k: &str| to_lower_case(k).replace("color", "colour");
    let Some(k) = m.iter().map(|(k, _)| k.to_string()).find(|k| !names.contains(&&**k)) else { return Ok(()) };
    let like = names.iter().find(|n| plain(n) == plain(&k)).map_or_else(String::new, |n| format!("; did you mean {n}?"));
    Err(SohError::new(format!("{place}: there is no \"{k}\"{like} ({}). Nothing was changed", names.join(", "))))
}

/// A field that is null or left out is the default.
fn given<'a>(m: &'a Map, k: &str) -> Option<&'a Value> {
    field(m, k).filter(|v| **v != Value::Null)
}

/// A number, or one that no check passes.
fn number(v: &Value) -> f64 {
    if let Value::Num(x) = v { *x } else { f64::NAN }
}

impl FromValue for PlanOptions {
    fn from_value(v: &Value, _: &str) -> Result<Self, SohError> {
        let Value::Obj(m) = v else { return Err(refuse("the options must be { keepExisting?, replaceSlots?, pins?, maxSheetPx?, colourErrorLimit?, budget? }")) };
        check_names(m, &["keepExisting", "replaceSlots", "pins", "maxSheetPx", "colourErrorLimit", "budget"], WHAT)?;
        let slots = |k: &str| match given(m, k) {
            None => Ok(None),
            Some(Value::List(l)) => slot_list(Some(&l.iter().map(number).collect()), k).map(|_| Some(l.iter().map(number).collect::<Vec<f64>>())),
            Some(_) => slot_list(Some(&vec![f64::NAN]), k).map(|_| None),
        };
        let (replace_slots, pins) = (slots("replaceSlots")?, slots("pins")?);
        let budget = match field(m, "budget") {
            None => None,
            Some(Value::Obj(b)) => {
                check_names(b, &["memoryShare", "compressedShare"], &format!("{WHAT}: budget"))?;
                Some(PlanOptionsBudget { memory_share: given(b, "memoryShare").map(number), compressed_share: given(b, "compressedShare").map(number) })
            }
            Some(_) => return Err(refuse("budget must be { memoryShare?, compressedShare? }")),
        };
        let wrong_limit = || refuse("colourErrorLimit must be { worst?, mean?, visible? }, worst and mean each a number from 0 to 255");
        let color_error_limit = match field(m, "colourErrorLimit") {
            None => None,
            Some(Value::Obj(l)) => {
                let [worst, mean] = ["worst", "mean"].map(|k| field(l, k).map(number));
                if [worst, mean].iter().flatten().any(|x| !(0.0..=255.0).contains(x)) {
                    return Err(wrong_limit());
                }
                check_names(l, &["worst", "mean", "visible"], &format!("{WHAT}: colourErrorLimit"))?;
                // Anything but true is refused as false is.
                Some(PlanOptionsColorErrorLimit { worst, mean, visible: field(l, "visible").map(|v| *v == Value::Bool(true)) })
            }
            Some(_) => return Err(wrong_limit()),
        };
        Ok(PlanOptions {
            // What JavaScript takes for true keeps them.
            keep_existing: given(m, "keepExisting").map(|v| !matches!(v, Value::Bool(false)) && *v != Value::Num(0.0)),
            replace_slots,
            pins: pins.map(|l| l.iter().map(|x| *x as u32).collect()),
            max_sheet_px: given(m, "maxSheetPx").map(number),
            color_error_limit,
            budget,
        })
    }
}

/// The requests of a caller, each refused as the original does, with its number or its name.
pub fn read_requests(v: &Value) -> Result<Vec<TextureRequest>, SohError> {
    let Value::List(l) = v else { return Err(refuse("requests lists at least one texture")) };
    l.iter().enumerate().map(|(i, r)| read_one(i, r)).collect()
}

fn read_one(idx: usize, v: &Value) -> Result<TextureRequest, SohError> {
    let Value::Obj(m) = v else { return Err(refuse(format_args!("request {idx} must be {{ name, image, tiles, faces, uvRegion?, depth?, shareColours?, library? }}"))) };
    let name = match m.get("name") {
        Some(Value::Str(s)) if !s.is_empty() => s.clone(),
        _ => return Err(refuse(format_args!("request {idx}: name must be text"))),
    };
    let place = format!("{WHAT}: \"{name}\"");
    let refuse = |why: &str| SohError::new(format!("{place}: {why}"));
    check_names(m, REQUEST_NAMES, &place)?;
    let Some(Value::Bool(tiles)) = m.get("tiles") else { return Err(refuse("tiles must be true or false")) };
    let depth = match given(m, "depth") {
        None => None,
        Some(Value::Str(s)) if s == "auto" => Some(CompanionDepth::Auto),
        Some(Value::Num(1.0)) => Some(CompanionDepth::One),
        Some(Value::Num(8.0)) => Some(CompanionDepth::Eight),
        Some(Value::Num(32.0)) => Some(CompanionDepth::ThirtyTwo),
        Some(_) => return Err(refuse("depth must be 'auto', 1, 8 or 32")),
    };
    let image = match m.get("image") {
        Some(Value::Bytes(b)) => TextureRequestImage::U8s(b.to_vec()),
        Some(Value::Obj(i)) => TextureRequestImage::Image(read_image(i).ok_or_else(|| refuse("image must be an Image or a PNG's bytes"))?),
        _ => return Err(refuse("image must be an Image or a PNG's bytes")),
    };
    let share_colors = match field(m, "shareColours") {
        None => None,
        Some(Value::Str(s)) => Some(s.clone()),
        // No name is no group, which the plan refuses.
        Some(_) => Some(String::new()),
    };
    let uv_region = match given(m, "uvRegion") {
        None => None,
        Some(Value::List(l)) if l.len() == 4 => Some([0, 1, 2, 3].map(|k| number(&l[k]))),
        Some(_) => Some([f64::NAN; 4]),
    };
    let Some(Value::List(faces)) = m.get("faces") else { return Err(refuse("faces must be a list of UV selections or faces")) };
    let faces = faces.iter().enumerate().map(|(n, f)| read_faces(f, &format!("{place}: selection {n}"))).collect::<Result<_, _>>()?;
    Ok(TextureRequest { name, image, tiles: *tiles, faces, uv_region, depth, share_colors, library: field(m, "library").map(number) })
}

/// An Image as a caller holds it: { width, height, data }.
fn read_image(m: &Map) -> Option<Image> {
    let mut img = Image::new(number(m.get("width")?), number(m.get("height")?), None).ok()?;
    let Value::Bytes(data) = m.get("data")? else { return None };
    (data.len() == img.data.len()).then(|| {
        img.data = data.to_vec();
        img
    })
}

fn read_faces(v: &Value, place: &str) -> Result<TextureRequestFace, SohError> {
    let face = if let Value::Obj(m) = v { m.get("face").map(|f| (m, f)) } else { None };
    let Some((m, face)) = face else {
        let UvSelection { part, faces, state, include, .. } = UvSelection::from_value(v, place)?;
        let include = include.map(|i| if i == UvSelectionInclude::All { TextureRequestFaceInclude::All } else { TextureRequestFaceInclude::Default });
        return Ok(TextureRequestFace::UvSelection { part, faces: Some(faces), state, include });
    };
    // A single face is a selection of that one.
    let mut of = Map::new();
    for (k, v) in [("part", field(m, "part").cloned()), ("faces", Some(Value::List(vec![face.clone()]))), ("state", field(m, "state").cloned())] {
        if let Some(v) = v {
            of.insert(k.to_owned(), v);
        }
    }
    let UvSelection { part, faces, state, .. } = UvSelection::from_value(&Value::Obj(of), place)?;
    Ok(TextureRequestFace::UvSelection { part, faces: Some(faces), state, include: None })
}
