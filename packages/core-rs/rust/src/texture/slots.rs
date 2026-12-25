// SPDX-License-Identifier: MIT
//! The palette's slots by hand: move, merge, free and pin a slot, replace a texture's image, and the palette report. Each
//! edit moves every face of every state with its slot (a state part that doesn't decode is refused, naming it, with nothing
//! changed), and keeps the texture list in step. Slot 1 keeps the game's rule: with no image it shows the hull material and
//! ignores its library id (OpenShoresMain@1c4a45c src/lib/designer/spacecraft/appearance/auscpalettedlg.cpp:313-324), so a
//! library texture never goes there. A freed slot holds the game's default library texture for its number, what
//! AuDesignTex::RepairPalette gives a slot left invalid (OpenShoresMain@1c4a45c src/lib/data/designs/audesign.cpp:61-79).
//! No file is read; a host passes the source images it read (`sources`).

use crate::checks::blueprint_v2::{compressed_size_check, CompressedSizeCheck, CompressedSizeOptions};
use crate::checks::data::MAX_MEMORY_BYTES;
use crate::checks::memory::{palette_image_bytes, png_q_image_depth};
use crate::companion::index::reference_file_problem;
use crate::companion::surface::{next_texture_id, surface_of, tiled_slots};
use crate::companion::surface_trim::trim_on;
use crate::companion::surface_paint::{layer_file_taken, stack_at, with_stack};
use crate::companion::{Companion, CompanionKey, Depth, SurfaceEntry, SurfaceTexture, Text, TexturePlace, TextureSource};
use crate::format::design::Design;
use crate::format::errors::{guarded, SohError};
use crate::format::header::{with_header, Header, Slot, Stored as StoredPng, IMAGE_WRITE_LIMIT_PX, LIBRARY_TEXTURE_COUNT, PALETTE_SIZE};
use crate::build::body::cutters::looks_on_slots;
use crate::format::new_design::SC_DEFAULT_PALETTE;
use crate::given::plural;
use crate::interior::lent::{kept_of, lent_slots};
use crate::js::json::string_value;
use crate::js::jsnum::{js_max, js_min, js_round, to_fixed, to_js_string};
use crate::js::map::{JsMap, JsSet};
use crate::model::args::{field, is_int, quoted, units_of, FromValue};
use crate::model::change::ChangeEvent;
use crate::model::edit::{Cx, Made, Op, State};
use crate::planned::Makers;
use crate::texture::atlas_sheet::option_depth;
use crate::texture::auto_density::thousands;
use crate::build::pictures::same_pixels;
use crate::texture::image::{png_size, resize_to_limit, Image, PngOptions};
use crate::texture::image_size::{aspect_of, shown_size};
use crate::texture::make_room::{let_go, TakenOff};
use crate::texture::pack_islands::{option_sources, recording_entry, safe_memory, uvs_of};
use crate::texture::paint::flatten::stack_trouble;
use crate::texture::paint::fresh::fresh_stack;
use crate::texture::paint::reduce::{reduce_stack, same_image, ReduceStackO, Stored};
use crate::texture::paint::stamp::mark_committed;
use crate::texture::planner::{apply_planned_edits, plan_palette, PalettePlan, PlanInternals, PlanOptions, PlanOptionsColorErrorLimit, PlannedSlotKind, TextureRequest, TextureRequestFace, TextureRequestImage};
use crate::texture::preview::{preview_image, stored_image, ImagePreview, PreviewImageOpts, PreviewImageSrc};
use crate::texture::sheets::trim_use::{area_of_faces, on_ships, strips_and_pieces};
use crate::texture::source_crop::{cut, is_cropped, part_at, recorded_part, repacked, whole_part, with_part, Part, RepackedPlaces};
use crate::texture::surface_state::{
    faces_by_slot, gutter_box, has_image, in_rect, lost_note, picture_of, piece_of, place_is_stale, placed, slot_use, stored_stacks, unseen_on, write_faces, FaceAt, PictureFrom, PlacedPlaces, StoredStack,
    StoredStacksPlaces, StoredStacksResult, SurfaceSources, with_entry, WriteFacesChange,
};
use crate::texture::uv_edits::{moved_pins, LaidFace};
use crate::vec3::Vec2;
use crate::wire::Value;
use std::sync::Arc;

/// The slot of a number a caller gave, or a refusal in these words.
fn slot_of(n: f64, refusal: &str) -> Result<u8, SohError> {
    is_int(Some(&Value::Num(n)), 0.0, PALETTE_SIZE as f64 - 1.0).map(|s| s as u8).ok_or_else(|| SohError::new(format!("{refusal} 0 to {}", PALETTE_SIZE - 1)))
}

fn numbered(n: f64, what: &str) -> Result<u8, SohError> {
    slot_of(n, &format!("{what}: slots are numbered"))
}

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.add("moveSlot", |a, _| Ok(Arc::new(MoveSlot { from: numbered(a.number(0)?, "moveSlot")?, to: numbered(a.number(1)?, "moveSlot")? })));
    makers.add("mergeSlots", |a, _| {
        let (from, into) = (numbered(a.number(0)?, MERGE)?, numbered(a.number(1)?, MERGE)?);
        if from == into {
            return Err(SohError::new(format!("{MERGE}: merge two different slots")));
        }
        Ok(Arc::new(MergeSlots { from, into, opts: a.typed_or_default(2, "opts")? }))
    });
    makers.add("freeSlot", |a, _| Ok(Arc::new(FreeSlot { slot: numbered(a.number(0)?, "freeSlot")?, opts: a.typed_or_default(1, "opts")? })));
    makers.add("pinSlot", |a, _| {
        let slot = numbered(a.number(0)?, "pinSlot")?;
        let Some(Value::Bool(on)) = a.value(1)? else { return Err(SohError::new("pinSlot: on is true (pin) or false (unpin)")) };
        Ok(Arc::new(PinSlot { slot, on }))
    });
    makers.add("replaceTextureImage", |a, _| {
        let Some(Value::Bytes(png)) = a.value(1)? else { return Err(SohError::new(format!("{REPLACE}: png is the image's PNG bytes"))) };
        let opts = a.typed_or_default(2, "opts")?;
        Ok(Arc::new(ReplaceTextureImage { target: a.typed(0, "target")?, png: png.to_vec(), opts }))
    });
}

const MERGE: &str = "mergeSlots";
const REPLACE: &str = "replaceTextureImage";

/// The slot that shows the hull material when it holds no image.
pub const MATERIAL_SLOT: u8 = 1;

/// The game's default for a freed slot: the spacecraft palette's library texture for its number, and no image.
pub fn freed_slot(slot: u8) -> Slot {
    Slot { tex_lib_id: SC_DEFAULT_PALETTE[usize::from(slot)], image: None, name: None }
}

/// The PNG a slot holds.
fn png_of(s: &Slot) -> Option<&[u8]> {
    s.image.as_ref().filter(|_| has_image(s)).map(|i| &i.png.bytes[..])
}

fn slot_at(d: &Design, slot: u8) -> &Slot {
    &d.head.header.slots[usize::from(slot)]
}

/// The design with other palette slots.
pub(crate) fn with_slots(d: &Design, change: impl FnOnce(&mut [Slot; PALETTE_SIZE])) -> Result<Arc<Design>, SohError> {
    let mut h: Header = (*d.head.header).clone();
    change(&mut h.slots);
    with_header(d, h)
}

/// The textures of a list placed on `slot`.
fn on_slot(entry: &SurfaceEntry, slot: u8) -> impl Iterator<Item = &SurfaceTexture> {
    entry.textures.iter().filter(move |t| t.place.as_ref().is_some_and(|p| p.slot == u16::from(slot)))
}

fn rect_of(t: &SurfaceTexture) -> Option<[f64; 4]> {
    t.place.as_ref()?.rect.map(|r| r.map(f64::from))
}

/// "Plates (tex-3)".
fn named_with_id(t: &SurfaceTexture) -> String {
    format!("{} ({})", t.name, t.id)
}

fn joined<'a>(ts: impl IntoIterator<Item = &'a SurfaceTexture>, by: &str) -> String {
    ts.into_iter().map(named_with_id).collect::<Vec<_>>().join(by)
}

/// `entry` with these textures placed nowhere.
fn unplaced(entry: &Arc<SurfaceEntry>, ids: impl Iterator<Item = Text>) -> Arc<SurfaceEntry> {
    let places: JsMap<String, Option<PlacedPlaces>> = ids.map(|id| (id.to_string(), None)).collect();
    placed(entry, &places, None)
}

/// The list once the image of `slot` has gone: nothing whose only picture that is goes with it (make_room.rs). Refused where layers
/// that can't be drawn can't give the picture back, as then the sheet here is the only one there is.
pub(crate) fn image_gone(what: &str, d: &Arc<Design>, c: &Companion, entry: &Arc<SurfaceEntry>, slot: u8, sources: Option<&SurfaceSources>) -> Result<TakenOff, SohError> {
    if let Some(off) = let_go(d, c, entry, slot, sources)? {
        return Ok(off);
    }
    let trouble = |t: &SurfaceTexture| if let TextureSource::Stack(id) = &t.source { stack_trouble(entry, &id.to_string()) } else { None };
    let only: Vec<&SurfaceTexture> = on_slot(entry, slot).filter(|t| trouble(t).is_some()).collect();
    let why = only.first().and_then(|t| trouble(t)).unwrap_or_default();
    Err(SohError::new(format!("{what}: the image in slot {slot} is the only picture of {} that can be shown, as {why}. Nothing was changed.", joined(only, ", "))))
}

type Places = JsMap<String, Option<RepackedPlaces>>;

// ------------------------------------------------------------------ the report

/// The palette as the Surface workspace shows it: each texture, each slot, and the costs.
#[derive(Clone)]
pub struct PaletteReport {
    /// kindDiffers: the stored list keeps it a Picture, but its faces run past its edge, so the game tiles it (the kind a derived list gives, tiledSlots).
    pub textures: Vec<PaletteReportTexture>,
    pub slots: Vec<PaletteReportSlot>,
    /// Slots faces use, without those lent to default floors and ceilings.
    pub used: usize,
    /// The whole design's memory (memoryBreakdown's total) against the 120,000,000-byte limit.
    pub memory: PaletteReportMemory,
    /// The compressed-size check as an edit makes it (compressedSizeCheck with exact: false), or null when the design can't be written.
    pub compressed: Option<CompressedSizeCheck>,
}

