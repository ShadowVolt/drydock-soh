// SPDX-License-Identifier: MIT
//! The 2D UV editor's picture of picked faces: their texture (its slot's image, dimmed outside a sheet piece's rect), or a
//! checker instead; each face's outline in UV, the edges where islands end brighter; pinned corners as small squares. Only
//! the picked faces are drawn, as the game's Texture Wrapper draws only the picked faces of picked parts
//! (OpenShoresMain@1c4a45c src/lib/designer/core/audesignertexturewrap.cpp:508-575). The Effects layer's frames live in
//! render, above this layer: the caller passes the frame's pixels in (`frame`), else it is drawn over the checker. UV 0 to
//! 1 fills the image at its own proportions, v up.

use crate::companion::surface::surface_of;
use crate::companion::surface_paint::stack_of;
use crate::companion::surface_uv::{pin_holds, uv_on};
use crate::companion::{Companion, PendingSeam, TextureSource, UvLayer, UvPin};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::geometry::decode_face_attr;
use crate::given::MeshFace;
use crate::js::jsnum::{js_max, js_min, js_round};
use crate::js::map::JsMap;
use crate::mesh::Mesh;
use crate::model::args::quoted;
use crate::planned::Makers;
use crate::texture::charts::{outline_of, pos_key};
use crate::texture::image::{png_size, Image};
use crate::texture::image_size::image_size_of;
use crate::texture::islands::{islands_of, layer_selection, IslandsOfO};
use crate::texture::pack_islands::region_of;
use crate::texture::paint::flatten::{stack_image, StackImageO};
use crate::texture::surface_state::{faces_by_slot, has_image, in_rect, piece_of, place_is_stale, slot_of_face, FaceAt, SurfaceSources};
use crate::texture::uv::{MeshSelection, UvSelection};
use crate::texture::uv_edits::MeshKey;
use crate::vec3::{Vec2, Vec3};
use crate::wire::Value;
use std::collections::HashMap;
use std::sync::Arc;

const DRAW: &str = "can't draw the UVs";

/// Where islands end, an outline of the picked faces.
pub const UV_ISLAND_EDGE: [u8; 4] = [255, 170, 0, 255];
/// Each face's outline inside an island.
pub const UV_FACE_EDGE: [u8; 4] = [200, 200, 200, 255];
/// A pinned corner.
pub const UV_PIN: [u8; 4] = [230, 40, 40, 255];
/// The checker's two tones, and its squares along the longer side.
pub const UV_CHECKER: [[u8; 4]; 2] = [[90, 90, 90, 255], [150, 150, 150, 255]];
const CHECKER_SQUARES: f64 = 8.0;
/// How much a sheet's texels outside the piece shown keep of their color.
const DIM: f64 = 0.35;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

#[derive(Clone, Default)]
pub struct RenderUVO {
    pub layer: Option<UvLayer>,
    pub checker: Option<bool>,
    pub size: Option<f64>,
    /// Not read: the slot's image is drawn as stored.
    pub sources: Option<SurfaceSources>,
    pub frame: Option<Option<RenderUVOFrame>>,
}

#[derive(Clone)]
pub struct RenderUVOFrame {
    pub w: f64,
    pub h: f64,
    pub px: Vec<u8>,
}

#[derive(Clone, Default)]
pub struct UvLayoutImageO {
    pub lines: Option<bool>,
    pub picture: Option<bool>,
}

#[derive(Clone, Default)]
pub struct BackgroundSlotO {
    pub layer: Option<UvLayer>,
    pub checker: Option<bool>,
}

/// `img` scaled to `w` x `h`, nearest texel (the editor shows texels as they are).
fn scaled(img: &Image, w: f64, h: f64) -> Result<Image, SohError> {
    let mut out = Image::new(w, h, None)?;
    let nearest = |i: usize, from: u32, to: f64| js_min(f64::from(from) - 1.0, (((i as f64 + 0.5) * f64::from(from)) / to).floor()) as usize;
    let across: Vec<usize> = (0..out.width as usize).map(|x| nearest(x, img.width, w)).collect();
    let rows = img.data.chunks_exact(img.width as usize * 4);
    let rows: Vec<&[[u8; 4]]> = rows.map(|r| r.as_chunks::<4>().0).collect();
    for (y, row) in out.data.chunks_exact_mut(w as usize * 4).enumerate() {
        let from = rows[nearest(y, img.height, h)];
        for (to, sx) in row.as_chunks_mut::<4>().0.iter_mut().zip(&across) {
            *to = from[*sx];
        }
    }
    Ok(out)
}

