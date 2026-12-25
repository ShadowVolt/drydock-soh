// SPDX-License-Identifier: MIT
//! Pack (texture/pack.ts): every unpinned texture faces use, packed again by the palette planner. A Surface tiles in a slot of
//! its own; a Picture (one whose faces stay inside its image) is a piece of a shared sheet, cropped to the part its faces use.
//! Pieces share one indexed sheet's colors only where the change can't be seen (the planner's error limit, `visible`); 1-bit
//! pieces kept apart only by their color pairs go on an indexed sheet together, with nothing reduced. Pictures come from their
//! sources when the host read them, else from the stored image (a note says which have no source). Each texture keeps its slot
//! when it can. Every face of every state follows; a state part that doesn't decode is refused, naming it. With no texture list
//! (no companion entry), the slots themselves are the textures. The automatic repack of applyTexture runs this too, with the
//! texture being applied added.

use crate::companion::surface::{next_texture_id, pictures_within, surface_of, tiled_slots};
use crate::companion::{Companion, Depth, LibraryPicture, SurfaceEntry, SurfaceTexture, Text, TexturePlace, TextureSource};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::build::pictures::{cached_slots, hash_of};
use crate::format::header::{Slot, Stored as StoredPng, PALETTE_SIZE};
use crate::format::parts::{PartId, StateId};
use crate::given::plural;
use crate::js::json::Map;
use crate::js::jsnum::{js_max, js_min, to_fixed, to_js_string};
use crate::js::map::JsMap;
use crate::model::args::{field, FromValue};
use crate::model::change::ChangeEvent;
use crate::model::commands::FaceRef;
use crate::model::edit::{Cx, Made, Op, State};
use crate::planned::Makers;
use crate::texture::image::{color_histogram_of, png_size, thousands, ColorError, Image};
use crate::texture::make_room::taken_off;
use crate::texture::paint::flatten::stack_trouble;
use crate::texture::paint::reduce::Stored;
use crate::texture::paint::stamp::mark_committed;
use crate::texture::planner::{
    apply_planned_edits, plan_palette, PalettePlanSheetPiece, PlanInternals, PlanOptions, PlanOptionsBudget, PlanOptionsColorErrorLimit, PlannedEdit, PlannedSlotKind, TextureRequest, TextureRequestFace, TextureRequestImage,
};
use crate::texture::slots::{freed_slot, palette_report, PaletteReport};
use crate::texture::source_crop::{crop_box, with_part, Part};
use crate::texture::surface_state::{
    faces_by_slot, has_image, lost_note, option_sources, picture_of, place_is_stale, placed_on, stored_stacks, unseen_on, with_entry, write_each, FaceAt, Picture, PictureFrom, StoredStack, StoredStacksPlaces,
    SurfaceSources,
};
use crate::vec3::Vec2;
use crate::wire::Value;
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.add("packPalette", |a, _| Ok(Arc::new(PackPalette { opts: a.typed_or_default(0, "opts")? })));
}

const WHAT: &str = "Pack";
/// The slot that shows the hull material when it holds no image.
const MATERIAL_SLOT: usize = 1;

/// What Pack would do: the edits, the palette before and after, the slots freed, the sheets, reductions, pieces kept apart, notes.
#[derive(Clone)]
pub struct PackPlan {
    pub edits: Vec<PlannedEdit>,
    pub before: PaletteReport,
    pub after: PaletteReport,
    /// Slots faces used before and none use after.
    pub freed: Vec<u8>,
    pub sheets: Vec<PackPlanSheet>,
    /// Each sharing of colors that changed pixels, by texture id, with its error (in the notes too).
    pub reductions: Vec<PackPlanReduction>,
    /// Textures left on sheets of their own because sharing would show, and why.
    pub apart: Vec<PackPlanApart>,
    pub notes: Vec<String>,
}

#[derive(Clone)]
pub struct PackPlanSheet {
    pub slot: u8,
    pub image: Image,
    pub pieces: Vec<PackPlanSheetPiece>,
}

#[derive(Clone)]
pub struct PackPlanSheetPiece {
    pub id: String,
    pub rect: [f64; 4],
}

#[derive(Clone)]
pub struct PackPlanReduction {
    pub ids: Vec<String>,
    pub error: ColorError,
}

#[derive(Clone)]
pub struct PackPlanApart {
    pub ids: Vec<String>,
    pub why: String,
}

/// Pack's options: the largest sheet side (2048 by default) and the shares of the game's limits it may take.
#[derive(Clone, Default)]
pub struct PackOptions {
    pub max_sheet_px: Option<f64>,
    pub budget: Option<PlanOptionsBudget>,
}

/// A texture the automatic repack places with the rest: applyTexture's, with its faces and their UVs on its own picture.
pub struct ExtraTexture<'a> {
    pub texture: SurfaceTexture,
    /// True when the list doesn't hold it yet.
    pub is_new: bool,
    pub picture: Option<Image>,
    /// What to say of it once stored, for one painted in layers (Picture.stored).
    pub stored: Option<&'a dyn Fn(&Image) -> Stored>,
    pub library: Option<f64>,
    pub faces: Vec<FaceAt>,
    /// Each face's UVs on the texture's own picture (0-1 for a Picture), corner by corner.
    pub uvs: Vec<Vec<Vec2>>,
    /// Whether it repeats across its faces (a slot of its own) or is a piece.
    pub tiles: bool,
}