#[derive(Clone)]
pub struct PaletteReportTexture {
    pub id: Text,
    pub name: Text,
    pub kind: PaletteReportTextureKind,
    pub repeats: bool,
    pub place: Option<TexturePlace>,
    pub faces: usize,
    /// In square feet, a door's faces once, as it stands closed.
    pub area: f64,
    /// The strips and pieces it has as a trim sheet or as a picture with pieces, by trimUse's rules. `found`: from its faces, not from the notes.
    pub strips: usize,
    pub pieces: usize,
    pub found: bool,
    pub bytes: f64,
    pub no_source: bool,
    pub kind_differs: bool,
}

named! {
    /// The palette as the Surface workspace shows it: each texture, each slot, and the costs.
    pub enum PaletteReportTextureKind {
        Image = "image",
        Library = "library",
        Material = "material",
    }
}

#[derive(Clone)]
pub struct PaletteReportSlot {
    pub slot: u8,
    pub pinned: bool,
    pub holds: PaletteReportSlotHolds,
    pub ids: Vec<Text>,
    pub size: Option<Vec2>,
    pub depth: Option<f64>,
    pub faces: usize,
    pub bytes: f64,
    /// Only default floors and ceilings show it, which give it back when a texture needs it.
    pub lent: bool,
}

named! {
    /// The palette as the Surface workspace shows it: each texture, each slot, and the costs.
    pub enum PaletteReportSlotHolds {
        Texture = "texture",
        Sheet = "sheet",
        Library = "library",
        Material = "material",
        Free = "free",
    }
}

#[derive(Clone)]
pub struct PaletteReportMemory {
    pub bytes: f64,
    pub limit: f64,
    pub share: f64,
}

/// paletteReport(d, c): the texture list (surface_of) with each texture's kind, place, faces and bytes, each slot with
/// what it holds, its faces and costs (a slot no face uses holds 'free', whatever is stored there), how many slots faces
/// use, and the whole design's memory and compressed size.
pub fn palette_report(d: &Arc<Design>, c: &Arc<Companion>) -> Result<PaletteReport, SohError> {
    let entry = surface_of(d, c)?;
    let palette = &d.head.header.slots;
    let by_slot = guarded(|| faces_by_slot(d, "paletteReport").map(Some), None)?;
    let counts: Vec<usize> = match (slot_use(d)?, &by_slot) {
        (Some(n), _) => n.into_iter().map(|n| n as usize).collect(),
        (None, Some(s)) => s.iter().map(Vec::len).collect(),
        _ => vec![0; PALETTE_SIZE],
    };
    // A derived list takes its kinds from the faces, so only a stored one can disagree.
    let tiled = c.surface.as_ref().map(|_| tiled_slots(d));
    // Those on a ship, by slot: what covers it, and what strips are found from.
    let covering: Vec<Vec<FaceAt>> = by_slot.iter().flatten().zip(0u16..).map(|(l, slot)| on_ships(d, slot, l)).collect();
    let mut textures = vec![];
    for t in entry.textures.iter() {
        let library = matches!(t.source, TextureSource::Library(_));
        // A place the slot contradicts isn't reported: the texture shows as placed nowhere.
        let place = t.place.as_ref().filter(|_| !place_is_stale(t, palette));
        let slot = place.map(|p| p.slot as usize);
        let s = slot.map(|s| &palette[s]);
        let kind = match s {
            _ if library => PaletteReportTextureKind::Library,
            Some(s) if !has_image(s) => if slot == Some(usize::from(MATERIAL_SLOT)) { PaletteReportTextureKind::Material } else { PaletteReportTextureKind::Library },
            _ => PaletteReportTextureKind::Image,
        };
        let (mut faces, mut bytes) = (0, 0.0);
        if let (Some(slot), Some(s)) = (slot, s) {
            let png = png_of(s);
            bytes = png.map_or(0.0, |p| palette_image_bytes(Some(p)));
            faces = counts[slot];
            if let (Some(r), Some(png)) = (rect_of(t), png) {
                let [sw, sh] = png_size(png)?;
                faces = by_slot.as_ref().map_or(0, |b| b[slot].iter().filter(|x| in_rect(x, &r, sw, sh)).count());
                bytes = js_round((bytes * (r[2] * r[3])) / (sw * sh));
            }
        }
        let kind_differs = !t.repeats && kind == PaletteReportTextureKind::Image && place.is_some_and(|p| p.rect.is_none() && tiled.as_ref().is_some_and(|t| t.has(&(p.slot as u8))));
        let covering = slot.and_then(|s| covering.get(s)).map_or(&[][..], |l| l);
        let area = match (place.and_then(|_| rect_of(t)), s.and_then(png_of)) {
            (Some(r), Some(png)) => {
                let [sw, sh] = png_size(png)?;
                area_of_faces(d, covering.iter().filter(|x| in_rect(x, &r, sw, sh)))
            }
            _ => area_of_faces(d, covering),
        };
        let (strips, pieces, found) = strips_and_pieces(d, &entry, t, covering);
        textures.push(PaletteReportTexture { id: t.id.clone(), name: t.name.clone(), kind, repeats: t.repeats, place: place.cloned(), faces, area, strips, pieces, found, bytes, no_source: t.no_source, kind_differs });
    }
    let lent = lent_slots(d, c)?;
    let mut slots = vec![];
    for (slot, s) in (0u8..).zip(palette) {
        let ts: Vec<&SurfaceTexture> = on_slot(&entry, slot).filter(|t| !place_is_stale(t, palette)).collect();
        let png = png_of(s);
        let faces = counts[usize::from(slot)];
        let holds = match png {
            _ if faces == 0 => PaletteReportSlotHolds::Free,
            None if slot == MATERIAL_SLOT => PaletteReportSlotHolds::Material,
            None => PaletteReportSlotHolds::Library,
            Some(_) if ts.len() > 1 || ts.iter().any(|t| rect_of(t).is_some()) => PaletteReportSlotHolds::Sheet,
            Some(_) => PaletteReportSlotHolds::Texture,
        };
        let depth = png.map(png_q_image_depth).map(|q| if q == 1.0 || q == 8.0 { q } else { 32.0 });
        let ids = ts.iter().map(|t| t.id.clone()).collect();
        slots.push(PaletteReportSlot { slot, pinned: entry.pins.contains(&slot), holds, ids, size: png.map(png_size).transpose()?, depth, faces, bytes: png.map_or(0.0, |p| palette_image_bytes(Some(p))), lent: lent.iter().any(|l| l.slot == slot) });
    }
    let bytes = safe_memory(d)?.unwrap_or_else(|| slots.iter().fold(0.0, |a, s| a + s.bytes));
    let quick = CompressedSizeOptions { rule: None, zlib: None, exact: Some(false) };
    let compressed = guarded(|| compressed_size_check(d, &quick).map(Some), None)?;
    Ok(PaletteReport { textures, slots, used: kept_of(&counts, &lent), memory: PaletteReportMemory { bytes, limit: MAX_MEMORY_BYTES, share: bytes / MAX_MEMORY_BYTES }, compressed })
}

// ------------------------------------------------------------------ moveSlot

/// `made`, recording the texture list, and the looks that bodies keep on the slots where `to` says that their pictures are now.
fn with_looks<'a>(made: Made<'a>, entry: Option<Arc<SurfaceEntry>>, to: impl Fn(u8) -> Option<u8> + 'a) -> Made<'a> {
    made.recording(move |c, _| looks_on_slots(&entry.map_or_else(|| c.clone(), |e| with_entry(&c, &e)), to))
}

/// The design with the faces listed by slot moved to other slots, every state's.
fn remapped(d: &Arc<Design>, by_slot: &[Vec<FaceAt>], map: &[(u8, u8)]) -> Result<Arc<Design>, SohError> {
    let changes: Vec<WriteFacesChange> = map.iter().flat_map(|(from, to)| by_slot[usize::from(*from)].iter().map(|at| WriteFacesChange { at: at.clone(), slot: Some(*to), uvs: None })).collect();
    write_faces(d, &changes)
}

/// moveSlot(from, to): what slot `from` holds and the faces on it go to slot `to`, and what `to` held, with its faces,
/// to `from` (a swap; a slot no face uses simply takes `from`'s place). Pins follow their content. Slot 1's rule holds:
/// a library texture (no image) whose faces would land on slot 1 is refused, as is moving faces off slot 1 that show the
/// hull material there; an image moved out leaves slot 1 with no image, so the material shows again.
#[derive(Clone)]
pub struct MoveSlot {
    pub from: u8,
    pub to: u8,
}

