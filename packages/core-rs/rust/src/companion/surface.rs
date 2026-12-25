// SPDX-License-Identifier: MIT
//! The companion's `surface` entry (companion/surface.ts): the design's texture list (each texture's source, depth, kind and
//! place on the palette), the pinned slots and the repeat size the Surface workspace last used. With no entry, the list is
//! derived from the .SoH: one texture a slot, named by its image's name, its library label or "Hull material" (slot 1 with
//! no image, which shows the hull material: OpenShoresMain@1c4a45c
//! src/lib/designer/spacecraft/appearance/auscpalettedlg.cpp:313-324). Source images live unchanged in the `textures` folder
//! beside the design; core never reads a file.

use super::given::{flag, has_other_keys, id_record, list, num, num_list, number_after, obj, one_of, record, rest, str_value, text, text_value, word, Out};
use super::layer_copy::{layer_copy_text, pack_layers, quoted_key, unpack_layers, PackLayersO};
use super::surface_paint::{files_named, is_base64_text, is_plain_png, read_colors, read_hash, read_stacks, write_colors, write_stack};
use super::surface_sheets::{read_sheets, read_trim_recipe, write_trim_recipe, written_sheets, SHEET_KEYS};
use super::surface_trim::{read_trim_bands, write_trim_bands, TRIM_KEY};
use super::surface_uv::{read_detail, read_face, read_pin, read_seam, write_detail, write_face, write_pin, write_seam};
use super::text::reference_file_problem;
use crate::companion::*;
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::geometry::decode_face_attr;
use crate::format::header::{masked_tex_index, Header, LIBRARY_TEXTURE_COUNT, PALETTE_SIZE};
use crate::format::parts::PartId;
use crate::js::json::Map;
use crate::js::jsnum::{is_js_whitespace, js_max, to_js_string};
use crate::js::map::JsSet;
use crate::knowledge::textures::library_texture_name;
use crate::mesh::Mesh;
use crate::model::args::{is_int, js_text};
use crate::planned::Makers;
use crate::wire::Value;
use std::collections::HashSet;
use std::sync::{Arc, Mutex, PoisonError, Weak};

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// Slot 0 and slot 1 (the hull material) are pinned by default.
pub const DEFAULT_PINS: &[f64] = &[0.0, 1.0];

/// Slot 1's name when it holds no image: the game shows the hull material there.
pub const HULL_MATERIAL_NAME: &str = "Hull material";

/// How far past the unit square a face's UV may run and its slot's image still count as laid once (a Picture): a hundredth
/// of a repeat. Past it, the image is tiled on its faces, so it is a repeating Surface whatever its edges look like.
pub const PAST_UNIT_SQUARE: f64 = 0.01;

/// The most unsaved images one companion may carry, as base64 text: each, and all together.
pub const UNSAVED_READ_EACH: f64 = (24_u64 * 1024 * 1024).div_ceil(3) as f64 * 4.0;
pub const UNSAVED_READ_TOTAL: f64 = (256_u64 * 1024 * 1024).div_ceil(3) as f64 * 4.0;

/// The highest slot number a texture can name.
const LAST_SLOT: usize = PALETTE_SIZE - 1;
const TEXTURE_KEYS: [&str; 8] = ["id", "name", "source", "depth", "dither", "repeats", "place", "noSource"];
const ENTRY_KEYS: [&str; 14] = ["textures", "pins", "repeatSize", "seams", "uvPins", "detail", "ownTexels", "overlays", "unsaved", "unsavedLayers", "stacks", "colors", "bakedLight", "shown"];
const MODES: [(&str, OverlayMode); 2] = [("follow", OverlayMode::Follow), ("never", OverlayMode::Never)];

/// A texture painted in layers whose place can't be its own: its id and name, the slot, and why, as the end of a sentence about its sheet.
#[derive(Clone)]
pub struct MisplacedStack {
    pub texture: Text,
    pub name: Text,
    pub slot: u8,
    pub why: String,
}

#[derive(Clone, Default)]
pub struct ReadSurfaceO {
    pub unsaved: Option<bool>,
}

#[derive(Clone)]
pub struct ReadSurfaceResult {
    pub entry: Option<Arc<SurfaceEntry>>,
    pub unused: Vec<Value>,
    pub extra: Map,
    pub warnings: Vec<String>,
    pub notices: Vec<String>,
    pub problem: Option<String>,
}

pub struct WriteSurfaceO<'a> {
    pub unsaved: Option<bool>,
    pub layers: Option<Vec<String>>,
    pub layers_left: Option<Box<dyn Fn(&[Text]) + 'a>>,
}

/// `e` with `hashes`, by source file, recorded for the textures from those files; `e` itself when it has them already.
pub fn with_source_hashes(e: &Arc<SurfaceEntry>, hashes: &Rec<String>) -> Arc<SurfaceEntry> {
    let mut textures: Option<Vec<SurfaceTexture>> = None;
    for (i, t) in e.textures.iter().enumerate() {
        let TextureSource::File { file, .. } = &t.source else { continue };
        let Some(sha256) = hashes.get(file) else { continue };
        if t.source_hash.as_ref().is_some_and(|h| h.file == *file && h.sha256 == sha256.as_str()) {
            continue;
        }
        textures.get_or_insert_with(|| (*e.textures).clone())[i].source_hash = Some(SourceHash { file: file.clone(), sha256: sha256.as_str().into() });
    }
    textures.map_or_else(|| e.clone(), |t| Arc::new(SurfaceEntry { textures: Arc::new(t), ..(**e).clone() }))
}

// ------------------------------------------------------------------ the list a design has

fn overlap(a: Option<[u16; 4]>, b: Option<[u16; 4]>) -> bool {
    let Some((a, b)) = a.zip(b) else { return true };
    let [a, b] = [a, b].map(|r| r.map(u32::from));
    a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3]
}

