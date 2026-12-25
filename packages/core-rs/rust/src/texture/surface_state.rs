// SPDX-License-Identifier: MIT
//! What the Surface edits share (texture/surface-state.ts): the faces on each palette slot in every state, a face's slot and
//! UVs rewritten, and a texture's picture (its source PNG as it is stored, or its region of the stored image). The game shows
//! a face with the slot of its texture index's low four bits, 15 as 14 (format/header.rs shown_slot).

use crate::companion::placed_props::from_base64;
use crate::companion::surface::pictures_moved;
use crate::companion::{Companion, SurfaceEntry, SurfaceTexture, TexturePlace, TextureSource};
use crate::format::clamp::FaceOf;
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::build::fresh_look::is_plain;
use crate::format::geometry::{decode_face_attr, encode_face_attr, FaceAttr};
use crate::format::header::{shown_slot, Slot, PALETTE_SIZE};
use crate::format::part_types::TURRET;
use crate::format::parts::{Part as DesignPart, PartBody, PartId, StateId};
use crate::given::MeshFace;
use crate::js::jsnum::{js_max, js_min};
use crate::js::map::{JsMap, JsSet};
use crate::mesh::{Columns, Mesh};
use crate::model::args::js_text;
use crate::model::commands::{write_mesh_faces, MeshFaces};
use crate::model::state_parts::decode_state_meshes;
use crate::planned::Makers;
use crate::texture::image::{png_size, resize_to_limit, Image};
use crate::texture::image_size::{aspect_of, image_size_of};
use crate::texture::paint::flatten::{stack_image, StackImageO};
use crate::texture::paint::reduce::{reduce_stack, ReduceStackO, Stored};
use crate::texture::planner::piece_box;
use crate::texture::preview::stored_image;
use crate::texture::source_crop::{cut, find_piece, part_at, recorded_part, whole_part, Found, Part};
use crate::vec3::Vec2;
use crate::wire::Value;
use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// One face where it lives: its part, its state for a door, gear, lift or turret, its index there.
#[derive(Clone)]
pub struct FaceAt {
    pub part: PartId,
    pub state: Option<StateId>,
    pub face: u32,
    pub f: MeshFace,
}

/// The source images a host read from the design's textures folder, by texture id (tools surfaceSources).
pub type SurfaceSources = JsMap<String, Vec<u8>>;

/// The `sources` of an options object: a PNG's bytes by texture id.
pub(crate) fn option_sources(m: &crate::js::json::Map, place: &str) -> Result<Option<SurfaceSources>, SohError> {
    let Some(v) = m.get("sources").filter(|v| !matches!(v, Value::Undef | Value::Null)) else { return Ok(None) };
    let wrong = || SohError::new(format!("{place}.sources: must be PNG bytes by texture id"));
    let read = |k: String, v: &Value| if let Value::Bytes(b) = v { Ok((k, b.to_vec())) } else { Err(wrong()) };
    let all: Result<SurfaceSources, SohError> = match v {
        Value::Obj(all) => all.iter().filter(|(_, v)| !matches!(v, Value::Undef)).map(|(k, v)| read(k.to_string(), v)).collect(),
        Value::Map(all) => all.iter().map(|(k, v)| read(js_text(Some(k)), v)).collect(),
        _ => Err(wrong()),
    };
    all.map(Some)
}

#[derive(Clone)]
pub struct WriteFacesChange {
    pub at: FaceAt,
    pub slot: Option<u8>,
    pub uvs: Option<Vec<Vec2>>,
}

/// A texture's picture (pictureOf).
pub struct Picture<'a> {
    pub img: Image,
    pub from: PictureFrom,
    /// From a source, the picture before the texture's depth reduced it.
    pub raw: Option<Image>,
    /// The part of the whole source the picture is (all of it, for a whole one), when that is known.
    pub part: Option<Part>,
    /// Its source was read, but the piece isn't a part of it that can be found, so the stored pixels stand in (lostNote).
    pub lost: Option<bool>,
    /// Its source holds the piece in several places, so which part it is can't be told: the picture is the stored one, and no `raw`.
    pub several: Option<bool>,
    /// Of a texture painted in layers, for an edit that stores the picture: what to say of it as it came out (paint/reduce.ts).
    pub stored: Option<Box<dyn Fn(&Image) -> Stored + 'a>>,
}

