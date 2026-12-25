// SPDX-License-Identifier: MIT
//! The pictures of parts that come from another design (a prop, a saved room, a kit piece, a paste): they go onto shared sheets of
//! the palette in the same step, and none comes twice.
//!
//! **How a picture is known.** A copied face shows a part of an image of its own design. The texture list says of each texture which
//! parts of which images it holds (`SurfaceTexture.pictures`: the image by its hash, the part of it, and where that lies), and Pack
//! keeps that up. So a second copy finds its picture wherever it went. A ship whose list doesn't know a picture is searched for equal
//! pixels. A picture whose colors were reduced to share a sheet is found by the list alone.
//!
//! **Where a copied face goes** (`Shown`) is worked out from the list each time, and never stored: a placed prop records only the slots
//! that hold an image or a library texture whole (`PlacedProp.slots`). Its Update and Revert work it out again, after any packing.
//!
//! **What moves.** Only the sheets that hold nothing but such pictures are packed again to take a new one. When the slots run out, all
//! of the palette is, as when a texture is added; it is refused only when that doesn't do. No picture is scaled. In a prop library
//! pictures get slots of their own while there are any: a sheet there that changes makes each prop on it out of date.
//!
//! **A sheet painted in layers** (carry_stacks.rs) comes whole, as one texture, however little of it the faces show: its layers are to be
//! edited here. From then on it is drawn from them at whatever size they have, so a picture it is known by always means all of it. When
//! the strips of a trim sheet have moved here, a copied face goes with its strip (`Relaid`).
//!
//! Prior art: a texture atlas with a content-addressed index, as glyph caches have (one entry a source and rect, found before drawn).

use crate::build::carry_stacks::{strips_of, Sheet, Sheets};
use crate::build::kit::{carry_slots_beside, faces_of, has_image, remap_mesh, remap_part, remap_with, same_slot, slot_text, CarriedSlots, CarryRefusal, SlotMap, SlotWords};
use crate::checks::memory::palette_image_bytes;
use crate::companion::placed_props::cached_slot;
use crate::companion::surface_paint::stack_of;
use crate::companion::surface_sheets::TrimRecipe;
use crate::companion::surface::{next_texture_id, surface_of};
use crate::companion::{CachedProp, Companion, Depth, LibraryPicture, SurfaceEntry, SurfaceTexture, Text, TexturePlace, TextureSource};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::geometry::{decode_face_attr, encode_face_attr};
use crate::format::header::{empty_slots, shown_slot, Slot, Stored, IMAGE_WRITE_LIMIT_PX, LIBRARY_TEXTURE_COUNT, PALETTE_SIZE};
use crate::format::parts::{Part, PartId, PartList};
use crate::given::plural;
use crate::js::jsnum::{parse_js_number, to_js_string};
use crate::js::map::{JsMap, JsSet};
use crate::mesh::{Columns, Mesh};
use crate::model::change::{parts_between, ChangeEvent};
use crate::texture::image::{png_size, thousands, Image};
use crate::texture::make_room::may_pack_all;
use crate::texture::pack::{pack_for, ExtraTexture, PackOptions, Packed, Placing};
use crate::texture::paint::sha256::sha256;
use crate::texture::sheets::trim::relay_faces;
use crate::texture::source_crop::cut;
use crate::texture::surface_state::{faces_by_slot, placed_on, with_entry, write_faces, SurfaceSources};
use crate::vec3::Vec2;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError, Weak};

/// The slot that shows the hull's plating when it holds no image.
const MATERIAL_SLOT: u8 = 1;
/// How far past a piece's edge, in its pixels, a face may reach and still be on it: the rounding of UVs on a large image.
pub(crate) const PAST_EDGE_PX: f64 = 0.5;
/// How far past 0 to 1 a UV may run and its image still count as laid once, as Pack has it (texture/pack.rs).
const PAST_UNIT: f64 = 1e-4;

type Palette = [Slot; PALETTE_SIZE];

/// The name a stored image goes by, worked out once.
pub fn hash_of(png: &Stored) -> Text {
    png.png.memo.get_or_init(Box::default).sha256.get_or_init(|| Text::from(sha256(&png.png.bytes))).clone()
}

/// Whether two stored images are one picture, whatever their bytes. Each is decoded once at most, and only beside one of its own size;
/// one that can't be decoded is like no other.
pub(crate) fn same_pixels(a: &Stored, b: &Stored) -> bool {
    let pixels = |p: &Stored| p.png.memo.get_or_init(Box::default).pixels.get_or_init(|| Image::from_png(&p.png.bytes).ok().map(|i| Text::from(sha256(&i.data)))).clone();
    a.png.bytes == b.png.bytes || png_size(&a.png.bytes).ok().zip(png_size(&b.png.bytes).ok()).is_some_and(|(x, y)| x == y) && pixels(a).is_some_and(|x| pixels(b) == Some(x))
}

/// The palette of a prop as last read: a slot it doesn't name (no member uses it) holds nothing.
pub(crate) fn cached_slots(p: &CachedProp) -> Arc<Palette> {
    let read = || {
        let mut slots = empty_slots([LIBRARY_TEXTURE_COUNT; PALETTE_SIZE]);
        for (i, slot) in slots.iter_mut().enumerate() {
            if let Some(s) = p.palette.get(&Text::from(i.to_string())).and_then(|t| cached_slot(&t.to_string())) {
                *slot = s;
            }
        }
        Arc::new(slots)
    };
    p.checked.1 .0.get_or_init(read).clone()
}

fn image_of(s: &Slot) -> Option<&Stored> {
    s.image.as_ref().filter(|_| has_image(s))
}

// ------------------------------------------------------------------ where a picture is

/// A part of a source image and where it lies here.
#[derive(Clone, PartialEq, Debug)]
pub struct Piece {
    pub slot: u8,
    /// The source image's size.
    size: Vec2,
    /// The part of it, x, y, w, h.
    rect: [f64; 4],
    /// Where that part starts on this ship's image, its size there, and that image's size.
    at: Vec2,
    to: Vec2,
    sheet: Vec2,
}

impl Piece {
    /// All of the image, with nothing beside it: its faces keep their UVs, and may repeat it.
    fn is_whole(&self) -> bool {
        self.at == [0.0; 2] && self.sheet == self.to && self.rect == [0.0, 0.0, self.size[0], self.size[1]]
    }

    fn holds(&self, b: &Reach) -> bool {
        let [x, y, w, h] = self.rect;
        self.is_whole() || !b.repeats && b.px[0] >= x - PAST_EDGE_PX && b.px[1] >= y - PAST_EDGE_PX && b.px[2] <= x + w + PAST_EDGE_PX && b.px[3] <= y + h + PAST_EDGE_PX
    }

    /// A corner's UV on the source image, on this ship's: inside the piece, whatever its rounding.
    fn lay(&self, [u, v]: Vec2) -> Vec2 {
        let [x, y, w, h] = self.rect;
        let px = ((u * self.size[0]).clamp(x, x + w) - x) * (self.to[0] / w) + self.at[0];
        let py = (((1.0 - v) * self.size[1]).clamp(y, y + h) - y) * (self.to[1] / h) + self.at[1];
        [px / self.sheet[0], 1.0 - py / self.sheet[1]].map(|x| f64::from(x as f32))
    }
}

/// What of an image a face shows: [x0, y0, x1, y1] in its pixels, or that it runs past it.
#[derive(Clone, Copy)]
pub(crate) struct Reach {
    pub px: [f64; 4],
    pub repeats: bool,
}

pub(crate) fn reach(m: &Mesh, f: u32, [w, h]: Vec2) -> Reach {
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    let mut repeats = false;
    for c in m.corners(f) {
        let uv = m.uv.at(c);
        repeats |= !uv.iter().all(|x| (-PAST_UNIT..=1.0 + PAST_UNIT).contains(x));
        for k in 0..2 {
            lo[k] = lo[k].min(uv[k]);
            hi[k] = hi[k].max(uv[k]);
        }
    }
    Reach { px: [lo[0] * w, (1.0 - hi[1]) * h, hi[0] * w, (1.0 - lo[1]) * h], repeats }
}

/// The pieces of `palette`'s image `sha256` that the textures of `list` hold, each with its texture.
fn pieces_of<'t>(palette: &Palette, list: &'t [SurfaceTexture], sha256: &Text) -> Vec<(&'t SurfaceTexture, Piece)> {
    let mut out = vec![];
    for t in list {
        let (Some(place), Some(known)) = (t.place, &t.pictures) else { continue };
        let Some(sheet) = palette.get(usize::from(place.slot)).and_then(image_of).and_then(|i| png_size(&i.png.bytes).ok()) else { continue };
        let on = place.rect.map_or([0.0, 0.0, sheet[0], sheet[1]], |r| r.map(f64::from));
        for p in known.iter().filter(|p| p.sha256 == *sha256) {
            let (rect, mut at, mut to) = (p.rect.map(f64::from), p.at.map(f64::from), p.laid().map(f64::from));
            if let Some(of) = p.sheet {
                let by = [on[2] / f64::from(of[0]), on[3] / f64::from(of[1])];
                (at, to) = ([at[0] * by[0], at[1] * by[1]], [to[0] * by[0], to[1] * by[1]]);
            } else if matches!(t.source, TextureSource::Stack(_)) {
                (at, to) = ([0.0; 2], [on[2], on[3]]);
            }
            // A list that another program's change left behind says nothing.
            let fits = at[0] + to[0] <= on[2] && at[1] + to[1] <= on[3] && on[0] + on[2] <= sheet[0] && on[1] + on[3] <= sheet[1];
            if fits {
                out.push((t, Piece { slot: place.slot as u8, size: p.size.map(f64::from), rect, at: [on[0] + at[0], on[1] + at[1]], to, sheet }));
            }
        }
    }
    out
}

/// Where the faces of parts from another design go here: a slot that holds their image or library texture whole, or a piece of a
/// sheet.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Shown {
    slots: BTreeMap<u8, u8>,
    pieces: BTreeMap<u8, Vec<Piece>>,
    strips: Vec<Relaid>,
    /// The ship without its parts, whose palette the strips' sheets are on.
    ship: Bare,
}

/// A trim sheet here whose strips aren't those the source's faces were laid for: each face goes with its strip.
#[derive(Clone, PartialEq, Debug)]
struct Relaid {
    slot: u8,
    from: Arc<TrimRecipe>,
    to: Arc<TrimRecipe>,
}

/// Two of these are always equal: what a face shows doesn't depend on the rest of the ship.
#[derive(Clone, Default)]
struct Bare(Option<Arc<Design>>);