/// The px of an image of `w` x `h` drawn at its own proportions, its longer side `size` px.
fn fitted([w, h]: Vec2, size: f64) -> Vec2 {
    if w >= h {
        [size, js_max(1.0, js_round((size * h) / w))]
    } else {
        [js_max(1.0, js_round((size * w) / h)), size]
    }
}

/// Colors the pixel at (x, y), whole numbers, when it is on the image.
fn put(img: &mut Image, x: f64, y: f64, color: [u8; 4]) {
    if x >= 0.0 && y >= 0.0 && x < f64::from(img.width) && y < f64::from(img.height) {
        img.data.as_chunks_mut::<4>().0[y as usize * img.width as usize + x as usize] = color;
    }
}

/// The steps from 0 to `n` of a way from a to b that can lie on the image, a px of room on each side: `d` is the way's length
/// each way a step.
fn steps_on(img: &Image, a: &Vec2, d: Vec2, n: f64) -> (f64, f64) {
    let (mut from, mut to) = (0.0, n);
    for (k, side) in [f64::from(img.width), f64::from(img.height)].into_iter().enumerate() {
        if d[k] == 0.0 {
            continue;
        }
        let (s, t) = ((-1.0 - a[k]) / d[k], (side + 1.0 - a[k]) / d[k]);
        from = js_max(from, js_min(s, t).floor());
        to = js_min(to, js_max(s, t).ceil());
    }
    (from, to)
}

/// The whole numbers from `from` to `to`; none when either isn't a number.
fn whole(from: f64, to: f64) -> impl Iterator<Item = f64> {
    let n = if to >= from { (to - from) as u64 + 1 } else { 0 };
    (0..n).map(move |i| from + i as f64)
}

/// A 1 px line from a to b (px) in `color`, clipped to the image.
fn line(img: &mut Image, a: Vec2, b: Vec2, color: [u8; 4]) {
    let n = js_max(1.0, (js_max((b[0] - a[0]).abs(), (b[1] - a[1]).abs()) * 2.0).ceil());
    if !n.is_finite() {
        return;
    }
    let (from, to) = steps_on(img, &a, [(b[0] - a[0]) / n, (b[1] - a[1]) / n], n);
    for i in whole(from, to) {
        put(img, (a[0] + ((b[0] - a[0]) * i) / n).floor(), (a[1] + ((b[1] - a[1]) * i) / n).floor(), color);
    }
}

/// The picked faces' outline edges in UV: those where islands end, and the rest.
struct UvLines {
    inner: Vec<[Vec2; 2]>,
    ends: Vec<[Vec2; 2]>,
}

/// The UV of a face's first corner that shares its posKey with `at`, one of its corners' places.
fn uv_there(m: &Mesh, face: u32, layer: UvLayer, at: &Vec3) -> Vec2 {
    let pos = m.shape.pos.view();
    // Places of one key lie within 1e-4 ft of each other, so few are worth writing a key for.
    let same = |p: &Vec3| p == at || ((0..3).all(|k| (p[k] - at[k]).abs() <= 2e-4) && pos_key(p) == pos_key(at));
    let c = m.corners(face).find(|c| same(pos.at(*c)));
    uv_on(m, c.unwrap_or(m.corners(face).start), layer)
}

fn uv_lines(meshes: &[MeshSelection], layer: UvLayer, seams: &[PendingSeam]) -> Result<UvLines, SohError> {
    let mut out = UvLines { inner: vec![], ends: vec![] };
    for mi in islands_of(meshes, layer, seams, &IslandsOfO::default())? {
        let m = &mi.m;
        let mut count: HashMap<&str, u32> = HashMap::new();
        for e in m.picked.iter().flat_map(|i| outline_of((&m.faces, *i))) {
            *count.entry(&e.key).or_default() += 1;
        }
        for i in &m.picked {
            for e in outline_of((&m.faces, *i)) {
                let list = if count.get(&*e.key) == Some(&1) || mi.cut.has(&e.key) { &mut out.ends } else { &mut out.inner };
                list.push([uv_there(&m.faces, *i, layer, &e.a), uv_there(&m.faces, *i, layer, &e.b)]);
            }
        }
    }
    Ok(out)
}

fn seams_of(c: &Companion) -> &[PendingSeam] {
    c.surface.as_ref().and_then(|s| s.seams.as_ref()).map_or(&[], |s| &s[..])
}