named! {
    /// A texture's picture (pictureOf).
    pub enum PictureFrom {
        Source = "source",
        Stored = "stored",
    }
}

/// A texture painted in layers whose piece an edit stores: what to say of it once stored (Picture.stored).
pub struct StoredStack<'a> {
    pub t: SurfaceTexture,
    pub stored: Box<dyn Fn(&Image) -> Stored + 'a>,
}

#[derive(Clone)]
pub struct StoredStacksPlaces {
    pub slot: u8,
    pub rect: Option<[f64; 4]>,
}

#[derive(Clone)]
pub struct StoredStacksResult {
    pub notes: Vec<String>,
    pub shows: JsSet<String>,
}

#[derive(Clone)]
pub struct PlacedPlaces {
    pub slot: u8,
    pub rect: Option<[f64; 4]>,
}

/// The slot a face shows.
pub fn slot_of_face((m, f): FaceOf<'_>) -> Result<u8, SohError> {
    Ok(shown_slot(decode_face_attr(m.attr(f))?.tex_index))
}

/// The width over the height of the image face `f` shows in `d`, its slot's own or the library texture's (image_size_of).
pub fn image_aspect(d: &Arc<Design>, f: FaceOf<'_>) -> Result<f64, SohError> {
    Ok(aspect_of(&image_size_of(d, slot_of_face(f)?)?))
}

/// The parts the game holds (one per id, the last), in file order.
pub(crate) fn held_parts(d: &Design) -> impl Iterator<Item = &Arc<DesignPart>> {
    d.parts.iter().enumerate().filter(|(i, p)| d.parts.place_of(p.id) == Some(*i as u32)).map(|(_, p)| p)
}

pub(crate) type StateAndMesh<'a> = (Option<StateId>, &'a Arc<Mesh>);

/// A part's meshes, with their states for a state part; none for a path. None for a state part whose body doesn't decode
/// (whatever the decoder refused).
pub(crate) fn meshes_of(p: &DesignPart) -> Option<Vec<StateAndMesh<'_>>> {
    Some(match &p.body {
        PartBody::List { mesh, .. } | PartBody::Quad { mesh, .. } => vec![(None, mesh)],
        PartBody::State(_) => decode_state_meshes(p).ok().flatten()?.meshes.iter().map(|m| (Some(m.state), &m.mesh)).collect(),
        PartBody::Path(_) => vec![],
    })
}

/// The faces of the parts the game holds (one per id), by the slot they show, every state's of a state part. Refuses,
/// naming the parts and saying nothing changed, when a state part doesn't decode: its faces could be on any slot, so no
/// remap can be sure to reach them all.
pub fn faces_by_slot(d: &Arc<Design>, what: &str) -> Result<Vec<Vec<FaceAt>>, SohError> {
    let mut out: Vec<Vec<FaceAt>> = (0..PALETTE_SIZE).map(|_| vec![]).collect();
    let mut undecoded: Vec<String> = vec![];
    for p in held_parts(d) {
        let Some(meshes) = meshes_of(p) else {
            undecoded.push(p.id.to_string());
            continue;
        };
        for (state, m) in meshes {
            for face in 0..m.faces() {
                out[slot_of_face((m, face))? as usize].push(FaceAt { part: p.id, state, face, f: MeshFace { mesh: m.clone(), face } });
            }
        }
    }
    if !undecoded.is_empty() {
        let one = undecoded.len() == 1;
        return Err(SohError::new(format!(
            "{what}: the state meshes of {} {} don't decode, so the faces {} put on each slot can't be found and moved with it. Nothing was changed. Repair or remove {} first.",
            if one { "part" } else { "parts" },
            undecoded.join(", "),
            if one { "it" } else { "they" },
            if one { "that part" } else { "those parts" }
        )));
    }
    Ok(out)
}