/// What a placing asks of a pack: its pictures come before the faces that are to show them (build/pictures.rs). Nothing of it is
/// asked by Pack itself.
#[derive(Default)]
pub struct Placing<'a> {
    /// The slots to pack again; None: every unpinned one.
    pub only: Option<&'a [usize]>,
    /// Slots nothing may be put on, besides the pinned ones.
    pub keep: Vec<usize>,
    /// Textures that new faces will show: they stay, whole, though no face shows them now.
    pub held: HashSet<Text>,
    /// Slots whose whole picture new faces will show, and whether those repeat it.
    pub whole: HashMap<usize, bool>,
    /// Its pictures may be cropped to what faces show, as Pack crops: nothing else is about to be placed.
    pub crops: bool,
    /// A library picture as its library has it, so that packing it again and again takes no color from it.
    pub original: Option<&'a dyn Fn(&LibraryPicture) -> Option<Image>>,
    /// How many slots it was short of, when it is refused for that.
    pub short: Cell<Option<usize>>,
}

/// What a pack makes: the plan, the design after it, and the texture list after it.
#[derive(Clone)]
pub struct Packed {
    pub plan: PackPlan,
    pub design: Arc<Design>,
    pub entry: Arc<SurfaceEntry>,
    /// Where each texture went, by id: its slot before and after, and whether it is a piece of a sheet now.
    pub moves: Vec<PackedMove>,
}

#[derive(Clone)]
pub struct PackedMove {
    pub id: String,
    pub from: Option<f64>,
    pub to: f64,
    pub piece: bool,
}

type FaceKey = (PartId, Option<StateId>, u32);

fn key(x: &FaceAt) -> FaceKey {
    (x.part, x.state, x.face)
}

