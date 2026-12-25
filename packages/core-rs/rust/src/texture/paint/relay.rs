// SPDX-License-Identifier: MIT
//! Paint that stays on its faces when their UVs are laid again: every edit that keeps a texture's look (look.rs
//! transfer_look) moves each raster layer and each painted mask of a stack on its own, in the same step, and then draws the
//! sheet from them. Only the islands' own texels are carried, and their padding is made anew from them, so paint laid again
//! and again isn't blurred by what lies round it. A fill and a face-set mask have no texels to move: they lie by the faces.
//! Faces given a new sheet (unwrap for painting, islands with no room on their picture) take their layers to a new stack
//! there. Copied, never lit.

use crate::companion::shape_mask::{MaskBy, MaskHow, MaskRule, ShapeMask, MAX_RULES};
use crate::companion::surface_paint::{files_named, new_layer_file, pixels_at, stack_at, with_stack};
use crate::companion::surface_sheets::{PxRect, Recipe};
use crate::companion::surface_uv::mark_of;
use crate::companion::{Blend, FaceOwn, LayerKind, LayerMask, MeshRef, PaintLayer, PaintStack, Raster, Rec, SurfaceEntry, SurfaceTexture, Text, TextureSource};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::js::jsnum::{js_max, to_fixed, to_js_string};
use crate::js::map::JsSet;
use crate::planned::Makers;
use crate::texture::atlas::ATLAS_PADDING_PX;
use crate::texture::atlas_sheet::{bake_sheet, LookSource, SheetIsland, SheetIslandFace, WriteSheetResult};
use crate::texture::image::Image;
use crate::texture::look::{check_reach, texels_in, transfer_look, FaceUvs, TransferLookO};
use crate::texture::paint::stack::smooth;
use crate::texture::pack_islands::tris_len;
use crate::texture::paint::commit::{after_drawing, draw_sheet, planned_share, DrawSheetO};
use crate::texture::paint::flatten::{pixel_trouble, rasters_of, reads_faces, stack_image, stack_trouble, StackImageO};
use crate::texture::paint::fresh::next_stack_id;
use crate::texture::paint::raster::{clear_raster, image_of, raster_of};
use crate::texture::paint::stamp::stack_stamp;
use crate::texture::sheets::draw::draw_recipe;
use crate::texture::surface_state::SurfaceSources;
use crate::vec3::Vec2;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

fn is_clear(r: &Raster) -> bool {
    r.tiles.iter().all(Option::is_none)
}

/// The id of the stack a texture is painted in; what isn't painted in layers is a fault of the caller.
fn stack_id(t: &SurfaceTexture) -> Result<&Text, SohError> {
    if let TextureSource::Stack(id) = &t.source { Ok(id) } else { Err(SohError::arg("a texture that isn't painted in layers has no stack")) }
}

/// The pixels of a file the stack's check found.
fn pixels(entry: &Arc<SurfaceEntry>, file: &Text) -> Result<Arc<Raster>, SohError> {
    pixels_at(entry, file).ok_or_else(|| SohError::arg("a layer whose pixels aren't loaded"))
}

/// The stack of texture `t`, every layer of which can be moved, or a refusal: UVs laid again under paint that can't
/// follow them would leave it on the wrong faces.
pub fn movable_stack(entry: &Arc<SurfaceEntry>, t: &SurfaceTexture, what: &str) -> Result<Arc<PaintStack>, SohError> {
    let id = stack_id(t)?;
    let s = stack_at(entry, id);
    let why = stack_trouble(entry, &id.to_string()).or_else(|| s.as_ref().and_then(|s| pixel_trouble(entry, s, None)));
    match (why, s) {
        (None, Some(s)) => Ok(s),
        (why, _) => Err(SohError::new(format!("{what}: {} is painted in layers, and they can't follow its UVs, as {}. Nothing was changed.", t.name, why.unwrap_or_default()))),
    }
}