/// How many faces show each slot, counting the parts the game holds (as faces_by_slot does: a part an id repeats is one
/// part), or None when a state part doesn't decode.
pub fn slot_use(d: &Arc<Design>) -> Result<Option<Vec<f64>>, SohError> {
    let mut n = vec![0.0; PALETTE_SIZE];
    for p in held_parts(d) {
        let Some(meshes) = meshes_of(p) else { return Ok(None) };
        for (_, m) in meshes {
            for f in 0..m.faces() {
                n[slot_of_face((m, f))? as usize] += 1.0;
            }
        }
    }
    Ok(Some(n))
}

/// What becomes of one face: its slot, its UVs.
pub(crate) type FaceEdit<'a> = (Option<u8>, Option<&'a [Vec2]>);

/// `m` with some faces' slots and UVs (f32, as the file stores them) set. The faces' hints stay. The same mesh when nothing
/// in it changes.
pub(crate) fn with_slots_and_uvs(m: &Arc<Mesh>, edits: &BTreeMap<u32, FaceEdit<'_>>) -> Result<Arc<Mesh>, SohError> {
    let mut c = Columns::of(m);
    let new = edits.iter().filter_map(|(f, e)| Some((*f, e.1?)));
    c.uv = m.uv.set(new.flat_map(|(f, uvs)| m.corners(f).zip(uvs.iter().map(|uv| uv.map(|x| f64::from(x as f32))))));
    let mut attrs: Vec<(u32, Vec<u8>)> = vec![];
    for (f, slot) in edits.iter().filter_map(|(f, e)| Some((*f, e.0?))) {
        let a = decode_face_attr(m.attr(f))?;
        if a.tex_index != Some(slot) {
            attrs.push((f, encode_face_attr(&FaceAttr { tex_index: Some(slot), ..a })));
        }
    }
    if !attrs.is_empty() {
        c.set_attrs(attrs.iter().map(|(f, a)| (*f, &a[..])));
    }
    Ok(c.finish(Some(m)))
}

/// One face to rewrite: its part, state and number, and its new slot and UVs, either of which may be left out.
pub(crate) type FaceWrite<'a> = (PartId, Option<StateId>, u32, Option<u8>, Option<&'a [Vec2]>);

/// The design with faces rewritten: each its new slot and UVs (either may be left out), every mesh written once.
pub fn write_faces(d: &Arc<Design>, changes: &[WriteFacesChange]) -> Result<Arc<Design>, SohError> {
    write_each(d, changes.iter().map(|c| (c.at.part, c.at.state, c.at.face, c.slot, c.uvs.as_deref())))
}

/// write_faces, for a caller that has no faces of the meshes at hand.
pub(crate) fn write_each<'a>(d: &Arc<Design>, changes: impl Iterator<Item = FaceWrite<'a>>) -> Result<Arc<Design>, SohError> {
    let mut meshes: JsMap<(PartId, Option<StateId>), BTreeMap<u32, FaceEdit>> = JsMap::new();
    for (part, state, face, slot, uvs) in changes {
        let was = meshes.get_or_set((part, state), BTreeMap::new).entry(face).or_default();
        *was = (slot.or(was.0), uvs.or(was.1));
    }
    let mut writes = vec![];
    for ((part, state), edits) in meshes.iter() {
        let there = d.parts.held(*part).and_then(|p| meshes_of(p)).and_then(|l| l.into_iter().find(|m| m.0 == *state));
        let Some((_, m)) = there else { return Err(SohError::arg(format!("part {part} has no such faces to write"))) };
        let faces = with_slots_and_uvs(m, edits)?;
        if !Arc::ptr_eq(&faces, m) {
            writes.push(MeshFaces { part: *part, state: *state, faces });
        }
    }
    if writes.is_empty() { Ok(d.clone()) } else { Ok(write_mesh_faces(d, &writes)?.design) }
}