/// renderUV(d, c, faces, o?): the picked faces' UVs on `layer` (Base when left out) drawn over their texture, at the
/// image's own proportions, `size` px on the longer side (512 when left out, at most 2048; a library texture's own
/// proportions, though a checker stands for it): the first picked face's slot image scaled to fill it (texels outside a
/// sheet piece's rect dimmed), on the Effects layer the effect's `frame` when given, or a checker when `checker` is set, on
/// the Effects layer with no frame, or for a slot with no image; then every face's outline (UV_FACE_EDGE), the edges where
/// islands end over them (UV_ISLAND_EDGE), and each pinned corner (UV_PIN, 5 px). Only the picked faces are drawn. The
/// slot's image is drawn as stored (what the game shows), so `sources` is not read here.
pub fn render_uv(d: &Arc<Design>, c: &Arc<Companion>, sel: &[UvSelection], o: &RenderUVO) -> Result<Image, SohError> {
    let layer = o.layer.unwrap_or(UvLayer::Base);
    let size = o.size.unwrap_or(512.0);
    if !(size.fract() == 0.0 && (16.0..=2048.0).contains(&size)) {
        return Err(SohError::new(format!("{DRAW}: size is a whole number of px from 16 to 2048")));
    }
    let entry = surface_of(d, c)?;
    let meshes = layer_selection(d, sel, layer, DRAW)?;
    let Some((first, face)) = meshes.iter().find_map(|m| Some((m, *m.picked.first()?))) else {
        return Err(SohError::new(format!("{DRAW}: the selection holds no face to draw.")));
    };
    // ---- the background
    let slot = slot_of_face((&first.faces, face))?;
    let checker = o.checker.unwrap_or(false);
    let frame = o.frame.as_ref().and_then(Option::as_ref);
    // The image behind the faces, whether drawn or replaced by a checker: the picture takes its shape.
    let shown = d.head.header.slots.get(usize::from(slot)).filter(|s| layer == UvLayer::Base && has_image(s));
    let own = shown.and_then(|s| s.image.as_ref()).map(|i| &i.png.bytes);
    let shape = match (own, layer, frame) {
        (Some(png), ..) => png_size(png)?,
        (_, UvLayer::Effect, Some(f)) => [f.w, f.h],
        (_, UvLayer::Effect, None) => [1.0, 1.0],
        _ => image_size_of(d, slot)?,
    };
    let [w, h] = fitted(shape, size);
    let mut img = match (own, frame) {
        (Some(png), _) if !checker => {
            let mut img = scaled(&Image::from_png(png)?, w, h)?;
            let at = FaceAt { part: first.part, state: first.state, face, f: MeshFace { mesh: first.faces.clone(), face } };
            if let Some((r, [x, y, rw, rh])) = region_of(d, &entry, &at)?.and_then(|r| r.rect.map(|rect| (r, rect))) {
                let (x0, y0) = ((x / r.sw) * w, (y / r.sh) * h);
                let (x1, y1) = (((x + rw) / r.sw) * w, ((y + rh) / r.sh) * h);
                let dim: [u8; 256] = std::array::from_fn(|v| js_round(v as f64 * DIM) as u8);
                for (y, row) in img.data.chunks_exact_mut(w as usize * 4).enumerate() {
                    let in_row = y as f64 + 0.5 >= y0 && (y as f64 + 0.5) < y1;
                    for (x, p) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                        if !(in_row && x as f64 + 0.5 >= x0 && (x as f64 + 0.5) < x1) {
                            p[..3].iter_mut().for_each(|v| *v = dim[usize::from(*v)]);
                        }
                    }
                }
            }
            img
        }
        (_, Some(frame)) if !checker && layer == UvLayer::Effect => {
            // The effect's frame, as the view shows it.
            let mut f = Image::new(frame.w, frame.h, None)?;
            let n = f.data.len().min(frame.px.len());
            f.data[..n].copy_from_slice(&frame.px[..n]);
            scaled(&f, w, h)?
        }
        _ => {
            let mut img = Image::new(w, h, None)?;
            let square = |i: usize| ((i as f64 * CHECKER_SQUARES) / size).floor() as usize;
            for (y, row) in img.data.chunks_exact_mut(w as usize * 4).enumerate() {
                for (x, p) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                    *p = UV_CHECKER[(square(x) + square(y)) % 2];
                }
            }
            img
        }
    };
    let at = |uv: Vec2| [uv[0] * w, (1.0 - uv[1]) * h];
    // ---- outlines, then island edges over them
    let lines = uv_lines(&meshes, layer, seams_of(c))?;
    lines.inner.iter().for_each(|[a, b]| line(&mut img, at(*a), at(*b), UV_FACE_EDGE));
    lines.ends.iter().for_each(|[a, b]| line(&mut img, at(*a), at(*b), UV_ISLAND_EDGE));
    // ---- pinned corners
    let pins = c.surface.as_ref().and_then(|s| s.uv_pins.as_ref());
    for m in &meshes {
        let pins: Vec<&UvPin> = pins.iter().flat_map(|p| p.iter()).filter(|p| p.layer == layer && p.on_mesh.part == m.part && p.on_mesh.state == m.state).collect();
        if pins.is_empty() {
            continue;
        }
        for v in m.picked.iter().flat_map(|i| m.faces.corners(*i)).filter(|v| pins.iter().any(|p| pin_holds(p, &m.faces, *v))) {
            let [x, y] = at(uv_on(&m.faces, v, layer)).map(f64::floor);
            for i in 0..25 {
                put(&mut img, x + f64::from(i % 5 - 2), y + f64::from(i / 5 - 2), UV_PIN);
            }
        }
    }
    Ok(img)
}