/// What `settled` found for an entry on a header.
#[derive(Clone)]
struct Settled {
    entry: Weak<SurfaceEntry>,
    header: Weak<Header>,
    out: Arc<SurfaceEntry>,
    lost: Arc<Vec<MisplacedStack>>,
}

/// The last few entries with misplaced layers, so that each asker gets the very same settled list.
static SETTLED: Mutex<Vec<Settled>> = Mutex::new(Vec::new());
const SETTLED_KEPT: usize = 4;

fn settled(d: &Design, entry: &Arc<SurfaceEntry>) -> (Arc<SurfaceEntry>, Arc<Vec<MisplacedStack>>) {
    let is_stack = |t: &SurfaceTexture| matches!(t.source, TextureSource::Stack(_));
    if !entry.textures.iter().any(|t| is_stack(t) && t.place.is_some()) {
        return (entry.clone(), Arc::default());
    }
    let header = &d.head.header;
    let mut kept = SETTLED.lock().unwrap_or_else(PoisonError::into_inner);
    let (this, on) = (Arc::downgrade(entry), Arc::downgrade(header));
    if let Some(s) = kept.iter().find(|s| s.entry.ptr_eq(&this) && s.header.ptr_eq(&on)) {
        return (s.out.clone(), s.lost.clone());
    }
    let mut lost = vec![];
    let mut out: Option<Vec<SurfaceTexture>> = None;
    for (i, t) in entry.textures.iter().enumerate().filter(|(_, t)| is_stack(t)) {
        let Some(TexturePlace { slot, rect }) = t.place else { continue };
        // A library texture listed on a slot that holds an image isn't what the slot shows, so it takes no place there.
        let takes = |x: &SurfaceTexture| !matches!(x.source, TextureSource::Library(_)) && x.place.is_some_and(|p| p.slot == slot && overlap(rect, p.rect));
        let image = header.slots.get(usize::from(slot)).and_then(|s| s.image.as_ref()).is_some_and(|i| !i.png.bytes.is_empty());
        let what = if !image {
            format!("slot {slot}, where its sheet was, holds no image now")
        } else if entry.textures.iter().enumerate().any(|(j, x)| j != i && takes(x)) {
            format!("slot {slot}, where its sheet was, holds another texture now")
        } else {
            continue;
        };
        let why = format!("{what}. Another version of Drydock, or a change to the file made outside the app, can cause this. The layers are kept: put {} on its faces again to show them", t.name);
        lost.push(MisplacedStack { texture: t.id.clone(), name: t.name.clone(), slot: slot as u8, why });
        out.get_or_insert_with(|| (*entry.textures).clone())[i].place = None;
    }
    let Some(textures) = out else { return (entry.clone(), Arc::default()) };
    let now = Settled { entry: this, header: on, out: Arc::new(SurfaceEntry { textures: Arc::new(textures), ..(**entry).clone() }), lost: Arc::new(lost) };
    if kept.len() >= SETTLED_KEPT {
        kept.remove(0);
    }
    kept.push(now.clone());
    (now.out, now.lost)
}

/// The textures painted in layers whose place can't be their own: the slot holds no image, or another texture has the whole slot or a piece that overlaps theirs. Their layers are drawn nowhere until the texture is put on faces again: drawn at that place, they would cover another texture.
pub fn misplaced_stacks(d: &Arc<Design>, entry: &Arc<SurfaceEntry>) -> Result<Vec<MisplacedStack>, SohError> {
    Ok((*settled(d, entry).1).clone())
}

/// What to say of misplaced layers when a design is opened.
pub fn misplaced_notes(d: &Arc<Design>, c: &Arc<Companion>) -> Result<Vec<String>, SohError> {
    let Some(s) = &c.surface else { return Ok(vec![]) };
    Ok(settled(d, s).1.iter().map(|x| format!("The layers of {} aren't shown on the ship: {}.", x.name, x.why)).collect())
}

/// The stored entry, or one derived from the .SoH: a texture per slot (source { slot }, place that slot), named by its image name, library label or "Hull material", pins [0, 1], no repeat size. A derived library texture repeats; a derived custom image counts as a Picture unless its faces tile it.
pub fn surface_of(d: &Arc<Design>, c: &Arc<Companion>) -> Result<Arc<SurfaceEntry>, SohError> {
    if let Some(s) = &c.surface {
        return Ok(settled(d, s).0);
    }
    let tiled = tiled(d);
    let mut textures = vec![];
    for (slot, s) in d.head.header.slots.iter().enumerate() {
        let image = s.image.is_some();
        let named = s.name.as_ref().map(|n| Text::from_units(n)).filter(|n| !n.to_string().chars().all(is_js_whitespace));
        let name = match named {
            _ if !image && slot == 1 => HULL_MATERIAL_NAME.into(),
            _ if !image && s.tex_lib_id < LIBRARY_TEXTURE_COUNT => library_texture_name(s.tex_lib_id).into(),
            _ if !image => format!("Slot {slot}").into(),
            Some(n) => n,
            None => format!("Image in slot {slot}").into(),
        };
        textures.push(SurfaceTexture {
            id: format!("tex-{}", slot + 1).into(),
            name,
            source: TextureSource::Slot(slot as u16),
            depth: Depth::Auto,
            dither: false,
            repeats: !image || tiled.contains(&(slot as u8)),
            place: Some(TexturePlace { slot: slot as u16, rect: None }),
            crop: None,
            source_hash: None,
            pictures: None,
            from: None,
            trim: None,
            game: None,
            no_source: false,
            extra: None,
        });
    }
    Ok(Arc::new(SurfaceEntry { textures: Arc::new(textures), pins: Arc::new(vec![0, 1]), ..SurfaceEntry::default() }))
}