/// The design with the color of Plain (build/fresh_look.rs) off those of these faces that have it: a texture was put on them, and is to show.
pub(crate) fn uncovered(d: &Arc<Design>, faces: impl Iterator<Item = (PartId, Option<StateId>, u32)>) -> Result<Arc<Design>, SohError> {
    let mut on: JsMap<(PartId, Option<StateId>), Vec<u32>> = JsMap::new();
    for (part, state, face) in faces {
        on.get_or_set((part, state), Vec::new).push(face);
    }
    let mut writes = vec![];
    for ((part, state), faces) in on.iter() {
        let Some((_, m)) = d.parts.held(*part).and_then(|p| meshes_of(p)).and_then(|l| l.into_iter().find(|m| m.0 == *state)) else { continue };
        let mut attrs: Vec<(u32, Vec<u8>)> = vec![];
        for f in faces {
            let a = decode_face_attr(m.attr(*f))?;
            if is_plain(&a) {
                attrs.push((*f, encode_face_attr(&FaceAttr { paint: None, ..a })));
            }
        }
        if !attrs.is_empty() {
            let mut c = Columns::of(m);
            c.set_attrs(attrs.iter().map(|(f, a)| (*f, &a[..])));
            writes.push(MeshFaces { part: *part, state: *state, faces: c.finish(Some(m)) });
        }
    }
    if writes.is_empty() { Ok(d.clone()) } else { Ok(write_mesh_faces(d, &writes)?.design) }
}

/// write_faces for faces that a texture is put on: those given a slot show it.
pub(crate) fn write_shown(d: &Arc<Design>, changes: &[WriteFacesChange]) -> Result<Arc<Design>, SohError> {
    uncovered(&write_faces(d, changes)?, changes.iter().filter(|c| c.slot.is_some()).map(|c| (c.at.part, c.at.state, c.at.face)))
}

/// A face's UVs inside rect [x, y, w, h] of a `sw` x `sh` image (v up from the bottom row).
pub fn in_rect(at: &FaceAt, r: &[f64; 4], sw: f64, sh: f64) -> bool {
    const E: f64 = 1e-4;
    let ([x, y, w, h], m) = (*r, &at.f.mesh);
    m.corners(at.f.face).all(|c| {
        let [u, v] = m.uv.at(c);
        let (px, py) = (u * sw, (1.0 - v) * sh);
        px >= x - E * sw && px <= x + w + E * sw && py >= y - E * sh && py <= y + h + E * sh
    })
}

/// Whether a slot holds an image.
pub fn has_image(s: &Slot) -> bool {
    s.image.as_ref().is_some_and(|i| !i.png.bytes.is_empty())
}

/// Whether texture `t`'s place is stale: its slot holds something the texture can't be. A library texture on a slot holding
/// an image, another library texture or slot 1 (the hull material); a texture with a source file, or painted in layers, on a
/// slot holding no image. A texture sourced from its slot stands for whatever the slot holds, so it never is.
pub fn place_is_stale(t: &SurfaceTexture, palette: &[Slot]) -> bool {
    let Some(place) = &t.place else { return false };
    let Some(s) = palette.get(place.slot as usize) else { return true };
    match &t.source {
        TextureSource::Library(id) => has_image(s) || s.tex_lib_id != *id || place.slot == 1,
        TextureSource::File { .. } | TextureSource::Stack(_) => !has_image(s),
        TextureSource::Slot(_) => false,
    }
}

/// The textures of `entry` placed on `slot`, without a copy.
pub(crate) fn placed_on(entry: &SurfaceEntry, slot: u16) -> impl Iterator<Item = &SurfaceTexture> {
    entry.textures.iter().filter(move |t| t.place.is_some_and(|p| p.slot == slot))
}

/// The textures of `entry` placed on `slot`.
pub fn textures_on(entry: &Arc<SurfaceEntry>, slot: u8) -> Vec<SurfaceTexture> {
    placed_on(entry, u16::from(slot)).cloned().collect()
}

