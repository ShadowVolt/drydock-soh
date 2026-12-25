// SPDX-License-Identifier: MIT
//! Room on the palette: the one way every texture that comes into a design gets its slot. A design has 15, and a user must not run
//! into that where it can be avoided.
//!
//! **The ladder,** climbed only when an edit says that slots are missing (`SohError.no_room`), one step at a time, the edit tried again
//! after each:
//! 1. what the ship has is used, and pictures go on shared sheets that are there (each edit's own work, build/pictures.rs for copies);
//! 2. a slot whose image no face shows is let go; the texture stays in the list, with its picture;
//! 3. a slot that only untouched default floors and ceilings show is given back by them (interior/lent.rs);
//! 4. two slots that hold the same picture become one;
//! 5. the whole palette is packed, together with what comes in where the edit can do that (`may_pack_all`).
//!
//! What would change the ship or cost something is never done unasked: letting go a pinned slot, a repeating texture as a picture on a
//! sheet, a texture of the game's library on a sheet, smaller pictures. Those are the offers of room_offers.rs, which a refusal names.
//!
//! **No edit has to ask for it.** The runner (model/edit.rs) climbs for each edit that is refused with `no_room`, and what the ladder did
//! is part of that edit's one undo step. An edit's own duty is to say `no_room`, to take no slot whose image is shown nowhere, and to
//! pack all of the palette only when `may_pack_all` says so.
//!
//! **No picture is lost.** A texture that loses its place while the ship's image may be all there is of it keeps that as a file, unsaved
//! until the next save (`taken_off`), and the note says where.
//!
//! **A slot named by number stays what it is.** Where the edit, or a later one of its list, names slots by number (`Around.named`), those
//! aren't let go or merged away, and the palette isn't packed.

use crate::build::fresh_look::CEILING;
use crate::build::pictures::{hash_of, same_pixels};
use crate::companion::game_textures::{cached_hashes, joined};
use crate::companion::placed_props::to_base64;
use crate::companion::surface::{next_texture_id, surface_of};
use crate::companion::{Companion, PlacedProps, SurfaceEntry, SurfaceTexture, Text, TextureSource};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::header::PALETTE_SIZE;
use crate::given::plural;
use crate::interior::lent::{lent_slots, Lent};
use crate::model::change::{parts_between, ChangeEvent};
use crate::model::edit::{run, Cx, Edit, State};
use crate::planned::Makers;
use crate::texture::image::{Image, PngOptions};
use crate::texture::look::relaid;
use crate::texture::pack::{known_as, number_of, pack_with, shown_by_a_prop, slot_texture, PackOptions};
use crate::texture::paint::flatten::stack_trouble;
use crate::texture::room_offers::in_words;
use crate::texture::slots::{freed_slot, with_slots, MergeSlots, MergeSlotsOpts, MATERIAL_SLOT};
use crate::texture::surface_state::{faces_by_slot, has_image, piece_of, place_is_stale, placed_on, with_entry, SurfaceSources};
use crate::wire::EditNamed;
use std::cell::Cell;
use std::collections::hash_map::Entry;
use std::collections::HashMap;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

const WHAT: &str = "making room on the palette";

thread_local! {
    /// Whether an edit may pack the whole palette. Outside the ladder there is nothing to try before it.
    static PACK_ALL: Cell<bool> = const { Cell::new(true) };
    /// The slots that the edit being run, or a later one of its list, names by number, a bit each.
    static NAMED: Cell<u16> = const { Cell::new(0) };
}

/// Whether the edit being run may pack all of the palette for what it brings: not before the cheaper steps were tried. One that may not
/// is refused with `no_room`, and runs again.
pub fn may_pack_all() -> bool {
    PACK_ALL.get()
}