impl PartialEq for Bare {
    fn eq(&self, _: &Bare) -> bool {
        true
    }
}

impl std::fmt::Debug for Bare {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a ship's palette")
    }
}

impl Shown {
    /// By the slots `from` that are known, and what the list of `d` holds of the images of `source`. A slot that still holds the very
    /// image goes first, and one whose image was replaced here stays when the list knows no other place.
    pub fn of(d: &Design, c: &Companion, source: &Palette, from: &BTreeMap<u8, u8>) -> Shown {
        Shown::by(&d.head.header.slots, c, source, from).in_ship(d)
    }

    fn by(palette: &Palette, c: &Companion, source: &Palette, from: &BTreeMap<u8, u8>) -> Shown {
        let mut out = Shown { slots: from.clone(), ..Shown::default() };
        let list = c.surface.as_ref().map_or(&[][..], |s| &s.textures[..]);
        let any = list.iter().any(|t| t.place.is_some() && t.pictures.is_some());
        for (s, slot) in (0u8..).zip(source) {
            let to = from.get(&s).copied();
            if to.is_some_and(|t| same_slot(slot, s, &palette[usize::from(t)], t)) {
                continue;
            }
            match image_of(slot) {
                Some(image) if any => {
                    let hash = hash_of(image);
                    let there = pieces_of(palette, list, &hash);
                    for (t, p) in &there {
                        let laid = t.pictures.iter().flat_map(|l| l.iter()).find(|p| p.sha256 == hash).and_then(|p| p.strips.as_ref());
                        let stack = c.surface.as_ref().and_then(|e| stack_of(e, t));
                        let (Some(laid), Some(now)) = (laid, stack.as_deref().and_then(strips_of)) else { continue };
                        if !same_layout(laid, now) && !out.strips.iter().any(|x| x.slot == p.slot) {
                            out.strips.push(Relaid { slot: p.slot, from: laid.clone(), to: Arc::new(now.clone()) });
                        }
                    }
                    let there: Vec<Piece> = there.into_iter().map(|x| x.1).collect();
                    if !there.is_empty() {
                        out.pieces.insert(s, there);
                    }
                }
                // A library texture that a pack gave another slot.
                None if to.is_some() => {
                    if let Some(t) = (0..PALETTE_SIZE as u8).find(|t| same_slot(slot, s, &palette[usize::from(*t)], *t)) {
                        out.slots.insert(s, t);
                    }
                }
                _ => {}
            }
        }
        out
    }

    /// With the ship whose slots it names, for its strips.
    fn in_ship(mut self, d: &Design) -> Shown {
        if !self.strips.is_empty() {
            self.ship = Bare(Some(with_only(d, vec![])));
        }
        self
    }

    /// The slots that hold an image or library texture whole, by the source's.
    pub fn slots(&self) -> &BTreeMap<u8, u8> {
        &self.slots
    }

    /// Every slot here that a source slot in `used` may go to.
    pub fn slots_shown(&self, used: impl IntoIterator<Item = u8>) -> Vec<u8> {
        used.into_iter().flat_map(|s| self.pieces.get(&s).into_iter().flatten().map(|p| p.slot).chain(self.slots.get(&s).copied())).collect()
    }

    /// Whether every face of `parts` on the source's slot `s` has a piece to go on.
    fn covers(&self, parts: &[&Arc<Part>], s: u8) -> Result<bool, SohError> {
        Ok(self.pieces.contains_key(&s) && faces_on(parts, s)?.into_iter().all(|(m, f)| self.piece(m, f, s).is_some()))
    }

    fn piece(&self, m: &Mesh, f: u32, slot: u8) -> Option<&Piece> {
        let there = self.pieces.get(&slot)?;
        let b = reach(m, f, there.first()?.size);
        there.iter().find(|p| p.holds(&b))
    }

    /// A copied part with its faces where they go here, every state's.
    pub fn on(&self, p: &Arc<Part>) -> Result<Arc<Part>, SohError> {
        let map: SlotMap = self.slots.iter().map(|(k, v)| (*k, *v)).collect();
        if self.pieces.is_empty() {
            return remap_part(p, &map);
        }
        self.on_strips(remap_with(p, &|m| self.mesh_on(m, &map))?)
    }

    /// `p`, whose faces lie where the strips of its trim sheets were, with each on its strip where that is now.
    fn on_strips(&self, p: Arc<Part>) -> Result<Arc<Part>, SohError> {
        let Some(ship) = self.ship.0.as_ref().filter(|_| !self.strips.is_empty()) else { return Ok(p) };
        let (id, mut alone) = (p.id, with_only(ship, vec![p.clone()]));
        for x in &self.strips {
            let sheet = on_slot(x.slot);
            let laid = match relay_faces(&alone, &sheet, &x.from, &x.to, &crate::companion::Rec::new(), &HashSet::<PartId>::new()) {
                Ok(x) => x,
                // The strip of some face is gone here: where the user put that face can't be told, so it reads as painted here.
                Err(e) if e.kind == "SohError" => continue,
                Err(e) => return Err(e),
            };
            if !laid.changes.is_empty() {
                alone = write_faces(&alone, &laid.changes)?;
            }
        }
        Ok(alone.parts.held(id).cloned().unwrap_or(p))
    }

    fn mesh_on(&self, m: &Arc<Mesh>, map: &SlotMap) -> Result<Option<Arc<Mesh>>, SohError> {
        let shown = (0..m.attrs.blocks()).map(|n| Ok(shown_slot(decode_face_attr(m.attrs.block(n))?.tex_index))).collect::<Result<Vec<u8>, SohError>>()?;
        let slot_of = |f: u32| shown[m.attrs.block_of(f)];
        let onto: Vec<(u32, &Piece)> = (0..m.faces()).filter_map(|f| Some((f, self.piece(m, f, slot_of(f))?))).collect();
        // The faces on slots first; those on pieces are written over that.
        let rest = remap_mesh(m, map)?;
        if onto.is_empty() {
            return Ok(rest);
        }
        let base = rest.as_ref().unwrap_or(m);
        let mut c = Columns::of(base);
        c.uv = m.uv.set(onto.iter().filter(|(_, p)| !p.is_whole()).flat_map(|(f, p)| m.corners(*f).map(|k| (k, p.lay(m.uv.at(k))))));
        let mut made: HashMap<(usize, u8), Vec<u8>> = HashMap::new();
        for (f, p) in &onto {
            let block = m.attrs.block_of(*f);
            if let std::collections::hash_map::Entry::Vacant(e) = made.entry((block, p.slot)) {
                // As Pack writes it (texture/surface_state.rs with_slots_and_uvs), so that a packed face is no change of its own.
                let mut a = decode_face_attr(m.attrs.block(block))?;
                let same = a.tex_index == Some(p.slot);
                a.tex_index = Some(p.slot);
                e.insert(if same { m.attrs.block(block).to_vec() } else { encode_face_attr(&a) });
            }
        }
        c.set_attrs(onto.iter().map(|(f, p)| (*f, &made[&(m.attrs.block_of(*f), p.slot)][..])));
        Ok(Some(c.finish(Some(m))))
    }
}

/// Whether two trim sheets have the same strips in the same places.
fn same_layout(a: &TrimRecipe, b: &TrimRecipe) -> bool {
    let strip = |s: &crate::companion::surface_sheets::TrimStrip| (s.id.clone(), s.kind, s.height_ft, s.picture.as_ref().map(|p| p.width_ft), s.pattern.map(|p| p.spacing_ft));
    a.density == b.density && a.width_ft == b.width_ft && a.px_per_ft == b.px_per_ft && a.strips.iter().map(strip).eq(b.strips.iter().map(strip))
}

/// The ship with these parts and no others.
fn with_only(d: &Design, parts: Vec<Arc<Part>>) -> Arc<Design> {
    d.with_parts(PartList::new(parts.into()))
}

/// A texture that has slot `slot` to itself, as `relay_faces` asks for one.
fn on_slot(slot: u8) -> SurfaceTexture {
    SurfaceTexture {
        id: Text::from("tex-1"),
        name: Text::from(""),
        source: TextureSource::Slot(slot.into()),
        depth: Depth::Auto,
        dither: false,
        repeats: true,
        place: Some(TexturePlace { slot: slot.into(), rect: None }),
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

// ------------------------------------------------------------------ what comes in

/// Parts of another design, about to be placed.
pub struct Incoming<'a> {
    /// The palette their faces are on.
    pub palette: &'a Palette,
    pub parts: Vec<&'a Arc<Part>>,
    /// The texture list of their design, when it is at hand: a piece of a sheet there comes as a whole.
    pub list: Option<&'a SurfaceEntry>,
    /// The slots a placed prop's faces are on already.
    pub from: BTreeMap<u8, u8>,
    /// Their sheets that are painted in layers, when those are to come along.
    pub sheets: Option<&'a Sheets>,
    /// Each image comes whole, as one that repeats does (LibraryInput.whole).
    pub whole: bool,
}

/// An image that comes in: what is shown of it, and by which source slot.
struct Wanted<'a> {
    slot: u8,
    source: &'a Slot,
    size: Vec2,
    repeats: bool,
    /// What the faces show of it that isn't here: [x0, y0, x1, y1].
    boxes: Vec<[f64; 4]>,
    /// The sheets painted in layers that they show, each to come whole and by itself.
    sheets: Vec<&'a Sheet>,
}

/// The slots some parts show, in rising order; those whose states don't decode show none (the copying refuses them).
fn slots_of(parts: &[&Arc<Part>]) -> Result<BTreeSet<u8>, SohError> {
    let mut used = JsSet::new();
    for m in parts.iter().filter_map(|p| faces_of(p)).flatten() {
        crate::build::kit::add_slots(&mut used, m)?;
    }
    Ok(used.iter().copied().collect())
}