impl Op for MoveSlot {
    fn label(&self) -> String {
        format!("Move slot {} to {}", self.from, self.to)
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let (what, from, to) = ("moveSlot", self.from, self.to);
        let (d, c) = (before.design(), before.companion());
        if from == to {
            return Ok(Made::new(d.clone(), ChangeEvent::unknown()));
        }
        let by_slot = faces_by_slot(d, what)?;
        let count = |s: u8| by_slot[usize::from(s)].len();
        let faces = |n: usize| plural(n as f64, "face", "faces");
        // What goes into slot 1, and what leaves it.
        if from == MATERIAL_SLOT || to == MATERIAL_SLOT {
            let other = if from == MATERIAL_SLOT { to } else { from };
            if !has_image(slot_at(d, other)) && count(other) > 0 {
                return Err(SohError::new(format!("{what}: slot 1 shows the hull material whenever it holds no image, so the library texture of slot {other} can't go there (its {} would show the hull material instead). Nothing was changed.", faces(count(other)))));
            }
            if !has_image(slot_at(d, MATERIAL_SLOT)) && count(MATERIAL_SLOT) > 0 {
                return Err(SohError::new(format!("{what}: the {} on slot 1 show the hull material, which only slot 1 shows with no image, so they can't move to slot {other}. Nothing was changed.", faces(count(MATERIAL_SLOT)))));
            }
        }
        let (mut a, mut b) = (slot_at(d, from).clone(), slot_at(d, to).clone());
        // An image no face uses would linger unseen on slot 1, and faces put on slot 1 later would show it instead of the hull
        // material; so slot 1 is left with no image then. The slot whose unused image it was cleared of loses its textures.
        let mut dropped = None;
        for (s, entering, was) in [(to, &mut a, from), (from, &mut b, to)] {
            if s == MATERIAL_SLOT && has_image(entering) && count(was) == 0 {
                *entering = freed_slot(MATERIAL_SLOT);
                dropped = Some(was);
            }
        }
        // The list follows: a texture placed on the image slot 1 drops loses its place, and keeps its picture.
        let kept = dropped.map(|was| image_gone(what, d, c, &surface_of(d, c)?, was, None)).transpose()?;
        let swapped = count(to) > 0 || has_image(slot_at(d, to));
        let design = remapped(d, &by_slot, &[(from, to), (to, from)])?;
        let design = with_slots(&design, |s| {
            s[usize::from(to)] = a;
            s[usize::from(from)] = b;
        })?;
        let and = if swapped { format!(", and slot {to} is now slot {from}") } else { String::new() };
        let note = format!("Slot {from} is now slot {to}{and}; {} followed.", faces(count(from) + count(to)));
        let notes = std::iter::once(note).chain(kept.iter().flat_map(TakenOff::notes)).collect::<Vec<_>>();
        let entry = kept.map(|k| k.entry).or_else(|| c.surface.clone()).map(|was| {
            let moved = |s: u16| if s == u16::from(from) { u16::from(to) } else if s == u16::from(to) { u16::from(from) } else { s };
            let mut textures = (*was.textures).clone();
            for t in &mut textures {
                if let Some(p) = &mut t.place {
                    p.slot = moved(p.slot);
                }
                if let TextureSource::Slot(s) = &mut t.source {
                    *s = moved(*s);
                }
            }
            // A pin follows what it pinned.
            let mut pins: Vec<u8> = was.pins.iter().map(|p| moved(u16::from(*p)) as u8).collect();
            pins.sort_unstable();
            pins.dedup();
            Arc::new(SurfaceEntry { textures: Arc::new(textures), pins: Arc::new(pins), ..(*was).clone() })
        });
        Ok(with_looks(Made::new(design, ChangeEvent::unknown().with_notes(notes)), entry, move |s| Some(if s == from { to } else if s == to { from } else { s })))
    }
}

// ------------------------------------------------------------------ mergeSlots

/// Whether the faces' UVs leave 0-1: the image repeats across them.
fn repeats_on(faces: &[FaceAt]) -> bool {
    faces.iter().flat_map(|x| uvs_of(&x.f)).flatten().flatten().any(|v| !(-1e-4..=1.0 + 1e-4).contains(&v) && !v.is_nan())
}

/// UVs on a piece of a sheet of sw x sh px taken to the piece's own 0-1, as changes to write.
fn onto_piece(faces: &[FaceAt], [px, py, pw, ph]: [f64; 4], [sw, sh]: Vec2) -> Vec<WriteFacesChange> {
    let own = |v: Vec2| [(v[0] * sw - px) / pw, 1.0 - ((1.0 - v[1]) * sh - py) / ph];
    faces.iter().map(|at| WriteFacesChange { at: at.clone(), slot: None, uvs: Some(uvs_of(&at.f).flatten().map(own).collect()) }).collect()
}

/// A piece of a sheet to make: its texture, whether the list has it, its faces.
struct Piece {
    t: SurfaceTexture,
    is_new: bool,
    faces: Vec<FaceAt>,
}

/// The pieces a slot's faces use, for a sheet: each texture with a rect and the faces inside it (their UVs as they lie
/// on the piece, 0-1, in `uvs`), or the slot's one whole texture and all its faces (a texture made for it when the list
/// has none).
fn pieces_of(entry: &SurfaceEntry, slot: u8, faces: &[FaceAt], s: &Slot, new_id: &mut dyn FnMut() -> Text, uvs: &mut Vec<WriteFacesChange>) -> Result<Vec<Piece>, SohError> {
    let rects: Vec<(&SurfaceTexture, [f64; 4])> = on_slot(entry, slot).filter_map(|t| Some((t, rect_of(t)?))).collect();
    if let (false, Some(png)) = (rects.is_empty(), png_of(s)) {
        let size = png_size(png)?;
        return Ok(rects
            .into_iter()
            .map(|(t, r)| {
                let mine: Vec<FaceAt> = faces.iter().filter(|at| in_rect(at, &r, size[0], size[1])).cloned().collect();
                uvs.extend(onto_piece(&mine, r, size));
                Piece { t: t.clone(), is_new: false, faces: mine }
            })
            .collect());
    }
    let own = on_slot(entry, slot).next().cloned();
    let is_new = own.is_none();
    let t = own.unwrap_or_else(|| SurfaceTexture {
        id: new_id(),
        name: s.name.as_ref().map_or_else(|| Text::from(format!("Image in slot {slot}")), |n| Text::from_units(n)),
        source: TextureSource::Slot(u16::from(slot)),
        depth: Depth::Auto,
        dither: false,
        repeats: false,
        place: Some(TexturePlace { slot: u16::from(slot), rect: None }),
        crop: None,
        source_hash: None,
        pictures: None,
        from: None,
        trim: None,
        game: None,
        no_source: false,
        extra: None,
    });
    Ok(vec![Piece { t, is_new, faces: faces.to_vec() }])
}

/// The pictures that go on a sheet, and what is to be said of them once it is made.
#[derive(Default)]
struct Pictures {
    requests: Vec<TextureRequest>,
    stacks: Vec<StoredStack<'static>>,
    lost: Vec<String>,
    from_layers: Vec<String>,
    parts: JsMap<String, Part>,
}

impl Pictures {
    /// A texture's own picture.
    fn picture(&mut self, d: &Arc<Design>, entry: &Arc<SurfaceEntry>, t: &SurfaceTexture, sources: &SurfaceSources) -> Result<Image, SohError> {
        let Some(pic) = picture_of(t, &d.head.header.slots, sources, entry, d)? else { return Err(SohError::arg("a piece of a sheet with no picture")) };
        if pic.lost == Some(true) {
            self.lost.push(t.name.to_string());
        }
        if let Some(p) = pic.part {
            self.parts.set(t.id.to_string(), p);
        }
        if pic.from == PictureFrom::Source && matches!(t.source, TextureSource::Stack(_)) {
            self.from_layers.push(t.id.to_string());
        }
        if let Some(stored) = pic.stored {
            self.stacks.push(StoredStack { t: t.clone(), stored });
        }
        Ok(pic.img)
    }

    fn ask(&mut self, id: &Text, image: Image, faces: &[FaceAt], share: &str) {
        let faces = faces.iter().map(|x| TextureRequestFace::FaceRef { part: x.part, state: x.state, face: x.face }).collect();
        self.requests.push(TextureRequest { name: id.to_string(), image: TextureRequestImage::Image(image), tiles: false, faces, uv_region: None, depth: None, share_colors: Some(share.to_string()), library: None });
    }

    /// The plan of one sheet that takes these slots and leaves every other alone.
    fn plan(&self, d: &Arc<Design>, slots: &[u8], into: u8) -> Result<PalettePlan, SohError> {
        let opts = PlanOptions {
            pins: Some((0..PALETTE_SIZE as u32).filter(|s| !slots.iter().any(|x| u32::from(*x) == *s)).collect()),
            replace_slots: Some(slots.iter().map(|s| f64::from(*s)).collect()),
            color_error_limit: Some(PlanOptionsColorErrorLimit { visible: Some(true), ..PlanOptionsColorErrorLimit::default() }),
            ..PlanOptions::default()
        };
        let prefer = self.requests.iter().map(|r| (r.name.clone(), f64::from(into))).collect();
        plan_palette(d, &self.requests, &opts, None, &PlanInternals { prefer: Some(prefer), ..PlanInternals::default() })
    }
}