/// The slots that the edit being run, or a later one of its list, names by number, in words; None when there are none. Their pictures may
/// not be moved.
pub(crate) fn named_slots() -> Option<String> {
    let l: Vec<String> = (0..PALETTE_SIZE).filter(|s| NAMED.get() >> s & 1 == 1).map(|s| s.to_string()).collect();
    (!l.is_empty()).then(|| format!("{} {}", if l.len() == 1 { "slot" } else { "slots" }, l.join(", ")))
}

/// Sets what `may_pack_all` and `named_slots` say until it is dropped.
struct Says(bool, u16);

impl Says {
    fn now(all: bool, named: u16) -> Says {
        Says(PACK_ALL.replace(all), NAMED.replace(named))
    }
}

impl Drop for Says {
    fn drop(&mut self) {
        PACK_ALL.set(self.0);
        NAMED.set(self.1);
    }
}

/// What the ladder has to know of the call an edit is in.
#[derive(Clone, Copy, Default)]
pub struct Around<'a> {
    /// The palette slots that the edit, or a later one of its list, names by number, a bit each.
    pub named: u16,
    /// Those of them that the edit itself names: one that is lent to default pictures is what it asks for.
    pub own: u16,
    /// The source images the caller read, by texture id.
    pub sources: Option<&'a SurfaceSources>,
}

impl Around<'_> {
    fn names(&self, slot: u8) -> bool {
        self.named >> slot & 1 == 1
    }

    fn asks_for(&self, slot: u8) -> bool {
        self.own >> slot & 1 == 1
    }
}

/// A ship with more room than before, and what was done for it.
pub struct Roomier {
    pub state: State,
    pub notes: Vec<String>,
}

impl Roomier {
    /// The change from `before`, the ship it began as.
    pub fn told(&self, before: &State) -> ChangeEvent {
        if Arc::ptr_eq(before.design(), self.state.design()) {
            return ChangeEvent::companion(vec![]).with_notes(self.notes.clone());
        }
        ChangeEvent::design(parts_between(before.design(), self.state.design())).with_notes(self.notes.clone())
    }

    fn then(&self, state: State, more: impl IntoIterator<Item = String>) -> Roomier {
        let mut notes = self.notes.clone();
        notes.extend(more);
        Roomier { state, notes }
    }
}

/// `step` on the ship, and where it is refused for want of slots, on the ship with more and more room. What it gave, and the ship it gave
/// it on, None for `before` itself. A refusal of another kind ends it at once.
pub fn climb<T>(before: &State, step: &mut dyn FnMut(&State) -> Result<T, SohError>) -> Result<(T, Option<Roomier>), SohError> {
    climb_with(before, &Around::default(), step)
}

/// `climb` for an edit of a call.
pub fn climb_with<T>(before: &State, around: &Around<'_>, step: &mut dyn FnMut(&State) -> Result<T, SohError>) -> Result<(T, Option<Roomier>), SohError> {
    let mut tried = |on: &State, all: bool| -> Result<Option<T>, SohError> {
        let _says = Says::now(all, around.named);
        match step(on) {
            Ok(x) => Ok(Some(x)),
            Err(e) if e.no_room.is_some() => Ok(None),
            Err(e) => Err(e),
        }
    };
    if let Some(x) = tried(before, false)? {
        return Ok((x, None));
    }
    let mut now = Roomier { state: before.clone(), notes: vec![] };
    while let Some(next) = with_one_more(&now, around)? {
        now = next;
        if let Some(x) = tried(&now.state, false)? {
            return Ok((x, Some(now)));
        }
    }
    // A pack may move any picture, and then a number names another.
    let may_pack = around.named == 0;
    if may_pack {
        if let Some(x) = tried(&now.state, true)? {
            return Ok((x, Some(now).filter(|n| !n.notes.is_empty())));
        }
        if let Some(packed) = packed(&now) {
            if let Some(x) = tried(&packed.state, true)? {
                return Ok((x, Some(packed)));
            }
        }
    }
    // Once more for its words, with what the user could still do.
    let _says = Says::now(may_pack, around.named);
    match step(&now.state) {
        Ok(x) => Ok((x, Some(now))),
        Err(e) => {
            // `edit` has a list's own words for it, without the edit's name.
            let held = named_slots().map_or_else(String::new, |l| format!(" The palette wasn't packed to make room, because this step also names {l} by number, and packing can move what is there. Make the edits that name slots a step of their own."));
            let more = format!("{held}{}", in_words(before)?);
            let edit = e.edit.map(|x| Box::new(EditNamed { reason: format!("{}{more}", x.reason), ..*x }));
            Err(SohError { message: format!("{}{more}", e.message), edit, ..e })
        }
    }
}