fn list(xs: &[String]) -> String {
    match xs {
        [] => String::new(),
        [one] => one.clone(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}

/// A face's UVs, corner by corner.
pub(crate) fn uvs_of(at: &FaceAt) -> Vec<Vec2> {
    let m = &at.f.mesh;
    m.corners(at.f.face).map(|c| m.uv.at(c)).collect()
}

pub(crate) fn inside01(uvs: &[Vec<Vec2>]) -> bool {
    uvs.iter().flatten().flatten().all(|x| *x >= -1e-4 && *x <= 1.0 + 1e-4)
}

/// The least and the most u (0) or v (1) of the UVs.
fn ends(uvs: &[Vec<Vec2>], k: usize) -> [f64; 2] {
    uvs.iter().flatten().fold([f64::INFINITY, f64::NEG_INFINITY], |[lo, hi], p| [js_min(lo, p[k]), js_max(hi, p[k])])
}

/// Whether the faces use the image along one line only: every corner's u (or v) within one texel of the others'. That is a bar
/// (panel lines drawn as one column of shades, stretched along the hull): it keeps a slot of its own, where it can be drawn as
/// it is, rather than being cropped to a sliver one or two texels wide on a sheet. Thin lines are also seen at the small mips, where a
/// sheet's neighbors would bleed into them; and all networks of panel lines share one bar (build/panel_lines.rs), so it is one slot for them all.
pub(crate) fn is_bar(uvs: &[Vec<Vec2>], [w, h]: Vec2) -> bool {
    let spread = |k: usize| {
        let [lo, hi] = ends(uvs, k);
        hi - lo
    };
    uvs.iter().any(|f| !f.is_empty()) && (spread(0) * w < 1.0 || spread(1) * h < 1.0)
}

/// The part of 0-1 the UVs use, [u0, v0, u1, v1], a little wider when it has no width or height.
fn region_of(uvs: &[Vec<Vec2>]) -> [f64; 4] {
    let [[u0, u1], [v0, v1]] = [0, 1].map(|k| {
        let [lo, hi] = ends(uvs, k).map(|v| js_min(1.0, js_max(0.0, v)));
        if hi - lo < 1e-3 { [js_max(0.0, lo - 1e-3), js_min(1.0, hi + 1e-3)] } else { [lo, hi] }
    });
    [u0, v0, u1, v1]
}

/// The textures of a pack as the planner's requests, and what is known of them.
#[derive(Default)]
struct Requests<'a> {
    reqs: Vec<TextureRequest>,
    /// The faces' UVs as they lie on their own pictures.
    uv_fix: Vec<(FaceKey, Vec<Vec2>)>,
    prefer: JsMap<String, f64>,
    /// Request name to texture id.
    ids: JsMap<String, Text>,
    /// By texture id: the slot it was on.
    from: JsMap<Text, Option<u8>>,
    /// The part of its source each piece packed here holds, all of it included (source_crop.rs).
    parts: JsMap<Text, Part>,
    /// The part of the picture it had here, [x, y, w, h], for one that was cropped now.
    cropped: JsMap<Text, [f64; 4]>,
    /// The library pictures of textures that had none noted, and None for those that hold them no more.
    pictures: JsMap<Text, Option<Arc<Vec<LibraryPicture>>>>,
    /// Textures painted in layers: those drawn from them here, whose stacks are marked, and those whose layers can't be drawn.
    from_layers: Vec<String>,
    no_layers: Vec<String>,
    stacks: Vec<StoredStack<'a>>,
    no_source: Vec<String>,
    /// Pieces whose source doesn't hold them.
    lost: Vec<String>,
    /// The color pairs of the 1-bit pieces, and those pieces' requests.
    one_pairs: HashSet<Vec<u32>>,
    one_bit: Vec<usize>,
}

impl<'a> Requests<'a> {
    fn name_for(&mut self, t: &SurfaceTexture) -> String {
        let own = t.name.to_string();
        let name = if self.ids.has(&own) { format!("{own} ({})", t.id) } else { own };
        self.ids.set(name.clone(), t.id.clone());
        name
    }

    /// Adds a texture with a slot of its own.
    fn add_tiling(&mut self, t: &SurfaceTexture, image: Image, faces: &[&FaceAt], library: Option<f64>) -> String {
        let name = self.name_for(t);
        self.reqs.push(TextureRequest { name: name.clone(), image: TextureRequestImage::Image(image), tiles: true, faces: refs(faces), uv_region: None, depth: None, share_colors: None, library });
        name
    }

    fn sourced(&mut self, t: &SurfaceTexture, pic: &mut Picture<'a>) {
        let name = t.name.to_string();
        if let TextureSource::Stack(_) = t.source {
            if let Some(stored) = pic.stored.take() {
                self.stacks.push(StoredStack { t: t.clone(), stored });
            }
            if pic.from == PictureFrom::Source { self.from_layers.push(t.id.to_string()) } else { self.no_layers.push(name) }
        } else if pic.lost == Some(true) {
            self.lost.push(name);
        } else if matches!(t.source, TextureSource::File { .. }) && pic.from == PictureFrom::Stored {
            self.no_source.push(name);
        }
    }

    /// `held`: it goes in whole, whatever part of it `faces` use; and by itself when that says it repeats.
    fn add_piece(&mut self, t: &SurfaceTexture, img: Image, faces: &[&FaceAt], uvs: &[Vec<Vec2>], slot: Option<usize>, part: Option<Part>, held: Option<bool>) {
        let whole = t.place.is_none_or(|p| p.rect.is_none());
        let tiles = held == Some(true) || !inside01(uvs) || (whole && slot.is_some() && (t.repeats || is_bar(uvs, [img.width, img.height].map(f64::from))));
        let mut uv_region = None;
        if let Some(part) = &part {
            self.parts.set(t.id.clone(), part.clone());
        }
        // A picture painted in layers goes in whole: its layers lie on all of it, so its rect must hold all of it too.
        if !tiles && held.is_none() && !matches!(t.source, TextureSource::Stack(_)) {
            let region = region_of(uvs);
            uv_region = Some(region);
            let [x0, y0, x1, y1] = crop_box(&region, img.width, img.height);
            self.cropped.set(t.id.clone(), [x0, y0, x1 - x0, y1 - y0]);
            if let Some(part) = &part {
                self.parts.set(t.id.clone(), Part { size: part.size, rect: [part.rect[0] + x0, part.rect[1] + y0, x1 - x0, y1 - y0] });
            }
        }
        let (mut depth, mut share_colors) = (None, None);
        if !tiles && t.depth == Depth::ThirtyTwo {
            depth = Some(Depth::ThirtyTwo);
        } else if !tiles {
            let pair = color_histogram_of(&[&img]).keys;
            if pair.len() <= 2 {
                // Two colors: a 1-bit piece, unless its pair differs from another's (then they go indexed together).
                self.one_pairs.insert(pair);
                self.one_bit.push(self.reqs.len());
            } else {
                share_colors = Some("indexed".to_owned());
            }
        }
        let name = self.name_for(t);
        if let Some(slot) = slot {
            self.prefer.set(name.clone(), slot as f64);
        }
        self.reqs.push(TextureRequest { name, image: TextureRequestImage::Image(img), tiles, faces: refs(faces), uv_region, depth, share_colors, library: None });
    }
}

fn refs(faces: &[&FaceAt]) -> Vec<TextureRequestFace> {
    faces.iter().map(|x| TextureRequestFace::FaceRef { part: x.part, state: x.state, face: x.face }).collect()
}

/// A picture that stands in for a library texture, which has none.
fn no_picture() -> Result<Image, SohError> {
    Image::new(1.0, 1.0, None)
}

pub(crate) fn number_of(id: &Text) -> f64 {
    let n = id.as_str().and_then(|s| s.strip_prefix("tex-")).filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    n.and_then(|n| n.parse().ok()).unwrap_or(0.0)
}

/// The pieces of a sheet with the faces whose UVs lie in each one's rect, and the number of faces in none.
pub(crate) fn on_sheet<'a>(pieces: &[&'a SurfaceTexture], faces: &[&'a FaceAt], [sw, sh]: Vec2) -> (Vec<(&'a SurfaceTexture, [f64; 4], Vec<&'a FaceAt>)>, usize) {
    let mut left: Vec<&FaceAt> = faces.to_vec();
    let mut out = vec![];
    for t in pieces {
        let Some(r) = t.place.and_then(|p| p.rect) else { continue };
        let r @ [x, y, w, h] = r.map(f64::from);
        let inside = |at: &&FaceAt| {
            uvs_of(at).iter().all(|uv| {
                let (px, py) = (uv[0] * sw, (1.0 - uv[1]) * sh);
                px >= x - 1e-3 && px <= x + w + 1e-3 && py >= y - 1e-3 && py <= y + h + 1e-3
            })
        };
        let (mine, rest): (Vec<&FaceAt>, Vec<&FaceAt>) = left.into_iter().partition(inside);
        left = rest;
        out.push((*t, r, mine));
    }
    (out, left.len())
}