/// The slots a mesh's faces tile, in the order met.
fn tiled_on(m: &Mesh) -> Box<[u8]> {
    let slots: Vec<Option<u8>> = (0..m.attrs.blocks()).map(|b| decode_face_attr(m.attrs.block(b)).ok().map(|a| masked_tex_index(a.tex_index))).collect();
    let past = |x: f64| !(-PAST_UNIT_SQUARE..=1.0 + PAST_UNIT_SQUARE).contains(&x) && !x.is_nan();
    let mut out = vec![];
    for f in 0..m.faces() {
        let Some(slot) = slots[m.attrs.block_of(f)].filter(|s| !out.contains(s)) else { continue };
        let corners = m.corners(f);
        let Some(first) = corners.clone().next().map(|c| m.uv.at(c)) else { continue };
        // Flat-painted faces, all corners one UV, don't count.
        if corners.clone().any(|c| m.uv.at(c) != first) && corners.clone().any(|c| m.uv.at(c).into_iter().any(past)) {
            out.push(slot);
        }
    }
    out.into()
}

/// The slots tiled on any part's faces, every stored state of a door, gear, lift or turret among them.
fn tiled(d: &Design) -> &[u8] {
    d.parts.memo().tiled_slots.get_or_init(|| {
        let mut out = vec![];
        for mesh in d.parts.iter().flat_map(|p| p.meshes()) {
            for s in mesh.memo.get_or_init(Box::default).tiled_slots.get_or_init(|| tiled_on(mesh)) {
                if !out.contains(s) {
                    out.push(*s);
                }
            }
        }
        out.into()
    })
}

/// The palette slots whose faces have a UV past the unit square by more than PAST_UNIT_SQUARE: their images are tiled on the faces.
pub fn tiled_slots(d: &Arc<Design>) -> JsSet<u8> {
    tiled(d).iter().copied().collect()
}

/// The number in a texture id ('tex-7' is 7), or 0 for anything else.
fn id_number(id: Option<&Text>) -> f64 {
    id.and_then(|t| number_after(t.as_str()?, "tex-")).unwrap_or(0.0)
}

/// The id a new texture takes: one above the highest in `entry` and in the textures a file had that couldn't be used. (`unused` is [] when left out.)
pub fn next_texture_id(entry: &Arc<SurfaceEntry>, unused: Option<&[Value]>) -> Text {
    let kept = unused.unwrap_or(&[]).iter().map(|t| id_number(obj(t).and_then(|t| text(t.get("id"))).as_ref()));
    let top = entry.textures.iter().map(|t| id_number(Some(&t.id))).chain(kept).fold(0.0, js_max);
    format!("tex-{}", to_js_string(top + 1.0)).into()
}

// ------------------------------------------------------------------ reading

/// A slot's number, or why it isn't one of the palette's.
fn read_slot(v: Option<&Value>, none: &str, names: &str) -> Result<u16, String> {
    let slot = is_int(v, 0.0, 65535.0).ok_or(none)? as u16;
    if usize::from(slot) > LAST_SLOT {
        return Err(format!("its {names} names slot {slot}, and the palette's slots are 0 to {LAST_SLOT}"));
    }
    Ok(slot)
}

fn read_source(v: Option<&Value>) -> Result<TextureSource, String> {
    let what = "its source must be { file }, { library }, { slot } or { stack }";
    let m = v.and_then(obj).ok_or(what)?;
    if let Some(file) = m.get("file") {
        if has_other_keys(m, &["file", "original"]) {
            return Err("a file source is { file, original? }".to_owned());
        }
        if let Some(why) = reference_file_problem(Some(file)) {
            return Err(why.replacen("its file", "its source file", 1));
        }
        let original = match m.get("original") {
            None | Some(Value::Undef) => None,
            v if reference_file_problem(v).is_some() => return Err("its source's original must be a path inside the design's folder too".to_owned()),
            v => text(v),
        };
        return Ok(TextureSource::File { file: text(Some(file)).ok_or(what)?, original });
    }
    if let Some(l) = m.get("library") {
        let last = LIBRARY_TEXTURE_COUNT - 1;
        let id = is_int(Some(l), 0.0, f64::from(last)).filter(|_| m.len() == 1);
        return id.map(|x| TextureSource::Library(x as u16)).ok_or_else(|| format!("a library source is {{ library }}, an id from 0 to {last}"));
    }
    if let Some(s) = m.get("slot") {
        return read_slot((m.len() == 1).then_some(s), "a slot source is { slot }, a slot number", "source").map(TextureSource::Slot);
    }
    if let Some(s) = m.get("stack") {
        return text(Some(s)).filter(|t| m.len() == 1 && *t != "").map(TextureSource::Stack).ok_or_else(|| "a stack source is { stack }, the id of a stack".to_owned());
    }
    Err(what.to_owned())
}

fn wholes<const N: usize>(v: Option<&Value>) -> Option<[u16; N]> {
    let l = list(v).filter(|l| l.len() == N)?;
    let mut out = [0; N];
    for (o, x) in out.iter_mut().zip(l) {
        *o = is_int(Some(x), 0.0, 65535.0)? as u16;
    }
    Some(out)
}

fn read_place(v: Option<&Value>) -> Result<Option<TexturePlace>, String> {
    if v == Some(&Value::Null) {
        return Ok(None);
    }
    let m = v.and_then(obj).filter(|m| !has_other_keys(m, &["slot", "rect"])).ok_or("its place must be null or { slot, rect? }")?;
    let slot = read_slot(m.get("slot"), "its place needs a slot number", "place")?;
    let rect = match m.get("rect") {
        None | Some(Value::Undef) => None,
        r => Some(wholes::<4>(r).filter(|r| r[2] >= 1 && r[3] >= 1).ok_or("its place's rect must be [x, y, w, h], whole pixels, w and h at least 1")?),
    };
    Ok(Some(TexturePlace { slot, rect }))
}