/// stored_stacks on the places a sheet gave.
fn said_of(d: &Arc<Design>, stacks: &[StoredStack<'_>], places: &Places) -> Result<StoredStacksResult, SohError> {
    let places = places.iter().map(|(k, p)| (k.clone(), p.as_ref().map(|p| StoredStacksPlaces { slot: p.slot, rect: p.rect }))).collect();
    stored_stacks(d, stacks, &places)
}

/// The notes on the pieces that share their colors now.
fn reduction_notes(plan: &PalettePlan, shows: &JsSet<String>, name: &dyn Fn(&str) -> String) -> Vec<String> {
    let one = |r: &crate::texture::planner::PalettePlanReduction| {
        let names: Vec<String> = r.names.iter().map(|n| name(n)).collect();
        format!("{} share their colors: worst {} of 255, mean {}{}", names.join(" and "), to_js_string(r.error.worst), to_fixed(r.error.mean, 3), unseen_on(&r.names, shows, &mut |id| name(id)))
    };
    plan.reductions.iter().map(one).collect()
}

fn whys(plan: &PalettePlan) -> String {
    plan.apart.iter().map(|x| x.why.as_str()).collect::<Vec<_>>().join("; ")
}

#[derive(Clone, Default)]
pub struct MergeSlotsOpts {
    pub use_picture: bool,
    pub sources: Option<SurfaceSources>,
}

/// mergeSlots(from, into, { usePicture?, sources? }): the faces of slot `from` move to slot `into`, and `from` is freed.
/// The same picture (the same pixels, or the same library texture): the faces move as they are. Two pictures: one sheet
/// in `into` holds both (plan_palette on their pieces, sharing colors only where nothing visible changes), every face's
/// UVs moved onto its piece. A slot whose image repeats across its faces (or holds a library texture) can't share a
/// sheet: refused, unless usePicture: true, which gives `from`'s faces `into`'s picture as it is; the textures of `from` stay
/// in the list with theirs.
#[derive(Clone)]
pub struct MergeSlots {
    pub from: u8,
    pub into: u8,
    pub opts: MergeSlotsOpts,
}

impl Op for MergeSlots {
    fn label(&self) -> String {
        format!("Merge slot {} into {}", self.from, self.into)
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        merge_slots(before, self.from, self.into, &self.opts)
    }
}

/// A slot's textures told as sourced from it follow a merge: those of either slot placed on `into` now.
fn sources_moved(entry: &SurfaceEntry, from: u8, into: u8, folded: &[Text]) -> Arc<SurfaceEntry> {
    let mut textures: Vec<SurfaceTexture> = entry.textures.iter().filter(|t| !folded.contains(&t.id)).cloned().collect();
    for t in &mut textures {
        let there = t.place.as_ref().is_some_and(|p| p.slot == u16::from(into));
        if let TextureSource::Slot(s) = &mut t.source {
            if there && (*s == u16::from(from) || *s == u16::from(into)) {
                *s = u16::from(into);
            }
        }
    }
    Arc::new(SurfaceEntry { textures: Arc::new(textures), ..entry.clone() })
}

/// `MergeSlots` on a state.
pub fn merge_slots<'a>(before: &State, from: u8, into: u8, opts: &MergeSlotsOpts) -> Result<Made<'a>, SohError> {
    let what = MERGE;
    let (d, c) = (before.design(), before.companion());
    let by_slot = faces_by_slot(d, what)?;
    let (a, b) = (slot_at(d, from), slot_at(d, into));
    let entry = surface_of(d, c)?;
    let base = c.surface.as_ref().unwrap_or(&entry);
    let free = |d: &Design| with_slots(d, |s| s[usize::from(from)] = freed_slot(from));
    let count = |s: u8| by_slot[usize::from(s)].len();
    let faces = |n: usize| plural(n as f64, "face", "faces");
    let image = |s: &Slot| s.image.clone().filter(|_| has_image(s));
    let same = match (image(a), image(b)) {
        (Some(a), Some(b)) => same_pixels(&a, &b),
        (None, None) => a.tex_lib_id == b.tex_lib_id && from != MATERIAL_SLOT && into != MATERIAL_SLOT,
        _ => false,
    };
    if same || opts.use_picture {
        if into == MATERIAL_SLOT && !has_image(b) && !same {
            return Err(SohError::new(format!("{what}: slot 1 shows the hull material with no image; merge into another slot. Nothing was changed.")));
        }
        // The same picture: a texture of `from` goes to `into` only where `into` has none in its place (the whole slot, or
        // the same rect). Where it has one, the moved texture folds into it when their sources agree (it reads the stored
        // picture, which is the kept one's, or it names the same file or library texture), else it stays listed with no
        // place. One painted in layers never folds: its layers would leave the list with it.
        let agree = |a: &SurfaceTexture, b: &SurfaceTexture| match (&a.source, &b.source) {
            (TextureSource::Slot(_), _) => true,
            (TextureSource::File { file: a, .. }, TextureSource::File { file: b, .. }) => a == b,
            (TextureSource::Library(a), TextureSource::Library(b)) => a == b,
            _ => false,
        };
        let mut places: JsMap<String, Option<PlacedPlaces>> = JsMap::new();
        let (mut folded, mut folded_names) = (vec![], vec![]);
        for t in on_slot(&entry, from) {
            match on_slot(&entry, into).find(|k| rect_of(k) == rect_of(t)).filter(|_| same) {
                None => drop(places.set(t.id.to_string(), same.then(|| PlacedPlaces { slot: into, rect: rect_of(t) }))),
                Some(there) if agree(t, there) => {
                    folded.push(t.id.clone());
                    folded_names.push(format!("{} is now {}", named_with_id(t), named_with_id(there)));
                }
                Some(_) => drop(places.set(t.id.to_string(), None)),
            }
        }
        let design = free(&*remapped(d, &by_slot, &[(from, into)])?)?;
        let how = if same { ", which shows the same picture" } else { ", taking its picture" };
        let mut notes = vec![format!("{} of slot {from} moved to slot {into}{how}; slot {from} is free.", faces(count(from)))];
        if !folded_names.is_empty() {
            notes.push(format!("On the texture list, {}.", folded_names.join("; ")));
        }
        let kept = if !same && has_image(a) { Some(image_gone(what, d, c, &entry, from, opts.sources.as_ref())?) } else { None };
        notes.extend(kept.iter().flat_map(TakenOff::notes));
        // A list derived from the .SoH stays derived, unless it is what holds a picture now.
        let after = kept.map(|k| k.entry).or_else(|| c.surface.clone()).map(|s| mark_committed(&design, &sources_moved(&placed(&s, &places, None), from, into, &folded), &[])).transpose()?;
        return Ok(with_looks(Made::new(design, ChangeEvent::unknown().with_notes(notes)), after, move |s| Some(if s == from { into } else { s })));
    }
    let instead = format!("Nothing was changed. To give slot {from}'s faces slot {into}'s picture as it is, merge with usePicture: true.");
    for s in [into, from] {
        // A slot with no image says what it holds instead.
        if !has_image(slot_at(d, s)) {
            let holds = if s == MATERIAL_SLOT { "the hull material" } else { "a library texture" };
            return Err(SohError::new(format!("{what}: Slot {s} holds {holds}, not an image, so it can't share a sheet. {instead}")));
        }
        if repeats_on(&by_slot[usize::from(s)]) || on_slot(&entry, s).any(|t| t.repeats && rect_of(t).is_none()) {
            return Err(SohError::new(format!("{what}: Slot {s}'s image repeats across its faces, so it can't share a slot. {instead}")));
        }
    }
    // Two pictures: one sheet in `into`, its pieces each slot's textures.
    let mut next: u64 = next_texture_id(&entry, None).to_string().trim_start_matches("tex-").parse().unwrap_or(1);
    let mut new_id = || {
        next += 1;
        Text::from(format!("tex-{}", next - 1))
    };
    let mut uvs = vec![];
    let mut pieces = pieces_of(&entry, into, &by_slot[usize::from(into)], b, &mut new_id, &mut uvs)?;
    pieces.extend(pieces_of(&entry, from, &by_slot[usize::from(from)], a, &mut new_id, &mut uvs)?);
    let none = SurfaceSources::new();
    let mut pics = Pictures::default();
    for p in &pieces {
        let img = pics.picture(d, &entry, &p.t, opts.sources.as_ref().unwrap_or(&none))?;
        pics.ask(&p.t.id, img, &p.faces, "merge");
    }
    let d1 = write_faces(d, &uvs)?;
    let plan = pics.plan(&d1, &[into, from], into)?;
    let [sheet] = &plan.sheets[..] else { return Err(cant_share(&plan, from, into)) };
    if sheet.slot != into || plan.slots.iter().any(|s| matches!(s.kind, PlannedSlotKind::Tiling | PlannedSlotKind::Library)) {
        return Err(cant_share(&plan, from, into));
    }
    let design = free(&*apply_planned_edits(&d1, &plan.edits)?)?;
    let places: Places = sheet.pieces.iter().map(|p| (p.name.clone(), Some(RepackedPlaces { slot: into, rect: Some(p.rect) }))).collect();
    let name = |id: &str| pieces.iter().find(|p| p.t.id == *id).map_or_else(|| id.to_string(), |p| p.t.name.to_string());
    let mut notes = vec![format!("Slots {from} and {into} now share one sheet in slot {into}; {} moved onto their pieces, and slot {from} is free.", faces(count(from) + count(into)))];
    if !pics.lost.is_empty() {
        notes.push(lost_note(&pics.lost));
    }
    let said = said_of(&design, &pics.stacks, &places)?;
    notes.extend(reduction_notes(&plan, &said.shows, &name));
    notes.extend(said.notes);
    let all: Vec<SurfaceTexture> = base.textures.iter().cloned().chain(pieces.iter().filter(|p| p.is_new).map(|p| p.t.clone())).collect();
    let moved = SurfaceEntry { textures: Arc::new(repacked(&all, &places, &pics.parts)), ..(**base).clone() };
    let after = mark_committed(&design, &sources_moved(&moved, from, into, &[]), &pics.from_layers)?;
    // Both pictures are pieces of a sheet now, which a wall that isn't there can't be laid on.
    Ok(with_looks(Made::new(design, ChangeEvent::unknown().with_notes(notes)), Some(after), move |s| Some(s).filter(|s| *s != from && *s != into)))
}

fn cant_share(plan: &PalettePlan, from: u8, into: u8) -> SohError {
    let why = if plan.apart.is_empty() { "they need more room than one sheet".to_string() } else { whys(plan) };
    SohError::new(format!("{MERGE}: slots {from} and {into} can't share one sheet: {why}. Nothing was changed."))
}

impl FromValue for MergeSlotsOpts {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        let Value::Obj(m) = v else { return Err(SohError::new(format!("{MERGE}: the options are {{ usePicture?, sources? }}"))) };
        Ok(MergeSlotsOpts { use_picture: crate::texture::pack_islands::option_flag(m, "usePicture", MERGE)?.unwrap_or(false), sources: option_sources(m, place)? })
    }
}

// ------------------------------------------------------------------ freeSlot and pinSlot

#[derive(Clone, Default)]
pub struct FreeSlotOpts {
    pub into: Option<u8>,
    pub sources: Option<SurfaceSources>,
}

/// freeSlot(slot, { into? }): a slot no face uses goes back to the game's default (its library texture, no image; slot 1
/// shows the hull material again) and its textures leave it, each with its picture. A slot faces use is refused, unless `into` names the slot
/// they go to, which is mergeSlots(slot, into); default floors and ceilings go to the walls' picture unasked (interior/lent.rs).
#[derive(Clone)]
pub struct FreeSlot {
    pub slot: u8,
    pub opts: FreeSlotOpts,
}