/// Where the faces of `inc` go in `d`, whose pictures came by `bring`: on the pieces there are, else on slots, into which what is
/// missing is carried (kit.rs carry_slots). `taken`: slots that aren't free, whatever `d` says.
pub(crate) fn carry(d: &Arc<Design>, c: &Companion, inc: &Incoming<'_>, taken: &[u8], w: &SlotWords<'_>) -> Result<(CarriedSlots, Shown), CarryRefusal> {
    let own = &d.head.header.slots;
    let shown = Shown::of(d, c, inc.palette, &inc.from);
    let mut need = JsSet::new();
    for s in slots_of(&inc.parts)?.into_iter().filter(|s| !inc.from.contains_key(s)) {
        let whole = (0u8..).zip(own).any(|(t, slot)| same_slot(&inc.palette[usize::from(s)], s, slot, t));
        if whole || !shown.covers(&inc.parts, s)? {
            need.add(s);
        }
    }
    // Slot 0 is pinned from the start and yet the last a texture falls back to, as it always was.
    let pinned = c.surface.iter().flat_map(|s| s.pins.iter().copied()).filter(|p| *p != 0);
    let taken: Vec<u8> = taken.iter().copied().chain(pinned).collect();
    let carried = carry_slots_beside(d, inc.palette, &need, &taken, w)?;
    let mut slots = inc.from.clone();
    slots.extend(carried.map.iter().map(|(k, v)| (*k, *v)));
    let shown = Shown::by(&carried.palette, c, inc.palette, &slots).in_ship(d);
    Ok((carried, shown))
}

/// What bringing pictures made: the ship with them on its sheets.
#[derive(Clone)]
pub struct Brought {
    pub design: Arc<Design>,
    pub companion: Arc<Companion>,
    /// None when nothing had to be done; the list alone may have changed (pictures found by their pixels).
    list: Option<Arc<SurfaceEntry>>,
    pub change: ChangeEvent,
    /// The pictures that came, and those that were here already.
    pub new: usize,
    pub had: usize,
    /// The whole palette was packed to make room.
    pub all_packed: bool,
}

impl Brought {
    fn nothing(d: &Arc<Design>, c: &Arc<Companion>, list: Option<Arc<SurfaceEntry>>, had: usize) -> Brought {
        let companion = list.as_ref().map_or_else(|| c.clone(), |l| with_entry(c, l));
        Brought { design: d.clone(), companion, list, change: ChangeEvent::nothing(), new: 0, had, all_packed: false }
    }

    /// Whether the ship's palette changed.
    pub fn is_new(&self) -> bool {
        self.new > 0 || self.all_packed
    }

    /// The companion of an edit that started from this ship, with its texture list: `c` has what the edit's runner did since.
    pub fn record(&self, c: &Arc<Companion>) -> Arc<Companion> {
        let Some(list) = &self.list else { return c.clone() };
        let entry = c.surface.as_ref().map_or_else(|| list.clone(), |s| Arc::new(SurfaceEntry { textures: list.textures.clone(), stacks: list.stacks.clone(), unsaved: list.unsaved.clone(), ..(**s).clone() }));
        with_entry(c, &entry)
    }

    /// An edit's own change, from this ship on, as one from the ship before it.
    pub fn told(&self, own: ChangeEvent) -> ChangeEvent {
        if self.is_new() { crate::model::change::merge_changes(&self.change, &own) } else { own }
    }
}

/// The last answer, for the next trial of the same edit: a panel places the same prop again at each change.
struct Kept {
    d: Weak<Design>,
    c: Weak<Companion>,
    asked: Vec<Asked>,
    out: Brought,
}
/// One incoming design's part of a question: its images, how its faces use them and the slots it has.
type Asked = (Vec<(u8, u16, Option<Text>, u64)>, BTreeMap<u8, u8>, Vec<TexturePlace>, Vec<(u8, [u16; 4])>, bool);
static LAST: Mutex<Option<Kept>> = Mutex::new(None);

fn asked(inc: &Incoming<'_>) -> Result<Asked, SohError> {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut by_slot: BTreeMap<u8, DefaultHasher> = BTreeMap::new();
    for m in inc.parts.iter().filter_map(|p| faces_of(p)).flatten() {
        let shown = (0..m.attrs.blocks()).map(|n| Ok(shown_slot(decode_face_attr(m.attrs.block(n))?.tex_index))).collect::<Result<Vec<u8>, SohError>>()?;
        for f in 0..m.faces() {
            let h = by_slot.entry(shown[m.attrs.block_of(f)]).or_default();
            m.corners(f).for_each(|c| m.uv.at(c).iter().for_each(|x| x.to_bits().hash(h)));
        }
    }
    let one = |(s, h): (u8, DefaultHasher)| {
        let slot = &inc.palette[usize::from(s)];
        (s, slot.tex_lib_id, image_of(slot).map(hash_of), h.finish())
    };
    Ok((by_slot.into_iter().map(one).collect(), inc.from.clone(), inc.list.iter().flat_map(|l| l.textures.iter().filter_map(|t| t.place)).collect(), inc.sheets.iter().flat_map(|s| s.all.iter().map(|x| (x.slot, x.rect))).collect(), inc.whole))
}

