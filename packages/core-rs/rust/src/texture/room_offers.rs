// SPDX-License-Identifier: MIT
//! Steps 5 to 8 of the ladder of make_room.rs: what makes room on the palette and changes the ship or costs something, so that it is
//! done only when the user says so.
//!
//! 5. **Unpin** a slot, so that what it holds is packed or let go like the rest.
//! 6. **A repeating image on a small area** as a picture on a sheet: the image drawn once, as often as the faces show it.
//! 7. **A texture of the game's library** the same way. The ship's file then holds a copy of the game's pixels. Their license allows
//!    that in a ship for the game and asks for its notice beside them, which the companion carries (companion/game_textures.rs).
//!    Slot 1's plating never: it goes by the hull's material.
//! 8. **Smaller pictures,** half as wide and high, or a quarter where halves don't do.
//!
//! **One offer is a `Choice`,** by a name that crosses to the hosts and back: `unpin:3`, `sheet:tex-5`, `shrink:tex-4:256x128`. It goes
//! by the texture's id, not by its slot, as the silent steps move textures about.
//!
//! **Taking them** is an edit of its own, `clearSlots(names)`, put in front of the edits that were refused, in one list and so in one
//! undo step. The edits after it climb the silent steps as always. All that moves is packed once (`pack_for`), each picture as a texture
//! that comes in: its faces leave their slot, which is freed when it has none left.
//!
//! **What is enough** (`room_offers`) is found by trying the refused edits themselves, not by counting slots: the first offers in the
//! ladder's order, cheapest first, by halving; then those that turn out not to be needed go.

use crate::checks::memory::palette_image_bytes;
use crate::companion::game_textures::notice_bytes;
use crate::companion::placed_props::to_base64;
use crate::companion::surface::{next_texture_id, surface_of};
use crate::companion::{Companion, Depth, LibraryPicture, SurfaceEntry, SurfaceTexture, Text, TextureSource};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::header::{IMAGE_WRITE_LIMIT_PX, LIBRARY_TEXTURE_COUNT, PALETTE_SIZE};
use crate::format::view::{num, nums, object, text};
use crate::given::{plural, MeshFace};
use crate::model::args::FromValue;
use crate::model::commands::FaceRef;
use crate::model::edit::{run_list, Cx, Edit, Made, Op, State};
use crate::planned::Makers;
use crate::render::library::{bundled_library_texture, library_texture_rule, LibraryTextureRuleWrapV};
use crate::render::sampler::library_texture_image;
use crate::texture::image::{png_size, Image, PngOptions};
use crate::texture::look::{relaid, resized, to_piece};
use crate::texture::make_room::{let_go, named_slots, tightest, Roomier};
use crate::texture::pack::{inside01, is_bar, number_of, on_sheet, pack_for, slot_texture, uvs_of, ExtraTexture, PackOptions, Placing};
use crate::texture::planner::{apply_planned_edits, plan_palette, selection, PalettePlan, PlanInternals, PlanOptions, PlannedEdit, TextureRequest};
use crate::texture::preview::stored_image;
use crate::texture::slots::MATERIAL_SLOT;
use crate::texture::surface_state::{faces_by_slot, has_image, piece_of, place_is_stale, placed_on, with_entry, FaceAt, SurfaceSources};
use crate::texture::uv::{resolve_selection, UvSelection};
use crate::vec3::{cross, length_hypot, sub, Vec2};
use crate::wire::Value;
use std::collections::HashMap;
use std::sync::Arc;

const WHAT: &str = "can't make room on the palette";
/// A picture with no side longer than this isn't made smaller: nothing would be left to see.
const LEAST_TO_SHRINK_PX: f64 = 32.0;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.own("clearSlots", |a, _| Ok(Arc::new(ClearSlots { choices: a.typed(0, "offers")? })));
}

// ------------------------------------------------------------------ what can be chosen

/// One thing the user may let happen for room.
#[derive(Clone, PartialEq, Debug)]
pub enum Choice {
    /// The silent steps alone, all of them (make_room.rs `tightest`): what a plan made on the ship after them starts with.
    Tidy,
    Unpin(u8),
    /// The texture with a slot to itself, as a picture on a sheet.
    Sheet(Text),
    /// The texture's picture at this size.
    Shrink(Text, [u16; 2]),
}

impl Choice {
    pub fn name(&self) -> String {
        match self {
            Choice::Tidy => "tidy".to_owned(),
            Choice::Unpin(s) => format!("unpin:{s}"),
            Choice::Sheet(t) => format!("sheet:{t}"),
            Choice::Shrink(t, [w, h]) => format!("shrink:{t}:{w}x{h}"),
        }
    }

    pub fn read(name: &str) -> Option<Choice> {
        if name == "tidy" {
            return Some(Choice::Tidy);
        }
        let (kind, of) = name.split_once(':')?;
        match kind {
            "unpin" => of.parse().ok().filter(|s| usize::from(*s) < PALETTE_SIZE).map(Choice::Unpin),
            "sheet" if !of.is_empty() => Some(Choice::Sheet(Text::from(of))),
            "shrink" => {
                let (id, size) = of.rsplit_once(':')?;
                let (w, h) = size.split_once('x')?;
                let size = [w.parse().ok()?, h.parse().ok()?];
                (!id.is_empty() && size.iter().all(|v| (1..=IMAGE_WRITE_LIMIT_PX).contains(&u32::from(*v)))).then(|| Choice::Shrink(Text::from(id), size))
            }
            _ => None,
        }
    }
}