impl Op for FreeSlot {
    fn label(&self) -> String {
        format!("Free slot {}", self.slot)
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let (what, slot) = ("freeSlot", self.slot);
        if let Some(into) = self.opts.into {
            if into == slot {
                return Err(SohError::new(format!("{MERGE}: merge two different slots")));
            }
            return merge_slots(before, slot, into, &MergeSlotsOpts { use_picture: false, sources: self.opts.sources.clone() });
        }
        let (d, surface) = (before.design(), &before.companion().surface);
        let n = faces_by_slot(d, what)?[usize::from(slot)].len();
        if let Some(l) = lent_slots(d, before.companion())?.iter().find(|l| l.slot == slot) {
            let after = l.given_back(before);
            let rooms = after.companion().rooms.clone();
            let freed = with_slots(after.design(), |s| s[usize::from(slot)] = freed_slot(slot))?;
            let entry = surface.as_ref().map(|s| unplaced(s, on_slot(s, slot).map(|t| t.id.clone())));
            let note = format!("Slot {slot} is free: the default floors and ceilings on it show the walls' picture now.");
            return Ok(Made::new(freed, ChangeEvent::unknown().with_notes(vec![note])).recording(move |c, _| {
                Ok(Arc::new(Companion { rooms, surface: entry.or_else(|| c.surface.clone()), ..(*c).clone() }))
            }));
        }
        if n > 0 {
            let (uses, it) = if n == 1 { ("uses", "it") } else { ("use", "them") };
            return Err(SohError::new(format!("{what}: {} {uses} slot {slot}; move {it} first, or name the slot they go to (into). Nothing was changed.", plural(n as f64, "face", "faces"))));
        }
        let mut notes = vec![format!("Slot {slot} is free: it holds the game's default library texture for its number.")];
        let after = if has_image(slot_at(d, slot)) {
            let off = image_gone(what, d, before.companion(), &surface_of(d, before.companion())?, slot, self.opts.sources.as_ref())?;
            notes.extend(off.notes());
            Some(off.entry)
        } else {
            surface.as_ref().map(|s| unplaced(s, on_slot(s, slot).map(|t| t.id.clone())))
        };
        let design = with_slots(d, |s| s[usize::from(slot)] = freed_slot(slot))?;
        Ok(recording_entry(Made::new(design, ChangeEvent::unknown().with_notes(notes)), after))
    }
}

impl FromValue for FreeSlotOpts {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        let Value::Obj(m) = v else { return Err(SohError::new("freeSlot: the options are { into?, sources? }")) };
        let into = field(m, "into").map(|v| slot_of(if let Value::Num(n) = v { *n } else { f64::NAN }, "freeSlot: into is a slot,")).transpose()?;
        Ok(FreeSlotOpts { into, sources: option_sources(m, place)? })
    }
}

/// pinSlot(slot, on): pins slot `slot` (Pack and the automatic repack never move it) or unpins it. The design is unchanged.
#[derive(Clone)]
pub struct PinSlot {
    pub slot: u8,
    pub on: bool,
}

impl Op for PinSlot {
    fn label(&self) -> String {
        format!("{} slot {}", if self.on { "Pin" } else { "Unpin" }, self.slot)
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let entry = surface_of(before.design(), before.companion())?;
        let after = (entry.pins.contains(&self.slot) != self.on).then(|| {
            let mut pins: Vec<u8> = entry.pins.iter().copied().filter(|s| *s != self.slot).collect();
            if self.on {
                pins.push(self.slot);
                pins.sort_unstable();
            }
            Arc::new(SurfaceEntry { pins: Arc::new(pins), ..(*entry).clone() })
        });
        Ok(recording_entry(Made::new(before.design().clone(), ChangeEvent::companion(vec![CompanionKey::Surface])), after))
    }
}

// ------------------------------------------------------------------ replaceTextureImage

/// The texture to change: by its id, or the one on a slot.
#[derive(Clone)]
pub enum ReplaceTextureImageTarget {
    Id(Text),
    Slot(f64),
}

#[derive(Clone, Default)]
pub struct ReplaceOptions {
    pub depth: Option<Depth>,
    pub dither: Option<bool>,
    pub file: Option<Text>,
    pub original: Option<Text>,
    pub sources: Option<SurfaceSources>,
}

/// replaceTextureImage(target, png, { depth?, dither?, file?, sources? }): texture `target` (an id, or { slot }: the
/// texture on that slot) shows `png` (stored at `depth`, as preview_image stores it). On a slot of its own the image is
/// swapped and no UV changes. On a sheet its rect is redrawn when the new picture is the same size; otherwise that sheet
/// alone is packed again and its faces' UVs move onto their new rects. A piece Pack cropped to a part of its source shows
/// the same part of the new image, so the faces show what they would have before the pack; an image just the piece's
/// size is taken whole. Where the part isn't known, the new image is taken whole and a note says so. `file` is the new
/// source's path in the textures folder, set by the host after placing it; without one the texture keeps only the stored
/// image (no_source). A texture painted in layers keeps its stack, which starts over from the new image (fresh_stack),
/// with a note. The faces of a repeating texture on a slot of its own keep its proportions when the new image has another
/// shape, as Automatic does (applyTexture): their v is scaled.
#[derive(Clone)]
pub struct ReplaceTextureImage {
    pub target: ReplaceTextureImageTarget,
    pub png: Vec<u8>,
    pub opts: ReplaceOptions,
}

impl Op for ReplaceTextureImage {
    fn label(&self) -> String {
        "Replace texture image".to_string()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let r = replace_image(before.design(), before.companion(), &self.target, &self.png, &self.opts, false)?;
        Ok(recording_entry(Made::new(r.design, r.told), r.entry))
    }
}

/// What replacing an image made: the list only when it changed.
pub struct Replaced {
    pub design: Arc<Design>,
    pub told: ChangeEvent,
    pub entry: Option<Arc<SurfaceEntry>>,
}

/// The faces on `slot` with their v scaled so a repeating image keeps its proportions there: what it was and is now, [w, h]. None when the shape is the same.
fn in_proportion(d: &Arc<Design>, slot: u16, was: &Vec2, now: &Vec2, name: &Text) -> Result<Option<(Vec<LaidFace>, String)>, SohError> {
    let k = aspect_of(now) / aspect_of(was);
    if k == 1.0 {
        return Ok(None);
    }
    let Some(by_slot) = guarded(|| faces_by_slot(d, REPLACE).map(Some), None)? else {
        // A state part that doesn't decode: the image is replaced all the same.
        return Ok(Some((vec![], format!("{name} isn't the shape of the image before it, but its faces kept their UVs, as a part of the design can't be read. Put {name} on them again to set its proportions."))));
    };
    let faces = &by_slot[usize::from(slot)];
    if faces.is_empty() {
        return Ok(None);
    }
    let changes = faces.iter().map(|at| LaidFace { at: at.clone(), uvs: uvs_of(&at.f).flatten().map(|v| [v[0], v[1] * k]).collect() }).collect();
    let note = format!("{} kept the texture's proportions: {} UVs were scaled in v, since {name} isn't the shape of the image shown before.", plural(faces.len() as f64, "face", "faces"), if faces.len() == 1 { "its" } else { "their" });
    Ok(Some((changes, note)))
}

/// A PNG at most the game's 2048 px a side.
fn limited(png: &[u8]) -> Result<Image, SohError> {
    let [w, h] = png_size(png)?;
    if js_max(w, h) > f64::from(IMAGE_WRITE_LIMIT_PX) { Image::from_png(&resize_to_limit(png, None)?.png) } else { Image::from_png(png) }
}

fn preview(png: &[u8], depth: Depth, dither: bool) -> Result<ImagePreview, SohError> {
    preview_image(&PreviewImageSrc::U8s(png.to_vec()), Some(&PreviewImageOpts { depth: Some(depth), dither: Some(dither), max_px: None, compress: None }))
}