/// The ship after all of the silent steps, whether room is needed or not.
pub(crate) fn tightest(from: Roomier) -> Result<Roomier, SohError> {
    let mut now = from;
    while let Some(next) = with_one_more(&now, &Around::default())? {
        now = next;
    }
    Ok(packed(&now).unwrap_or(now))
}

const LENT_BACK: &str = "to make room: the default";
/// How the note of one ends; a second slot given back is told in the same line.
const AS_WALLS: &str = "show the walls' picture now.";

/// The ship with a lent slot given back.
pub(crate) fn lent_back(now: &Roomier, l: &Lent, d: &Design) -> Roomier {
    let what = if CEILING.shows_on(d, l.slot) { "ceilings" } else { "floors" };
    let mut next = now.then(l.given_back(&now.state), None);
    // "Slot 4 was freed to make room: the default ceilings show the walls' picture now."
    let one = next.notes.iter_mut().find_map(|n| {
        let (slot, rest) = n.strip_prefix("Slot ")?.split_once(" was freed ")?;
        let had = rest.strip_prefix(LENT_BACK)?.strip_suffix(AS_WALLS)?.trim().to_owned();
        let slot = slot.to_owned();
        *n = format!("Slots {slot} and {} were freed {LENT_BACK} {had} and {what} {AS_WALLS}", l.slot);
        Some(())
    });
    if one.is_none() {
        next.notes.push(format!("Slot {} was freed {LENT_BACK} {what} {AS_WALLS}", l.slot));
    }
    next
}

/// The ship with one slot more: the first that only holds an image no face shows, else one lent to default pictures, else the first that
/// holds what another does.
fn with_one_more(now: &Roomier, around: &Around<'_>) -> Result<Option<Roomier>, SohError> {
    let (d, c) = (now.state.design(), now.state.companion());
    let entry = surface_of(d, c)?;
    let by_slot = faces_by_slot(d, WHAT)?;
    let slots = &d.head.header.slots;
    let free_to_go = |s: u8| !entry.pins.contains(&s) && !around.names(s);
    let lent = lent_slots(d, c)?;
    if let Some(l) = lent.iter().find(|l| around.asks_for(l.slot)) {
        return Ok(Some(lent_back(now, l, d)));
    }
    for s in (0..PALETTE_SIZE as u8).filter(|s| free_to_go(*s) && has_image(&slots[usize::from(*s)]) && by_slot[usize::from(*s)].is_empty()) {
        let Some(off) = let_go(d, c, &entry, s, around.sources)? else { continue };
        let names: Vec<String> = placed_on(&entry, u16::from(s)).map(|t| t.name.to_string()).collect();
        let design = with_slots(d, |x| x[usize::from(s)] = freed_slot(s))?;
        let mut note = format!("Slot {s} was freed to make room: no face uses {}.", if names.is_empty() { "its image".to_owned() } else { names.join(", ") });
        if !off.left.is_empty() {
            note += &format!(" The texture list still has {}.", if off.gone.is_empty() { if off.left.len() == 1 { "it".to_owned() } else { "them".to_owned() } } else { off.left.join(", ") });
        }
        return Ok(Some(now.then(now.state.with(design, with_entry(c, &off.entry)), std::iter::once(note).chain(off.notes()))));
    }
    if let Some(l) = lent.iter().find(|l| free_to_go(l.slot)) {
        return Ok(Some(lent_back(now, l, d)));
    }
    for from in (0..PALETTE_SIZE as u8).filter(|s| free_to_go(*s) && !by_slot[usize::from(*s)].is_empty()) {
        // Layers go on being painted, and then the two are no longer the same.
        if placed_on(&entry, u16::from(from)).any(|t| matches!(t.source, TextureSource::Stack(_))) {
            continue;
        }
        for into in (0..PALETTE_SIZE as u8).filter(|s| *s != from && (!by_slot[usize::from(*s)].is_empty() || entry.pins.contains(s))) {
            if same_content(d, from, into) && !placed_on(&entry, u16::from(into)).any(|t| matches!(t.source, TextureSource::Stack(_))) {
                return Ok(Some(merged(now, &entry, from, into)?));
            }
        }
    }
    Ok(None)
}