impl FromValue for Vec<Choice> {
    fn from_value(v: &Value, _: &str) -> Result<Self, SohError> {
        let refuse = || SohError::new(format!("{WHAT}: the offers are a list of names as they were offered, like [\"unpin:3\", \"sheet:tex-5\", \"shrink:tex-4:256x128\"]"));
        let Value::List(l) = v else { return Err(refuse()) };
        l.iter().map(|x| if let Value::Str(s) = x { Choice::read(s) } else { None }.ok_or_else(refuse)).collect()
    }
}

named! {
    /// Which of the ladder's offered steps an offer is.
    pub enum Step {
        Unpin = "unpin",
        Repeat = "repeat",
        Library = "library",
        Smaller = "smaller",
    }
}

/// One way to make room, and its price.
#[derive(Clone, Debug)]
pub struct Offer {
    pub choice: Choice,
    pub step: Step,
    pub slot: u8,
    /// The textures it is about, by name: those on the slot, for a pin.
    pub names: Vec<String>,
    /// The faces that show them.
    pub faces: usize,
    /// It lets go of the slot's pin too.
    pub pinned: bool,
    /// Placed props show it, and read as repainted there afterwards.
    pub props: bool,
    /// Its size on the sheet, and before when that is another.
    pub size: Option<[f64; 2]>,
    pub was: Option<[f64; 2]>,
    /// Pixels a foot on its faces afterwards, and before.
    pub per_ft: Option<[f64; 2]>,
    /// The memory it adds, in bytes, and what it adds to the file; below 0 for what it saves. Both without what a sheet pads.
    pub bytes: f64,
    pub file_bytes: f64,
}

// ------------------------------------------------------------------ what is on the palette

/// A texture faces show, and how.
struct Held {
    texture: SurfaceTexture,
    slot: u8,
    /// Its picture's size, its part of the slot's image; the library texture's own.
    size: Vec2,
    whole: bool,
    faces: Vec<FaceAt>,
    /// The faces' UVs on its own picture.
    uvs: Vec<Vec<Vec2>>,
}

impl Held {
    /// It shares no sheet: its image repeats, or is said to.
    fn repeats(&self) -> bool {
        self.whole && (self.texture.repeats || !inside01(&self.uvs))
    }

    /// The area of the faces in feet, and what they show in pixels.
    fn areas(&self) -> [f64; 2] {
        let mut sum = [0.0; 2];
        for (at, uvs) in self.faces.iter().zip(&self.uvs) {
            let m = &at.f.mesh;
            let pos = m.shape.pos.view();
            for (t, [a, b, c]) in m.tris(at.f.face).zip(uvs.as_chunks::<3>().0) {
                let [p, q, r] = pos.tri(t);
                sum[0] += length_hypot(&cross(&sub(q, p), &sub(r, p))) / 2.0;
                sum[1] += ((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])).abs() / 2.0 * self.size[0] * self.size[1];
            }
        }
        sum
    }
}

/// The texture list with a texture for every slot faces use, and the faces by slot.
fn listed(d: &Arc<Design>, c: &Companion, entry: &Arc<SurfaceEntry>) -> Result<(Arc<SurfaceEntry>, Vec<Vec<FaceAt>>), SohError> {
    let by_slot = faces_by_slot(d, WHAT)?;
    let palette = &d.head.header.slots;
    let mut next = number_of(&next_texture_id(entry, unused(c)));
    let mut textures = (*entry.textures).clone();
    for s in (0..PALETTE_SIZE).filter(|s| !by_slot[*s].is_empty() && (*s != usize::from(MATERIAL_SLOT) || has_image(&palette[*s]))) {
        if placed_on(entry, s as u16).all(|t| place_is_stale(t, palette)) {
            textures.push(slot_texture(d, s, next));
            next += 1.0;
        }
    }
    let entry = if textures.len() == entry.textures.len() { entry.clone() } else { Arc::new(SurfaceEntry { textures: Arc::new(textures), ..(**entry).clone() }) };
    Ok((entry, by_slot))
}

fn unused(c: &Companion) -> Option<&[Value]> {
    c.unused.as_ref().and_then(|u| u.surface.as_deref())
}

/// The textures faces show, by slot. A sheet with a face on no piece is left out, as Pack leaves it.
fn held(d: &Arc<Design>, entry: &Arc<SurfaceEntry>, by_slot: &[Vec<FaceAt>]) -> Result<Vec<Held>, SohError> {
    let palette = &d.head.header.slots;
    let mut out = vec![];
    for (s, faces) in by_slot.iter().enumerate().filter(|(_, f)| !f.is_empty()) {
        let on: Vec<&SurfaceTexture> = placed_on(entry, s as u16).filter(|t| !place_is_stale(t, palette)).collect();
        let Some(first) = on.first() else { continue };
        let png = palette[s].image.as_ref().filter(|_| has_image(&palette[s]));
        let size = match png {
            Some(png) => png_size(&png.png.bytes)?,
            None if s == usize::from(MATERIAL_SLOT) => continue,
            None => crate::texture::image_size::shown_size(Some(&palette[s]), s as u8),
        };
        let pieces: Vec<&SurfaceTexture> = on.iter().copied().filter(|t| t.place.is_some_and(|p| p.rect.is_some())).collect();
        if pieces.is_empty() {
            let uvs = faces.iter().map(uvs_of).collect();
            out.push(Held { texture: (*first).clone(), slot: s as u8, size, whole: true, faces: faces.clone(), uvs });
            continue;
        }
        let (each, left) = on_sheet(&pieces, &faces.iter().collect::<Vec<_>>(), size);
        if left > 0 {
            continue;
        }
        for (t, r, mine) in each.into_iter().filter(|x| !x.2.is_empty()) {
            let own = to_piece(&r, size[0], size[1]);
            let uvs = mine.iter().map(|at| uvs_of(at).iter().map(own).collect()).collect();
            out.push(Held { texture: t.clone(), slot: s as u8, size: [r[2], r[3]], whole: false, faces: mine.into_iter().cloned().collect(), uvs });
        }
    }
    Ok(out)
}