/// `entry` with the recipe layers of texture `t`'s stack made image layers of what they draw: a recipe lies by its box on the sheet, not
/// by the faces, so it moves with them only as pixels. With `moved` (the islands laid again on the same picture, their UVs on it), only
/// the texts and displays whose box meets a moved island's texels, before or after, are made images; the others stay, still editable, and
/// so do trim strips, which lie along the faces' UVs. Without it (a picture of another size, or another sheet) every one, strips too,
/// whose layout says their sheet's size. The notes name the layers that can't be edited any more. A hidden one that can't be drawn
/// stays as it is. Call only when movable_stack passed.
fn baked_recipes(entry: &Arc<SurfaceEntry>, t: &SurfaceTexture, moved: Option<&[FaceUvs]>) -> Result<(Arc<SurfaceEntry>, Vec<String>), SohError> {
    let id = stack_id(t)?;
    let Some(s) = stack_at(entry, id).filter(|s| s.layers.iter().any(|l| l.recipe.is_some())) else { return Ok((entry.clone(), vec![])) };
    let [w, h] = s.size.map(usize::from);
    let hit = moved.map(|moved| {
        let uvs = moved.iter().flat_map(|m| m.before.iter().chain(&m.after));
        let tris: Vec<Tri> = uvs.flat_map(|uv| uv.chunks_exact(3).map(|t| [t[0], t[1], t[2]])).collect();
        texels_in(&tris, w as f64, h as f64)
    });
    // The box grown by the rings transfer_look grows each island by, which lie under it too.
    let meets = |r: PxRect| {
        let Some(hit) = &hit else { return true };
        let g = ATLAS_PADDING_PX as usize;
        let [x, y, bw, bh] = r.map(usize::from);
        (y.saturating_sub(g)..h.min(y + bh + g)).any(|y| hit[y * w + x.saturating_sub(g)..y * w + w.min(x + bw + g)].iter().any(|on| *on != 0))
    };
    let mut taken: JsSet<String> = files_named(entry).iter().map(Text::to_string).collect();
    let mut new_pixels: Rec<Arc<Raster>> = Rec::new();
    let mut notes = vec![];
    let mut layers = vec![];
    for l in &s.layers {
        let mut next = l.clone();
        if l.recipe.as_ref().is_some_and(|r| r.rect().map_or(moved.is_none(), meets)) {
            match draw_recipe(entry, &s, l) {
                Ok(Some(picture)) => {
                    let file = new_layer_file(&mut taken, &t.name);
                    new_pixels.insert(file.clone(), raster_of(&picture, None));
                    let what = match l.kind {
                        LayerKind::Text => "text",
                        LayerKind::Screen => "display",
                        _ => "trim sheet",
                    };
                    notes.push(format!("{} was a {what}, and is a picture now, so it moved with its faces: its {what} can't be edited any more.", l.name));
                    next = PaintLayer { kind: LayerKind::Image, recipe: None, file: Some(file), ..next };
                }
                _ if !l.visible => {}
                Ok(None) => return Err(SohError::new(format!("The font of {} isn't there, so it can't move with its faces. Nothing was changed.", l.name))),
                Err(e) => return Err(e),
            }
        }
        layers.push(next);
    }
    Ok((with_stack(entry, id, &Arc::new(PaintStack { layers, ..(*s).clone() }), Some(&new_pixels)), notes))
}

/// Box `r` moved inside a sheet of `size` px, and cut only as far as it needs.
fn box_inside(r: PxRect, size: [u16; 2]) -> PxRect {
    let (w, h) = (r[2].min(size[0]), r[3].min(size[1]));
    [r[0].min(size[0] - w), r[1].min(size[1] - h), w, h]
}

/// Every raster of `s` (its layers' and painted masks') through `f`, by file; a raster with nothing on it is only resized.
pub fn each_raster(entry: &Arc<SurfaceEntry>, s: &PaintStack, size: &Vec2, f: &mut dyn FnMut(&Image) -> Result<Image, SohError>) -> Result<Rec<Arc<Raster>>, SohError> {
    let files: JsSet<String> = s.layers.iter().flat_map(rasters_of).collect();
    let [w, h] = size.map(|v| v as u32);
    let mut out = Rec::new();
    for file in files.iter() {
        let file = Text::from(file.as_str());
        let r = pixels(entry, &file)?;
        let new = match is_clear(&r) {
            true if r.w == w && r.h == h => r,
            true => clear_raster(w, h),
            false => raster_of(&f(&image_of(&r)?)?, Some(&r)),
        };
        out.insert(file, new);
    }
    Ok(out)
}