/// Whether two slots show the same: one library texture, or one picture whatever its bytes.
fn same_content(d: &Design, a: u8, b: u8) -> bool {
    let [x, y] = [a, b].map(|s| &d.head.header.slots[usize::from(s)]);
    match (x.image.as_ref().filter(|_| has_image(x)), y.image.as_ref().filter(|_| has_image(y))) {
        (None, None) => a != MATERIAL_SLOT && b != MATERIAL_SLOT && x.tex_lib_id == y.tex_lib_id,
        (Some(p), Some(q)) => same_pixels(p, q),
        _ => false,
    }
}

fn merged(now: &Roomier, entry: &Arc<SurfaceEntry>, from: u8, into: u8) -> Result<Roomier, SohError> {
    let (d, c) = (now.state.design(), now.state.companion());
    let op = MergeSlots { from, into, opts: MergeSlotsOpts::default() };
    let done = run(&Edit::internal(Arc::new(op)), &now.state, &mut Cx::default())?;
    let mut companion = done.state.companion().clone();
    // The copies of a prop on the slot that went are on the one that stays, and a picture stored as other bytes is known there.
    let gone = d.head.header.slots[usize::from(from)].image.as_ref().filter(|p| shown_by_a_prop(c, usize::from(from), p));
    if let Some(png) = gone.filter(|p| d.head.header.slots[usize::from(into)].image.as_ref().is_some_and(|q| hash_of(p) != hash_of(q))) {
        let list = surface_of(done.state.design(), &companion)?;
        let whole = |t: &SurfaceTexture| t.place.is_some_and(|p| p.slot == u16::from(into) && p.rect.is_none());
        let known = |t: &SurfaceTexture| Ok(if whole(t) { SurfaceTexture { pictures: known_as(t, png)?, ..t.clone() } } else { t.clone() });
        let textures = list.textures.iter().map(known).collect::<Result<Vec<_>, SohError>>()?;
        companion = with_entry(&companion, &Arc::new(SurfaceEntry { textures: Arc::new(textures), ..(*list).clone() }));
    }
    // What was made from the game's textures is so still where it is one with another.
    if placed_on(entry, u16::from(from)).any(|t| t.game.is_some()) {
        let list = surface_of(done.state.design(), &companion)?;
        let rect = |t: &SurfaceTexture| t.place.and_then(|p| p.rect);
        let marked = |t: &SurfaceTexture| {
            let is_there = t.place.is_some_and(|p| p.slot == u16::from(into));
            let game = joined(std::iter::once(t).chain(placed_on(entry, u16::from(from)).filter(|x| is_there && rect(x) == rect(t))));
            SurfaceTexture { game, ..t.clone() }
        };
        let textures = list.textures.iter().map(marked).collect();
        companion = with_entry(&companion, &Arc::new(SurfaceEntry { textures: Arc::new(textures), ..(*list).clone() }));
    }
    if let Some(props) = companion.props.clone().filter(|p| p.placed.values().any(|x| x.slots.values().any(|s| *s == from))) {
        let placed = props.placed.iter().map(|(k, x)| {
            let mut x = x.clone();
            x.slots.values_mut().filter(|s| **s == from).for_each(|s| *s = into);
            (k.clone(), x)
        });
        let props = PlacedProps { placed: placed.collect(), ..(*props).clone() };
        companion = Arc::new(Companion { props: Some(Arc::new(props)), ..(*companion).clone() });
    }
    let name = placed_on(entry, u16::from(into)).next().map_or_else(String::new, |t| format!(" ({})", t.name));
    let note = format!("Slots {into} and {from} held the same{name}, so they were merged into slot {into} to make room.");
    Ok(now.then(now.state.with(done.state.design().clone(), companion), [note]))
}