/// How many repeats of a repeating texture one line of its layout is followed over: past them it has crossed the picture
/// everywhere it soon would.
const LAYOUT_REPEATS: f64 = 4.0;

/// A line of a layout from a to b (px), on the texels it runs through; one along the picture's far edge is on its last
/// texels. `wrap`: it goes on from the other side.
fn layout_line(img: &mut Image, a: Vec2, b: Vec2, color: [u8; 4], wrap: bool) {
    let len = js_max((b[0] - a[0]).abs(), (b[1] - a[1]).abs());
    if !len.is_finite() {
        return;
    }
    let (w, h) = (f64::from(img.width), f64::from(img.height));
    let most = if wrap { js_min(1.0, (LAYOUT_REPEATS * js_max(w, h)) / js_max(len, 1.0)) } else { 1.0 };
    let n = js_max(1.0, (len * most * 2.0).ceil());
    // A hair past a texel's edge, where a float of the file rounds down from, is on it.
    let texel = |x: f64, side: f64| {
        let i = (x + 1e-3).floor();
        if wrap {
            ((i % side) + side) % side
        } else if i == side && x <= side + 1e-3 {
            side - 1.0
        } else {
            i
        }
    };
    // Outside a picture that doesn't repeat there is nothing to draw: the steps that could be on it only.
    let (from, to) = if wrap { (0.0, n) } else { steps_on(img, &a, [(b[0] - a[0]) / n, (b[1] - a[1]) / n], n) };
    for i in whole(from, to) {
        put(img, texel(a[0] + ((b[0] - a[0]) * most * i) / n, w), texel(a[1] + ((b[1] - a[1]) * most * i) / n, h), color);
    }
}