// ------------------------------------------------------------------ steps 6 and 7: a repeat drawn out once

/// The part of an endless repeat of an image that faces show.
struct LaidOut {
    /// Its first texel, y down, and its size.
    at: [f64; 2],
    size: Vec2,
    /// The faces' UVs on it.
    uvs: Vec<Vec<Vec2>>,
}

/// What faces show of an image of `w` x `h` that repeats, each face moved by whole repeats next to the others, so that they share what
/// they can. `clamp`: it doesn't repeat up and down. None for UVs that are no numbers, or more than one palette image holds.
fn laid_out(uvs: &[Vec<Vec2>], [w, h]: Vec2, clamp: bool) -> Option<LaidOut> {
    /// A hair past a texel's edge doesn't ask for the next one.
    const HAIR: f64 = 0.01;
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    // In texels, y down.
    let mut own: Vec<Vec<Vec2>> = Vec::with_capacity(uvs.len());
    for f in uvs {
        let mut px: Vec<Vec2> = f.iter().map(|[u, v]| [u * w, (1.0 - v) * h]).collect();
        if !px.iter().flatten().all(|x| x.is_finite()) {
            return None;
        }
        for (k, side) in [(0, w), (1, h)] {
            let least = px.iter().fold(f64::INFINITY, |a, p| a.min(p[k]));
            let by = if k == 1 && clamp || px.is_empty() { 0.0 } else { ((least + HAIR) / side).floor() * side };
            px.iter_mut().for_each(|p| p[k] -= by);
            lo[k] = px.iter().fold(lo[k], |a, p| a.min(p[k]));
            hi[k] = px.iter().fold(hi[k], |a, p| a.max(p[k]));
        }
        own.push(px);
    }
    let at = lo.map(|x| (x + HAIR).floor());
    let size = [0, 1].map(|k| ((hi[k] - HAIR).ceil() - at[k]).max(1.0));
    if !size.iter().all(|x| *x <= f64::from(IMAGE_WRITE_LIMIT_PX)) {
        return None;
    }
    let on = |[x, y]: Vec2| [((x - at[0]) / size[0]).clamp(0.0, 1.0), 1.0 - ((y - at[1]) / size[1]).clamp(0.0, 1.0)];
    Some(LaidOut { at, size, uvs: own.into_iter().map(|f| f.into_iter().map(on).collect()).collect() })
}

impl LaidOut {
    fn drawn(&self, tile: &Image, clamp: bool) -> Result<Image, SohError> {
        let mut out = Image::new(self.size[0], self.size[1], None)?;
        let (w, h) = (i64::from(tile.width), i64::from(tile.height));
        let from = tile.data.as_chunks::<4>().0;
        let across = out.width as usize;
        for (i, px) in out.data.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (x, y) = (self.at[0] as i64 + (i % across) as i64, self.at[1] as i64 + (i / across) as i64);
            let row = if clamp { y.clamp(0, h - 1) } else { y.rem_euclid(h) };
            *px = from[(row * w + x.rem_euclid(w)) as usize];
        }
        Ok(out)
    }
}

/// The image slot `slot` repeats, and whether it doesn't repeat up and down: its own, or the library texture's as the game loads it, in
/// the colors an image comes in with. None when it can't be read here.
fn tile_of(d: &Design, slot: u8) -> Result<Option<(Image, bool)>, SohError> {
    let s = &d.head.header.slots[usize::from(slot)];
    if let Some(png) = s.image.as_ref().filter(|_| has_image(s)) {
        return Ok(Some((Image::from_png(&png.png.bytes)?, false)));
    }
    let Some(file) = bundled_library_texture(library_texture_rule(s.tex_lib_id).shown_id) else { return Ok(None) };
    let t = library_texture_image(s.tex_lib_id, &file.bytes, None)?;
    let mut img = Image::new(f64::from(t.w), f64::from(t.h), None)?;
    img.data.copy_from_slice(&t.px);
    Ok(Some((stored_image(&img, Depth::Auto, false)?, t.wrap_v == LibraryTextureRuleWrapV::Clamp)))
}