/// The ship with its whole palette packed, for an edit that has no pictures of its own to pack along; None where that frees nothing.
fn packed(now: &Roomier) -> Option<Roomier> {
    let p = pack_with(now.state.design(), now.state.companion(), &SurfaceSources::new(), &PackOptions::default(), &[]).ok()?;
    if p.plan.freed.is_empty() {
        return None;
    }
    let state = now.state.with(p.design, with_entry(now.state.companion(), &p.entry));
    let mut out = now.then(state, [format!("The palette was packed to make room; {} freed.", plural(p.plan.freed.len() as f64, "slot was", "slots were"))]);
    out.notes.extend(p.plan.notes);
    Some(out)
}

/// The texture list after some textures lost their places.
pub(crate) struct TakenOff {
    pub entry: Arc<SurfaceEntry>,
    /// The names of those that are in the list still, placed nowhere.
    pub left: Vec<String>,
    /// Those whose picture was kept as a file that is written at the next save, with its name.
    pub kept: Vec<(String, String)>,
    /// Pictures of props that went from the list: the ship's copy of the prop has them.
    pub gone: Vec<String>,
}

impl TakenOff {
    pub(crate) fn notes(&self) -> Vec<String> {
        let mut out: Vec<String> = self.kept.iter().map(|(name, file)| format!("The ship's picture of {name} is kept as {file}, which is written when the design is saved.")).collect();
        if !self.gone.is_empty() {
            out.push(format!("Taken off the texture list, as the props that brought {} still have {}: {}.", if self.gone.len() == 1 { "it" } else { "them" }, if self.gone.len() == 1 { "it" } else { "them" }, self.gone.join(", ")));
        }
        out
    }
}