fn read_depth(v: Option<&Value>) -> Option<Depth> {
    match v? {
        Value::Str(s) if s == "auto" => Some(Depth::Auto),
        Value::Num(x) if *x == 1.0 => Some(Depth::One),
        Value::Num(x) if *x == 8.0 => Some(Depth::Eight),
        Value::Num(x) if *x == 32.0 => Some(Depth::ThirtyTwo),
        _ => None,
    }
}

/// The part of a source file; anything else under that key is kept as an unknown one.
fn read_crop(v: Option<&Value>) -> Option<SourceCrop> {
    let m = obj(v?).filter(|m| !has_other_keys(m, &["file", "size", "rect"]))?;
    let (file, size, rect) = (text(m.get("file"))?, wholes::<2>(m.get("size"))?, wholes::<4>(m.get("rect"))?);
    let [x, y, w, h] = rect.map(u32::from);
    (w >= 1 && h >= 1 && x + w <= u32::from(size[0]) && y + h <= u32::from(size[1])).then_some(SourceCrop { file, size, rect })
}

/// The library pictures a texture is known as; anything else under that key is kept as an unknown one.
fn read_pictures(v: Option<&Value>) -> Option<Vec<LibraryPicture>> {
    let one = |v: &Value| {
        let m = obj(v).filter(|m| !has_other_keys(m, &["sha256", "size", "rect", "at", "to", "sheet", "strips"]))?;
        let (size, rect, at) = (wholes::<2>(m.get("size"))?, wholes::<4>(m.get("rect"))?, wholes::<2>(m.get("at"))?);
        let [x, y, w, h] = rect.map(u32::from);
        let within = w >= 1 && h >= 1 && x + w <= u32::from(size[0]) && y + h <= u32::from(size[1]);
        let to = match m.get("to") {
            None => None,
            Some(v) => Some(wholes::<2>(Some(v)).filter(|[w, h]| *w >= 1 && *h >= 1)?),
        };
        let sheet = match m.get("sheet") {
            None => None,
            // The part lies on it.
            Some(v) => Some(wholes::<2>(Some(v)).zip(to).filter(|(s, to)| (0..2).all(|k| u32::from(at[k]) + u32::from(to[k]) <= u32::from(s[k])))?.0),
        };
        let strips = match m.get("strips") {
            None => None,
            Some(v) => Some(Arc::new(read_trim_recipe(v).ok()?)),
        };
        Some(LibraryPicture { sha256: read_hash(m.get("sha256")).filter(|_| within)?, size, rect, at, to, sheet, strips })
    };
    list(v).filter(|l| !l.is_empty())?.iter().map(one).collect()
}

/// `pictures` of a texture whose picture now shows only the part `[x, y, w, h]` of what it showed: the parts of them still there.
pub(crate) fn pictures_within(pictures: &[LibraryPicture], part: &[f64; 4]) -> Option<Arc<Vec<LibraryPicture>>> {
    let [px, py, pw, ph] = part.map(|v| v as u32);
    let cut = |p: &LibraryPicture| {
        // Counted in another size than the part is; only of a sheet painted in layers, which is never cropped.
        if p.sheet.is_some() {
            return None;
        }
        let ([x, y, w, h], [ax, ay], [tw, th]) = (p.rect.map(u32::from), p.at.map(u32::from), p.laid().map(u32::from));
        let (x0, y0) = (ax.max(px), ay.max(py));
        let (x1, y1) = ((ax + tw).min(px + pw), (ay + th).min(py + ph));
        if x0 >= x1 || y0 >= y1 {
            return None;
        }
        // Of one made smaller, the part of the image to its nearest pixel.
        let along = |at: u32, laid: u32, was: u32| (at * was + laid / 2) / laid;
        let (left, right) = (along(x0 - ax, tw, w), along(x1 - ax, tw, w));
        let (top, bottom) = (along(y0 - ay, th, h), along(y1 - ay, th, h));
        let rect = [x + left, y + top, right - left, bottom - top];
        let to = p.to.map(|_| [x1 - x0, y1 - y0].map(|v| v as u16));
        (rect[2] > 0 && rect[3] > 0).then(|| LibraryPicture { rect: rect.map(|v| v as u16), at: [x0 - px, y0 - py].map(|v| v as u16), to, ..p.clone() })
    };
    let left: Vec<LibraryPicture> = pictures.iter().filter_map(cut).collect();
    (!left.is_empty()).then(|| Arc::new(left))
}

/// The library pictures of a texture that goes from one place to another by an edit that doesn't say what it cropped: they stay
/// only on a piece as large as before.
pub(crate) fn pictures_moved(t: &SurfaceTexture, to: Option<TexturePlace>) -> Option<Arc<Vec<LibraryPicture>>> {
    let known = t.pictures.as_ref()?;
    // Layers are drawn anew at whatever size they have: the library's sheet is still all of them.
    if matches!(t.source, TextureSource::Stack(_)) {
        return Some(known.clone());
    }
    let size = |p: Option<TexturePlace>| p.and_then(|p| p.rect).map(|r| [r[2], r[3]]);
    let whole = known.iter().find(|p| p.rect == [0, 0, p.size[0], p.size[1]] && p.at == [0, 0]).map(|p| p.size);
    let same = to.is_none() || size(t.place).or(whole) == size(to).or(whole);
    same.then(|| known.clone())
}

fn read_source_hash(v: Option<&Value>) -> Option<SourceHash> {
    let m = obj(v?).filter(|m| !has_other_keys(m, &["file", "sha256"]))?;
    Some(SourceHash { file: text(m.get("file"))?, sha256: read_hash(m.get("sha256"))? })
}

/// The library sheet a texture came as; anything else under that key is kept as an unknown one.
fn read_from(v: Option<&Value>) -> Option<SheetFrom> {
    let m = obj(v?).filter(|m| !has_other_keys(m, &["library", "texture", "stamp"]))?;
    Some(SheetFrom { library: text(m.get("library"))?, texture: text(m.get("texture"))?, stamp: text(m.get("stamp"))? })
}