/// replaceTextureImage's work. `changed`: `png` is what the texture's own source file holds now (redraw_source), so a
/// cropped piece shows its part of it whatever its size, the picture the faces show already is no change, and `sources`
/// leaves the texture out.
pub fn replace_image(d: &Arc<Design>, c: &Arc<Companion>, target: &ReplaceTextureImageTarget, png: &[u8], opts: &ReplaceOptions, changed: bool) -> Result<Replaced, SohError> {
    let refuse = |m: String| Err(SohError::new(format!("{REPLACE}: {m} Nothing was changed.")));
    let depth = opts.depth.unwrap_or(Depth::Auto);
    let dither = opts.dither == Some(true);
    let mut stored = preview(png, depth, dither)?;
    let entry = surface_of(d, c)?;
    // By slot, the texture there: a sheet of several pieces is refused, listing them, so the right one is named.
    let t = match target {
        ReplaceTextureImageTarget::Id(id) => entry.textures.iter().find(|x| x.id == *id),
        ReplaceTextureImageTarget::Slot(s) => {
            let on: Vec<&SurfaceTexture> = entry.textures.iter().filter(|t| t.place.as_ref().is_some_and(|p| f64::from(p.slot) == *s)).collect();
            if on.len() > 1 {
                return refuse(format!("slot {} holds a sheet of {}; name the texture by its id.", to_js_string(*s), joined(on, ", ")));
            }
            on.first().copied()
        }
    };
    let Some(t) = t else {
        return refuse(match target {
            ReplaceTextureImageTarget::Id(id) => format!("there is no texture {}.", quoted(Some(&string_value(&id.to_units())))),
            ReplaceTextureImageTarget::Slot(s) => format!("no texture is on slot {}.", to_js_string(*s)),
        });
    };
    // Two whole textures on one slot: replacing the image would change the other's faces too, so it is refused, naming both.
    if let Some(p) = t.place.as_ref().filter(|p| p.rect.is_none()) {
        let whole: Vec<&SurfaceTexture> = on_slot(&entry, p.slot as u8).filter(|x| rect_of(x).is_none()).collect();
        if whole.len() > 1 {
            return refuse(format!("slot {} holds {} as one image, so replacing it would change the faces of both. Apply the new picture to the faces you mean instead.", p.slot, joined(whole, " and ")));
        }
    }
    let stack = if let TextureSource::Stack(id) = &t.source { Some(id) } else { None };
    // For layers, 1 bit only when there are two colors, as a commit stores them (paint/reduce.rs).
    if stack.is_some() && depth == Depth::Auto && stored.colors.before > 2.0 && stored.colors.after <= 2.0 {
        stored = preview(png, Depth::Eight, dither)?;
    }
    let mut notes = stored.notes.clone();
    let (mut restarted, mut from_layers) = (None, vec![]);
    if let Some(id) = stack {
        // Painted in layers: they start over from the new image, in full color, as the bottom one.
        let was = stack_at(&entry, id);
        if was.as_ref().is_some_and(|s| s.as_read.is_some()) {
            return refuse(format!("{} has layers this version of Drydock can't use, and a new image would replace them.", t.name));
        }
        restarted = Some((id, fresh_stack(&entry, &t.name, &limited(png)?, was.as_ref().and_then(|s| s.planned_bytes))));
        from_layers.push(t.id.to_string());
        let gone = match was.map_or(0, |s| s.layers.len()) {
            0 => String::new(),
            1 => " 1 layer was replaced; undo brings it back.".to_string(),
            n => format!(" {n} layers were replaced; undo brings them back."),
        };
        notes.push(format!("{} is painted in layers, so they start over: the new image is the bottom layer, with an empty paint layer above it.{gone}", t.name));
    } else if let Some(taken) = layer_file_taken(&entry, &[opts.file.clone(), opts.original.clone()]) {
        // Two textures on one file would lock the layers when the design is read again. Layers that start over name no file here.
        return refuse(taken.to_string());
    }
    // Its strips keep their shares of the picture, so the faces stay on them.
    let whole = png_size(png)?.map(|x| js_min(x, 65535.0) as u16);
    let (trim, strips) = trim_on(t, whole);
    notes.extend(strips);
    // The list after: the new places, and the texture's own source, settings and stack.
    let list = |design: &Arc<Design>, places: &Places, parts: &JsMap<String, Part>, part: Option<&Part>, scaled: &[LaidFace], from_layers: &[String]| -> Result<Arc<SurfaceEntry>, SohError> {
        let mut now = surface_of(design, c)?;
        if !scaled.is_empty() {
            now = moved_pins(&now, scaled, d, crate::companion::UvLayer::Base);
        }
        let mut textures = repacked(&now.textures, places, parts);
        for x in textures.iter_mut().filter(|x| x.id == t.id) {
            x.depth = opts.depth.unwrap_or(x.depth);
            x.dither = opts.dither.unwrap_or(x.dither);
            x.no_source = false;
            x.pictures = None;
            x.game = None;
            x.trim = trim.clone();
            if stack.is_some() {
                continue;
            }
            x.no_source = opts.file.is_none();
            if let Some(file) = &opts.file {
                x.source = TextureSource::File { file: file.clone(), original: opts.original.clone() };
            } else if let Some(p) = &x.place {
                x.source = TextureSource::Slot(p.slot);
            }
            *x = with_part(x, part);
        }
        let mut next = Arc::new(SurfaceEntry { textures: Arc::new(textures), ..(*now).clone() });
        if let Some((id, fresh)) = &restarted {
            next = with_stack(&next, id, &fresh.stack, Some(&fresh.pixels));
        }
        mark_committed(design, &next, from_layers)
    };
    let Some(place) = &t.place else {
        let entry = Some(list(d, &JsMap::new(), &JsMap::new(), None, &[], &from_layers)?);
        return Ok(Replaced { design: d.clone(), told: ChangeEvent::companion(vec![CompanionKey::Surface]).with_notes(notes), entry });
    };
    let none = SurfaceSources::new();
    let sources = opts.sources.as_ref().unwrap_or(&none);
    let palette = &d.head.header.slots;
    let (mut img, mut shown) = (stored.image, stored.png);
    let rect = rect_of(t);
    let asks = matches!(t.source, TextureSource::File { .. }) || matches!(t.source, TextureSource::Slot(_)) && rect.is_some();
    let pic = if asks { picture_of(t, palette, sources, &entry, d)? } else { None };
    // An image the size of the piece itself is taken whole.
    let other = pic.as_ref().is_some_and(|p| (img.width, img.height) != (p.img.width, p.img.height));
    let mut part = whole_part(img.width, img.height);
    match pic.as_ref().map(|p| &p.part) {
        Some(Some(was)) if is_cropped(was) && (other || changed) => {
            part = Part { size: [f64::from(img.width), f64::from(img.height)], rect: part_at(was, img.width, img.height) };
            notes.push(format!(
                "{}'s faces show the same part of the new image as of the old one: {} x {} of its {} x {} px.",
                t.name, thousands(part.rect[2]), thousands(part.rect[3]), thousands(part.size[0]), thousands(part.size[1])
            ));
            img = cut(&img, &part.rect)?;
            shown = img.to_png(&PngOptions { depth: Some(depth), ..PngOptions::default() })?;
        }
        Some(None) if other => {
            let why = match &pic {
                Some(p) if p.several == Some(true) => format!("Drydock can't tell which part of its source file {} shows", t.name),
                Some(p) if p.lost == Some(true) => format!("Drydock couldn't find {} in its source file", t.name),
                _ => format!("Drydock has no record of whether {} was cut from a larger image", t.name),
            };
            notes.push(format!("{why}, so its faces show all of the new image. To show only a part of it, cut the image to that part first."));
        }
        _ => {}
    }
    let slot = &palette[usize::from(place.slot)];
    if let Some(png) = png_of(slot).filter(|_| changed) {
        if same_image(&piece_of(&Image::from_png(png)?, rect.as_ref())?, &img)? && with_part(t, Some(&part)).crop == t.crop {
            return Ok(Replaced { design: d.clone(), told: ChangeEvent::companion(vec![CompanionKey::Surface]), entry: None });
        }
    }
    // Layers on a shared sheet: whether the colors it shares show is judged against them, as a commit does.
    let own = if stack.is_some() && rect.is_some() {
        let o = ReduceStackO { depth: Some(opts.depth.unwrap_or(t.depth)), dither: Some(opts.dither.unwrap_or(t.dither)), prior: None, fresh: Some(true) };
        Some(reduce_stack(&entry, t, palette, &limited(png)?, &o)?.stored)
    } else {
        None
    };
    let r = redraw_texture(d, &entry, t, &img, &RedrawTextureO { png: Some(shown), sources: Some(sources), stored: own.as_deref(), what: REPLACE })?;
    from_layers.extend(r.from_layers);
    let shape = if t.repeats && rect.is_none() && t.trim.is_none() { in_proportion(d, place.slot, &shown_size(Some(slot), place.slot as u8), &[f64::from(img.width), f64::from(img.height)], &t.name)? } else { None };
    let (mut design, mut scaled) = (r.design, vec![]);
    let mut said = r.notes;
    if let Some((changes, note)) = shape {
        said = vec![format!("{}'s image in slot {} is replaced.", t.name, place.slot), note];
        if !changes.is_empty() {
            let write: Vec<WriteFacesChange> = changes.iter().map(|x| WriteFacesChange { at: x.at.clone(), slot: None, uvs: Some(x.uvs.clone()) }).collect();
            design = write_faces(&design, &write)?;
        }
        scaled = changes;
    }
    said.append(&mut notes);
    let entry = Some(list(&design, &r.places, &r.parts, Some(&part), &scaled, &from_layers)?);
    Ok(Replaced { design, told: ChangeEvent::unknown().with_notes(said), entry })
}

impl FromValue for ReplaceTextureImageTarget {
    fn from_value(v: &Value, _: &str) -> Result<Self, SohError> {
        match v {
            Value::Obj(m) => Ok(ReplaceTextureImageTarget::Slot(if let Some(Value::Num(n)) = m.get("slot") { *n } else { f64::NAN })),
            v => units_of(v).map(|u| ReplaceTextureImageTarget::Id(Text::from_units(&u))).ok_or_else(|| SohError::new(format!("{REPLACE}: there is no texture {}. Nothing was changed.", quoted(Some(v))))),
        }
    }
}

/// A file directly in the textures folder, by its path; None for anything else.
pub(crate) fn texture_file(v: &Value) -> Option<Text> {
    let file = Text::from_units(&units_of(v).filter(|_| reference_file_problem(v).is_none())?);
    file.to_string().strip_prefix("textures/").is_some_and(|n| !n.is_empty() && !n.contains('/')).then_some(file)
}

impl FromValue for ReplaceOptions {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        let refuse = |m: String| SohError::new(format!("{REPLACE}: {m}"));
        let Value::Obj(m) = v else { return Err(refuse("the options are { depth?, dither?, file?, original?, sources? }".to_string())) };
        let folder = |v: &Value| format!("{} must be a file directly in the textures folder, like textures/", quoted(Some(v)));
        let file = field(m, "file").map(|v| texture_file(v).ok_or_else(|| refuse(format!("{}plates.png", folder(v))))).transpose()?;
        let named = |v: &Value| texture_file(v).filter(|_| file.is_some()).ok_or_else(|| refuse(format!("{}plates.jpg, beside the PNG named by file", folder(v))));
        let original = field(m, "original").map(named).transpose()?;
        let depth = option_depth(m.get("depth")).map_err(|()| refuse("depth is 'auto', 1, 8 or 32".to_string()))?;
        let dither = field(m, "dither").map(|v| *v == Value::Bool(true));
        Ok(ReplaceOptions { depth, dither, file, original, sources: option_sources(m, place)? })
    }
}

// ------------------------------------------------------------------ a source file another program changed

/// A texture whose picture is a file, on a place that shows it. `ask`: which part of the file its piece shows isn't known, so only all of it could go there.
#[derive(Clone)]
pub struct SourceUse {
    pub id: Text,
    pub ask: bool,
}

/// The textures of the list that show source file `file`, for redraw_source with a picture of `size` px: those with a place
/// that isn't stale, and not one whose image of that name is the list's own, not yet on disk.
pub fn source_uses(d: &Arc<Design>, c: &Arc<Companion>, file: &Text, size: &Vec2) -> Result<Vec<SourceUse>, SohError> {
    let entry = surface_of(d, c)?;
    if entry.unsaved.as_ref().is_some_and(|u| u.get(file).is_some()) {
        return Ok(vec![]);
    }
    let fits = js_max(size[0], size[1]) <= f64::from(IMAGE_WRITE_LIMIT_PX);
    let shows = |t: &&SurfaceTexture| matches!(&t.source, TextureSource::File { file: f, .. } if f == file) && t.place.is_some() && !place_is_stale(t, &d.head.header.slots);
    let one = |t: &SurfaceTexture| {
        let ask = t.place.as_ref().and_then(|p| p.rect).is_some_and(|[_, _, w, h]| recorded_part(t, w.into(), h.into()).is_none() && !(fits && *size == [f64::from(w), f64::from(h)]));
        SourceUse { id: t.id.clone(), ask }
    };
    Ok(entry.textures.iter().filter(shows).map(one).collect())
}