fn rect_of(t: &SurfaceTexture) -> Option<[f64; 4]> {
    t.place.as_ref()?.rect.map(|r| r.map(f64::from))
}

/// The box texture `t`'s piece of a shared sheet is drawn in, gutters included (planner.rs piece_box), or None for one with
/// no piece.
pub fn gutter_box(entry: &Arc<SurfaceEntry>, t: &SurfaceTexture) -> Option<[f64; 4]> {
    let rect = rect_of(t)?;
    let sizes: Vec<Vec2> = placed_on(entry, t.place.as_ref()?.slot).filter_map(rect_of).map(|r| [r[2], r[3]]).collect();
    Some(piece_box(&rect, &sizes))
}

/// The part of a slot's image a rect names (clipped to it), or the whole image with none.
pub fn piece_of(whole: &Image, r: Option<&[f64; 4]>) -> Result<Image, SohError> {
    let Some([x, y, w, h]) = r else { return Ok(whole.clone()) };
    let mut out = Image::new(js_max(1.0, js_min(*w, f64::from(whole.width) - x)), js_max(1.0, js_min(*h, f64::from(whole.height) - y)), None)?;
    let (x, y, across, row) = (*x as usize, *y as usize, whole.width as usize, out.width as usize * 4);
    for (k, to) in out.data.chunks_exact_mut(row).enumerate() {
        // Past the image's end nothing is copied.
        let at = ((y + k) * across + x) * 4;
        let from = whole.data.get(at.min(whole.data.len())..(at + row).min(whole.data.len())).unwrap_or(&[]);
        to[..from.len()].copy_from_slice(from);
    }
    Ok(out)
}

/// A texture's id as the maps here are keyed by it.
fn id_of(t: &SurfaceTexture) -> String {
    t.id.to_string()
}

/// What to say of each of `stacks` now that design `d` holds them at `places`, and the ids of those whose change shows.
pub fn stored_stacks(d: &Arc<Design>, stacks: &[StoredStack], places: &JsMap<String, Option<StoredStacksPlaces>>) -> Result<StoredStacksResult, SohError> {
    let mut images: HashMap<u16, Image> = HashMap::new();
    let mut out = StoredStacksResult { notes: vec![], shows: JsSet::new() };
    for StoredStack { t, stored } in stacks {
        // A place taken away leaves the texture's own.
        let given = places.get(&id_of(t)).and_then(Option::as_ref).map(|p| (u16::from(p.slot), p.rect));
        let Some((slot, rect)) = given.or_else(|| t.place.map(|p| (p.slot, rect_of(t)))) else { continue };
        let Some(png) = d.head.header.slots.get(slot as usize).filter(|s| has_image(s)).and_then(|s| s.image.as_ref()) else { continue };
        let whole = match images.entry(slot) {
            Entry::Occupied(e) => e.into_mut(),
            Entry::Vacant(e) => e.insert(Image::from_png(&png.png.bytes)?),
        };
        let r = stored(&piece_of(whole, rect.as_ref())?);
        out.notes.extend(r.notes);
        if r.shows {
            out.shows.add(id_of(t));
        }
    }
    Ok(out)
}

/// The end of a note on colors reduced to share a sheet by textures `ids`: that it can't be seen, on those it can't be seen
/// on.
pub fn unseen_on(ids: &[String], shows: &JsSet<String>, name: &mut dyn FnMut(&str) -> String) -> String {
    let left: Vec<&String> = ids.iter().filter(|id| !shows.has(id)).collect();
    let Some((last, others)) = left.split_last() else { return ".".to_owned() };
    if left.len() == ids.len() {
        return "; the change doesn't show.".to_owned();
    }
    let others: Vec<String> = others.iter().map(|id| name(id)).collect();
    let last = name(last);
    format!("; the change doesn't show on {}.", if others.is_empty() { last } else { format!("{} and {last}", others.join(", ")) })
}