/// A texture of the list (its unknown keys in `extra`), or why it isn't one: the first fault found.
pub(crate) fn read_texture(v: &Value) -> Result<SurfaceTexture, String> {
    let m = obj(v).ok_or("a texture is an object: { id, name, source, depth, dither, repeats, place }")?;
    let id = text(m.get("id")).filter(|t| id_number(Some(t)) != 0.0).ok_or("its id must be 'tex-' and a whole number from 1, like tex-1")?;
    let name = text(m.get("name")).ok_or("its name must be text")?;
    let source = read_source(m.get("source"))?;
    let depth = read_depth(m.get("depth")).ok_or("its depth must be 'auto', 1, 8 or 32")?;
    let (dither, repeats) = flag(m.get("dither")).zip(flag(m.get("repeats"))).ok_or("its dither and repeats must each be true or false")?;
    let place = read_place(m.get("place"))?;
    let no_source = match m.get("noSource") {
        None | Some(Value::Undef) => false,
        Some(Value::Bool(true)) => true,
        _ => return Err("its noSource is true or left out".to_owned()),
    };
    let (crop, source_hash, pictures) = (read_crop(m.get("crop")), read_source_hash(m.get("sourceHash")), read_pictures(m.get("pictures")));
    let from = read_from(m.get("from"));
    let mut known = TEXTURE_KEYS.to_vec();
    known.extend(from.is_some().then_some("from"));
    known.extend(crop.is_some().then_some("crop"));
    known.extend(source_hash.is_some().then_some("sourceHash"));
    known.extend(pictures.is_some().then_some("pictures"));
    let game = super::game_textures::read_ids(m.get(super::game_textures::GAME_KEY));
    known.extend(game.is_some().then_some(super::game_textures::GAME_KEY));
    let trim = m.get(TRIM_KEY).and_then(|v| read_trim_bands(v).ok()).map(Arc::new);
    known.extend(trim.is_some().then_some(TRIM_KEY));
    Ok(SurfaceTexture { id, name, source, depth, dither, repeats, place, crop, source_hash, pictures: pictures.map(Arc::new), from, trim, game, no_source, extra: rest(m, &known) })
}

/// Why `v` isn't a SurfaceTexture (its unknown keys aside), or null when it is one. The first fault found is named.
pub fn surface_texture_problem(v: &Value) -> Option<String> {
    read_texture(v).err()
}

/// Reads the companion's `surface` value. A value of the wrong shape is a `problem`, and the caller keeps it as read. Otherwise each texture that can't be used is left out of the entry with a warning and kept, as read, in `unused`; the entry's unknown keys are in `extra`. `notices` says what was kept but can't be used here.
pub fn read_surface(raw: &Value, o: &ReadSurfaceO) -> ReadSurfaceResult {
    read_entry(raw, o.unsaved == Some(true)).unwrap_or_else(|problem| ReadSurfaceResult { entry: None, unused: vec![], extra: Map::new(), warnings: vec![], notices: vec![], problem: Some(problem) })
}