/// The texture list when the textures `goes` names lose their places on the slots of `d`: they stay, placed nowhere, and one whose only
/// picture may be the slot's image keeps that as a file, unsaved until the next save. A texture with a file of its own has the copy beside
/// it, as its `original`, unless the caller read the file (`sources`): a ship from somebody else can name files that aren't there. Only a
/// picture that a placed prop's copy here holds whole goes from the list. A texture painted in layers has its layers: whether they can be
/// drawn is the caller's to ask.
pub(crate) fn taken_off(d: &Design, c: &Companion, entry: &Arc<SurfaceEntry>, sources: Option<&SurfaceSources>, goes: &dyn Fn(&SurfaceTexture) -> bool) -> Result<TakenOff, SohError> {
    let palette = &d.head.header.slots;
    let props = c.props.as_deref().map(cached_hashes).unwrap_or_default();
    let mut unsaved = entry.unsaved.as_deref().cloned().unwrap_or_default();
    let mut sheets: HashMap<u16, Image> = HashMap::new();
    let (mut textures, mut left, mut kept, mut gone) = (vec![], vec![], vec![], vec![]);
    for t in entry.textures.iter() {
        let Some(place) = t.place.filter(|_| goes(t)) else {
            textures.push(t.clone());
            continue;
        };
        let bare = SurfaceTexture { place: None, ..t.clone() };
        let png = palette.get(usize::from(place.slot)).filter(|s| has_image(s) && !place_is_stale(t, palette)).and_then(|s| s.image.as_ref());
        let in_hand = match &t.source {
            TextureSource::File { file, .. } => unsaved.get(file).is_some() || sources.is_some_and(|s| s.get(&t.id.to_string()).is_some()),
            TextureSource::Slot(_) => false,
            TextureSource::Stack(_) | TextureSource::Library(_) => true,
        };
        let Some(png) = png.filter(|_| !in_hand) else {
            left.push(t.name.to_string());
            textures.push(bare);
            continue;
        };
        if let (TextureSource::Slot(_), Some([_, _, w, h])) = (&t.source, place.rect) {
            // All of it, at its own size.
            let whole = |p: &crate::companion::LibraryPicture| p.at == [0, 0] && p.to.is_none() && p.rect[2..] == [w, h] && props.contains(&p.sha256);
            if t.pictures.iter().flat_map(|l| l.iter()).any(whole) {
                gone.push(t.name.to_string());
                continue;
            }
        }
        let bytes = match place.rect {
            None => png.png.bytes.to_vec(),
            Some(r) => {
                let sheet = match sheets.entry(place.slot) {
                    Entry::Occupied(e) => e.into_mut(),
                    Entry::Vacant(e) => e.insert(Image::from_png(&png.png.bytes)?),
                };
                piece_of(sheet, Some(&r.map(f64::from)))?.to_png(&PngOptions { depth: Some(crate::companion::Depth::Auto), ..PngOptions::default() })?
            }
        };
        // The names taken so far are asked of the list as it is by now.
        let now = SurfaceEntry { unsaved: Some(Arc::new(unsaved.clone())), ..(**entry).clone() };
        let copy = Text::from(relaid(&Arc::new(now), t, None));
        unsaved.insert(copy.clone(), Arc::from(to_base64(&bytes)));
        kept.push((t.name.to_string(), copy.to_string()));
        left.push(t.name.to_string());
        textures.push(match &t.source {
            TextureSource::File { file, .. } => SurfaceTexture { source: TextureSource::File { file: file.clone(), original: Some(copy) }, ..bare },
            _ => SurfaceTexture { source: TextureSource::File { file: copy, original: None }, no_source: false, ..bare },
        });
    }
    let entry = Arc::new(SurfaceEntry { textures: Arc::new(textures), unsaved: (!unsaved.is_empty()).then(|| Arc::new(unsaved)), ..(**entry).clone() });
    Ok(TakenOff { entry, left, kept, gone })
}

/// `taken_off` for all that is on slot `slot`, whose image goes. An image the list doesn't know joins it. None where the image is all
/// there is of a texture whose layers can't be drawn.
pub(crate) fn let_go(d: &Arc<Design>, c: &Companion, entry: &Arc<SurfaceEntry>, slot: u8, sources: Option<&SurfaceSources>) -> Result<Option<TakenOff>, SohError> {
    let lost = |t: &SurfaceTexture| if let TextureSource::Stack(id) = &t.source { stack_trouble(entry, &id.to_string()).is_some() } else { false };
    if placed_on(entry, u16::from(slot)).any(lost) {
        return Ok(None);
    }
    let palette = &d.head.header.slots;
    if !has_image(&palette[usize::from(slot)]) {
        return Ok(Some(TakenOff { entry: entry.clone(), left: vec![], kept: vec![], gone: vec![] }));
    }
    let known = placed_on(entry, u16::from(slot)).any(|t| !place_is_stale(t, palette));
    let listed = if known {
        entry.clone()
    } else {
        let unused = c.unused.as_ref().and_then(|u| u.surface.as_deref());
        let t = slot_texture(d, usize::from(slot), number_of(&next_texture_id(entry, unused)));
        Arc::new(SurfaceEntry { textures: Arc::new(entry.textures.iter().cloned().chain([t]).collect()), ..(**entry).clone() })
    };
    taken_off(d, c, &listed, sources, &|t| t.place.is_some_and(|p| p.slot == u16::from(slot))).map(Some)
}