/// The note for textures whose source was read but doesn't hold the piece stored (Picture.lost).
pub fn lost_note(names: &[String]) -> String {
    match names {
        [one] => format!("Drydock couldn't find {one} in its source file, so it used the image stored in the design. If you changed that file, use Replace image to bring in the new picture."),
        _ => {
            let (last, others) = names.split_last().map_or(("", &[][..]), |(l, o)| (l.as_str(), o));
            format!("Drydock couldn't find {} and {last} in their source files, so it used the images stored in the design. If you changed those files, use Replace image to bring in the new pictures.", others.join(", "))
        }
    }
}

fn picture(img: Image, from: PictureFrom) -> Picture<'static> {
    Picture { img, from, raw: None, part: None, lost: None, several: None, stored: None }
}

/// A texture's picture: what its place shows, so UVs measured on the place fit it. That is its source PNG as it is stored
/// (the texture's depth and dither, at most 2048 px: stored_image), when its file is an unsaved image of the list
/// (`entry.unsaved`, by file, read before the host's, which may be an older file of that name) or a source the host read;
/// else its region of the stored image (its rect on a sheet, or the slot's whole image). `from` says which. A piece Pack
/// cropped is that part of its source, never all of it (source_crop.rs). None for a library texture, slot 1's hull material,
/// or one with no place and no source. From a source, `raw` is it before the texture's depth reduced it. A texture painted in
/// layers answers as one with a source: its layers drawn (stack_image; from design `d` where a face-set mask or a gradient
/// lies by the faces) and reduced as a commit does it (paint/reduce.rs), or its region of the stored image when they can't
/// be. `stored` then says what was lost or moved, of the picture as the edit stored it: a sheet's pieces may be reduced
/// together after this.
pub fn picture_of(t: &SurfaceTexture, palette: &[Slot], sources: &SurfaceSources, entry: &Arc<SurfaceEntry>, d: &Arc<Design>) -> Result<Option<Picture<'static>>, SohError> {
    if let TextureSource::Stack(stack) = &t.source {
        if let Some(raw) = stack_image(entry, &stack.to_string(), &StackImageO { design: Some(d.clone()), ..StackImageO::default() })? {
            let r = reduce_stack(entry, t, palette, &raw, &ReduceStackO::default())?;
            return Ok(Some(Picture { raw: Some(raw), stored: Some(r.stored), ..picture(r.img, PictureFrom::Source) }));
        }
    }
    let kept = match &t.source {
        TextureSource::File { file, .. } => entry.unsaved.as_ref().and_then(|u| u.get(file)).map(|text| from_base64(text)),
        _ => None,
    };
    let read = if matches!(t.source, TextureSource::File { .. }) { sources.get(&id_of(t)) } else { None };
    // On no slot, and its file not read: the copy that was kept of the stored image when it lost its place (make_room.rs).
    let spare = match &t.source {
        TextureSource::File { original: Some(copy), .. } if t.place.is_none() && kept.is_none() && read.is_none() => entry.unsaved.as_ref().and_then(|u| u.get(copy)).map(|text| from_base64(text)),
        _ => None,
    };
    if let Some(src) = kept.as_ref().or(read).or(spare.as_ref()) {
        let [w, h] = png_size(src)?;
        // `raw`: the source as it is (at most 2048 px), before the texture's depth reduces it: what a new source keeps.
        let raw = if w > 2048.0 || h > 2048.0 { Image::from_png(&resize_to_limit(src, None)?.png)? } else { Image::from_png(src)? };
        let img = stored_image(&raw, t.depth, t.dither)?;
        let whole = |img, raw: Image| Picture { part: Some(whole_part(raw.width, raw.height)), raw: Some(raw), ..picture(img, PictureFrom::Source) };
        let sheet = t.place.as_ref().and_then(|p| palette.get(p.slot as usize)).filter(|s| has_image(s)).and_then(|s| s.image.as_ref());
        let Some(sheet) = sheet else { return Ok(Some(whole(img, raw))) };
        let r = rect_of(t);
        let [pw, ph] = r.map_or_else(|| png_size(&sheet.png.bytes), |r| Ok([r[2], r[3]]))?;
        let rect = match recorded_part(t, pw as u32, ph as u32) {
            Some(known) => part_at(&known, raw.width, raw.height),
            None if r.is_none() || (f64::from(raw.width) == pw && f64::from(raw.height) == ph) => return Ok(Some(whole(img, raw))),
            None => {
                let stored = piece_of(&Image::from_png(&sheet.png.bytes)?, r.as_ref())?;
                match find_piece(&img, &stored)? {
                    None => return Ok(Some(Picture { lost: Some(true), ..picture(stored, PictureFrom::Stored) })),
                    Some(Found::Several) => return Ok(Some(Picture { several: Some(true), ..picture(stored, PictureFrom::Source) })),
                    Some(Found::F644(rect)) => rect,
                }
            }
        };
        let part = Part { size: [f64::from(raw.width), f64::from(raw.height)], rect };
        return Ok(Some(Picture { raw: Some(cut(&raw, &rect)?), part: Some(part), ..picture(cut(&img, &rect)?, PictureFrom::Source) }));
    }
    let own = if let TextureSource::Slot(s) = t.source { Some(s) } else { None };
    let Some(slot) = t.place.as_ref().map(|p| p.slot).or(own) else { return Ok(None) };
    let Some(sheet) = palette.get(slot as usize).filter(|s| has_image(s)).and_then(|s| s.image.as_ref()) else { return Ok(None) };
    let r = rect_of(t);
    let img = piece_of(&Image::from_png(&sheet.png.bytes)?, r.as_ref())?;
    // With no source read, the list still says which part a piece is; a slot of its own holds the whole picture.
    let part = recorded_part(t, img.width, img.height).or_else(|| r.is_none().then(|| whole_part(img.width, img.height)));
    Ok(Some(Picture { part, ..picture(img, PictureFrom::Stored) }))
}