/// Whether a texture can go onto a sheet by being drawn out: which step that is.
fn sheet_step(d: &Design, h: &Held) -> Result<Option<Step>, SohError> {
    let s = &d.head.header.slots[usize::from(h.slot)];
    if !h.whole {
        return Ok(None);
    }
    if !has_image(s) {
        return Ok((h.slot != MATERIAL_SLOT && s.tex_lib_id < LIBRARY_TEXTURE_COUNT).then_some(Step::Library));
    }
    // A bar of shades drawn along the hull would come down to a sliver.
    if !h.repeats() || is_bar(&h.uvs, h.size) {
        return Ok(None);
    }
    // Of more than one texture on the whole slot, `held` has the first.
    Ok(Some(Step::Repeat))
}

// ------------------------------------------------------------------ step 8

/// The size of a picture made smaller by `by`; None for one that is too small for that.
fn smaller([w, h]: Vec2, by: f64) -> Option<[u16; 2]> {
    (w.max(h) / by * 2.0 > LEAST_TO_SHRINK_PX).then(|| [w, h].map(|v| (v / by).round().max(1.0) as u16))
}

fn can_shrink(h: &Held) -> bool {
    !h.repeats() && inside01(&h.uvs) && !matches!(h.texture.source, TextureSource::Stack(_) | TextureSource::Library(_)) && !(h.whole && is_bar(&h.uvs, h.size))
}

/// The library pictures of a texture whose picture goes from `was` to `to`.
fn scaled_pictures(t: &SurfaceTexture, was: Vec2, to: [u16; 2]) -> Option<Arc<Vec<LibraryPicture>>> {
    let by = [0, 1].map(|k| f64::from(to[k]) / was[k]);
    let one = |p: &LibraryPicture| {
        // It lies on a share of the picture, whatever its size.
        if p.sheet.is_some() {
            return p.clone();
        }
        let at = [0, 1].map(|k| ((f64::from(p.at[k]) * by[k]).round() as u16).min(to[k] - 1));
        let laid = p.laid();
        let size = [0, 1].map(|k| ((f64::from(laid[k]) * by[k]).round() as u16).clamp(1, to[k] - at[k]));
        LibraryPicture { at, to: Some(size), ..p.clone() }
    };
    t.pictures.as_ref().map(|l| Arc::new(l.iter().map(one).collect()))
}

// ------------------------------------------------------------------ the offers of a ship

/// The offers of a ship in the ladder's order, the cheapest of each step first, the pictures made smaller by `by`.
fn offers(before: &State, by: f64) -> Result<Vec<Offer>, SohError> {
    let (d, c) = (before.design(), before.companion());
    let palette = &d.head.header.slots;
    let entry = surface_of(d, c)?;
    let (entry, by_slot) = listed(d, c, &entry)?;
    let all = held(d, &entry, &by_slot)?;
    let pinned = |s: u8| entry.pins.contains(&s);
    let by_prop = |h: &Held| h.texture.pictures.is_some() || c.props.as_ref().is_some_and(|p| p.placed.values().any(|x| x.slots.values().any(|s| *s == h.slot)));

    let mut out = vec![];
    for slot in (0..PALETTE_SIZE as u8).filter(|s| pinned(*s)) {
        let (image, faces) = (has_image(&palette[usize::from(slot)]), by_slot[usize::from(slot)].len());
        // Slot 1 with no image is the hull's own, pinned or not; a library texture that faces show needs its slot either way.
        if if slot == MATERIAL_SLOT { image } else { image || faces == 0 } {
            let names = placed_on(&entry, u16::from(slot)).map(|t| t.name.to_string()).collect();
            out.push(Offer { choice: Choice::Unpin(slot), step: Step::Unpin, slot, names, faces, pinned: true, props: false, size: None, was: None, per_ft: None, bytes: 0.0, file_bytes: 0.0 });
        }
    }
    // One no face shows costs nothing at all.
    out.sort_by_key(|o| (o.faces > 0, o.slot));

    let mut sheets = vec![];
    for h in &all {
        let Some(step) = sheet_step(d, h)? else { continue };
        let Some((tile, clamp)) = tile_of(d, h.slot)? else { continue };
        let Some(laid) = laid_out(&h.uvs, [tile.width, tile.height].map(f64::from), clamp) else { continue };
        let png = laid.drawn(&tile, clamp)?.to_png(&PngOptions { depth: Some(Depth::Auto), ..PngOptions::default() })?;
        let had = palette[usize::from(h.slot)].image.as_ref().map_or([0.0; 2], |p| [palette_image_bytes(Some(&p.png.bytes)), p.png.bytes.len() as f64]);
        sheets.push(Offer {
            choice: Choice::Sheet(h.texture.id.clone()),
            step,
            slot: h.slot,
            names: vec![h.texture.name.to_string()],
            faces: h.faces.len(),
            pinned: pinned(h.slot),
            props: by_prop(h),
            size: Some(laid.size),
            was: None,
            per_ft: None,
            bytes: palette_image_bytes(Some(&png)) - had[0],
            file_bytes: png.len() as f64 - had[1],
        });
    }
    sheets.sort_by(|a, b| (a.step != Step::Repeat, a.pinned).cmp(&(b.step != Step::Repeat, b.pinned)).then(a.bytes.total_cmp(&b.bytes)));
    out.extend(sheets);

    // What a pixel is worth here: the middle of what the ship's own pictures have to a foot.
    let mut pictures: Vec<(f64, f64, &Held)> = vec![];
    for h in all.iter().filter(|h| can_shrink(h) && !pinned(h.slot)) {
        let [feet, px] = h.areas();
        if feet > 0.0 {
            pictures.push(((px / feet).sqrt(), feet, h));
        }
    }
    let mut each: Vec<f64> = pictures.iter().map(|p| p.0).collect();
    each.sort_by(f64::total_cmp);
    let middle = each.get(each.len() / 2).copied().unwrap_or(0.0);
    // Those that stay as fine as the others first, then those of which least is seen.
    pictures.sort_by(|a, b| (a.0 / by < middle).cmp(&(b.0 / by < middle)).then(a.1.total_cmp(&b.1)));
    for (per_ft, _, h) in pictures {
        let Some(to) = smaller(h.size, by) else { continue };
        let Some(png) = palette[usize::from(h.slot)].image.as_ref() else { continue };
        let [sw, sh] = png_size(&png.png.bytes)?;
        let less = (h.size[0] * h.size[1] - f64::from(to[0]) * f64::from(to[1])) / (sw * sh);
        out.push(Offer {
            choice: Choice::Shrink(h.texture.id.clone(), to),
            step: Step::Smaller,
            slot: h.slot,
            names: vec![h.texture.name.to_string()],
            faces: h.faces.len(),
            pinned: false,
            props: false,
            size: Some(to.map(f64::from)),
            was: Some(h.size),
            per_ft: Some([per_ft / by, per_ft]),
            bytes: -(palette_image_bytes(Some(&png.png.bytes)) * less).round(),
            file_bytes: -(png.png.bytes.len() as f64 * less).round(),
        });
    }
    Ok(out)
}