/// uvLayoutImage(d, c, texture, { lines?, picture? }): the UV islands of every face that shows texture `texture`, for
/// painting over in another program: a picture of the texture's own size (its layers'; its piece's, on a shared sheet),
/// clear behind the lines, which are render_uv's: where islands end (UV_ISLAND_EDGE) over the faces' own (UV_FACE_EDGE). A
/// repeating texture's lines go on from the other side. `picture`: the texture's picture under them, its layers as they are
/// now when it has them. `lines` false leaves them out.
pub fn uv_layout_image(d: &Arc<Design>, c: &Arc<Companion>, texture: &str, o: &UvLayoutImageO) -> Result<Image, SohError> {
    let what = "can't draw the UV layout";
    let refuse = |m: String| SohError::new(format!("{what}: {m} Nothing was changed."));
    let entry = surface_of(d, c)?;
    let t = entry.textures.iter().find(|x| x.id.as_str() == Some(texture)).ok_or_else(|| refuse(format!("there is no texture {}.", quoted(Some(&Value::Str(texture.to_owned()))))))?;
    let palette = &d.head.header.slots;
    let place = t.place.as_ref().filter(|_| !place_is_stale(t, palette));
    let stack = stack_of(&entry, t);
    if place.is_none() && stack.is_none() {
        return Err(refuse(format!("{} isn't on any faces.", t.name)));
    }
    let sheet = place.and_then(|p| palette.get(usize::from(p.slot))).filter(|s| has_image(s));
    let held = sheet.and_then(|s| s.image.as_ref()).map(|i| &i.png.bytes);
    let rect = place.and_then(|p| p.rect).map(|r| r.map(f64::from));
    let [w, h] = match (&stack, rect, place) {
        (Some(s), ..) if s.as_read.is_none() => s.size.map(f64::from),
        (_, Some([_, _, w, h]), _) => [w, h],
        (_, _, Some(p)) => image_size_of(d, p.slot as u8)?,
        // Layers this version can't use, on no faces: the original has nothing to measure either, and fails.
        _ => return Err(refuse(format!("{} isn't on any faces.", t.name))),
    };
    let mut img = Image::new(w, h, None)?;
    if o.picture == Some(true) {
        let drawn = match (&stack, &t.source) {
            (Some(_), TextureSource::Stack(id)) => stack_image(&entry, id.as_str().unwrap_or(""), &StackImageO { tiles: None, design: Some(d.clone()) })?,
            _ => None,
        };
        let pic = match (drawn, held) {
            (Some(pic), _) => pic,
            (None, Some(png)) => piece_of(&Image::from_png(png)?, rect.as_ref())?,
            _ => return Err(refuse(format!("{} has no picture in the design to put under the lines.", t.name))),
        };
        img = if f64::from(pic.width) == w && f64::from(pic.height) == h { pic } else { scaled(&pic, w, h)? };
    }
    let Some(place) = place.filter(|_| o.lines != Some(false)) else { return Ok(img) };
    let [sw, sh] = held.map_or(Ok([w, h]), |png| png_size(png))?;
    let mut meshes: JsMap<MeshKey, MeshSelection> = JsMap::new();
    for x in faces_by_slot(d, what)?.get(usize::from(place.slot)).into_iter().flatten() {
        if rect.is_some_and(|r| !in_rect(x, &r, sw, sh)) {
            continue;
        }
        let m = meshes.get_or_set((x.part, x.state), || MeshSelection { part: x.part, state: x.state, faces: x.f.mesh.clone(), picked: vec![], geoms: JsMap::new(), skipped: vec![] });
        m.picked.push(x.face);
    }
    let [rx, ry, rw, rh] = rect.unwrap_or([0.0, 0.0, sw, sh]);
    let at = |[u, v]: Vec2| [((u * sw - rx) / rw) * w, (((1.0 - v) * sh - ry) / rh) * h];
    let meshes: Vec<MeshSelection> = meshes.into_entries().map(|e| e.1).collect();
    let lines = uv_lines(&meshes, UvLayer::Base, seams_of(c))?;
    let wrap = rect.is_none() && t.repeats;
    lines.inner.iter().for_each(|[a, b]| layout_line(&mut img, at(*a), at(*b), UV_FACE_EDGE, wrap));
    lines.ends.iter().for_each(|[a, b]| layout_line(&mut img, at(*a), at(*b), UV_ISLAND_EDGE, wrap));
    Ok(img)
}

/// The slots the picked faces show, in the order render_uv meets them: the first is the one its background draws, so a pick
/// spanning several slots shows the others' faces over it; the caller says so. (`layer` is Base when left out.)
pub fn picked_slots(d: &Arc<Design>, sel: &[UvSelection], layer: Option<UvLayer>) -> Result<Vec<u8>, SohError> {
    let mut out = vec![];
    for m in layer_selection(d, sel, layer.unwrap_or(UvLayer::Base), DRAW)? {
        for i in &m.picked {
            let s = slot_of_face((&m.faces, *i))?;
            if !out.contains(&s) {
                out.push(s);
            }
        }
    }
    Ok(out)
}

/// The slot whose image render_uv draws behind the picked faces, or None when it draws a checker (asked for, the Effects
/// layer, or a first face's slot with no image): what a reply may name.
pub fn background_slot(d: &Arc<Design>, sel: &[UvSelection], o: &BackgroundSlotO) -> Result<Option<u8>, SohError> {
    let slots = picked_slots(d, sel, o.layer)?;
    if o.checker == Some(true) || o.layer == Some(UvLayer::Effect) {
        return Ok(None);
    }
    let shown = |s: &u8| d.head.header.slots.get(usize::from(*s)).is_some_and(has_image);
    Ok(slots.first().copied().filter(shown))
}

/// The surface effect (1-30) of the first picked face on the Effects layer that has one, or None: the frame render_uv's
/// caller draws.
pub fn first_effect(d: &Arc<Design>, sel: &[UvSelection]) -> Result<Option<f64>, SohError> {
    for m in layer_selection(d, sel, UvLayer::Effect, DRAW)? {
        for i in &m.picked {
            if let Some(e) = decode_face_attr(m.faces.attr(*i))?.surface_effect.filter(|e| (1..=30).contains(e)) {
                return Ok(Some(f64::from(e)));
            }
        }
    }
    Ok(None)
}