/// How much farther than a fresh reduction's a stored texel's color may be from the file's (of 255, on any channel).
const REDUCED_OFF: u32 = 48;
/// The share of texels that may be past that, in a slot that still shows the file.
const REDUCED_SHARE: f64 = 0.01;

/// Whether `png`, what texture `t`'s source file holds now, is another picture than the one its place shows, judged by the
/// two pictures alone, as a list with no hash of the file has nothing else to go by. True only where they settle it: the
/// file isn't the size its piece was cut from; or the picture is stored in its own colors and a texel differs; or it was
/// reduced to fewer colors and more than a hundredth of the texels are much farther off than a reduction takes them. The
/// rest could be the same file: a slot of another size (the game scales pictures itself), a piece whose part isn't known,
/// 1-bit and dithered pictures. Those are None; false is a place whose every texel is the file's.
fn shows_another(d: &Design, t: &SurfaceTexture, png: &[u8]) -> Result<Option<bool>, SohError> {
    let Some(image) = t.place.as_ref().and_then(|p| png_of(&d.head.header.slots[usize::from(p.slot)])).filter(|_| !t.dither && t.depth != Depth::One) else { return Ok(None) };
    let r = rect_of(t);
    let [w, h] = r.map_or_else(|| png_size(image), |r| Ok([r[2], r[3]]))?;
    let part = recorded_part(t, w as u32, h as u32);
    let size = png_size(png)?;
    if js_max(size[0], size[1]) > f64::from(IMAGE_WRITE_LIMIT_PX) {
        return Ok(None); // scaled on its way in
    }
    match &part {
        Some(p) if p.size != size => return Ok(Some(true)),
        None if size != [w, h] => return Ok(None),
        _ => {}
    }
    let depth = png_q_image_depth(image);
    if depth == 1.0 {
        return Ok(None);
    }
    let whole = Image::from_png(png)?;
    let file = if let Some(p) = &part { cut(&whole, &p.rect)? } else { whole };
    let stored = piece_of(&Image::from_png(image)?, r.as_ref())?;
    if f64::from(stored.width) != w || f64::from(stored.height) != h {
        return Ok(None);
    }
    let n = w * h;
    let off = |a: &[u8; 4], x: &[u8; 4]| if a[3] == 0 && x[3] == 0 { 0 } else { (0..4).fold(0, |m, k| m.max(u32::from(a[k].abs_diff(x[k])))) };
    let (a, b) = (file.data.as_chunks::<4>().0, stored.data.as_chunks::<4>().0);
    let offs: Vec<u32> = a.iter().zip(b).map(|(a, b)| off(a, b)).collect();
    if offs.iter().all(|e| *e == 0) {
        return Ok(Some(false));
    }
    // Kept in its own colors: full color, or few enough for an indexed picture that nothing else shares.
    if depth == 32.0 || r.is_none() && file.color_count() <= 256 {
        return Ok(Some(true));
    }
    if offs.iter().filter(|e| **e > REDUCED_OFF).count() as f64 <= n * REDUCED_SHARE {
        return Ok(None);
    }
    let fresh = stored_image(&file, t.depth, false)?;
    let past = a.iter().zip(fresh.data.as_chunks::<4>().0).zip(offs).filter(|((a, f), e)| *e > off(a, f) + REDUCED_OFF).count();
    Ok((past as f64 > n * REDUCED_SHARE).then_some(true))
}

/// Each of source_uses with whether its place shows another picture than `png`: None where the two don't settle it, or its part isn't known.
pub fn compared_uses(d: &Arc<Design>, c: &Arc<Companion>, file: &Text, png: &[u8]) -> Result<Vec<(SourceUse, Option<bool>)>, SohError> {
    let entry = surface_of(d, c)?;
    let mut out = vec![];
    for u in source_uses(d, c, file, &png_size(png)?)? {
        let another = match entry.textures.iter().find(|t| t.id == u.id) {
            Some(t) if !u.ask => shows_another(d, t, png)?,
            _ => None,
        };
        out.push((u, another));
    }
    Ok(out)
}

/// Those of source_uses whose place shows another picture than `png` for certain (shows_another), and whose part of it is known.
pub fn changed_uses(d: &Arc<Design>, c: &Arc<Companion>, file: &Text, png: &[u8]) -> Result<Vec<SourceUse>, SohError> {
    Ok(compared_uses(d, c, file, png)?.into_iter().filter(|u| u.1 == Some(true)).map(|u| u.0).collect())
}

/// redrawSource(file, png, { only?, sources? }): the textures whose source file is `file` show `png`, what the file holds
/// now that another program changed it, as one step: each as replaceTextureImage would, at the depth it is stored at, a
/// cropped piece from its part of the file. `only`: the ids of those to redraw. `sources`: the other textures' source files.
#[derive(Clone)]
pub struct RedrawSource {
    pub file: Text,
    pub png: Vec<u8>,
    pub only: Option<Vec<Text>>,
    pub sources: Option<SurfaceSources>,
}

impl Op for RedrawSource {
    fn label(&self) -> String {
        "Redraw texture".to_string()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let what = "can't redraw the texture";
        let (d, file) = (before.design(), &self.file);
        let ids = match &self.only {
            Some(ids) => ids.clone(),
            None => source_uses(d, before.companion(), file, &png_size(&self.png)?)?.into_iter().map(|u| u.id).collect(),
        };
        if ids.is_empty() {
            return Err(SohError::new(format!("{what}: there is no texture on any face that shows {file}. Nothing was changed.")));
        }
        let sources: SurfaceSources = self.sources.iter().flat_map(|s| s.iter()).filter(|(k, _)| !ids.iter().any(|id| *id == ***k)).map(|(k, v)| (k.clone(), v.clone())).collect();
        let (mut design, mut comp) = (d.clone(), before.companion().clone());
        let (mut names, mut notes): (Vec<String>, JsSet<String>) = (vec![], JsSet::new());
        for id in &ids {
            let entry = surface_of(&design, &comp)?;
            let found = entry.textures.iter().find(|x| x.id == *id).and_then(|t| if let TextureSource::File { original, .. } = &t.source { Some((t, original)) } else { None });
            let Some((t, original)) = found else {
                return Err(SohError::new(format!("{what}: there is no texture {} with a source file. Nothing was changed.", quoted(Some(&string_value(&id.to_units()))))));
            };
            let opts = ReplaceOptions { depth: Some(t.depth), dither: Some(t.dither), file: Some(file.clone()), original: original.clone(), sources: Some(sources.clone()) };
            let r = replace_image(&design, &comp, &ReplaceTextureImageTarget::Id(id.clone()), &self.png, &opts, true)?;
            let Some(after) = r.entry else { continue };
            names.push(t.name.to_string());
            comp = crate::texture::surface_state::with_entry(&comp, &after);
            design = r.design;
            for n in r.told.notes {
                notes.add(n);
            }
        }
        let into = match &names[..] {
            [] => return Ok(Made::new(d.clone(), ChangeEvent::companion(vec![CompanionKey::Surface]))),
            [one] => one.clone(),
            [first @ .., last] => format!("{} and {last}", first.join(", ")),
        };
        let notes = std::iter::once(format!("Loaded {file} into {into}.")).chain(notes.iter().cloned());
        Ok(recording_entry(Made::new(design, ChangeEvent::unknown().with_notes(notes)), comp.surface.clone()))
    }
}

pub struct RedrawTextureO<'a> {
    pub png: Option<Vec<u8>>,
    pub sources: Option<&'a SurfaceSources>,
    /// What to say of the texture itself as it comes out, when it is painted in layers.
    pub stored: Option<&'a dyn Fn(&Image) -> Stored>,
    pub what: &'a str,
}

#[derive(Clone)]
pub struct RedrawTextureResult {
    pub design: Arc<Design>,
    /// The pieces' new places; empty when none moved.
    pub places: JsMap<String, Option<RepackedPlaces>>,
    pub notes: Vec<String>,
    /// The sheet's other textures that are painted in layers and were drawn from them, whose stacks the caller marks (paint/stamp.rs mark_committed).
    pub from_layers: Vec<String>,
    /// The part of its source each of the others holds now, where that is known (source_crop.rs repacked).
    pub parts: JsMap<String, Part>,
}

/// A piece whose new picture `img` doesn't fit its sheet, in a slot of its own: a free one, which the runner makes when there is none
/// (make_room.rs). The sheet stays as it is, less one piece.
#[allow(clippy::too_many_arguments)]
fn onto_own_slot(d: &Arc<Design>, entry: &Arc<SurfaceEntry>, t: &SurfaceTexture, img: &Image, o: &RedrawTextureO<'_>, by_slot: &[Vec<FaceAt>], rect: [f64; 4], size: Vec2) -> Result<RedrawTextureResult, SohError> {
    let was = t.place.map_or(0, |p| p.slot);
    let palette = &d.head.header.slots;
    // One holding nothing before one whose library texture no face shows, and slot 1's plating last.
    let rank = |s: &u8| (*s == MATERIAL_SLOT, palette[usize::from(*s)].tex_lib_id < LIBRARY_TEXTURE_COUNT, *s);
    let free = (0..PALETTE_SIZE as u8).filter(|s| by_slot[usize::from(*s)].is_empty() && !has_image(&palette[usize::from(*s)]) && !entry.pins.contains(s)).min_by_key(rank);
    let Some(slot) = free else { return Err(SohError::new("no slot is free").for_room(1)) };
    let png = match &o.png {
        Some(p) => p.clone(),
        None => img.to_png(&PngOptions { depth: Some(Depth::Auto), ..PngOptions::default() })?,
    };
    let faces: Vec<FaceAt> = by_slot[usize::from(was)].iter().filter(|at| in_rect(at, &rect, size[0], size[1])).cloned().collect();
    let moved: Vec<WriteFacesChange> = onto_piece(&faces, rect, size).into_iter().map(|x| WriteFacesChange { slot: Some(slot), ..x }).collect();
    let design = with_slots(d, |s| s[usize::from(slot)] = Slot { tex_lib_id: 0, image: Some(StoredPng::new(&png)), name: Some(t.name.to_units().into()) })?;
    // What the list had on that slot is on none now.
    let mut places: Places = on_slot(entry, slot).map(|x| (x.id.to_string(), None)).collect();
    places.set(t.id.to_string(), Some(RepackedPlaces { slot, rect: None }));
    let notes = vec![format!("{}'s new picture didn't fit the sheet in slot {was} any more, so it went to slot {slot}, its own.", t.name)];
    Ok(RedrawTextureResult { design: write_faces(&design, &moved)?, places, notes, from_layers: vec![], parts: JsMap::new() })
}