/// What the user could still do on this ship, as the end of a refusal: told without trying it, as a refusal may come at each move of a
/// panel. Empty when there is nothing.
pub(crate) fn in_words(now: &State) -> Result<String, SohError> {
    let (d, c) = (now.design(), now.companion());
    let entry = surface_of(d, c)?;
    let (entry, by_slot) = listed(d, c, &entry)?;
    let all = held(d, &entry, &by_slot)?;
    let palette = &d.head.header.slots;
    let mut ways = vec![];
    let pins: Vec<String> = entry.pins.iter().filter(|s| has_image(&palette[usize::from(**s)]) || **s != MATERIAL_SLOT && by_slot[usize::from(**s)].is_empty()).map(u8::to_string).collect();
    if !pins.is_empty() {
        ways.push(format!("unpin {} {}", if pins.len() == 1 { "slot" } else { "slots" }, pins.join(", ")));
    }
    let mut sheets = vec![];
    for h in &all {
        if sheet_step(d, h)?.is_some() && laid_out(&h.uvs, h.size, false).is_some() {
            sheets.push(h.texture.name.to_string());
        }
    }
    if !sheets.is_empty() {
        ways.push(format!("turn {} into {} on a shared sheet", sheets.join(", "), if sheets.len() == 1 { "a picture" } else { "pictures" }));
    }
    let small = all.iter().filter(|h| can_shrink(h) && !entry.pins.contains(&h.slot) && smaller(h.size, 2.0).is_some()).count();
    if small > 0 {
        ways.push(format!("make {} smaller", plural(small as f64, "picture", "pictures")));
    }
    Ok(match &ways[..] {
        [] => String::new(),
        [one] => format!(" You could {one}."),
        [first @ .., last] => format!(" You could {}, or {last}.", first.join(", ")),
    })
}

// ------------------------------------------------------------------ taking them