/// Brings the pictures of `incoming` that `d` lacks onto its shared sheets, and makes room for what needs a slot of its own, so that
/// `carry` finds a place for all of it. Refused, in `w`'s words, when it doesn't fit even with everything packed.
pub(crate) fn bring(d: &Arc<Design>, c: &Arc<Companion>, incoming: &[Incoming<'_>], w: &SlotWords<'_>) -> Result<Brought, SohError> {
    let ask = incoming.iter().map(asked).collect::<Result<Vec<_>, _>>()?;
    let (dw, cw) = (Arc::downgrade(d), Arc::downgrade(c));
    if let Some(k) = LAST.lock().unwrap_or_else(PoisonError::into_inner).as_ref().filter(|k| k.d.ptr_eq(&dw) && k.c.ptr_eq(&cw) && k.asked == ask) {
        return Ok(k.out.clone());
    }
    let out = bring_now(d, c, incoming, w)?;
    if out.is_new() {
        *LAST.lock().unwrap_or_else(PoisonError::into_inner) = Some(Kept { d: dw, c: cw, asked: ask, out: out.clone() });
    }
    Ok(out)
}

fn bring_now(d: &Arc<Design>, c: &Arc<Companion>, incoming: &[Incoming<'_>], w: &SlotWords<'_>) -> Result<Brought, SohError> {
    let palette = &d.head.header.slots;
    let entry = surface_of(d, c)?;
    let mut look = Look { d, entry: &entry, list: None, images: HashMap::new(), held: HashSet::new(), whole: HashMap::new(), had: 0 };
    let mut wanted: JsMap<Text, Wanted> = JsMap::new();
    // Library textures no slot shows, or only one that no face uses.
    let mut plain: Vec<(u8, &Slot)> = vec![];
    for inc in incoming {
        for s in slots_of(&inc.parts)? {
            let slot = &inc.palette[usize::from(s)];
            let Some(image) = image_of(slot) else {
                let listed = plain.iter().any(|(_, p)| p.tex_lib_id == slot.tex_lib_id);
                if s != MATERIAL_SLOT && slot.tex_lib_id < LIBRARY_TEXTURE_COUNT && !listed {
                    plain.push((s, slot));
                }
                continue;
            };
            let hash = hash_of(image);
            // One that was replaced here stays as the user has it.
            let own = inc.from.get(&s).filter(|t| has_image(&palette[usize::from(**t)]));
            if own.is_some() && !entry.textures.iter().any(|t| t.pictures.iter().any(|l| l.iter().any(|p| p.sha256 == hash))) {
                continue;
            }
            let size = png_size(&image.png.bytes)?;
            let same = (0u8..).zip(palette).find(|(t, p)| same_slot(slot, s, p, *t)).map(|x| usize::from(x.0));
            let there: Vec<Piece> = pieces_of(palette, &entry.textures, &hash).into_iter().map(|x| x.1).collect();
            let own: Vec<&Sheet> = inc.sheets.iter().flat_map(|x| &x.all).filter(|x| x.slot == s).collect();
            let mut layered: Vec<&Sheet> = vec![];
            let mut missing: Vec<[f64; 4]> = vec![];
            let mut repeats = false;
            for (m, f) in faces_on(&inc.parts, s)? {
                let b = reach(m, f, size);
                repeats |= b.repeats;
                match there.iter().position(|p| p.holds(&b)) {
                    Some(i) if same.is_none() => look.hold(&hash, i),
                    _ => match own.iter().find(|x| x.holds(&b.px, b.repeats)) {
                        Some(x) if layered.iter().any(|y| std::ptr::eq(*x, *y)) => {}
                        Some(x) => layered.push(x),
                        None => missing.push(b.px),
                    },
                }
            }
            if let Some(t) = same {
                *look.whole.entry(t).or_default() |= repeats;
                look.had += 1;
                continue;
            }
            if missing.is_empty() && layered.is_empty() {
                continue;
            }
            let pieces: Vec<[f64; 4]> = inc.list.iter().flat_map(|l| placed_on(l, u16::from(s))).filter_map(|t| t.place?.rect).map(|r| r.map(f64::from)).collect();
            let boxes = missing.into_iter().map(|b| on_piece(&b, &pieces, size));
            let to = wanted.get_or_set(hash, || Wanted { slot: s, source: slot, size, repeats: false, boxes: vec![], sheets: vec![] });
            to.repeats |= repeats || inc.whole || inc.sheets.is_some_and(|x| x.has_strips(s));
            to.boxes.extend(boxes);
            layered.retain(|x| !to.sheets.iter().any(|y| y.rect == x.rect));
            to.sheets.extend(layered);
        }
    }

    // ---- what the ship has under no name, by its pixels; the rest has to come
    let mut extras: Vec<ExtraTexture> = vec![];
    let mut apart: Vec<ExtraTexture> = vec![];
    let unused = c.unused.as_ref().and_then(|u| u.surface.as_deref());
    let first = next_texture_id(&entry, unused);
    let first = parse_js_number(first.as_str().and_then(|s| s.strip_prefix("tex-")).unwrap_or(""));
    let mut made = 0.0;
    let mut texture = |slot: &Slot, s: u8, repeats: bool, pictures: Option<LibraryPicture>| {
        made += 1.0;
        SurfaceTexture {
            id: Text::from(format!("tex-{}", to_js_string(first + made - 1.0))),
            name: slot.name.as_ref().filter(|_| pictures.is_some()).map_or_else(|| Text::from(slot_name(slot, s)), |n| Text::from_units(n)),
            source: TextureSource::Slot(u16::from(s)),
            depth: Depth::Auto,
            dither: false,
            repeats,
            place: None,
            crop: None,
            source_hash: None,
            pictures: pictures.map(|p| Arc::new(vec![p])),
            from: None,
            trim: None,
            game: None,
            no_source: false,
            extra: None,
        }
    };
    let extra = |texture: SurfaceTexture, picture: Option<Image>, library: Option<f64>, tiles: bool| ExtraTexture { texture, is_new: true, picture, stored: None, library, faces: vec![], uvs: vec![], tiles };
    for (hash, x) in wanted.iter() {
        let Some(image) = image_of(x.source) else { continue };
        let limit = f64::from(IMAGE_WRITE_LIMIT_PX);
        if x.size.iter().any(|v| *v > limit) {
            // Larger than any the game stores: it comes as it is, and the checks say so.
            continue;
        }
        let whole = [0.0, 0.0, x.size[0], x.size[1]];
        let img = Image::from_png(&image.png.bytes)?;
        let known = |r: &[f64; 4], at: Vec2| LibraryPicture { sha256: hash.clone(), size: x.size.map(|v| v as u16), rect: r.map(|v| v as u16), at: at.map(|v| v as u16), to: None, sheet: None, strips: None };
        if look.find_whole(&img, &x.sheets.iter().find(|s| s.is_whole()).map_or_else(|| known(&whole, [0.0; 2]), |s| s.picture()))? {
            continue;
        }
        for s in &x.sheets {
            let r = s.rect.map(f64::from);
            let tiles = s.is_whole() && (x.repeats || s.texture.repeats);
            let own = SurfaceTexture { name: s.texture.name.clone(), depth: s.texture.depth, dither: s.texture.dither, ..texture(x.source, x.slot, tiles, Some(s.picture())) };
            let part = if s.is_whole() { img.clone() } else { cut(&img, &r)? };
            if tiles { &mut apart } else { &mut extras }.push(extra(own, Some(part), None, tiles));
        }
        if x.boxes.is_empty() {
            continue;
        }
        if x.repeats {
            apart.push(extra(texture(x.source, x.slot, true, Some(known(&whole, [0.0; 2]))), Some(img), None, true));
            continue;
        }
        for r in regions(&x.boxes) {
            let part = if r == whole { img.clone() } else { cut(&img, &r)? };
            if !look.find_part(&part, &|at| known(&r, at))? {
                extras.push(extra(texture(x.source, x.slot, false, Some(known(&r, [0.0; 2]))), Some(part), None, false));
            }
        }
    }
    let Look { list, held, whole, had, .. } = look;
    let list = list.map(|t| Arc::new(SurfaceEntry { textures: Arc::new(t), ..(*entry).clone() }));
    let same = Brought::nothing(d, c, list, had + held.len());
    let brought = |p: Packed, new: usize, all: bool| -> Brought {
        let companion = with_entry(c, &p.entry);
        let mut ids = parts_between(d, &p.design);
        // The palette is in the header, which only a design change covers.
        ids.added.clear();
        let change = ChangeEvent::design(ids);
        Brought { design: p.design, companion, list: Some(p.entry), change, new, had: same.had, all_packed: all }
    };
    // A library keeps a slot a picture while it can.
    if (extras.is_empty() || c.library.is_some()) && fits(&same, incoming, w).is_ok() {
        return Ok(same);
    }

    // ---- onto the sheets that hold nothing but such pictures, or a new one
    let by_slot = faces_by_slot(&same.design, w.what)?;
    let entry = surface_of(&same.design, &same.companion)?;
    let pinned = |s: usize| entry.pins.iter().any(|p| usize::from(*p) == s);
    let is_sheet = |s: usize| {
        let mut on = placed_on(&entry, s as u16).peekable();
        on.peek().is_some() && on.all(|t| t.pictures.is_some() && t.place.is_some_and(|p| p.rect.is_some()) && matches!(t.source, TextureSource::Slot(_)))
    };
    let sheets: Vec<usize> = (0..PALETTE_SIZE).filter(|s| !pinned(*s) && has_image(&palette[*s]) && is_sheet(*s)).collect();
    // An image no face shows is still the user's, and slot 1 with none the hull's.
    let idle = |s: &usize| (*s == usize::from(MATERIAL_SLOT) && !has_image(&palette[*s])) || (has_image(&palette[*s]) && by_slot[*s].is_empty() && !sheets.contains(s));
    let keep: Vec<usize> = (0..PALETTE_SIZE).filter(idle).collect();
    let originals = Originals { by_hash: originals(c, incoming), read: RefCell::default() };
    let original = |p: &LibraryPicture| originals.get(p);
    let none = SurfaceSources::new();
    let pack = |extra: &[ExtraTexture<'_>], placing: &Placing<'_>| pack_for(&same.design, &same.companion, &none, &PackOptions::default(), extra, Some(placing));
    if !extras.is_empty() {
        let placing = Placing { only: Some(&sheets), keep: keep.clone(), held: held.clone(), original: Some(&original), ..Placing::default() };
        if let Ok(p) = pack(&extras, &placing) {
            let b = brought(p, extras.len(), false);
            if fits(&b, incoming, w).is_ok() {
                return Ok(told(d, b, incoming));
            }
        }
    }

    // ---- everything packed, what needs a slot of its own among it, once nothing cheaper makes room
    if !may_pack_all() {
        return Err(SohError::new(format!("{}: no slot is free. Nothing was changed.", w.what)).for_room(1));
    }
    let new = extras.len();
    let shows = |x: &Slot| (0..PALETTE_SIZE).any(|s| same_slot(x, u8::MAX, &palette[s], s as u8) && (pinned(s) || !by_slot[s].is_empty()));
    for (s, x) in plain.into_iter().filter(|(_, x)| !shows(x)) {
        apart.push(extra(texture(x, s, true, None), None, Some(f64::from(x.tex_lib_id)), true));
    }
    extras.append(&mut apart);
    let placing = Placing { keep: keep.clone(), held, whole, original: Some(&original), ..Placing::default() };
    let packed = pack(&extras, &placing);
    let short = placing.short.get();
    let error = match packed {
        Ok(p) => {
            let b = brought(p, new, true);
            match fits(&b, incoming, w) {
                Ok(()) => return Ok(told(d, b, incoming)),
                Err(e) => e.for_room(1),
            }
        }
        // Too few slots, or a part whose states can't be read, or more pixels than one step takes.
        Err(e) => match short {
            Some(short) => no_room(&entry, palette, &keep, &extras, short, w),
            None => SohError { message: format!("{}: {}", w.what, e.message.trim_start_matches("Pack: ").trim_start_matches("can't plan the palette: ")), ..e },
        },
    };
    Err(error)
}

/// Whether `carry` finds a place for all of `incoming`, one after the other. The plating's own refusal is left to the step, which may
/// leave out the one prop it concerns.
fn fits(b: &Brought, incoming: &[Incoming<'_>], w: &SlotWords<'_>) -> Result<(), SohError> {
    carry_all(b, incoming, w, |_| {}).map(|_| ())
}

/// The ship with what all of `incoming` needs in its slots, and the slots each shows told to `each`.
fn carry_all(b: &Brought, incoming: &[Incoming<'_>], w: &SlotWords<'_>, mut each: impl FnMut(&[u8])) -> Result<Arc<Design>, SohError> {
    let (mut cur, mut taken) = (b.design.clone(), vec![]);
    for inc in incoming {
        match carry(&cur, &b.companion, inc, &taken, w) {
            Ok((carried, shown)) => {
                let on = shown.slots_shown(slots_of(&inc.parts)?);
                each(&on);
                taken.extend(on);
                if carried.added > 0 {
                    cur = carried.put(&cur)?;
                }
            }
            Err(CarryRefusal::Plating(_)) => {}
            Err(CarryRefusal::Other(e)) => return Err(e),
        }
    }
    Ok(cur)
}

/// The images that come in or that a placed prop came with, by name.
fn originals(c: &Companion, incoming: &[Incoming<'_>]) -> HashMap<Text, Stored> {
    let cached: Vec<Arc<Palette>> = c.props.iter().flat_map(|p| p.libraries.values()).flat_map(|l| l.cache.values()).map(|p| cached_slots(p)).collect();
    let all = incoming.iter().map(|i| i.palette).chain(cached.iter().map(|p| &**p)).flatten();
    all.filter_map(image_of).map(|i| (hash_of(i), i.clone())).collect()
}

struct Originals {
    by_hash: HashMap<Text, Stored>,
    read: RefCell<HashMap<Text, Option<Image>>>,
}

impl Originals {
    fn get(&self, p: &LibraryPicture) -> Option<Image> {
        let mut read = self.read.borrow_mut();
        let whole = read.entry(p.sha256.clone()).or_insert_with(|| Image::from_png(&self.by_hash.get(&p.sha256)?.png.bytes).ok()).as_ref()?;
        ([whole.width, whole.height] == p.size.map(u32::from)).then(|| cut(whole, &p.rect.map(f64::from)).ok())?
    }
}

/// What an unnamed image or a library texture is called in the list.
fn slot_name(slot: &Slot, s: u8) -> String {
    if has_image(slot) { format!("Image {s}") } else { crate::knowledge::textures::library_texture_name(slot.tex_lib_id).to_owned() }
}

/// The faces of some parts on slot `s`.
pub(crate) fn faces_on<'a>(parts: &[&'a Arc<Part>], s: u8) -> Result<Vec<(&'a Arc<Mesh>, u32)>, SohError> {
    let mut out = vec![];
    for m in parts.iter().filter_map(|p| faces_of(p)).flatten() {
        let on = (0..m.attrs.blocks()).map(|n| Ok(shown_slot(decode_face_attr(m.attrs.block(n))?.tex_index) == s)).collect::<Result<Vec<bool>, SohError>>()?;
        out.extend((0..m.faces()).filter(|f| on[m.attrs.block_of(*f)]).map(|f| (m, f)));
    }
    Ok(out)
}

// ------------------------------------------------------------------ the parts of an image to bring

/// The box a face shows as whole pixels, or the piece of its own design's sheet that it lies on.
fn on_piece(b: &[f64; 4], pieces: &[[f64; 4]], [w, h]: Vec2) -> [f64; 4] {
    let on = |[x, y, pw, ph]: &&[f64; 4]| b[0] >= x - PAST_EDGE_PX && b[1] >= y - PAST_EDGE_PX && b[2] <= x + pw + PAST_EDGE_PX && b[3] <= y + ph + PAST_EDGE_PX;
    if let Some([x, y, pw, ph]) = pieces.iter().find(on).filter(|r| r[0] + r[2] <= w && r[1] + r[3] <= h) {
        return [*x, *y, x + pw, y + ph];
    }
    // A corner a rounding past a pixel's edge doesn't ask for the next one.
    let side = |lo: f64, hi: f64, most: f64| {
        let a = (lo + PAST_EDGE_PX / 2.0).floor().clamp(0.0, most - 1.0);
        [a, (hi - PAST_EDGE_PX / 2.0).ceil().clamp(a + 1.0, most)]
    };
    let ([x0, x1], [y0, y1]) = (side(b[0], b[2], w), side(b[1], b[3], h));
    [x0, y0, x1, y1]
}

/// Boxes near each other are looked at together on a grid this wide, before they are compared one by one.
const NEAR_PX: f64 = 16.0;
/// The gutters a piece gets on a sheet, both sides.
const GUTTERS_PX: f64 = 16.0;
/// More pieces than this of one image come as one.
const MOST_PIECES: usize = 256;

/// The parts of an image that boxes on it need, [x, y, w, h], none lying over another: boxes together where one piece takes no more of
/// a sheet than two with their gutters.
fn regions(boxes: &[[f64; 4]]) -> Vec<[f64; 4]> {
    let mut seen = HashSet::new();
    let boxes: Vec<[f64; 4]> = boxes.iter().filter(|b| seen.insert(b.map(|v| v as u32))).copied().collect();
    let join = |a: &[f64; 4], b: &[f64; 4]| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])];
    // Cells of the grid that hang together.
    let mut cells: HashMap<(i32, i32), usize> = HashMap::new();
    let mut parent: Vec<usize> = (0..boxes.len()).collect();
    fn root(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    for (i, b) in boxes.iter().enumerate() {
        let [x0, y0, x1, y1] = [b[0] / NEAR_PX, b[1] / NEAR_PX, (b[2] - 1.0) / NEAR_PX, (b[3] - 1.0) / NEAR_PX].map(|v| v.floor() as i32);
        for y in y0..=y1 {
            for x in x0..=x1 {
                let j = *cells.entry((x, y)).or_insert(i);
                let (a, b) = (root(&mut parent, i), root(&mut parent, j));
                parent[a.max(b)] = a.min(b);
            }
        }
    }
    let mut all: BTreeMap<usize, [f64; 4]> = BTreeMap::new();
    for (i, b) in boxes.iter().enumerate() {
        let r = root(&mut parent, i);
        all.entry(r).and_modify(|x| *x = join(x, b)).or_insert(*b);
    }
    let mut all: Vec<[f64; 4]> = all.into_values().collect();
    if all.len() > MOST_PIECES {
        all = all.into_iter().reduce(|a, b| join(&a, &b)).into_iter().collect();
    }
    let area = |b: &[f64; 4], pad: f64| (b[2] - b[0] + pad) * (b[3] - b[1] + pad);
    let mut i = 0;
    while i < all.len() {
        let near = (0..all.len()).filter(|j| *j != i).find(|j| {
            let (a, b) = (&all[i], &all[*j]);
            let over = a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3];
            over || area(&join(a, b), GUTTERS_PX) <= area(a, GUTTERS_PX) + area(b, GUTTERS_PX)
        });
        match near {
            None => i += 1,
            Some(j) => {
                all[i.min(j)] = join(&all[i], &all[j]);
                all.remove(i.max(j));
                // The larger one may reach others now.
                i = 0;
            }
        }
    }
    all.into_iter().map(|[x0, y0, x1, y1]| [x0, y0, x1 - x0, y1 - y0]).collect()
}

// ------------------------------------------------------------------ equal pixels

fn texels_of(img: &Image) -> Vec<u32> {
    img.data.as_chunks::<4>().0.iter().map(|p| u32::from_le_bytes(*p)).collect()
}

/// An image to look for many parts in: its texels, and where each color is (texture/source_crop.rs find_piece looks for one alone).
struct Pixels {
    w: usize,
    texels: Vec<u32>,
    /// The places of the texels by the bucket of their color, and where each bucket starts.
    places: Vec<u32>,
    starts: Vec<u32>,
}

const BUCKETS: usize = 1 << 16;

fn bucket(c: u32) -> usize {
    (c.wrapping_mul(0x9e37_79b1) >> 16) as usize
}

impl Pixels {
    fn of(img: &Image) -> Pixels {
        let texels = texels_of(img);
        let mut starts = vec![0u32; BUCKETS + 1];
        texels.iter().for_each(|c| starts[bucket(*c) + 1] += 1);
        (0..BUCKETS).for_each(|i| starts[i + 1] += starts[i]);
        let (mut next, mut places) = (starts.clone(), vec![0u32; texels.len()]);
        for (i, c) in texels.iter().enumerate() {
            let at = &mut next[bucket(*c)];
            places[*at as usize] = i as u32;
            *at += 1;
        }
        Pixels { w: img.width as usize, texels, places, starts }
    }

    /// Where a part `w` wide lies in it, if in one place only.
    fn find(&self, part: &[u32], w: usize) -> Option<Vec2> {
        /// Texels compared before it gives up, on images that nearly repeat themselves.
        const MOST: usize = 1 << 26;
        let (h, high) = (part.len() / w, self.texels.len() / self.w);
        let of = |c: u32| &self.places[self.starts[bucket(c)] as usize..self.starts[bucket(c) + 1] as usize];
        let (at, rare) = part.iter().enumerate().min_by_key(|(_, c)| of(**c).len())?;
        let (ax, ay) = (at % w, at / w);
        let (mut found, mut left) = (None, MOST);
        for p in of(*rare) {
            let (px, py) = (*p as usize % self.w, *p as usize / self.w);
            if self.texels[*p as usize] != *rare || px < ax || py < ay || px - ax + w > self.w || py - ay + h > high {
                continue;
            }
            let (x, y) = (px - ax, py - ay);
            let same = part.chunks_exact(w).enumerate().all(|(k, row)| {
                left = left.saturating_sub(w);
                self.texels[(y + k) * self.w + x..][..w] == *row
            });
            if left == 0 || same && found.is_some() {
                return None;
            }
            if same {
                found = Some([x as f64, y as f64]);
            }
        }
        found
    }
}

/// The ship's pictures, while they are looked through.
struct Look<'a> {
    d: &'a Design,
    entry: &'a SurfaceEntry,
    /// The textures with what was found noted on them.
    list: Option<Vec<SurfaceTexture>>,
    images: HashMap<usize, Option<Pixels>>,
    /// The textures that hold a picture that comes in.
    held: HashSet<Text>,
    /// The slots whose very image comes in, and whether it repeats.
    whole: HashMap<usize, bool>,
    had: usize,
}