/// Texture `t` (placed) shows `img`, an image already stored at the texture's depth (stored_image), as
/// replaceTextureImage draws it: on a slot of its own the image is swapped (`png` when given, else img's PNG) and no UV
/// changes; on a sheet its rect is redrawn with its gutters when the new picture is the same size and the sheet's depth
/// holds its colors; otherwise that sheet alone is packed again into the same slot, its faces' UVs moved onto their new
/// rects. A picture the sheet can't hold beside its other pieces any more goes to a free slot of its own. The texture's own source isn't touched:
/// the caller records where it comes from.
pub fn redraw_texture(d: &Arc<Design>, entry: &Arc<SurfaceEntry>, t: &SurfaceTexture, img: &Image, o: &RedrawTextureO<'_>) -> Result<RedrawTextureResult, SohError> {
    let made = |design: Arc<Design>, notes: Vec<String>| RedrawTextureResult { design, places: JsMap::new(), notes, from_layers: vec![], parts: JsMap::new() };
    let Some(place) = &t.place else { return Ok(made(d.clone(), vec![])) };
    let slot = place.slot as u8;
    let at = usize::from(slot);
    let Some(rect) = rect_of(t) else {
        let png = match &o.png {
            Some(p) => p.clone(),
            None => img.to_png(&PngOptions { depth: Some(Depth::Auto), ..PngOptions::default() })?,
        };
        let design = with_slots(d, |s| s[at] = Slot { tex_lib_id: 0, image: Some(StoredPng::new(&png)), name: Some(t.name.to_units().into()) })?;
        return Ok(made(design, vec![format!("{}'s image in slot {slot} is replaced; no UV changed.", t.name)]));
    };
    // On a sheet: the same size redraws its rect and its gutters, from its own edge texels, over the box the planner drew it
    // in (gutter_box: one gutter before it, far_side past it), so a neighbor's gutter is never written.
    let Some(png) = slot_at(d, slot).image.as_ref().map(|i| &i.png.bytes[..]) else { return Err(SohError::arg("a piece of a slot that holds no image")) };
    let [x, y, w, h] = rect;
    if let (true, Some([x0, y0, x1, y1])) = (f64::from(img.width) == w && f64::from(img.height) == h, gutter_box(entry, t)) {
        let mut sheet = Image::from_png(png)?;
        let (sw, iw) = (sheet.width as usize, img.width as usize);
        let range = |a: f64, b: f64, n: u32| js_max(0.0, a) as usize..js_max(0.0, js_min(f64::from(n), b)) as usize;
        for ty in range(y0, y1, sheet.height) {
            let row = (ty as f64 - y).clamp(0.0, h - 1.0) as usize * iw;
            for tx in range(x0, x1, sheet.width) {
                let from = (row + (tx as f64 - x).clamp(0.0, w - 1.0) as usize) * 4;
                let to = (ty * sw + tx) * 4;
                sheet.data[to..to + 4].copy_from_slice(&img.data[from..from + 4]);
            }
        }
        let (depth, most) = match png_q_image_depth(png) {
            1.0 => (Depth::One, 2),
            8.0 => (Depth::Eight, 256),
            32.0 => (Depth::ThirtyTwo, usize::MAX),
            _ => (Depth::ThirtyTwo, 256),
        };
        if sheet.color_count() <= most {
            let png = sheet.to_png(&PngOptions { depth: Some(depth), ..PngOptions::default() })?;
            let design = with_slots(d, |s| s[at].image = Some(StoredPng::new(&png)))?;
            return Ok(made(design, vec![format!("{}'s rect on the sheet in slot {slot} is redrawn; no UV changed.", t.name)]));
        }
    }
    // Otherwise that sheet alone is packed again, into the same slot.
    let by_slot = faces_by_slot(d, o.what)?;
    let size = png_size(png)?;
    let none = SurfaceSources::new();
    let mut pics = Pictures::default();
    let mut uvs = vec![];
    for p in on_slot(entry, slot) {
        let Some(r) = rect_of(p) else { continue };
        let faces: Vec<FaceAt> = by_slot[at].iter().filter(|at| in_rect(at, &r, size[0], size[1])).cloned().collect();
        uvs.extend(onto_piece(&faces, r, size));
        let image = if p.id == t.id { img.clone() } else { pics.picture(d, entry, p, o.sources.unwrap_or(&none))? };
        pics.ask(&p.id, image, &faces, "sheet");
    }
    let d1 = write_faces(d, &uvs)?;
    let plan = pics.plan(&d1, &[slot], slot)?;
    let sheet = match &plan.sheets[..] {
        [s] if s.slot == slot => s,
        _ => {
            let why = if plan.apart.is_empty() { String::new() } else { format!(" ({})", whys(&plan)) };
            return onto_own_slot(d, entry, t, img, o, &by_slot, rect, size).map_err(|e| SohError { message: format!("{}: the new picture doesn't fit the sheet in slot {slot} with its other pieces{why}, and no slot is free for it. Nothing was changed.", o.what), ..e });
        }
    };
    let places: Places = sheet.pieces.iter().map(|p| (p.name.clone(), Some(RepackedPlaces { slot, rect: Some(p.rect) }))).collect();
    let name = |id: &str| on_slot(entry, slot).find(|p| p.id == *id && p.place.as_ref().is_some_and(|p| p.rect.is_some())).map_or_else(|| id.to_string(), |p| p.name.to_string());
    let mut notes = vec![format!("The sheet in slot {slot} was packed again for {}'s new picture; its faces' UVs moved onto their new rects.", t.name)];
    if !pics.lost.is_empty() {
        notes.push(lost_note(&pics.lost));
    }
    let design = apply_planned_edits(&d1, &plan.edits)?;
    let mut said = said_of(&design, &pics.stacks, &places)?;
    // `t`'s own notes are its caller's to give (paint/commit.rs draw_sheet); only whether its change shows is needed here.
    if let Some(stored) = o.stored {
        let own = StoredStack { t: t.clone(), stored: Box::new(move |i| stored(i)) };
        if !said_of(&design, &[own], &places)?.shows.is_empty() {
            said.shows.add(t.id.to_string());
        }
    }
    notes.extend(reduction_notes(&plan, &said.shows, &name));
    notes.extend(said.notes);
    Ok(RedrawTextureResult { design, places, notes, from_layers: pics.from_layers, parts: pics.parts })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::part_types::MESH;
    use crate::format::parts::Part;
    use crate::model::testing::design;
    use crate::texture::sheets::propose::GUESSES;
    use crate::texture::sheets::testing::{door, on_slot, quads, ship, wall};

    const SHEET: Vec2 = [64.0, 256.0];

    /// A sheet with walls of 10 x 4, 8 x 4 and 6 x 2 ft on three strips that stand apart.
    fn walls() -> Vec<Arc<Part>> {
        let one = |id: u16, w, h, rows| quads(id, MESH, "", &[wall([f64::from(id) * 20.0, 0.0, 0.0], w, h, SHEET, [0.0, 64.0], rows)]);
        vec![one(1, 10.0, 4.0, [0.0, 64.0]), one(2, 8.0, 4.0, [80.0, 112.0]), one(3, 6.0, 2.0, [128.0, 144.0])]
    }

    /// A door of 3 x 7 ft in 11 states, on slot 3.
    fn other(x: f64) -> Arc<Part> {
        let states: Vec<u8> = (0..=10).collect();
        on_slot(&door(9, "", 0, &states, &[wall([x, 30.0, 0.0], 3.0, 7.0, SHEET, [0.0, 48.0], [0.0, 112.0])]), 3)
    }

    fn row(r: &PaletteReport, slot: u16) -> &PaletteReportTexture {
        r.textures.iter().find(|t| t.place.is_some_and(|p| p.slot == slot)).unwrap()
    }

    #[test]
    fn the_report_gives_each_texture_its_area_and_its_strips() {
        let (d, c, _) = ship([walls(), vec![other(0.0)]].concat(), SHEET);
        let r = palette_report(&d, &c).unwrap();
        let said = |slot| {
            let t = row(&r, slot);
            ((t.area * 100.0).round() / 100.0, t.strips, t.pieces, t.found)
        };
        assert_eq!((said(0), said(3), said(5)), ((84.0, 3, 0, true), (21.0, 0, 0, false), (0.0, 0, 0, false)));
        assert_eq!(row(&r, 3).faces, 11);
    }

    #[test]
    fn a_step_elsewhere_keeps_the_guess() {
        let sheet = walls();
        let (first, c, _) = ship([sheet.clone(), vec![other(0.0)]].concat(), SHEET);
        let guesses = |d: &Arc<Design>| {
            let before = GUESSES.with(std::cell::Cell::get);
            assert_eq!(row(&palette_report(d, &c).unwrap(), 0).strips, 3);
            GUESSES.with(std::cell::Cell::get) - before
        };
        // One for each texture that a face shows, and then the door's alone.
        assert_eq!(guesses(&first), 2);
        let parts = design([sheet, vec![other(5.0)]].concat());
        let moved = first.with_parts(parts.parts.clone());
        assert_eq!(guesses(&moved), 1);
        assert_eq!(guesses(&moved), 0);
    }
}