pub struct KeepStackLookO<'a> {
    pub size_px: Option<Vec2>,
    /// transfer_look's options for a picture of a size: the texels no ring writes over, and whether past an edge comes back in.
    pub keep_on: Box<dyn Fn(&KeepStackLookOImg) -> KeepStackLookOKeepOn + 'a>,
}

#[derive(Clone)]
pub struct KeepStackLookOImg {
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Default)]
pub struct KeepStackLookOKeepOn {
    pub keep: Option<Vec<u8>>,
    pub wrap: Option<bool>,
}

#[derive(Clone)]
pub struct KeepStackLookResult {
    pub design: Arc<Design>,
    pub entry: Arc<SurfaceEntry>,
    pub notes: Vec<String>,
    pub lost_pct: f64,
}

/// A stack's picture on a design, for a stack that can be drawn.
fn picture(entry: &Arc<SurfaceEntry>, id: &Text, d: Option<&Arc<Design>>) -> Result<Image, SohError> {
    stack_image(entry, &id.to_string(), &StackImageO { tiles: None, design: d.cloned() })?.ok_or_else(|| SohError::arg("a stack with no picture"))
}

/// keep_look for a texture painted in layers: each raster laid again from the islands' UVs before to after (`moved`, on the
/// texture's own picture), resampled to `size_px` first when given, and the sheet drawn from them. `d` already has the new
/// UVs. Answers the design, the list and the notes.
pub fn keep_stack_look(d: &Arc<Design>, entry: &Arc<SurfaceEntry>, t: &SurfaceTexture, moved: &[FaceUvs], sources: &SurfaceSources, what: &str, o: &KeepStackLookO<'_>) -> Result<KeepStackLookResult, SohError> {
    let s0 = movable_stack(entry, t, what)?;
    let id = stack_id(t)?;
    let was = s0.size.map(f64::from);
    let size = o.size_px.unwrap_or(was);
    let same = size == was;
    // What the sheet was drawn from, when it is up to date: its texels off the moved islands then stay as they are stored.
    let up_to_date = same && !reads_faces(&s0) && s0.committed.as_ref().is_some_and(|c| *c == *stack_stamp(entry, &id.to_string()));
    let prior = if up_to_date { stack_image(entry, &id.to_string(), &StackImageO::default())? } else { None };
    // At the same size, only the recipes the moved islands meet become pictures; resampled, every one does.
    let (entry, baked) = baked_recipes(entry, t, same.then_some(moved))?;
    let entry = &entry;
    let s = movable_stack(entry, t, what)?;
    let mut lost_pct = 0.0;
    let on = (o.keep_on)(&KeepStackLookOImg { width: size[0], height: size[1] });
    if on.wrap == Some(true) {
        check_reach(moved, size[0], size[1], &t.name.to_string(), what)?;
    }
    let pixels = each_raster(entry, &s, &size, &mut |img| {
        let scaled = if same { None } else { Some(smooth(img, size[0], size[1])?) };
        let r = transfer_look(scaled.as_ref().unwrap_or(img), t.repeats, moved, TransferLookO { into: None, keep: on.keep.as_deref(), wrap: on.wrap == Some(true) });
        lost_pct = js_max(lost_pct, r.lost_pct);
        Ok(r.image)
    })?;
    let to = size.map(|v| v as u16);
    // A hidden text or display whose font isn't there is a recipe still; past the sheet's edge its box couldn't be read again.
    let inside = |l: &PaintLayer| {
        let Some((r, b)) = l.recipe.as_ref().and_then(|r| Some((r, r.rect()?))) else { return l.clone() };
        PaintLayer { recipe: Some(r.at_rect(box_inside(b, to))), ..l.clone() }
    };
    let next = with_stack(entry, id, &Arc::new(PaintStack { size: to, layers: s.layers.iter().map(inside).collect(), ..(*s).clone() }), Some(&pixels));
    let drew = draw_sheet(d, &next, t, &picture(&next, id, Some(d))?, &DrawSheetO { what, sources: Some(sources), prior, ..DrawSheetO::default() })?;
    let entry = after_drawing(&next, &t.id, &drew)?;
    let mut notes = drew.notes;
    if !same {
        notes.push(format!("Every layer of {} was resampled to {} x {} px.", t.name, to_js_string(size[0]), to_js_string(size[1])));
    }
    notes.push(format!("The layers of {} were laid again to the new UVs, each on its own, so its faces look as they did.", t.name));
    notes.extend(baked);
    if lost_pct > 0.0 {
        notes.push(format!("{}% of {}'s area lost detail: its pixels per foot fell by over 10% there.", to_fixed(lost_pct, 1), t.name));
    }
    Ok(KeepStackLookResult { design: drew.design, entry, notes, lost_pct })
}