fn read_entry(raw: &Value, trusted: bool) -> Result<ReadSurfaceResult, String> {
    let m = obj(raw).ok_or("the texture list must be an object: { textures, pins, repeatSize }")?;
    let given = match m.get("textures") {
        None => &[][..],
        v => list(v).ok_or("its textures must be a list")?,
    };
    let mut pins: Vec<u8> = match m.get("pins") {
        None => vec![0, 1],
        v => list(v).and_then(|l| l.iter().map(|p| is_int(Some(p), 0.0, LAST_SLOT as f64).map(|p| p as u8)).collect()).ok_or_else(|| format!("its pins must be a list of slot numbers from 0 to {LAST_SLOT}"))?,
    };
    pins.sort_unstable();
    pins.dedup();
    let repeat_size = match m.get("repeatSize") {
        None | Some(Value::Null) => None,
        v => Some(num(v).filter(|x| *x > 0.0).ok_or("its repeatSize must be a number of feet above 0, or null")?),
    };
    let (mut warnings, mut unused, mut textures) = (vec![], vec![], vec![]);
    let (mut ids, mut painted) = (HashSet::new(), HashSet::new());
    for (i, v) in given.iter().enumerate() {
        let read = read_texture(v).and_then(|t| {
            // One stack paints one texture: a second one naming it would show a sheet the other's commit never draws.
            if let TextureSource::Stack(s) = &t.source {
                if painted.contains(s) {
                    return Err(format!("its stack {s} is used by an earlier one"));
                }
            }
            if ids.contains(&t.id) { Err(format!("its id {} is used by an earlier one", js_text(obj(v).and_then(|v| v.get("id"))))) } else { Ok(t) }
        });
        match read {
            Ok(t) => {
                ids.insert(t.id.clone());
                if let TextureSource::Stack(s) = &t.source {
                    painted.insert(s.clone());
                }
                textures.push(t);
            }
            Err(why) => {
                warnings.push(format!("Left out texture {}: {why}.", i + 1));
                unused.push(v.clone());
            }
        }
    }
    let undef = Value::Undef;
    let at = |k: &str| m.get(k).unwrap_or(&undef);
    let mut e = SurfaceEntry { textures: Arc::new(textures), pins: Arc::new(pins), repeat_size, ..SurfaceEntry::default() };
    // What can't be used of the marks is left out with a warning, and goes back into the file under its own key (`write_surface`).
    let mut kept = Map::new();
    e.seams = list_of(at("seams"), ("seams", "seam"), read_seam, &mut warnings, &mut kept);
    e.uv_pins = list_of(at("uvPins"), ("uvPins", "UV pin"), read_pin, &mut warnings, &mut kept);
    e.detail = list_of(at("detail"), ("detail", "detail weight"), read_detail, &mut warnings, &mut kept);
    e.own_texels = list_of(at("ownTexels"), ("ownTexels", "face of its own texels"), read_face, &mut warnings, &mut kept);
    // One that can't be read says nothing, and the next save writes them all anew.
    let shown: Rec<Text> = obj(at("shown")).into_iter().flat_map(Map::iter).filter_map(|(k, v)| Some((k.clone(), text(Some(v))?))).collect();
    e.shown = (!shown.is_empty()).then(|| Arc::new(shown));
    let overlays = overlays_of(at("overlays"), &mut warnings, &mut kept);
    e.overlays = (!overlays.is_empty()).then(|| Arc::new(overlays));
    e.baked_light = super::baked_light::read_baked(at("bakedLight"), &mut warnings);
    if e.baked_light.is_none() {
        m.get("bakedLight").into_iter().for_each(|v| drop(kept.insert("bakedLight".to_owned(), v.clone())));
    }
    // The unsaved images are never in a saved file (a host writes them on save); only a recovery copy keeps them, and
    // reading it back restores them for the next save.
    if trusted {
        let unsaved = unsaved_of(at("unsaved"), &mut warnings);
        e.unsaved = (!unsaved.is_empty()).then(|| Arc::new(unsaved));
    } else if let Some(n) = many(at("unsaved")) {
        let images = if n == 1 { "image" } else { "images" };
        warnings.push(format!("Left out {n} unsaved {images} this companion file named: it isn't a recovery copy on Drydock's record (one kept before Drydock began checking them, or one from elsewhere), so nothing is written into the textures folder from it."));
    }
    let mut notices = vec![];
    let e_so_far = Arc::new(e);
    let named = files_named(&e_so_far);
    let of_stack = |id: &Text| e_so_far.textures.iter().find(|t| matches!(&t.source, TextureSource::Stack(s) if s == id));
    let stacks = read_stacks(at("stacks"), &named, &mut |id| of_stack(id).map_or(id, |t| &t.name).to_string(), &mut notices);
    let colors = read_colors(at("colors"), &mut notices);
    let mut e = (*e_so_far).clone();
    e.stacks = (!stacks.stacks.is_empty()).then(|| Arc::new(stacks.stacks));
    e.colors = (!colors.colors.is_empty()).then(|| Arc::new(colors.colors));
    // The layers a recovery copy carries, by the same trust as its unsaved images.
    if trusted {
        let whole = Arc::new(e);
        let pixels = unpack_layers(at("unsavedLayers"), &whole, &mut warnings);
        e = Arc::unwrap_or_clone(whole);
        e.pixels = (!pixels.is_empty()).then(|| Arc::new(pixels));
    } else if let Some(n) = many(at("unsavedLayers")) {
        let layers = if n == 1 { "layer" } else { "layers" };
        warnings.push(format!("Left out the unsaved paint of {n} {layers} this companion file holds: it isn't a recovery copy on Drydock's record, so nothing is written into the textures folder from it."));
    }
    for t in e.textures.iter().filter(|_| stacks.kept.is_none()) {
        if let TextureSource::Stack(s) = &t.source {
            if e.stacks.as_ref().is_none_or(|all| all.get(s).is_none()) {
                notices.push(format!("The layers of {} ({s}) aren't in the companion file, so it shows its last committed sheet and can't be edited in layers.", t.name));
            }
        }
    }
    // Stacks or colors that can't be used go back as they were read, as an unknown key does.
    let mut known = ENTRY_KEYS.to_vec();
    known.extend(SHEET_KEYS);
    let mut extra = rest(m, &known).map_or_else(Map::new, |x| (*x).clone());
    kept.iter().for_each(|(k, v)| drop(extra.insert_key(k.clone(), v.clone())));
    stacks.kept.into_iter().for_each(|v| drop(extra.insert("stacks".to_owned(), v)));
    colors.kept.into_iter().for_each(|v| drop(extra.insert("colors".to_owned(), v)));
    // The marks, the panel lines and the own screen styles, and of those too what can't be used.
    let sheets = read_sheets(m, &mut notices);
    (e.marks, e.lines, e.screen_styles) = (sheets.marks, sheets.lines, sheets.screen_styles);
    sheets.kept.into_iter().for_each(|(k, v)| drop(extra.insert(k.to_owned(), v)));
    Ok(ReadSurfaceResult { entry: Some(Arc::new(e)), unused, extra, warnings, notices, problem: None })
}

/// How many things a value the companion isn't trusted with holds; None for none.
fn many(v: &Value) -> Option<usize> {
    let n = match v {
        Value::Undef => 0,
        Value::Null => 1,
        Value::Obj(m) => m.len(),
        Value::List(l) => l.len(),
        _ => 1,
    };
    (n > 0).then_some(n)
}

/// A recovery copy's unsaved images: 'textures/`<name>`.png' to base64 PNG text; a malformed one is left out with a warning.
fn unsaved_of(v: &Value, warnings: &mut Vec<String>) -> Rec<Arc<str>> {
    let mut out = Rec::new();
    if *v == Value::Undef {
        return out;
    }
    let Some(m) = obj(v) else {
        warnings.push("Left out the unsaved images: they must be file names to base64 PNG text.".to_owned());
        return out;
    };
    let mut total = 0;
    for (k, b) in m.iter() {
        match b {
            Value::Str(b) if is_plain_png(k) && b.len() as f64 <= UNSAVED_READ_EACH && is_base64_text(b) => {
                total += b.len();
                out.insert(k.clone(), b.as_str().into());
            }
            _ => warnings.push(format!("Left out the unsaved image {}: it must be a PNG in the textures folder, as base64 text.", quoted_key(k))),
        }
    }
    // All of them together past the cap: none kept (what a save writes is bounded at the read, not only per save).
    if total as f64 > UNSAVED_READ_TOTAL {
        warnings.push("Left out the unsaved images: together they pass the 256 MB a companion file may carry.".to_owned());
        return Rec::new();
    }
    out
}