/// The pack itself (plan_pack, packPalette and applyTexture's automatic repack): every unpinned slot faces use, its textures as
/// requests, and `extra` besides. Refuses when the planner does (too many slots, a budget).
pub fn pack_with(d: &Arc<Design>, c: &Arc<Companion>, sources: &SurfaceSources, opts: &PackOptions, extra: &[ExtraTexture<'_>]) -> Result<Packed, SohError> {
    pack_for(d, c, sources, opts, extra, None)
}

/// pack_with, for the pictures of parts about to be placed when `placing` is there.
pub fn pack_for(d: &Arc<Design>, c: &Arc<Companion>, sources: &SurfaceSources, opts: &PackOptions, extra: &[ExtraTexture<'_>], placing: Option<&Placing<'_>>) -> Result<Packed, SohError> {
    let refuse = |why: &str| SohError::new(format!("{WHAT}: {why}"));
    let entry = surface_of(d, c)?;
    let palette = &d.head.header.slots;
    let pinned = |s: usize| entry.pins.iter().any(|p| usize::from(*p) == s);
    let by_slot = faces_by_slot(d, WHAT)?;
    let taken: HashSet<FaceKey> = extra.iter().flat_map(|e| &e.faces).map(key).collect();
    let mut notes: Vec<String> = vec![];
    let mut q = Requests::default();
    let mut adds: Vec<SurfaceTexture> = vec![];
    let unused = c.unused.as_ref().and_then(|u| u.surface.as_deref());
    let mut next = number_of(&next_texture_id(&entry, unused));
    for e in extra.iter().filter(|e| e.is_new) {
        next = js_max(next, number_of(&e.texture.id) + 1.0);
    }
    // Its picture, and whether it is as large as what its place holds, `size`.
    let picture = |t: &SurfaceTexture, size: Vec2| -> Result<(Picture<'static>, bool), SohError> {
        let all_of = |p: &&LibraryPicture| p.at == [0, 0] && p.to.is_none() && [p.rect[2], p.rect[3]].map(f64::from) == size;
        let own = placing.and_then(|p| p.original).zip(t.pictures.as_ref().and_then(|l| l.iter().find(all_of)));
        if let Some(img) = own.filter(|_| matches!(t.source, TextureSource::Slot(_))).and_then(|(original, p)| original(p)) {
            return Ok((Picture { img, from: PictureFrom::Stored, raw: None, part: None, lost: None, several: None, stored: None }, true));
        }
        let pic = picture_of(t, palette, sources, &entry, d)?.ok_or_else(|| SohError::arg("a texture on a slot with an image has no picture"))?;
        let same = [pic.img.width, pic.img.height].map(f64::from) == size;
        Ok((pic, same))
    };
    let held = |t: &SurfaceTexture| placing.is_some_and(|p| p.held.contains(&t.id));
    // A library's picture that a placing packs again stays whole: another copy may use more of it.
    let stays_whole = |t: &SurfaceTexture| (placing.is_some_and(|p| !p.crops) && t.pictures.is_some()).then_some(false);
    for s in 0..PALETTE_SIZE {
        let faces: Vec<&FaceAt> = by_slot[s].iter().filter(|x| taken.is_empty() || !taken.contains(&key(x))).collect();
        let ps = &palette[s];
        // The hull material shows only on slot 1.
        let waits = || placed_on(&entry, s as u16).any(held);
        if pinned(s) || placing.is_some_and(|p| p.only.is_some_and(|o| !o.contains(&s))) || (faces.is_empty() && !waits()) || (s == MATERIAL_SLOT && !has_image(ps)) {
            continue;
        }
        // A place the slot contradicts isn't trusted: the slot's contents speak for themselves.
        let made;
        let mut ts: Vec<&SurfaceTexture> = placed_on(&entry, s as u16).filter(|t| !place_is_stale(t, palette)).collect();
        if ts.is_empty() {
            made = slot_texture(d, s, next);
            next += 1.0;
            adds.push(made.clone());
            ts.push(&made);
        }
        let t = ts[0];
        let Some(png) = ps.image.as_ref().filter(|_| has_image(ps)) else {
            // A library texture: a slot of its own (one per id: the planner takes one slot for several asking for it).
            let name = q.add_tiling(t, no_picture()?, &faces, Some(f64::from(ps.tex_lib_id)));
            q.prefer.set(name, s as f64);
            q.from.set(t.id.clone(), Some(s as u8));
            continue;
        };
        let pieces: Vec<&SurfaceTexture> = ts.iter().copied().filter(|t| t.place.is_some_and(|p| p.rect.is_some())).collect();
        if pieces.is_empty() {
            let (mut pic, same) = picture(t, png_size(&png.png.bytes)?)?;
            q.sourced(t, &mut pic);
            let whole = placing.and_then(|p| p.whole.get(&s).copied());
            // From here on its stored bytes no longer tell what it is.
            let known = if whole.is_some() || shown_by_a_prop(c, s, png) { known_as(t, png)? } else { t.pictures.clone() };
            q.pictures.set(t.id.clone(), known.filter(|_| same));
            let uvs: Vec<Vec<Vec2>> = faces.iter().map(|at| uvs_of(at)).collect();
            q.add_piece(t, pic.img, &faces, &uvs, Some(s), pic.part, whole.or(stays_whole(t)));
            q.from.set(t.id.clone(), Some(s as u8));
            continue;
        }
        // A sheet: each piece's faces are those whose UVs lie in its rect; a face in none leaves the slot as it is.
        let size = png_size(&png.png.bytes)?;
        let (each, left) = on_sheet(&pieces, &faces, size);
        if left > 0 {
            notes.push(format!("Slot {s} was left as it is: {} on its sheet {} in no piece the texture list knows.", plural(left as f64, "face", "faces"), if left == 1 { "lies" } else { "lie" }));
            continue;
        }
        // Of one whose layers can't be drawn the piece is all there is: it goes along.
        let only_here = |t: &SurfaceTexture| if let TextureSource::Stack(id) = &t.source { stack_trouble(&entry, &id.to_string()).is_some() } else { false };
        for (t, [x, y, w, h], mine) in each.into_iter().filter(|(t, _, mine)| !mine.is_empty() || held(t) || only_here(t)) {
            let (mut pic, same) = picture(t, [w, h])?;
            q.sourced(t, &mut pic);
            q.pictures.set(t.id.clone(), t.pictures.clone().filter(|_| same));
            let own = |[u, v]: Vec2| [(u * size[0] - x) / w, 1.0 - ((1.0 - v) * size[1] - y) / h];
            let uvs: Vec<Vec<Vec2>> = mine.iter().map(|at| uvs_of(at).into_iter().map(own).collect()).collect();
            q.uv_fix.extend(mine.iter().map(|at| key(at)).zip(uvs.iter().cloned()));
            q.add_piece(t, pic.img, &mine, &uvs, Some(s), pic.part, stays_whole(t));
            q.from.set(t.id.clone(), Some(s as u8));
        }
    }
    for e in extra {
        add_extra(&mut q, e, placing.is_some_and(|p| !p.crops))?;
    }
    // 1-bit pieces kept apart only by their color pairs go on an indexed sheet together, as they are.
    if q.one_pairs.len() > 1 {
        for r in &q.one_bit {
            q.reqs[*r].depth = Some(Depth::Eight);
        }
    }
    if q.reqs.is_empty() {
        return Err(refuse("no unpinned slot holds a texture faces use, so there is nothing to pack. Nothing was changed."));
    }

    let d1 = write_each(d, q.uv_fix.iter().map(|((part, state, face), uvs)| (*part, *state, *face, None, Some(&uvs[..]))))?;
    // An image no face shows is somebody's still: it isn't written over (make_room.rs lets it go when it has to).
    let idle = |s: &usize| has_image(&palette[*s]) && by_slot[*s].is_empty() && !placing.is_some_and(|p| p.only.is_some_and(|o| o.contains(s))) && !placed_on(&entry, *s as u16).any(held);
    let idle: Vec<u32> = (0..PALETTE_SIZE).filter(idle).map(|s| s as u32).collect();
    let options = PlanOptions {
        pins: Some(entry.pins.iter().map(|p| u32::from(*p)).chain(placing.iter().flat_map(|p| &p.keep).map(|s| *s as u32)).chain(idle).collect()),
        max_sheet_px: opts.max_sheet_px,
        budget: opts.budget.clone(),
        color_error_limit: Some(PlanOptionsColorErrorLimit { visible: Some(true), ..PlanOptionsColorErrorLimit::default() }),
        ..PlanOptions::default()
    };
    let internals = PlanInternals { prefer: Some(q.prefer.clone()), any_size: placing.is_some(), ..PlanInternals::default() };
    let plan = plan_palette(&d1, &q.reqs, &options, None, &internals);
    if let Some(p) = placing {
        p.short.set(internals.short.get());
    }
    let plan = plan?;
    // The edits from `d`: the faces' UVs as they lie on their own pictures first (the plan moves a piece's onto its rect).
    let planned = apply_planned_edits(&d1, &plan.edits)?;
    // A slot faces used before and none use after goes back to the game's default for its number (slots.rs freed_slot),
    // unless it is pinned or the plan wrote it: the image it held would still count toward memory and be saved. Slot 1's
    // default shows the hull material.
    let used_after = faces_by_slot(&planned, WHAT)?;
    let written = |s: usize| plan.edits.iter().any(|e| matches!(e, PlannedEdit::SetPaletteSlot { index, .. } if usize::from(*index) == s));
    let mut resets = vec![];
    for (s, now) in planned.head.header.slots.iter().enumerate() {
        if pinned(s) || written(s) || by_slot[s].is_empty() || !used_after[s].is_empty() {
            continue;
        }
        let slot = freed_slot(s as u8);
        if has_image(now) || now.tex_lib_id != slot.tex_lib_id || now.name.is_some() {
            resets.push(PlannedEdit::SetPaletteSlot { index: s as u8, slot });
        }
    }
    let reset: Vec<u8> = resets.iter().filter_map(|e| if let PlannedEdit::SetPaletteSlot { index, .. } = e { Some(*index) } else { None }).collect();
    let design = if resets.is_empty() { planned } else { apply_planned_edits(&planned, &resets)? };
    let laid = q.uv_fix.iter().map(|((part, state, face), uvs)| PlannedEdit::SetUvs { face: FaceRef { part: *part, state: *state, face: *face }, uvs: uvs.clone() });
    let edits = laid.chain(plan.edits).chain(resets).collect();

    // The list after: each request's texture at its new place; a texture whose slot was taken by another loses its place.
    let mut places: JsMap<Text, StoredStacksPlaces> = JsMap::new();
    let taken_slots = || plan.slots.iter().filter(|s| s.kind != PlannedSlotKind::Kept);
    for s in taken_slots() {
        for id in s.contents.iter().filter_map(|n| q.ids.get(n)) {
            places.set(id.clone(), StoredStacksPlaces { slot: s.slot, rect: None });
        }
    }
    for (sh, p) in plan.sheets.iter().flat_map(|sh| sh.pieces.iter().map(move |p| (sh, p))) {
        if let Some(id) = q.ids.get(&p.name) {
            places.set(id.clone(), StoredStacksPlaces { slot: sh.slot, rect: Some(p.rect) });
        }
    }
    let gone: Vec<u16> = taken_slots().map(|s| s.slot).chain(reset).map(u16::from).collect();
    // What has a place no more, as no face shows it now, keeps its picture.
    let off = taken_off(d, c, &entry, Some(sources), &|t| t.place.is_some_and(|p| gone.contains(&p.slot)) && !places.has(&t.id))?;
    notes.extend(off.notes());
    let all: Vec<&SurfaceTexture> = off.entry.textures.iter().chain(&adds).chain(extra.iter().filter(|e| e.is_new).map(|e| &e.texture)).collect();
    let put = |t: &SurfaceTexture| {
        let new = places.get(&t.id).map(|p| TexturePlace { slot: p.slot.into(), rect: p.rect.map(|r| r.map(|v| v as u16)) });
        let place = new.or_else(|| t.place.filter(|p| !gone.contains(&p.slot) && !place_is_stale(t, palette)));
        let source = match (&t.source, place) {
            (TextureSource::Slot(_), Some(p)) => TextureSource::Slot(p.slot),
            (s, _) => s.clone(),
        };
        let pictures = q.pictures.get(&t.id).cloned().unwrap_or_else(|| t.pictures.clone());
        let pictures = pictures.and_then(|l| q.cropped.get(&t.id).filter(|_| new.is_some()).map_or_else(|| Some(l.clone()), |part| pictures_within(&l, part)));
        let at = SurfaceTexture { place, source, pictures, ..t.clone() };
        if new.is_some() { with_part(&at, q.parts.get(&t.id)) } else { at }
    };
    // A list derived from the .SoH keeps only what still describes it: a slot's texture that lost its place goes.
    let stays = |t: &SurfaceTexture| t.place.is_some() || !matches!(t.source, TextureSource::Slot(_)) || (c.surface.is_some() && t.pictures.is_none());
    let textures: Vec<SurfaceTexture> = all.iter().map(|t| put(t)).filter(stays).collect();
    let after = mark_committed(&design, &Arc::new(SurfaceEntry { textures: Arc::new(textures), ..(*off.entry).clone() }), &q.from_layers)?;

    let before_report = palette_report(d, c)?;
    let after_report = palette_report(&design, &with_entry(c, &after))?;
    let freed: Vec<u8> = before_report.slots.iter().zip(&after_report.slots).filter(|(b, a)| b.faces > 0 && a.faces == 0).map(|(b, _)| b.slot).collect();
    let moves: Vec<PackedMove> =
        places.iter().map(|(id, p)| PackedMove { id: id.to_string(), from: q.from.get(id).copied().flatten().map(f64::from), to: p.slot.into(), piece: p.rect.is_some() }).collect();
    // Pack packs only when it buys something: with no slot freed and no texture moving to another slot, a repack would only put
    // pictures on padded sheets and move UVs. The automatic repack (extra) is never refused here: it runs to make room for its
    // texture.
    if extra.is_empty() && freed.is_empty() && moves.iter().all(|m| m.from == Some(m.to)) {
        return Err(refuse("no slot would be freed and no texture would move to another slot, so there is nothing to free; nothing was changed."));
    }
    let name_of = |id: &str| all.iter().find(|t| t.id == *id).map_or_else(|| id.to_owned(), |t| t.name.to_string());
    let slots = |n: f64| plural(n, "slot", "slots");
    let freed_text = match &freed[..] {
        [] => String::new(),
        l => format!("; {} {} freed", if l.len() == 1 { "slot" } else { "slots" }, list(&l.iter().map(u8::to_string).collect::<Vec<_>>())),
    };
    let mut said_first = vec![format!("Pack: {} in use before, {} after{freed_text}.", slots(before_report.used as f64), slots(after_report.used as f64))];
    let moved: Vec<String> = moves
        .iter()
        .filter(|m| m.from != Some(m.to) || m.piece)
        .map(|m| {
            let to = to_js_string(m.to);
            let how = match m.from {
                None => "went".to_owned(),
                Some(from) if from == m.to => format!("stayed in slot {to},"),
                Some(from) => format!("moved from slot {}", to_js_string(from)),
            };
            format!("{} {how} {}", name_of(&m.id), if m.piece { format!("onto the sheet in slot {to}") } else { format!("to slot {to}") })
        })
        .collect();
    if !moved.is_empty() {
        said_first.push(format!("What moved: {}.", moved.join("; ")));
    }
    notes.splice(0..0, said_first);
    // A sheet's pieces may have been reduced together after each was drawn from its layers: what is stored now is what counts.
    let by_id = places.iter().map(|(id, p)| (id.to_string(), Some(p.clone()))).collect();
    let said = stored_stacks(&design, &q.stacks, &by_id)?;
    notes.extend(said.notes);
    let ids_of = |names: Vec<String>| -> Vec<String> { names.into_iter().map(|n| q.ids.get(&n).map_or(n, Text::to_string)).collect() };
    let mut reductions = vec![];
    for r in plan.reductions {
        let ids = ids_of(r.names);
        let named: Vec<String> = ids.iter().map(|id| format!("{} ({id})", name_of(id))).collect();
        let unseen = unseen_on(&ids, &said.shows, &mut |id| name_of(id));
        notes.push(format!("Colors reduced to share a sheet: {}, worst {} of 255, mean {}{unseen}", list(&named), to_js_string(r.error.worst), to_fixed(r.error.mean, 3)));
        reductions.push(PackPlanReduction { ids, error: r.error });
    }
    let mut apart = vec![];
    for a in plan.apart {
        let ids = ids_of(a.names);
        notes.push(format!("Kept on sheets of their own: {}, because {}.", list(&ids.iter().map(|id| name_of(id)).collect::<Vec<_>>()), a.why));
        apart.push(PackPlanApart { ids, why: a.why });
    }
    let bars: HashSet<&Text> = after.lines.iter().flat_map(|l| l.values()).map(|l| &l.bar).collect();
    for (t, p) in after.textures.iter().filter(|t| bars.contains(&t.id)).filter_map(|t| Some((t, t.place.as_ref()?))) {
        notes.push(format!("{} keeps slot {} to itself: on a shared sheet the pictures beside it would bleed into panel lines seen from afar. All panel lines share it.", t.name, p.slot));
    }
    // Pack's goal is slots: a few small pictures on one padded sheet can cost more memory than they did apart. Say so.
    let (mb, ma) = (before_report.memory.bytes, after_report.memory.bytes);
    if ma > mb {
        notes.push(format!("The sheets take more memory than the pictures did apart: {} bytes before, {} after.", thousands(mb), thousands(ma)));
    }
    // And the compressed size, the other limit a palette fills.
    if let Some((b, a)) = before_report.compressed.as_ref().zip(after_report.compressed.as_ref()).filter(|(b, a)| a.shown > b.shown) {
        notes.push(format!("The design compresses larger than before: about {} bytes before, {} after.", thousands(b.shown), thousands(a.shown)));
    }
    let their = |l: &[String]| if l.len() == 1 { "its" } else { "their" };
    if !q.no_source.is_empty() {
        notes.push(format!("No source file for {}: {} stored image was used.", list(&q.no_source), their(&q.no_source)));
    }
    if !q.lost.is_empty() {
        notes.push(lost_note(&q.lost));
    }
    if !q.no_layers.is_empty() {
        notes.push(format!("The layers of {} can't be drawn, so {} last committed sheet was used.", list(&q.no_layers), their(&q.no_layers)));
    }
    let piece = |p: PalettePlanSheetPiece| PackPlanSheetPiece { id: q.ids.get(&p.name).map_or(p.name, Text::to_string), rect: p.rect };
    let sheets = plan.sheets.into_iter().map(|s| PackPlanSheet { slot: s.slot, image: s.image, pieces: s.pieces.into_iter().map(piece).collect() }).collect();
    let plan = PackPlan { edits, before: before_report, after: after_report, freed, sheets, reductions, apart, notes };
    Ok(Packed { plan, design, entry: after, moves })
}

/// The texture a slot the list has none for stands for, as number `n`.
pub(crate) fn slot_texture(d: &Arc<Design>, s: usize, n: f64) -> SurfaceTexture {
    let ps: &Slot = &d.head.header.slots[s];
    let image = has_image(ps);
    let name = match &ps.name {
        _ if !image => Text::from(format!("Slot {s}")),
        Some(n) => Text::from_units(n),
        None => Text::from(format!("Image in slot {s}")),
    };
    SurfaceTexture {
        id: Text::from(format!("tex-{}", to_js_string(n))),
        name,
        source: TextureSource::Slot(s as u16),
        depth: Depth::Auto,
        dither: false,
        repeats: !image || tiled_slots(d).has(&(s as u8)),
        place: Some(TexturePlace { slot: s as u16, rect: None }),
        crop: None,
        source_hash: None,
        pictures: None,
        from: None,
        trim: None,
        game: None,
        no_source: false,
        extra: None,
    }
}

/// Whether a placed prop shows a picture of its library by slot `s`, which still holds it as it came.
pub(crate) fn shown_by_a_prop(c: &Companion, s: usize, png: &StoredPng) -> bool {
    let Some(props) = &c.props else { return false };
    props.placed.values().any(|pp| {
        let slots = pp.slots.iter().filter(|(_, to)| usize::from(**to) == s).map(|(from, _)| *from);
        let cached = props.libraries.get(&pp.library).and_then(|l| l.cache.get(&pp.prop));
        cached.is_some_and(|p| slots.into_iter().any(|from| cached_slots(p)[usize::from(from)].image.as_ref().is_some_and(|i| i.png.bytes == png.png.bytes)))
    })
}

/// The library pictures of texture `t`, which has a slot to itself holding `png`, that very image among them.
pub(crate) fn known_as(t: &SurfaceTexture, png: &StoredPng) -> Result<Option<Arc<Vec<LibraryPicture>>>, SohError> {
    let (sha256, [w, h]) = (hash_of(png), png_size(&png.png.bytes)?.map(|v| v as u16));
    let mut all = t.pictures.as_deref().cloned().unwrap_or_default();
    if all.iter().all(|p| p.sha256 != sha256) {
        all.push(LibraryPicture { sha256, size: [w, h], rect: [0, 0, w, h], at: [0, 0], to: None, sheet: None, strips: None });
    }
    Ok(Some(Arc::new(all)))
}

/// The texture the automatic repack places, among the requests.
fn add_extra<'a>(q: &mut Requests<'a>, e: &ExtraTexture<'a>, held: bool) -> Result<(), SohError> {
    let t = &e.texture;
    let faces: Vec<&FaceAt> = e.faces.iter().collect();
    q.uv_fix.extend(e.faces.iter().map(key).zip(e.uvs.iter().cloned()));
    q.from.set(t.id.clone(), t.place.map(|p| p.slot as u8));
    if matches!(t.source, TextureSource::Stack(_)) {
        q.from_layers.push(t.id.to_string());
    }
    if let Some(stored) = e.stored {
        q.stacks.push(StoredStack { t: t.clone(), stored: Box::new(stored) });
    }
    if e.library.is_some() {
        q.add_tiling(t, no_picture()?, &faces, e.library);
        return Ok(());
    }
    let img = e.picture.clone().ok_or_else(|| SohError::arg("a texture to place has no picture"))?;
    if e.tiles {
        q.add_tiling(t, img, &faces, None);
    } else {
        let whole = crate::texture::source_crop::whole_part(img.width, img.height);
        q.add_piece(&SurfaceTexture { repeats: false, ..t.clone() }, img, &faces, &e.uvs, None, Some(whole), held.then_some(false));
    }
    Ok(())
}

/// plan_pack(d, c, sources, opts): what Pack would do, changing nothing: the edits, the palette before and after, the slots
/// freed, the sheets with each piece's rect, every reduction with its error, the pieces kept apart and why, notes.
pub fn plan_pack(d: &Arc<Design>, c: &Arc<Companion>, sources: &SurfaceSources, opts: &PackOptions) -> Result<PackPlan, SohError> {
    Ok(pack_with(d, c, sources, opts, &[])?.plan)
}

#[derive(Clone, Default)]
pub struct PackPaletteOpts {
    pub pack: PackOptions,
    pub sources: Option<SurfaceSources>,
}

/// packPalette(opts?): Pack as one undo step: the design and the texture list after plan_pack's plan.
#[derive(Clone)]
pub struct PackPalette {
    pub opts: PackPaletteOpts,
}

impl Op for PackPalette {
    fn label(&self) -> String {
        "Pack palette".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let none = SurfaceSources::new();
        let p = pack_with(before.design(), before.companion(), self.opts.sources.as_ref().unwrap_or(&none), &self.opts.pack, &[])?;
        let told = ChangeEvent::unknown().with_notes(p.plan.notes);
        Ok(Made::new(p.design, told).recording(move |c, _| Ok(with_entry(&c, &p.entry))))
    }
}

impl FromValue for PackPaletteOpts {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        let Value::Obj(m) = v else { return Err(SohError::new(format!("{WHAT}: the options are {{ maxSheetPx?, budget? }}"))) };
        Ok(PackPaletteOpts { pack: read_options(m)?, sources: option_sources(m, place)? })
    }
}

/// Pack's options as a caller gives them; the planner checks the numbers.
fn read_options(m: &Map) -> Result<PackOptions, SohError> {
    let mut plan = Map::new();
    for k in ["maxSheetPx", "budget"] {
        if let Some(v) = field(m, k) {
            plan.insert(k.to_owned(), v.clone());
        }
    }
    let PlanOptions { max_sheet_px, budget, .. } = PlanOptions::from_value(&Value::Obj(plan), "opts")?;
    Ok(PackOptions { max_sheet_px, budget })
}