fn key_of(f: &SheetIslandFace) -> Option<&Text> {
    f.src.as_ref().map(|s| &s.key)
}

/// Refuses islands whose look comes from a texture whose layers can't be moved.
pub fn check_movable(entry: &Arc<SurfaceEntry>, islands: &[SheetIsland], what: &str) -> Result<(), SohError> {
    let keys: JsSet<&Text> = islands.iter().flat_map(|i| &i.faces).filter_map(key_of).collect();
    for key in keys.iter() {
        if let Some(t) = entry.textures.iter().find(|x| x.id == **key && matches!(x.source, TextureSource::Stack(_))) {
            movable_stack(entry, t, what)?;
        }
    }
    Ok(())
}

#[derive(Clone)]
pub struct LayeredSheetResult {
    pub design: Arc<Design>,
    pub entry: Arc<SurfaceEntry>,
    pub notes: Vec<String>,
}

type Tri = [Vec2; 3];

/// The sheet baked with the faces `pick` gives a source (Some(None): gray), the others (None) left out.
fn bake(size: &Vec2, islands: &[SheetIsland], uvs: &[Vec<Tri>], pick: impl Fn(&SheetIslandFace) -> Option<Option<Arc<LookSource>>>) -> Result<Image, SohError> {
    let (mut some, mut at) = (vec![], vec![]);
    for (isl, uvs) in islands.iter().zip(uvs) {
        let (mut faces, mut of, mut from) = (vec![], vec![], 0);
        for f in &isl.faces {
            let n = tris_len(&f.at);
            if let Some(src) = pick(f) {
                faces.push(SheetIslandFace { src, ..f.clone() });
                of.extend_from_slice(&uvs[from..from + n]);
            }
            from += n;
        }
        if !faces.is_empty() {
            some.push(SheetIsland { faces, shape: vec![], id: String::new(), ..*isl });
            at.push(of);
        }
    }
    bake_sheet(size, &some, &at)
}