/// The ship with these offers taken, in one pack. A pin that is off already, or a texture no face shows any more, is nothing to do.
pub fn clear(before: &State, choices: &[Choice]) -> Result<Roomier, SohError> {
    let refuse = |why: String| SohError::new(format!("{WHAT}: {why} Nothing was changed."));
    // A plan made on the tidied ship names the slots as they are after that.
    let moves = !choices.contains(&Choice::Tidy) && choices.iter().any(|c| matches!(c, Choice::Sheet(_) | Choice::Shrink(..)));
    if let Some(l) = named_slots().filter(|_| moves) {
        return Err(refuse(format!("a later edit of the same step names {l} by number, and what makes room here can move what is on it. Make the edits that name slots a step of their own.")));
    }
    let start = Roomier { state: before.clone(), notes: vec![] };
    let mut out = if choices.contains(&Choice::Tidy) { tightest(start)? } else { start };
    let (d, c) = (out.state.design().clone(), out.state.companion().clone());
    let (mut entry, by_slot) = listed(&d, &c, &surface_of(&d, &c)?)?;
    let all = held(&d, &entry, &by_slot)?;
    let find = |id: &Text| -> Result<Option<&Held>, SohError> {
        match all.iter().find(|h| h.texture.id == *id) {
            None if !entry.textures.iter().any(|t| t.id == *id) => Err(refuse(format!("there is no texture {id} any more, so ask for the offers again."))),
            h => Ok(h),
        }
    };
    let mut wanted: Vec<(&Choice, &Held)> = vec![];
    let mut unpinned: Vec<u8> = vec![];
    for choice in choices {
        match choice {
            Choice::Tidy => {}
            Choice::Unpin(s) => unpinned.push(*s),
            Choice::Sheet(id) | Choice::Shrink(id, _) => {
                let Some(h) = find(id)? else { continue };
                if wanted.iter().any(|w| w.1.texture.id == *id) {
                    return Err(refuse(format!("{} is in the list twice.", h.texture.name)));
                }
                if matches!(choice, Choice::Sheet(_)) {
                    unpinned.push(h.slot);
                }
                wanted.push((choice, h));
            }
        }
    }
    unpinned.retain(|s| entry.pins.contains(s));
    unpinned.sort_unstable();
    unpinned.dedup();
    if !unpinned.is_empty() {
        let pins = entry.pins.iter().copied().filter(|s| !unpinned.contains(s)).collect();
        entry = Arc::new(SurfaceEntry { pins: Arc::new(pins), ..(*entry).clone() });
        let l: Vec<String> = unpinned.iter().map(u8::to_string).collect();
        out.notes.push(if l.len() == 1 { format!("Slot {} was unpinned to make room.", l[0]) } else { format!("Slots {} were unpinned to make room.", l.join(", ")) });
    }

    let mut next = number_of(&next_texture_id(&entry, unused(&c)));
    let mut extras: Vec<ExtraTexture> = vec![];
    let mut images: HashMap<u8, Image> = HashMap::new();
    for (choice, h) in wanted {
        let name = &h.texture.name;
        let extra = |texture: SurfaceTexture, is_new: bool, picture: Image, uvs: Vec<Vec<Vec2>>| ExtraTexture { texture, is_new, picture: Some(picture), stored: None, library: None, faces: h.faces.clone(), uvs, tiles: false };
        if let Choice::Shrink(_, to) = choice {
            if entry.pins.contains(&h.slot) {
                return Err(refuse(format!("{name} is in slot {}, which is pinned.", h.slot)));
            }
            if !can_shrink(h) || f64::from(to[0]) > h.size[0] || f64::from(to[1]) > h.size[1] {
                return Err(refuse(format!("{name} can't be made {} x {} px any more, so ask for the offers again.", to[0], to[1])));
            }
            let whole = match images.entry(h.slot) {
                std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
                std::collections::hash_map::Entry::Vacant(e) => {
                    let png = d.head.header.slots[usize::from(h.slot)].image.as_ref().ok_or_else(|| SohError::arg("a picture of a slot that holds no image"))?;
                    e.insert(Image::from_png(&png.png.bytes)?)
                }
            };
            let was = piece_of(whole, h.texture.place.and_then(|p| p.rect).map(|r| r.map(f64::from)).as_ref())?;
            let fine = resized(&was, f64::from(to[0]), f64::from(to[1]))?;
            let picture = stored_image(&fine, h.texture.depth, h.texture.dither)?;
            let mut t = SurfaceTexture { pictures: scaled_pictures(&h.texture, h.size, *to), crop: None, source_hash: None, ..h.texture.clone() };
            // Its file is the large picture still, and would bring that back. The file stays where it is; the texture gets one of its own.
            let mut unsaved = entry.unsaved.clone();
            if matches!(t.source, TextureSource::File { .. }) {
                let file = Text::from(relaid(&entry, &t, None));
                let mut l = entry.unsaved.as_deref().cloned().unwrap_or_default();
                l.insert(file.clone(), Arc::from(to_base64(&fine.to_png(&PngOptions { depth: Some(Depth::ThirtyTwo), ..PngOptions::default() })?)));
                unsaved = Some(Arc::new(l));
                t = SurfaceTexture { source: TextureSource::File { file, original: None }, no_source: false, ..t };
            }
            let textures = entry.textures.iter().map(|x| if x.id == t.id { t.clone() } else { x.clone() }).collect();
            entry = Arc::new(SurfaceEntry { textures: Arc::new(textures), unsaved, ..(*entry).clone() });
            out.notes.push(format!("{name} was made smaller to make room: {} x {} px, from {} x {}.", to[0], to[1], h.size[0], h.size[1]));
            extras.push(extra(t, false, picture, h.uvs.clone()));
            continue;
        }
        let library = d.head.header.slots[usize::from(h.slot)].tex_lib_id;
        let step = sheet_step(&d, h)?.ok_or_else(|| refuse(format!("{name} doesn't repeat any more, so ask for the offers again.")))?;
        let (tile, clamp) = tile_of(&d, h.slot)?.ok_or_else(|| refuse(format!("the game's picture of {name} can't be read here.")))?;
        let laid = laid_out(&h.uvs, [tile.width, tile.height].map(f64::from), clamp).ok_or_else(|| refuse(format!("the faces of {name} show more of it than one image of {IMAGE_WRITE_LIMIT_PX} x {IMAGE_WRITE_LIMIT_PX} px holds.")))?;
        // Pixels of the game's own go on with its notice (companion/game_textures.rs).
        let made_from = if step == Step::Library { Some(Arc::new(vec![library_texture_rule(library).shown_id])) } else { h.texture.game.clone() };
        // The texture itself stays in the list, to be used again; what its faces show is a picture of its own now.
        let off = let_go(&d, &c, &entry, h.slot, None)?.ok_or_else(|| refuse(format!("the layers of {name} can't be drawn, so the image in slot {} is all there is of it.", h.slot)))?;
        entry = off.entry.clone();
        let t = SurfaceTexture {
            id: Text::from(format!("tex-{next}")),
            name: name.clone(),
            source: TextureSource::Slot(u16::from(h.slot)),
            depth: Depth::Auto,
            dither: false,
            repeats: false,
            place: None,
            crop: None,
            source_hash: None,
            pictures: None,
            from: None, trim: None, game: made_from.clone(),
            no_source: false,
            extra: None,
        };
        next += 1.0;
        let whose = if step == Step::Library { "the game's texture " } else { "" };
        out.notes.push(format!("What faces show of {whose}{name} is a picture of {} x {} px on a shared sheet now, to free slot {}. The texture is still in the list.", laid.size[0], laid.size[1], h.slot));
        out.notes.extend(off.notes());
        extras.push(extra(t, true, laid.drawn(&tile, clamp)?, laid.uvs));
    }

    let with_list = with_entry(&c, &entry);
    if extras.is_empty() {
        out.state = out.state.with(d, if unpinned.is_empty() { c } else { with_list });
        return Ok(out);
    }
    let placing = Placing { crops: true, ..Placing::default() };
    let p = pack_for(&d, &with_list, &SurfaceSources::new(), &PackOptions::default(), &extras, Some(&placing)).map_err(|e| SohError { message: format!("{WHAT}: {}", e.message), ..e })?;
    out.notes.extend(p.plan.notes);
    out.state = out.state.with(p.design, with_entry(&with_list, &p.entry));
    Ok(out)
}