/// The overlay marks of a file: part id to 'follow' or 'never'; a malformed one is left out with a warning, and put in `kept`.
fn overlays_of(v: &Value, warnings: &mut Vec<String>, kept: &mut Map) -> IdMap<OverlayMode> {
    let mut out = IdMap::new();
    if *v == Value::Undef {
        return out;
    }
    let Some(m) = obj(v) else {
        warnings.push("Left out the overlay marks: they must be part ids to \"follow\" or \"never\".".to_owned());
        kept.insert("overlays".to_owned(), v.clone());
        return out;
    };
    let mut unused = Map::new();
    for (k, mode) in m.iter() {
        // Zeros in front of a number don't matter here.
        let id = k.as_str().filter(|k| !k.is_empty() && k.bytes().all(|b| b.is_ascii_digit())).and_then(|k| format!("0{}", k.trim_start_matches('0')).parse().ok());
        match id.zip(one_of(Some(mode), &MODES)) {
            Some((id, mode)) => drop(out.insert(PartId(id), mode)),
            None => {
                warnings.push(format!("Left out the overlay mark of {}: it must be a part id to \"follow\" or \"never\".", quoted_key(k)));
                unused.insert_key(k.clone(), mode.clone());
            }
        }
    }
    if !unused.is_empty() {
        kept.insert("overlays".to_owned(), Value::Obj(unused));
    }
    out
}

/// The items of a list that can be read; None when there are none. Each other is said, and put in `kept` under the list's `key`.
fn list_of<T>(v: &Value, (key, what): (&str, &str), read: impl Fn(&Value) -> Result<T, String>, warnings: &mut Vec<String>, kept: &mut Map) -> Option<Arc<Vec<T>>> {
    let (mut out, mut unused) = (vec![], vec![]);
    match v {
        Value::Undef => {}
        Value::List(l) => {
            for (i, x) in l.iter().enumerate() {
                match read(x) {
                    Ok(x) => out.push(x),
                    Err(why) => {
                        warnings.push(format!("Left out {what} {}: {why}.", i + 1));
                        unused.push(x.clone());
                    }
                }
            }
        }
        _ => {
            warnings.push(format!("Left out the {what}s: they must be a list."));
            kept.insert(key.to_owned(), v.clone());
        }
    }
    if !unused.is_empty() {
        kept.insert(key.to_owned(), Value::List(unused));
    }
    (!out.is_empty()).then(|| Arc::new(out))
}

// ------------------------------------------------------------------ writing

pub(crate) fn write_source(s: &TextureSource) -> Value {
    match s {
        TextureSource::File { file, original } => Out::new().put("file", text_value(file)).maybe("original", original.as_ref().map(text_value)).done(),
        TextureSource::Library(n) => Out::new().put("library", Value::Num(f64::from(*n))).done(),
        TextureSource::Slot(n) => Out::new().put("slot", Value::Num(f64::from(*n))).done(),
        TextureSource::Stack(s) => Out::new().put("stack", text_value(s)).done(),
    }
}

/// A texture as the file keeps it.
pub(crate) fn write_texture(t: &SurfaceTexture) -> Value {
    let wide = |x: &[u16]| num_list(&x.iter().map(|x| f64::from(*x)).collect::<Vec<_>>());
    let depth = match t.depth {
        Depth::Auto => str_value("auto"),
        Depth::One => Value::Num(1.0),
        Depth::Eight => Value::Num(8.0),
        Depth::ThirtyTwo => Value::Num(32.0),
    };
    let place = t.place.map_or(Value::Null, |p| Out::new().put("slot", Value::Num(f64::from(p.slot))).maybe("rect", p.rect.map(|r| wide(&r))).done());
    let crop = t.crop.as_ref().map(|c| Out::new().put("file", text_value(&c.file)).put("size", wide(&c.size)).put("rect", wide(&c.rect)).done());
    // A newer form's hash, kept as read, gives its own keys to the one recorded since.
    let kept = t.extra.as_ref().and_then(|x| x.get("sourceHash")).and_then(obj).cloned().unwrap_or_default();
    let hash = t.source_hash.as_ref().map(|h| Out(kept).put("file", text_value(&h.file)).put("sha256", text_value(&h.sha256)).done());
    let picture = |p: &LibraryPicture| Out::new().put("sha256", text_value(&p.sha256)).put("size", wide(&p.size)).put("rect", wide(&p.rect)).put("at", wide(&p.at)).maybe("to", p.to.map(|t| wide(&t))).maybe("sheet", p.sheet.map(|s| wide(&s))).maybe("strips", p.strips.as_ref().map(|s| write_trim_recipe(s))).done();
    let pictures = t.pictures.as_ref().filter(|l| !l.is_empty()).map(|l| Value::List(l.iter().map(picture).collect()));
    let from = t.from.as_ref().map(|f| Out::new().put("library", text_value(&f.library)).put("texture", text_value(&f.texture)).put("stamp", text_value(&f.stamp)).done());
    Out::over(&t.extra)
        .put("id", text_value(&t.id))
        .put("name", text_value(&t.name))
        .put("source", write_source(&t.source))
        .put("depth", depth)
        .put("dither", Value::Bool(t.dither))
        .put("repeats", Value::Bool(t.repeats))
        .put("place", place)
        .maybe("crop", crop)
        .maybe("sourceHash", hash)
        .maybe("pictures", pictures)
        .maybe("from", from)
        .maybe(TRIM_KEY, t.trim.as_ref().map(|t| write_trim_bands(t)))
        .maybe(super::game_textures::GAME_KEY, t.game.as_ref().map(super::game_textures::write_ids))
        .maybe("noSource", t.no_source.then_some(Value::Bool(true)))
        .done()
}