/// A sheet write_sheet has just made (`w`) turned into a stack when faces on it came from textures painted in layers:
/// each of those layers baked on its own onto the sheet (`islands` at `uvs`, as bake_sheet takes them), above one image
/// layer of every other face's look. `was` is the list before. Two textures' layers never mix: each covers its own
/// faces only, and a fill with no mask takes a mask of them. None when no face came from layers.
pub fn layered_sheet(w: &WriteSheetResult, was: &Arc<SurfaceEntry>, islands: &[SheetIsland], uvs: &[Vec<[Vec2; 3]>], size: &Vec2, what: &str) -> Result<Option<LayeredSheetResult>, SohError> {
    let keys: JsSet<Option<&Text>> = islands.iter().flat_map(|i| &i.faces).map(key_of).collect();
    let from: Vec<&SurfaceTexture> = was.textures.iter().filter(|t| matches!(t.source, TextureSource::Stack(_)) && keys.has(&Some(&t.id))).collect();
    if from.is_empty() {
        return Ok(None);
    }
    let layered = |k: Option<&Text>| k.is_some_and(|k| from.iter().any(|t| t.id == *k));
    let others = keys.iter().any(|k| !layered(*k));
    let mixed = from.len() > 1 || others;
    let Some(sheet) = w.entry.textures.iter().find(|t| t.place.as_ref().is_some_and(|p| p.slot == u16::from(w.slot))) else { return Err(SohError::arg("a sheet that isn't on the list")) };
    // An image with the texels of the faces that aren't of texture `key` cleared: a ring grown round its own never lies on them.
    let own_only = |img: &mut Image, key: &Text| {
        if !mixed {
            return;
        }
        let mut tris: Vec<Tri> = vec![];
        for (isl, uvs) in islands.iter().zip(uvs) {
            let mut from = 0;
            for f in &isl.faces {
                let n = tris_len(&f.at);
                if key_of(f) != Some(key) {
                    tris.extend_from_slice(&uvs[from..from + n]);
                }
                from += n;
            }
        }
        let on = texels_in(&tris, f64::from(img.width), f64::from(img.height));
        img.data.as_chunks_mut::<4>().0.iter_mut().zip(on).filter(|(_, on)| *on != 0).for_each(|(px, _)| *px = [0; 4]);
    };
    let mut taken: JsSet<String> = files_named(was).iter().chain(files_named(&w.entry).iter()).map(Text::to_string).collect();
    let mut new_pixels: Rec<Arc<Raster>> = Rec::new();
    let mut keep = |r: Arc<Raster>| {
        let file = new_layer_file(&mut taken, &sheet.name);
        new_pixels.insert(file.clone(), r);
        file
    };
    let mut layers: Vec<PaintLayer> = vec![];
    if others {
        let img = bake(size, islands, uvs, |f| (!layered(key_of(f))).then(|| f.src.clone()))?;
        let file = Some(keep(raster_of(&img, None)));
        layers.push(PaintLayer { id: Text::from(""), name: Text::from("Picture"), kind: LayerKind::Image, visible: true, opacity: 1.0, blend: Blend::Normal, mask: None, file, sha256: None, fill: None, recipe: None, extra: None });
    }
    let mut baked_notes = vec![];
    for t in &from {
        movable_stack(was, t, what)?;
        let (was, baked) = baked_recipes(was, t, None)?;
        let was = &was;
        baked_notes.extend(baked);
        let s = movable_stack(was, t, what)?;
        let mut pictures: Vec<(Text, Text)> = vec![];
        for p in s.layers.iter().flat_map(|l| l.recipe.iter().flat_map(Recipe::pictures)) {
            // A file is one stack's: the strips of this one take copies.
            if pictures.iter().all(|(had, _)| *had != p.file) {
                pictures.push((p.file.clone(), keep(pixels(was, &p.file)?)));
            }
        }
        let mut raster = |file: &Text| -> Result<Text, SohError> {
            let r = pixels(was, file)?;
            if is_clear(&r) {
                return Ok(keep(clear_raster(size[0] as u32, size[1] as u32)));
            }
            let src = Arc::new(LookSource { key: t.id.clone(), img: image_of(&r)?, repeats: t.repeats });
            let mut img = bake(size, islands, uvs, |f| (key_of(f) == Some(&t.id)).then(|| Some(src.clone())))?;
            own_only(&mut img, &t.id);
            Ok(keep(raster_of(&img, None)))
        };
        let faces = || -> Vec<FaceOwn> {
            let mine = islands.iter().flat_map(|isl| &isl.faces).filter(|f| key_of(f) == Some(&t.id));
            // A sliver the file can't name is left out: it has no area for the layer to show on.
            mine.filter_map(|f| mark_of(MeshRef { part: f.at.part, state: f.at.state }, (&f.at.f.mesh, f.at.f.face))).collect()
        };
        for l in &s.layers {
            let file = l.file.as_ref().map(&mut raster).transpose()?;
            let mask = match &l.mask {
                Some(LayerMask::File { file, .. }) => Some(LayerMask::File { file: raster(file)?, sha256: None }),
                // On a sheet with others, a fill's mask by shape would find their edges too: it is held to its own faces.
                Some(LayerMask::Shape(m)) if mixed && l.kind == LayerKind::Fill => Some(LayerMask::Shape(held_to(m, faces()))),
                Some(m) => Some(m.clone()),
                None if mixed && l.kind == LayerKind::Fill => Some(LayerMask::Faces(faces())),
                None => None,
            };
            let recipe = l.recipe.clone().map(|mut r| {
                if let Recipe::Strips(strips) = &mut r {
                    for p in strips.strips.iter_mut().filter_map(|s| s.picture.as_mut()) {
                        if let Some((_, new)) = pictures.iter().find(|(had, _)| *had == p.file) {
                            (p.file, p.sha256) = (new.clone(), None);
                        }
                    }
                }
                // One whose picture couldn't be drawn (baked_recipes) has the box of its old sheet.
                if let Some(b) = r.rect() {
                    r = r.at_rect(box_inside(b, size.map(|v| v as u16)));
                }
                r
            });
            layers.push(PaintLayer { file, sha256: None, mask, recipe, ..l.clone() });
        }
    }
    if mixed {
        layers.iter_mut().enumerate().for_each(|(i, l)| l.id = Text::from(format!("layer-{}", i + 1)));
    }
    // The flat picture write_sheet kept as the source goes: the layers are the source now.
    let mut unsaved = w.entry.unsaved.as_deref().cloned().unwrap_or_default();
    if let TextureSource::File { file, .. } = &sheet.source {
        unsaved.remove(file);
    }
    let id = Text::from(next_stack_id(&w.entry));
    let mut textures = (*w.entry.textures).clone();
    textures.iter_mut().filter(|t| t.id == sheet.id).for_each(|t| t.source = TextureSource::Stack(id.clone()));
    let entry = Arc::new(SurfaceEntry { textures: Arc::new(textures), unsaved: (!unsaved.is_empty()).then(|| Arc::new(unsaved)), ..(*w.entry).clone() });
    let png = w.design.head.header.slots[usize::from(w.slot)].image.as_ref().map(|i| &i.png.bytes[..]);
    let stack = PaintStack { size: size.map(|v| v as u16), layers, committed: None, planned_bytes: planned_share(&w.design, png)?, as_read: None, extra: None };
    let next = with_stack(&entry, &id, &Arc::new(stack), Some(&new_pixels));
    let Some(t) = next.textures.iter().find(|x| x.id == sheet.id) else { return Err(SohError::arg("a sheet that isn't on the list")) };
    let drew = draw_sheet(&w.design, &next, t, &picture(&next, &id, Some(&w.design))?, &DrawSheetO { what, fresh: true, ..DrawSheetO::default() })?;
    let names = from.iter().map(|x| x.name.to_string()).collect::<Vec<_>>().join(", ");
    let whose = if from.len() == 1 { format!("{names}'s") } else { format!("those of {names}") };
    let entry = after_drawing(&next, &t.id, &drew)?;
    let mut notes = drew.notes;
    notes.extend(baked_notes);
    notes.push(format!("{} is painted in layers: {whose} came along{}. The layers {names} had stay on the texture list.", t.name, if mixed { ", each on its own faces" } else { "" }));
    Ok(Some(LayeredSheetResult { design: drew.design, entry, notes }))
}