/// clearSlots(offers): makes room on the palette by the offers named (`roomOffers` gives them), in front of the edits that need it.
#[derive(Clone)]
pub struct ClearSlots {
    pub choices: Vec<Choice>,
}

impl Op for ClearSlots {
    fn label(&self) -> String {
        "Make room on the palette".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let r = clear(before, &self.choices)?;
        let told = r.told(before);
        let (design, now) = (r.state.design().clone(), r.state.companion().clone());
        // Only these are its own: the runner did the rest.
        // Its rooms where default floors and ceilings gave their slots back (interior/lent.rs).
        let rooms = Some(now.rooms.clone()).filter(|_| r.state.companion().rooms.as_ref().map(Arc::as_ptr) != before.companion().rooms.as_ref().map(Arc::as_ptr));
        Ok(Made::new(design, told).recording(move |c, _| Ok(Arc::new(Companion { surface: now.surface.clone(), props: now.props.clone(), rooms: rooms.unwrap_or_else(|| c.rooms.clone()), ..(*c).clone() }))))
    }
}

// ------------------------------------------------------------------ a plan of the palette

/// planPalette for a ship whose companion is known: the plan as asked, and where it is refused for want of slots, on the ship after
/// the silent steps. The second is whether it was: then `clearSlots(["tidy"])` goes before the plan's edits.
pub fn plan_with_room(before: &State, requests: &[TextureRequest], opts: &PlanOptions) -> Result<(PalettePlan, bool), SohError> {
    let plan = |d: &Arc<Design>| plan_palette(d, requests, opts, None, &PlanInternals::default());
    let refused = match plan(before.design()) {
        Err(e) if e.no_room.is_some() => e,
        r => return r.map(|p| (p, false)),
    };
    let now = tightest(Roomier { state: before.clone(), notes: vec![] })?.state;
    if Arc::ptr_eq(now.design(), before.design()) {
        return Err(SohError { message: format!("{}{}", refused.message, in_words(before)?), ..refused });
    }
    // The requests' faces have their UVs laid for the new images already; a pack took them for UVs on what the slots held.
    let sel: Vec<UvSelection> = requests.iter().flat_map(|r| &r.faces).map(selection).collect();
    let mut laid = vec![];
    for m in resolve_selection(before.design(), &sel, WHAT)? {
        for face in m.picked.iter().copied() {
            let uvs = uvs_of(&FaceAt { part: m.part, state: m.state, face, f: MeshFace { mesh: m.faces.clone(), face } });
            laid.push(PlannedEdit::SetUvs { face: FaceRef { part: m.part, state: m.state, face }, uvs });
        }
    }
    let ready = apply_planned_edits(now.design(), &laid)?;
    let mut p = plan(&ready).map_err(|e| SohError { message: format!("{}{}", e.message, in_words(before).unwrap_or_default()), ..e })?;
    p.edits.splice(0..0, laid);
    p.notes.push("The slots were short, so the palette is tidied first: images no face shows let go, the slots of default floors and ceilings given back, equal ones merged, and pictures packed onto shared sheets.".to_owned());
    Ok((p, true))
}

// ------------------------------------------------------------------ what some edits need

/// What can make room for edits that were refused for want of slots.
pub struct RoomOffers {
    /// The slots that are missing, as the refusal has it, and its words.
    pub short: usize,
    pub refused: String,
    pub offers: Vec<Offer>,
    /// The cheapest that are enough, among `offers`; None when all of them aren't.
    pub enough: Option<Vec<Choice>>,
    /// Where none are enough: the slots each step would free by itself.
    pub gives: Vec<(Step, usize)>,
    /// The bytes the notice of the game's license adds to the file, once, when any of the library's textures is taken.
    pub notice: f64,
}