/// A list as the file has it, with those of its items after it that a read couldn't use (`kept`).
fn some_list<T>(l: &Option<Arc<Vec<T>>>, f: impl Fn(&T) -> Value, kept: Option<&Value>) -> Option<Value> {
    let kept = list(kept).into_iter().flatten().cloned();
    l.as_ref().filter(|l| !l.is_empty()).map(|l| Value::List(l.iter().map(f).chain(kept).collect()))
}

/// The entry as the file keeps it: its textures (their unknown keys back in), then the ones a read couldn't use, the pins and the repeat size. (`unused` is [] when left out.)
pub fn write_surface(e: &Arc<SurfaceEntry>, unused: Option<&[Value]>, extra: Option<&Map>, o: Option<&WriteSurfaceO<'_>>) -> Map {
    let with_unsaved = o.is_some_and(|o| o.unsaved == Some(true));
    let unsaved = e.unsaved.as_ref().filter(|u| with_unsaved && !u.is_empty());
    // The unsaved images are text in the same copy, so they take of the room its layers have. The stacks' pixels are never
    // written by a save: a host saves them as the layers' own files. A recovery copy takes those of the files `layers`
    // names, and hears which had no room.
    let copy = o.and_then(|o| o.layers.as_ref()).map(|files| {
        let images: usize = unsaved.iter().flat_map(|u| u.values()).map(|b| b.len()).sum();
        let files: Vec<Text> = files.iter().map(|f| f.as_str().into()).collect();
        pack_layers(e, &files, &PackLayersO { bytes: None, text: Some(layer_copy_text() - images as f64) })
    });
    if let (Some(copy), Some(left)) = (&copy, o.and_then(|o| o.layers_left.as_ref())) {
        if !copy.left.is_empty() {
            left(&copy.left);
        }
    }
    let textures = e.textures.iter().map(write_texture).chain(unused.unwrap_or(&[]).iter().cloned()).collect();
    let pins: Vec<f64> = e.pins.iter().map(|p| f64::from(*p)).collect();
    let kept_colors = extra.and_then(|x| x.get("colors")).and_then(obj);
    let kept = |k: &str| extra.and_then(|x| x.get(k));
    let out = Out(extra.cloned().unwrap_or_default())
        .put("textures", Value::List(textures))
        .put("pins", num_list(&pins))
        .put("repeatSize", e.repeat_size.map_or(Value::Null, Value::Num))
        .maybe("seams", some_list(&e.seams, write_seam, kept("seams")))
        .maybe("uvPins", some_list(&e.uv_pins, write_pin, kept("uvPins")))
        .maybe("detail", some_list(&e.detail, write_detail, kept("detail")))
        .maybe("ownTexels", some_list(&e.own_texels, write_face, kept("ownTexels")))
        .maybe("overlays", e.overlays.as_ref().filter(|m| !m.is_empty()).map(|m| Value::Obj(id_record(kept("overlays").and_then(obj), m, |m| word(*m, &MODES)))))
        .maybe("unsaved", unsaved.map(|u| Value::Obj(record(None, u, |b| Value::Str(b.to_string())))))
        .maybe("unsavedLayers", copy.map(|c| c.layers).filter(|l| !l.is_empty()).map(Value::Obj))
        .maybe("stacks", e.stacks.as_ref().filter(|s| !s.is_empty()).map(|s| Value::Obj(record(None, s, write_stack))))
        .maybe("colors", e.colors.as_ref().filter(|c| !c.is_empty()).map(|c| write_colors(kept_colors, c)))
        .maybe("bakedLight", e.baked_light.as_ref().map(|b| super::baked_light::write_baked(b)))
        .maybe("shown", e.shown.as_ref().filter(|s| !s.is_empty()).map(|s| Value::Obj(record(None, s, text_value))));
    // The marks, the panel lines and the own screen styles.
    written_sheets(e, extra).into_iter().fold(out, |out, (k, v)| out.maybe(k, v)).0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::parts::{PartBody, StateBody, StateId, StateMesh};
    use crate::model::testing::{design, mesh_of, plain, sheet};
    use std::sync::OnceLock;

    /// A picture that repeats on a door alone, in a state it isn't in, is tiled.
    #[test]
    fn a_doors_faces_count_as_tiled() {
        // Its UVs run from 0 to 8.
        let mesh = mesh_of(&sheet(1, 3, 0.0)).clone();
        let body = StateBody { current: StateId(0), meshes: [StateMesh { state: StateId(10), mesh }].into(), rest: [].into(), memo: OnceLock::new() };
        let door = plain(9, 7, 0x11, PartBody::State(Arc::new(body)));
        assert_eq!(tiled_slots(&design(vec![Arc::new(door)])).iter().copied().collect::<Vec<u8>>(), [0]);
        assert_eq!(tiled_slots(&design(vec![])).iter().count(), 0);
    }

    /// Marks of a newer Drydock go back into the file as they were, beside those this one has.
    #[test]
    fn marks_that_cannot_be_used_stay_in_the_file() {
        use crate::companion::text::{read, write};
        let text = r#"{"drydock":1,"surface":{"textures":[],"seams":[{"newer":1}],"uvPins":{"newer":2},"overlays":{"4":"never","5":"newer"},"bakedLight":{"newer":3}}}"#;
        let first = read(text, &Default::default());
        assert!(first.warnings.len() >= 3, "{:?}", first.warnings);
        let once = write(&first.companion, None);
        for kept in ["\"newer\": 1", "\"newer\": 2", "\"newer\": 3", "\"4\": \"never\"", "\"5\": \"newer\""] {
            assert!(once.contains(kept), "{kept} in {once}");
        }
        assert_eq!(write(&read(&once, &Default::default()).companion, None), once);
    }
}