impl Look<'_> {
    /// Notes that the piece number `i` of image `hash` is used.
    fn hold(&mut self, hash: &Text, i: usize) {
        let (palette, textures) = (&self.d.head.header.slots, &self.entry.textures);
        if let Some((t, _)) = pieces_of(palette, textures, hash).get(i) {
            self.held.insert(t.id.clone());
        }
    }

    fn note(&mut self, i: usize, p: LibraryPicture) {
        let list = self.list.get_or_insert_with(|| (*self.entry.textures).clone());
        let mut known = list[i].pictures.as_deref().cloned().unwrap_or_default();
        known.push(p);
        list[i].pictures = Some(Arc::new(known));
        self.held.insert(list[i].id.clone());
    }

    /// A slot's pixels, read once; None for an image that can't be, or smaller than `size`.
    fn image(&mut self, s: usize, size: [u32; 2]) -> Option<&Pixels> {
        let png = image_of(&self.d.head.header.slots[s])?;
        let [w, h] = png_size(&png.png.bytes).ok()?;
        if w < f64::from(size[0]) || h < f64::from(size[1]) {
            return None;
        }
        self.images.entry(s).or_insert_with(|| Image::from_png(&png.png.bytes).ok().map(|i| Pixels::of(&i))).as_ref()
    }

    /// A texture painted in layers is drawn anew by them, so nothing else may rest on what it shows now.
    fn may_hold(t: &SurfaceTexture) -> bool {
        !matches!(t.source, TextureSource::Stack(_) | TextureSource::Library(_))
    }

    /// Whether a texture with a slot to itself is this picture, stored as other bytes (Pack writes its images anew).
    fn find_whole(&mut self, img: &Image, p: &LibraryPicture) -> Result<bool, SohError> {
        let texels = texels_of(img);
        for s in 0..PALETTE_SIZE {
            let own = |t: &SurfaceTexture| Self::may_hold(t) && t.place == Some(TexturePlace { slot: s as u16, rect: None });
            let Some(i) = self.entry.textures.iter().position(own) else { continue };
            if self.image(s, [img.width, img.height]).is_some_and(|x| x.w == img.width as usize && x.texels == texels) {
                self.note(i, p.clone());
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Whether some slot's image has this part in it, in one place only, on one texture. A part of one color, or of a few pixels, could
    /// lie anywhere, with anything round it, so it isn't looked for.
    fn find_part(&mut self, part: &Image, p: &dyn Fn(Vec2) -> LibraryPicture) -> Result<bool, SohError> {
        const LEAST_PIXELS: usize = 64;
        let px = texels_of(part);
        if px.len() < LEAST_PIXELS || px.iter().all(|c| *c == px[0]) {
            return Ok(false);
        }
        for s in 0..PALETTE_SIZE {
            let Some(whole) = self.image(s, [part.width, part.height]) else { continue };
            let size = [whole.w as f64, (whole.texels.len() / whole.w) as f64];
            let Some([x, y]) = whole.find(&px, part.width as usize) else { continue };
            let [w, h] = [part.width, part.height].map(f64::from);
            let on = |t: &SurfaceTexture| {
                let place = t.place.filter(|p| usize::from(p.slot) == s && Self::may_hold(t))?;
                let [rx, ry, rw, rh] = place.rect.map_or([0.0, 0.0, size[0], size[1]], |r| r.map(f64::from));
                (x >= rx && y >= ry && x + w <= rx + rw && y + h <= ry + rh).then_some([x - rx, y - ry])
            };
            if let Some((i, at)) = self.entry.textures.iter().enumerate().find_map(|(i, t)| Some((i, on(t)?))) {
                self.note(i, p(at));
                return Ok(true);
            }
        }
        Ok(false)
    }
}

// ------------------------------------------------------------------ what it costs, in words

/// What placing parts costs a palette, beside what it would with a slot for each picture.
#[derive(Clone, PartialEq, Debug)]
pub struct PlacingCost {
    /// Pictures that came onto sheets, and those the ship had.
    pub new: usize,
    pub had: usize,
    /// Slots in use before, after, and after with a slot for each picture (which may be more than there are).
    pub slots: [usize; 3],
    /// The palette's bytes of the memory limit, the same way.
    pub bytes: [f64; 3],
    /// The whole palette was packed to make room.
    pub all_packed: bool,
}

/// The cost of what `bring` made of `d` for `incoming`.
pub(crate) fn cost_of(d: &Arc<Design>, b: &Brought, incoming: &[Incoming<'_>], w: &SlotWords<'_>) -> Result<PlacingCost, SohError> {
    let shown_by = |d: &Arc<Design>| -> Result<BTreeSet<u8>, SohError> { slots_of(&d.parts.iter().collect::<Vec<_>>()) };
    let memory = |p: &Palette| p.iter().map(|s| palette_image_bytes(image_of(s).map(|i| &i.png.bytes[..]))).sum::<f64>();
    let before = shown_by(d)?;
    let mut after = shown_by(&b.design)?;
    let mut apart: HashSet<Text> = HashSet::new();
    let (mut more, mut more_bytes) = (0, 0.0);
    let cur = carry_all(b, incoming, w, |on| after.extend(on))?;
    for inc in incoming {
        for s in slots_of(&inc.parts)? {
            let slot = &inc.palette[usize::from(s)];
            if (0u8..).zip(&d.head.header.slots).any(|(t, p)| same_slot(slot, s, p, t) && before.contains(&t)) {
                continue;
            }
            let name = image_of(slot).map_or_else(|| Text::from(format!("{}", slot.tex_lib_id)), hash_of);
            if apart.insert(name) {
                more += 1;
                more_bytes += palette_image_bytes(image_of(slot).map(|i| &i.png.bytes[..]));
            }
        }
    }
    let start = memory(&d.head.header.slots);
    Ok(PlacingCost { new: b.new, had: b.had, slots: [before.len(), after.len(), before.len() + more], bytes: [start, memory(&cur.head.header.slots), start + more_bytes], all_packed: b.all_packed })
}

/// `b` with its note.
fn told(d: &Arc<Design>, b: Brought, incoming: &[Incoming<'_>]) -> Brought {
    let words = SlotWords { what: "", source: "", move_in: "", items: "", faces: "" };
    let Ok(cost) = cost_of(d, &b, incoming, &words) else { return b };
    let mut notes = vec![];
    if b.new > 0 {
        let mut sheets: Vec<u16> = b.list.iter().flat_map(|l| l.textures.iter()).filter(|t| t.pictures.is_some()).filter_map(|t| t.place.filter(|p| p.rect.is_some())).map(|p| p.slot).collect();
        sheets.sort_unstable();
        sheets.dedup();
        let sheets: Vec<String> = sheets.iter().map(u16::to_string).collect();
        let had = if b.had > 0 { format!("; {} here already", plural(b.had as f64, "more was", "more were")) } else { String::new() };
        notes.push(format!(
            "{} onto shared sheets ({} {}){had}. {} of {PALETTE_SIZE} slots are in use{}, and the palette takes {} bytes of memory ({} before).",
            plural(b.new as f64, "picture went", "pictures went"),
            if sheets.len() == 1 { "slot" } else { "slots" },
            sheets.join(", "),
            cost.slots[1],
            if cost.slots[2] > cost.slots[1] { format!(", {} fewer than with a slot for each picture", cost.slots[2] - cost.slots[1]) } else { String::new() },
            thousands(cost.bytes[1]),
            thousands(cost.bytes[0])
        ));
    }
    if b.all_packed {
        notes.push("There were too few free slots, so the whole palette was packed to make room. The ship's own pictures moved to shared sheets where they could; pinned slots stayed.".to_owned());
    }
    Brought { change: b.change.clone().with_notes(notes), ..b }
}

/// Why it doesn't fit even packed: how many slots are missing, and what holds on to one.
fn no_room(entry: &SurfaceEntry, palette: &Palette, keep: &[usize], extras: &[ExtraTexture<'_>], short: usize, w: &SlotWords<'_>) -> SohError {
    let own: Vec<String> = extras.iter().filter(|e| e.tiles).map(|e| format!("\"{}\"", e.texture.name)).collect();
    let mut why = vec![];
    if !own.is_empty() {
        why.push(format!("{} {} a slot to {}, because {} on the faces or {} from the game", own.join(", "), if own.len() == 1 { "needs" } else { "each need" }, if own.len() == 1 { "itself" } else { "themselves" }, if own.len() == 1 { "it repeats" } else { "they repeat" }, if own.len() == 1 { "comes" } else { "come" }));
    }
    let idle: Vec<String> = keep.iter().filter(|s| **s != usize::from(MATERIAL_SLOT)).map(|s| format!("slot {s} ({})", slot_text(&palette[*s], *s as u8))).collect();
    if !idle.is_empty() {
        why.push(format!("{} {} an image no face shows, which you can remove", idle.join(", "), if idle.len() == 1 { "holds" } else { "each hold" }));
    }
    let pins: Vec<String> = entry.pins.iter().map(u8::to_string).collect();
    if !pins.is_empty() {
        why.push(format!("{} {} pinned", if pins.len() == 1 { "slot" } else { "slots" }, format_args!("{} {}", pins.join(", "), if pins.len() == 1 { "is" } else { "are" })));
    }
    let why = if why.is_empty() { String::new() } else { format!(" {}.", sentence(&why.join("; "))) };
    SohError::new(format!(
        "{}: {} textures don't fit in this design's {PALETTE_SIZE} slots, even with everything packed onto shared sheets. {} missing.{why} Nothing was changed.",
        w.what,
        w.source,
        plural(short as f64, "slot is", "slots are")
    ))
    .for_room(short)
}

fn sentence(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or_else(String::new, |f| f.to_uppercase().chain(c).collect())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::build::place_props::{LibraryInput, PlacePropsCommand};
    use crate::build::prop_overrides::prop_overrides;
    use crate::build::prop_update::UpdatePropsCommand;
    use crate::companion::placed_props::{from_base64, placed_props_of};
    use crate::companion::surface::{read_texture, write_texture};
    use crate::companion::types::{PropDef, PropLibrary};
    use crate::companion::{empty_companion, Rec};
    use crate::format::build::{box_faces, make_mesh_part};
    use crate::format::design::DesignType;
    use crate::format::geometry::FaceAttr;
    use crate::format::header::{with_header, Header};
    use crate::format::new_design::new_design;
    use crate::format::parts::PartId;
    use crate::format::view::{nums, object, text};
    use crate::model::edit::{run, run_list, Budget, Cx, Edit, State};
    use crate::model::op_table::Side;
    use crate::model::mat4::identity;
    use crate::texture::image::PngOptions;
    use crate::texture::pack::{PackPalette, PackPaletteOpts};
    use crate::wire::Value;

    /// A picture of a few colors, another for each `seed`, with no two parts alike.
    pub(crate) fn picture(seed: u32, w: u32, h: u32) -> Image {
        let mut img = Image::new(f64::from(w), f64::from(h), None).unwrap();
        let mut x = seed.wrapping_mul(2_654_435_761) | 1;
        for p in img.data.as_chunks_mut::<4>().0 {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            *p = [(x % 5 * 40) as u8, (seed % 7 * 30) as u8, 90, 255];
        }
        img
    }

    pub(crate) fn slot(img: &Image, name: &str) -> Slot {
        let png = img.to_png(&PngOptions { depth: Some(Depth::Auto), ..PngOptions::default() }).unwrap();
        Slot { tex_lib_id: LIBRARY_TEXTURE_COUNT, image: Some(Stored::new(&png)), name: Some(name.encode_utf16().collect()) }
    }

    /// A box whose faces all show `[u0, v0, u1, v1]` of slot `on`.
    pub(crate) fn shows(id: u16, on: u8, [u0, v0, u1, v1]: [f64; 4]) -> Arc<Part> {
        let mut c = Columns::of(&box_faces(&[0.0; 3], &[2.0; 3]));
        let attr = encode_face_attr(&FaceAttr { tex_index: Some(on), ..FaceAttr::default() });
        c.set_attrs((0..6).map(|f| (f, &attr[..])));
        let m = c.finish(None);
        let mut c = Columns::of(&m);
        let corner = |k: u32| [[u0, v0], [u1, v0], [u1, v1]][k as usize % 3];
        c.uv = m.uv.set((0..m.corners_len() as u32).map(|k| (k, corner(k))));
        Arc::new(make_mesh_part(PartId(id), c.finish(None), &crate::model::testing::made(1, 1, &[]).header))
    }

    /// A library of a prop a part, `prop-1` on, over these slots.
    pub(crate) fn library(slots: &[(u8, Slot)], parts: &[Arc<Part>]) -> LibraryInput {
        let d = new_design(DesignType::Spacecraft, None).unwrap();
        let mut header: Header = (*d.head.header).clone();
        slots.iter().for_each(|(i, s)| header.slots[usize::from(*i)] = s.clone());
        let prop = |p: &Arc<Part>| {
            let members = Rec::from_iter([(Text::from(format!("m{}", p.id)), p.id)]);
            (Text::from(format!("prop-{}", p.id)), PropDef { name: Text::from(format!("Prop {}", p.id)), frame: identity(), members, room: None, foot: None })
        };
        let props = parts.iter().map(prop).collect();
        let design = with_header(&d.with_parts(d.parts.after(parts.into())), header).unwrap();
        let companion = Companion { library: Some(Arc::new(PropLibrary { id: Text::from("0123456789abcdef"), next: 99.0, props })), ..(*empty_companion()).clone() };
        LibraryInput { design, companion: Arc::new(companion), path: "Props.SoH".to_owned(), whole: false }
    }

    pub(crate) fn place(s: &State, lib: &LibraryInput, props: &[&str]) -> Result<State, SohError> {
        put(s, lib, props, true)
    }

    fn put(s: &State, lib: &LibraryInput, props: &[&str], linked: bool) -> Result<State, SohError> {
        let one = |p: &&str| object([("prop", text(*p)), ("matrix", nums(&identity())), ("roomGroup", Value::Null)]);
        let op = PlacePropsCommand { lib: lib.clone(), placements: Value::List(props.iter().map(one).collect()), linked };
        run(&Edit::internal(Arc::new(op)), s, &mut Cx::default()).map(|d| d.state)
    }

    pub(crate) fn ship() -> State {
        State::new(new_design(DesignType::Spacecraft, None).unwrap(), empty_companion())
    }

    /// The texels part `id`'s first face spans, cut from the image it shows.
    fn seen(s: &State, id: u16) -> (u32, Vec<u8>) {
        let m = s.design().parts.held(PartId(id)).unwrap().meshes().next().unwrap().clone();
        let on = shown_slot(decode_face_attr(m.attr(0)).unwrap().tex_index);
        let img = Image::from_png(&image_of(&s.design().head.header.slots[usize::from(on)]).unwrap().png.bytes).unwrap();
        let [x0, y0, x1, y1] = reach(&m, 0, [f64::from(img.width), f64::from(img.height)]).px.map(f64::round);
        of(&cut(&img, &[x0, y0, x1 - x0, y1 - y0]).unwrap())
    }

    fn of(img: &Image) -> (u32, Vec<u8>) {
        (img.width, img.data.clone())
    }

    fn images(s: &State) -> Vec<Vec<u8>> {
        s.design().head.header.slots.iter().filter_map(image_of).map(|i| i.png.bytes.to_vec()).collect()
    }

    #[test]
    fn a_second_copy_adds_no_pixel_and_a_pack_loses_no_picture() {
        let (a, b) = (picture(1, 32, 32), picture(2, 40, 24));
        let whole = [0.0, 0.0, 1.0, 1.0];
        let lib = library(&[(3, slot(&a, "a")), (4, slot(&b, "b"))], &[shows(1, 3, whole), shows(2, 4, whole)]);
        let one = place(&ship(), &lib, &["prop-1", "prop-2"]).unwrap();
        assert_eq!(images(&one).len(), 1);
        assert!(seen(&one, 1) == of(&a) && seen(&one, 2) == of(&b));
        assert!(prop_overrides(one.design(), one.companion()).is_empty());
        let two = place(&one, &lib, &["prop-2"]).unwrap();
        assert_eq!(images(&two), images(&one));
        assert!(seen(&two, 3) == of(&b));
        // What the list says of them is read back as it was written.
        for t in two.companion().surface.as_ref().unwrap().textures.iter().filter(|t| t.pictures.is_some()) {
            assert_eq!(read_texture(&write_texture(t)).unwrap().pictures, t.pictures);
        }
        // A third picture packs the sheet again: the first copies are as their library has them, wherever they lie now.
        let c = picture(3, 64, 16);
        let more = library(&[(3, slot(&a, "a")), (4, slot(&b, "b")), (5, slot(&c, "c"))], &[shows(1, 3, whole), shows(2, 4, whole), shows(3, 5, whole)]);
        let three = place(&two, &more, &["prop-3"]).unwrap();
        assert_eq!(images(&three).len(), 1);
        assert!(seen(&three, 1) == of(&a) && seen(&three, 3) == of(&b) && seen(&three, 4) == of(&c));
        assert!(prop_overrides(three.design(), three.companion()).is_empty());
        // The library moves its picture to another slot and changes the prop: the update brings nothing.
        let moved = library(&[(6, slot(&a, "a")), (4, slot(&b, "b"))], &[shows(1, 6, [0.0, 0.0, 0.5, 0.5]), shows(2, 4, whole)]);
        let key = placed_props_of(three.companion()).libraries.iter().next().map(|(k, _)| k.to_string()).unwrap();
        let update = UpdatePropsCommand { libs: JsMap::from_iter([(key, moved)]), only: Some(vec![Text::from("prop-1")]) };
        let updated = run(&Edit::internal(Arc::new(update)), &three, &mut Cx::default()).unwrap().state;
        assert_eq!(images(&updated), images(&three));
        assert!(seen(&updated, 1) == of(&cut(&a, &[0.0, 16.0, 16.0, 16.0]).unwrap()));
    }

    /// A library whose pictures come whole (Drydock's furniture set): a piece that shows a corner of a sheet brings all of it, and
    /// one that tiles it afterwards finds it there instead of bringing it again. A sheet no piece placed uses doesn't come.
    #[test]
    fn a_whole_sheet_comes_once_and_only_when_used() {
        let (a, b) = (picture(21, 32, 32), picture(22, 16, 16));
        let lib = library(&[(2, slot(&a, "a")), (3, slot(&b, "b"))], &[shows(1, 2, [0.0, 0.0, 0.5, 0.5]), shows(2, 2, [0.0, 0.0, 3.0, 1.0]), shows(3, 3, [0.0, 0.0, 1.0, 1.0])]);
        let lib = LibraryInput { whole: true, ..lib };
        let one = place(&ship(), &lib, &["prop-1"]).unwrap();
        assert_eq!(images(&one).len(), 1);
        let two = place(&one, &lib, &["prop-2"]).unwrap();
        assert_eq!(images(&two), images(&one));
    }

    /// A plain copy keeps no word of its library, so its body takes the prop's name; a linked one is told by the ship's list.
    #[test]
    fn an_appended_props_body_takes_the_props_name() {
        let whole = [0.0, 0.0, 1.0, 1.0];
        let lib = library(&[(3, slot(&picture(4, 32, 32), "a"))], &[shows(1, 3, whole)]);
        let names = |s: &State| s.companion().names.values().map(ToString::to_string).collect::<Vec<_>>();
        assert_eq!(names(&put(&ship(), &lib, &["prop-1", "prop-1"], false).unwrap()), ["Prop 1", "Prop 1"]);
        assert!(names(&place(&ship(), &lib, &["prop-1"]).unwrap()).is_empty());
    }

    /// A ship that has the picture by itself keeps it there; packed by hand, the copy still follows, and another one finds it.
    #[test]
    fn a_picture_of_the_ships_own_is_shared_also_after_a_pack() {
        let (a, b) = (picture(4, 32, 32), picture(5, 32, 32));
        let whole = [0.0, 0.0, 1.0, 1.0];
        let empty = ship();
        let mut header = (*empty.design().head.header).clone();
        (header.slots[5], header.slots[6]) = (slot(&a, "mine"), slot(&b, "other"));
        let d = with_header(&empty.design().with_parts(empty.design().parts.after([shows(1, 5, whole), shows(2, 6, whole)].into())), header).unwrap();
        let lib = library(&[(3, slot(&a, "a"))], &[shows(1, 3, whole)]);
        let placed = place(&State::new(d, empty_companion()), &lib, &["prop-1"]).unwrap();
        assert_eq!(images(&placed).len(), 2);
        let pack = PackPalette { opts: PackPaletteOpts::default() };
        let packed = run(&Edit::internal(Arc::new(pack)), &placed, &mut Cx::default()).unwrap().state;
        assert_eq!(images(&packed).len(), 1);
        assert!(prop_overrides(packed.design(), packed.companion()).is_empty());
        assert_eq!(images(&place(&packed, &lib, &["prop-1"]).unwrap()), images(&packed));
        // The same with no list to go by.
        let bare = State::new(packed.design().clone(), empty_companion());
        let again = place(&bare, &lib, &["prop-1"]).unwrap();
        assert_eq!(images(&again), images(&bare));
        assert!(seen(&again, 4) == of(&a) && prop_overrides(again.design(), again.companion()).is_empty());
    }

    /// Thirteen slots with a picture each: twelve that repeat on a box, two of them the same, and one no face shows.
    fn full(idle: bool) -> State {
        let empty = ship();
        let mut header = (*empty.design().head.header).clone();
        let mut parts = vec![];
        for i in 2..15u8 {
            let seed = if i == 9 { 8 } else { u32::from(i) };
            header.slots[usize::from(i)] = slot(&picture(seed + 40, 16, 16), &format!("wall {i}"));
            if !(idle && i == 4) {
                parts.push(shows(u16::from(i), i, [0.0, 0.0, 3.0, 3.0]));
            }
        }
        let d = with_header(&empty.design().with_parts(empty.design().parts.after(parts.into())), header).unwrap();
        State::new(d, empty_companion())
    }

    #[test]
    fn a_picture_nobody_sees_gives_up_its_slot_and_then_two_alike_share_one() {
        let sign = picture(90, 32, 32);
        let lib = library(&[(3, slot(&sign, "sign"))], &[shows(1, 3, [0.0, 0.0, 1.0, 1.0])]);
        let s = place(&full(true), &lib, &["prop-1"]).unwrap();
        let list = s.companion().surface.as_ref().unwrap();
        // The texture stays, with its picture as a file to be saved.
        let t = list.textures.iter().find(|t| t.name == "wall 4").unwrap();
        let TextureSource::File { file, .. } = &t.source else { panic!("{:?}", t.source) };
        assert!(t.place.is_none() && list.unsaved.as_ref().unwrap().get(file).is_some());
        // The two alike are still apart: one slot was enough.
        assert!(image_of(&s.design().head.header.slots[9]).is_some());
        let s = place(&full(false), &lib, &["prop-1"]).unwrap();
        let of = |id: u16| shown_slot(decode_face_attr(s.design().parts.held(PartId(id)).unwrap().meshes().next().unwrap().attr(0)).unwrap().tex_index);
        assert_eq!(of(8), of(9));
        assert!(prop_overrides(s.design(), s.companion()).is_empty());
    }

    /// The picture an unsaved file of the list holds.
    fn unsaved(s: &State, file: &Text) -> (u32, Vec<u8>) {
        let list = s.companion().surface.as_ref().unwrap();
        of(&Image::from_png(&from_base64(list.unsaved.as_ref().unwrap().get(file).unwrap())).unwrap())
    }

    fn with_list(s: &State, f: impl Fn(&mut SurfaceTexture)) -> State {
        let list = surface_of(s.design(), s.companion()).unwrap();
        let mut textures = (*list.textures).clone();
        textures.iter_mut().for_each(f);
        s.with(s.design().clone(), with_entry(s.companion(), &Arc::new(SurfaceEntry { textures: Arc::new(textures), ..(*list).clone() })))
    }

    fn edit(op: &str, args: Vec<Value>) -> Edit {
        Edit::read(object([("op", text(op)), ("args", Value::List(args))]), Side::Design, &mut Budget::default()).unwrap()
    }

    /// A ship from somebody else names files that aren't there: the slot's picture stays beside the name, and the texture can be used.
    #[test]
    fn a_freed_slot_keeps_its_picture_though_the_texture_names_a_file() {
        let lib = library(&[(3, slot(&picture(90, 32, 32), "sign"))], &[shows(1, 3, [0.0, 0.0, 1.0, 1.0])]);
        let plates = Text::from("textures/plates.png");
        let s = with_list(&full(true), |t| if t.name == "wall 4" { t.source = TextureSource::File { file: plates.clone(), original: None } });
        let s = place(&s, &lib, &["prop-1"]).unwrap();
        let list = s.companion().surface.clone().unwrap();
        let t = list.textures.iter().find(|t| t.name == "wall 4").unwrap();
        let TextureSource::File { file, original: Some(copy) } = &t.source else { panic!("{:?}", t.source) };
        assert!(t.place.is_none() && *file == plates && unsaved(&s, copy) == of(&picture(44, 16, 16)));
        let shown = crate::texture::surface_state::picture_of(t, &s.design().head.header.slots, &SurfaceSources::new(), &list, s.design()).unwrap().unwrap();
        assert!(of(&shown.img) == of(&picture(44, 16, 16)));
    }

    /// A picture on a sheet that no face shows is packed away: it stays as a file, but where the ship's copy of a prop has it.
    #[test]
    fn a_pack_keeps_the_only_copy_of_a_picture() {
        let (a, b, c) = (picture(1, 32, 32), picture(2, 40, 24), picture(3, 64, 16));
        let whole = [0.0, 0.0, 1.0, 1.0];
        let lib = library(&[(3, slot(&a, "a")), (4, slot(&b, "b"))], &[shows(1, 3, whole), shows(2, 4, whole)]);
        let more = library(&[(3, slot(&a, "a")), (4, slot(&b, "b")), (5, slot(&c, "c"))], &[shows(1, 3, whole), shows(2, 4, whole), shows(3, 5, whole)]);
        let one = place(&ship(), &lib, &["prop-1", "prop-2"]).unwrap();
        let bare = run(&edit("deletePart", vec![Value::Num(2.0)]), &one, &mut Cx::default()).unwrap().state;
        let alone = bare.with(bare.design().clone(), Arc::new(Companion { props: None, ..(**bare.companion()).clone() }));
        let packed = place(&alone, &more, &["prop-3"]).unwrap();
        assert_eq!(images(&packed).len(), 1);
        let t = packed.companion().surface.as_ref().unwrap().textures.iter().find(|t| t.name == "b").unwrap().clone();
        let TextureSource::File { file, .. } = &t.source else { panic!("{:?}", t.source) };
        assert!(t.place.is_none() && unsaved(&packed, file) == of(&b));
        // With the prop's copy at hand nothing is kept twice.
        let packed = place(&bare, &more, &["prop-3"]).unwrap();
        let list = packed.companion().surface.as_ref().unwrap();
        assert!(list.unsaved.is_none() && !list.textures.iter().any(|t| t.name == "b"));
    }

    /// Islands moved to texels of their own leave the picture they came from in the list.
    #[test]
    fn islands_given_texels_of_their_own_leave_the_picture_whole() {
        use crate::texture::atlas_sheet::{write_sheet, WriteSheetO};
        use crate::texture::uv_edits::LaidFace;
        let a = picture(1, 32, 32);
        let d = crate::texture::slots::with_slots(&crate::model::testing::design(vec![shows(1, 3, [0.0, 0.0, 1.0, 1.0])]), |s| s[3] = slot(&a, "a")).unwrap();
        let (c, none) = (empty_companion(), crate::texture::surface_state::SurfaceSources::new());
        let entry = surface_of(&d, &c).unwrap();
        let on = crate::texture::surface_state::faces_by_slot(&d, "test").unwrap().swap_remove(3);
        let faces: Vec<LaidFace> = on.into_iter().map(|at| LaidFace { uvs: crate::texture::pack_islands::uvs_of(&at.f).flatten().collect(), at }).collect();
        // As relaid_own_texels asks for it.
        let name = Text::from("a");
        let o = WriteSheetO { name: &name, depth: Depth::Eight, kind: crate::texture::look::RelaidKind::Relaid, what: "test", unused_ids: None, depth_hint: true, keep: Some((&c, &none)) };
        let w = write_sheet(&d, &entry, &faces, &picture(2, 16, 16), &o).unwrap();
        let s = State::new(w.design, Arc::new(Companion { surface: Some(w.entry), ..Companion::default() }));
        let old = s.companion().surface.as_ref().unwrap().textures.iter().find(|t| t.place.is_none() && matches!(t.source, TextureSource::File { .. })).unwrap().clone();
        let TextureSource::File { file, .. } = &old.source else { unreachable!() };
        assert!(old.name == "a" && unsaved(&s, file) == of(&a));
    }

    /// Slots 8 and 9 hold the same: one is merged away, but never one that a later edit names.
    #[test]
    fn room_is_made_beside_the_slots_a_list_names() {
        let lib = library(&[(3, slot(&picture(90, 32, 32), "sign"))], &[shows(1, 3, [0.0, 0.0, 1.0, 1.0])]);
        let one = object([("prop", text("prop-1")), ("matrix", nums(&identity())), ("roomGroup", Value::Null)]);
        let placing = Edit::internal(Arc::new(PlacePropsCommand { lib, placements: Value::List(vec![one]), linked: true }));
        let paint = |slot: f64| edit("setFaceAttributes", vec![Value::Num(5.0), text("all"), object([("texIndex", Value::Num(slot))])]);
        // The one that goes was made from a texture of the game's.
        let s = with_list(&full(false), |t| if t.name == "wall 8" || t.name == "wall 9" { t.game = Some(Arc::new(vec![if t.name == "wall 8" { 38 } else { 40 }])) });
        let done = run_list(&[placing.clone(), paint(8.0)], &s, &mut Cx::default()).unwrap().state;
        assert!(seen_whole(&done, 5) == of(&picture(48, 16, 16)));
        let on = done.companion().surface.as_ref().unwrap().textures.iter().find(|t| t.place.is_some_and(|p| p.slot == 8)).unwrap().clone();
        assert_eq!(on.game.as_deref(), Some(&vec![38, 40]));
        let e = run_list(&[placing, paint(8.0), paint(9.0)], &s, &mut Cx::default()).err().unwrap();
        assert!(e.no_room.is_some() && e.message.contains("names slots 8, 9 by number"), "{}", e.message);
    }

    /// The image part `id`'s first face is on.
    fn seen_whole(s: &State, id: u16) -> (u32, Vec<u8>) {
        let m = s.design().parts.held(PartId(id)).unwrap().meshes().next().unwrap().clone();
        let on = shown_slot(decode_face_attr(m.attr(0)).unwrap().tex_index);
        of(&Image::from_png(&image_of(&s.design().head.header.slots[usize::from(on)]).unwrap().png.bytes).unwrap())
    }

    /// Repeating pictures each need a slot, whatever is packed.
    #[test]
    fn too_many_repeating_pictures_are_refused_with_what_is_missing() {
        let slots: Vec<(u8, Slot)> = (0..15).map(|i| (i, slot(&picture(u32::from(i) + 10, 16, 16), "r"))).collect();
        let parts: Vec<Arc<Part>> = (0..15).map(|i| shows(i + 1, i as u8, [0.0, 0.0, 3.0, 3.0])).collect();
        let props: Vec<String> = (1..16).map(|i| format!("prop-{i}")).collect();
        let e = place(&ship(), &library(&slots, &parts), &props.iter().map(String::as_str).collect::<Vec<_>>()).err().unwrap();
        // Slots 0 and 1 are pinned.
        assert!(e.message.contains("2 slots are missing"), "{}", e.message);
    }

    /// Thirteen different walls that repeat: nothing goes without a word, and each offer taken makes the room.
    #[test]
    fn what_is_offered_makes_the_room_it_says() {
        use crate::texture::room_offers::{room_offers, Choice, ClearSlots};
        let sign = picture(90, 32, 32);
        let lib = library(&[(3, slot(&sign, "sign"))], &[shows(1, 3, [0.0, 0.0, 1.0, 1.0])]);
        let s = full(false);
        let mut header = (*s.design().head.header).clone();
        header.slots[9] = slot(&picture(77, 16, 16), "wall 9");
        let s = s.with(with_header(s.design(), header).unwrap(), s.companion().clone());
        let e = place(&s, &lib, &["prop-1"]).err().unwrap();
        assert!(e.no_room == Some(1) && e.message.contains("You could unpin slot 0, or turn wall 2,"), "{}", e.message);
        let one = object([("prop", text("prop-1")), ("matrix", nums(&identity())), ("roomGroup", Value::Null)]);
        let edit = Edit::internal(Arc::new(PlacePropsCommand { lib: lib.clone(), placements: Value::List(vec![one]), linked: true }));
        let offered = room_offers(&s, std::slice::from_ref(&edit)).unwrap().unwrap();
        assert_eq!(offered.enough, Some(vec![Choice::Unpin(0)]));
        assert_eq!(offered.offers.len(), 14);
        // Wall 5, drawn out: 3 x 3 of its 16 px.
        let wall = offered.offers.iter().find(|o| o.slot == 5).unwrap();
        assert_eq!(wall.size, Some([48.0, 48.0]));
        assert_eq!(Choice::read(&wall.choice.name()), Some(wall.choice.clone()));
        let clear = Edit::internal(Arc::new(ClearSlots { choices: vec![wall.choice.clone()] }));
        let done = crate::model::edit::run_list(&[clear, edit], &s, &mut Cx::default()).unwrap().state;
        let (w, px) = seen(&done, 5);
        let tile = picture(45, 16, 16);
        let at = |x: usize, y: usize| &tile.data[((y % 16) * 16 + x % 16) * 4..][..4];
        assert!(w == 48 && (0..48 * 48).all(|i| px[i * 4..][..4] == *at(i % 48, i / 48)));
        // The texture is in the list still, with its own picture.
        let list = done.companion().surface.as_ref().unwrap();
        assert!(list.textures.iter().any(|t| t.name == "wall 5" && t.place.is_none() && matches!(t.source, TextureSource::File { .. })));
    }

    /// A copy of a prop whose picture was made smaller is the library's still, and another copy finds it.
    #[test]
    fn a_smaller_picture_is_known_as_the_librarys() {
        use crate::texture::room_offers::{clear, Choice};
        let a = picture(1, 64, 32);
        let lib = library(&[(3, slot(&a, "a"))], &[shows(1, 3, [0.0, 0.0, 1.0, 1.0])]);
        let one = place(&ship(), &lib, &["prop-1"]).unwrap();
        let id = one.companion().surface.as_ref().unwrap().textures.iter().find(|t| t.pictures.is_some()).unwrap().id.clone();
        let small = clear(&one, &[Choice::Shrink(id, [32, 16])]).unwrap().state;
        assert_eq!(seen(&small, 1).0, 32);
        assert!(prop_overrides(small.design(), small.companion()).is_empty());
        let two = place(&small, &lib, &["prop-1"]).unwrap();
        assert_eq!(images(&two), images(&small));
        for t in two.companion().surface.as_ref().unwrap().textures.iter().filter(|t| t.pictures.is_some()) {
            assert_eq!(read_texture(&write_texture(t)).unwrap().pictures, t.pictures);
        }
    }

    #[test]
    fn parts_of_a_picture_come_together_where_that_is_smaller() {
        assert_eq!(regions(&[[0.0, 0.0, 8.0, 8.0], [10.0, 0.0, 20.0, 8.0]]), [[0.0, 0.0, 20.0, 8.0]]);
        assert_eq!(regions(&[[0.0, 0.0, 8.0, 8.0], [900.0, 900.0, 908.0, 908.0]]).len(), 2);
    }
}