/// What can make room for `edits` on this ship; None when they go through, or are refused for another reason.
pub fn room_offers(before: &State, edits: &[Edit]) -> Result<Option<RoomOffers>, SohError> {
    let tried = |l: &[Choice]| {
        let first = (!l.is_empty()).then(|| Edit::internal(Arc::new(ClearSlots { choices: l.to_vec() })));
        run_list(&first.into_iter().chain(edits.iter().cloned()).collect::<Vec<_>>(), before, &mut Cx::default())
    };
    let Err(e) = tried(&[]) else { return Ok(None) };
    let Some(short) = e.no_room else { return Ok(None) };
    let refused = e.edit.map_or(e.message, |x| x.reason);
    let ok = |l: &[Choice]| tried(l).is_ok();
    let of = |l: &[Offer], step: Step| -> Vec<Choice> { l.iter().filter(|o| o.step == step).map(|o| o.choice.clone()).collect() };
    let halves = offers(before, 2.0)?;
    let library = |o: &Offer| (o.step == Step::Library).then(|| before.design().head.header.slots[usize::from(o.slot)].tex_lib_id);
    let notice = notice_bytes(before.companion(), &halves.iter().filter_map(library).collect::<Vec<_>>())?;

    let mut base: Vec<Choice> = vec![];
    for step in [Step::Unpin, Step::Repeat, Step::Library, Step::Smaller] {
        if let Some(enough) = first_enough(&base, &of(&halves, step), &ok) {
            return Ok(Some(RoomOffers { short, refused, offers: halves, enough: Some(enough), gives: vec![], notice }));
        }
        if step != Step::Smaller {
            base.extend(of(&halves, step));
        }
    }
    let quarters = offers(before, 4.0)?;
    let enough = first_enough(&base, &of(&quarters, Step::Smaller), &ok);
    let mut gives = vec![];
    if enough.is_none() {
        let room = |l: &[Choice]| -> Result<usize, SohError> { free_slots(&tightest(clear(before, l)?)?.state) };
        let now = room(&[])?;
        for step in [Step::Unpin, Step::Repeat, Step::Library, Step::Smaller] {
            let all = of(&quarters, step);
            if !all.is_empty() {
                gives.push((step, room(&all).unwrap_or(now).saturating_sub(now)));
            }
        }
    }
    Ok(Some(RoomOffers { short, refused, offers: quarters, enough, gives, notice }))
}

/// `base` and as many of `more` as are enough, less what turns out not to be needed; None when all of them aren't, or there are none.
fn first_enough(base: &[Choice], more: &[Choice], ok: &dyn Fn(&[Choice]) -> bool) -> Option<Vec<Choice>> {
    let with = |n: usize| -> Vec<Choice> { base.iter().chain(&more[..n]).cloned().collect() };
    if more.is_empty() || !ok(&with(more.len())) {
        return None;
    }
    // `few` aren't enough, `many` are.
    let (mut few, mut many) = (0, more.len());
    while many - few > 1 {
        let mid = few.midpoint(many);
        if ok(&with(mid)) { many = mid } else { few = mid }
    }
    let new = &more[..many];
    if base.is_empty() {
        return Some(without_idle(new.to_vec(), many - 1, ok));
    }
    // Often the steps before gave nothing.
    let all = if ok(new) { new.to_vec() } else { with(many) };
    let tried = all.len() - 1;
    Some(without_idle(all, tried, ok))
}

/// `all`, which is enough, without those among its first `n` that it is enough without: the last ones, which cost most, first. Each is
/// a try of the edits, so a long list is left as it is.
fn without_idle(mut all: Vec<Choice>, n: usize, ok: &dyn Fn(&[Choice]) -> bool) -> Vec<Choice> {
    const MOST: usize = 8;
    if n > MOST {
        return all;
    }
    for i in (0..n).rev() {
        let gone = all.remove(i);
        if !ok(&all) {
            all.insert(i, gone);
        }
    }
    all
}

fn texts(l: &[String]) -> Value {
    Value::List(l.iter().map(|s| text(&**s)).collect())
}

/// The slots a new image could take.
fn free_slots(s: &State) -> Result<usize, SohError> {
    let entry = surface_of(s.design(), s.companion())?;
    let by_slot = faces_by_slot(s.design(), WHAT)?;
    let free = |i: &usize| by_slot[*i].is_empty() && !has_image(&s.design().head.header.slots[*i]) && !entry.pins.iter().any(|p| usize::from(*p) == *i);
    Ok((0..PALETTE_SIZE).filter(free).count())
}

impl RoomOffers {
    /// As the hosts get it (src/api/types/texture/room-offers.ts).
    pub fn value(&self) -> Value {
        let two = |x: Option<[f64; 2]>| x.map_or(Value::Undef, |x| nums(&x));
        let one = |o: &Offer| {
            object([
                ("name", text(o.choice.name())),
                ("step", text(o.step.name())),
                ("slot", num(o.slot)),
                ("textures", texts(&o.names)),
                ("faces", num(o.faces as f64)),
                ("pinned", Value::Bool(o.pinned)),
                ("props", Value::Bool(o.props)),
                ("size", two(o.size)),
                ("was", two(o.was)),
                ("perFt", two(o.per_ft)),
                ("bytes", num(o.bytes)),
                ("fileBytes", num(o.file_bytes)),
            ])
        };
        let enough = self.enough.as_ref().map_or(Value::Null, |l| texts(&l.iter().map(Choice::name).collect::<Vec<_>>()));
        let gives = self.gives.iter().map(|(s, n)| object([("step", text(s.name())), ("slots", num(*n as f64))])).collect();
        object([("short", num(self.short as f64)), ("refused", text(&*self.refused)), ("offers", Value::List(self.offers.iter().map(one).collect())), ("enough", enough), ("gives", Value::List(gives)), ("notice", num(self.notice))])
    }
}