/// The one rule for "the same face in another state" (provisional pending the owner): face `b` of another state of a part of
/// type `part_type` is face `a` there when it has the same index (the caller's pairing), the same triangle count and the same
/// slot; never on a turret, whose other states are its fire and reload frames. Positions are not compared: a door's leaves
/// move between its states.
pub fn same_state_face(part_type: u8, a: FaceOf<'_>, b: FaceOf<'_>) -> Result<bool, SohError> {
    Ok(part_type != TURRET && a.0.tris(a.1).len() == b.0.tris(b.1).len() && slot_of_face(a)? == slot_of_face(b)?)
}

/// The ids of the turrets among `d`'s held parts.
pub fn turret_ids(d: &Arc<Design>) -> JsSet<u32> {
    held_parts(d).filter(|p| p.ty == TURRET).map(|p| u32::from(p.id.0)).collect()
}

/// The companion with `entry` as its texture list.
pub fn with_entry(c: &Arc<Companion>, entry: &Arc<SurfaceEntry>) -> Arc<Companion> {
    Arc::new(Companion { surface: Some(entry.clone()), ..(**c).clone() })
}

/// `entry` with each texture `places` names put there (None: no place), and those `added` appended (none when left out).
pub fn placed(entry: &Arc<SurfaceEntry>, places: &JsMap<String, Option<PlacedPlaces>>, added: Option<&[SurfaceTexture]>) -> Arc<SurfaceEntry> {
    let put = |t: &SurfaceTexture| match places.get(&id_of(t)) {
        None => t.clone(),
        Some(p) => {
            let place = p.as_ref().map(|p| TexturePlace { slot: p.slot.into(), rect: p.rect.map(|r| r.map(|v| v as u16)) });
            SurfaceTexture { place, pictures: pictures_moved(t, place), ..t.clone() }
        }
    };
    let textures = entry.textures.iter().chain(added.unwrap_or(&[])).map(put).collect();
    Arc::new(SurfaceEntry { textures: Arc::new(textures), ..(**entry).clone() })
}