/// A mask by shape that shows on `faces` alone. One that names faces of its own already has its one rule by faces, and stays as
/// it is: only one with 'either' after that rule, or 'not' before it, could show on the other textures of the sheet.
fn held_to(m: &ShapeMask, faces: Vec<FaceOwn>) -> ShapeMask {
    if m.faces.is_some() || m.rules.len() >= MAX_RULES || faces.is_empty() {
        return m.clone();
    }
    let mut rules = m.rules.clone();
    rules.push(MaskRule { how: MaskHow::Both, by: MaskBy::Faces });
    ShapeMask { rules, faces: Some(faces), ..m.clone() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::companion::{Companion, Depth, LayerColor, LayerFill, TexturePlace};
    use crate::format::geometry::{encode_face_attr, FaceAttr};
    use crate::format::header::Stored;
    use crate::format::parts::PartBody;
    use crate::js::json::Map;
    use crate::mesh::MeshBuilder;
    use crate::model::edit::{run, Budget, Cx, Edit, State};
    use crate::model::op_table::Side;
    use crate::model::testing::{design, plain};
    use crate::texture::image::PngOptions;
    use crate::texture::slots::with_slots;
    use crate::wire::Value;

    #[test]
    fn the_mask_a_relaid_fill_gets_names_only_faces_the_file_can_hold() {
        // A square and a sliver along its edge on the painted sheet of slot 2, and a square on the picture of slot 3.
        let mut b = MeshBuilder::new(5, 3);
        let mut face = |slot: u8, corners: &[[f64; 2]]| {
            corners.iter().for_each(|[x, y]| b.corner([*x, *y, 0.0], [0.0, 0.0, 1.0], [x % 3.0 / 2.0, y / 2.0], &[0]));
            b.face(corners.len() as u8 / 3, &encode_face_attr(&FaceAttr { tex_index: Some(slot), ..FaceAttr::default() }), &[], None);
        };
        face(2, &[[0.0, 0.0], [0.0, 2.0], [2.0, 2.0], [2.0, 2.0], [2.0, 0.0], [0.0, 0.0]]);
        face(2, &[[0.0, 0.0], [-4e-5, 2.0], [0.0, 2.0]]);
        face(3, &[[3.0, 0.0], [3.0, 2.0], [5.0, 2.0], [5.0, 2.0], [5.0, 0.0], [3.0, 0.0]]);
        let part = plain(1, crate::format::part_types::MESH, 0x11, PartBody::List { mesh: b.finish(None), suffix: [].into() });
        let mut picture = Image::new(64.0, 64.0, None).unwrap();
        picture.data.as_chunks_mut::<4>().0.iter_mut().enumerate().for_each(|(i, px)| *px = [i as u8, 90, 30, 255]);
        let png = picture.to_png(&PngOptions::default()).unwrap();
        let d = with_slots(&design(vec![Arc::new(part)]), |s| [2, 3].into_iter().for_each(|i: usize| s[i].image = Some(Stored::new(&png)))).unwrap();
        let layer = PaintLayer {
            id: Text::from("layer-1"), name: Text::from("Fill"), kind: LayerKind::Fill, visible: true, opacity: 1.0, blend: Blend::Normal, mask: None,
            file: None, sha256: None, fill: Some(LayerFill::Color(LayerColor::Rgba([200, 10, 10, 255]))), recipe: None, extra: None,
        };
        let stack = PaintStack { size: [64, 64], layers: vec![layer], committed: None, planned_bytes: None, as_read: None, extra: None };
        let texture = SurfaceTexture {
            id: Text::from("tex-1"), name: Text::from("Sheet"), source: TextureSource::Stack(Text::from("stack-1")), depth: Depth::Auto, dither: false, repeats: false,
            place: Some(TexturePlace { slot: 2, rect: None }), crop: None, source_hash: None, pictures: None, from: None, trim: None, game: None, no_source: false, extra: None,
        };
        let other = SurfaceTexture { id: Text::from("tex-2"), source: TextureSource::Slot(3), place: Some(TexturePlace { slot: 3, rect: None }), ..texture.clone() };
        let surface = SurfaceEntry { textures: Arc::new(vec![texture, other]), stacks: Some(Arc::new([(Text::from("stack-1"), Arc::new(stack))].into_iter().collect())), ..SurfaceEntry::default() };
        let object = |l: Vec<(&str, Value)>| Value::Obj(l.into_iter().fold(Map::new(), |mut m, (k, v)| { m.insert(k.to_owned(), v); m }));
        let args = vec![Value::List(vec![object(vec![("part", Value::Num(1.0)), ("include", Value::Str("all".to_owned()))])]), object(vec![("method", Value::Str("painting".to_owned())), ("mirror", Value::Str("own".to_owned())), ("density", Value::Num(16.0))])];
        let e = Edit::read(object(vec![("op", Value::Str("unwrap".to_owned())), ("args", Value::List(args))]), Side::Design, &mut Budget::default()).unwrap();
        let before = State::new(d, Arc::new(Companion { surface: Some(Arc::new(surface)), ..Companion::default() }));
        let done = run(&e, &before, &mut Cx::default()).unwrap_or_else(|e| panic!("{}", e.message));
        let s = done.state.companion().surface.as_ref().unwrap();
        let masks: Vec<Vec<usize>> = s.stacks.iter().flat_map(|s| s.values()).flat_map(|s| &s.layers).filter_map(|l| if let Some(LayerMask::Faces(f)) = &l.mask { Some(f.iter().map(|x| x.at.len()).collect()) } else { None }).collect();
        assert_eq!(masks, [[4]], "{:?}", done.told.notes);
    }
}
