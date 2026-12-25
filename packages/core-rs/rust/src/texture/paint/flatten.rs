// SPDX-License-Identifier: MIT
//! A paint stack drawn to one picture (texture/paint/flatten.ts): its visible layers, bottom first, each laid on what lies
//! under it. The mixing follows the W3C's Compositing and Blending Level 1, on the 8-bit values as stored (the game mixes
//! paint on stored values, not in linear light): source-over (co = cs x as + cb x ab x (1 - as)), the source color first
//! blended with the backdrop (Cs = (1 - ab) x Cs + ab x B(Cb, Cs)), and the B of multiply, screen and overlay. The sums run
//! in 32-bit floats and are rounded once, at the end, so stacking layers never adds rounding on rounding. No layer, mask or
//! fill reads a light: what is drawn comes from the layers' own pixels and colors, and from where the faces' texels lie on
//! the ship (a mask by shape reads which way a surface faces too: shape_mask.rs).

#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::companion::surface_paint::{pixels_at, stack_at};
use crate::companion::surface_uv::{corners_key, face_corners};
use crate::companion::{Blend, FaceOwn, Gradient, LayerColor, LayerFill, LayerMask, MeshRef, PaintLayer, PaintStack, SurfaceEntry, SurfaceTexture, Text, TextureSource, TILE_BYTES};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::js::json::{string_value, stringify};
use crate::js::jsnum::{js_max, js_min, js_round, to_int32, to_js_string};
use crate::js::map::JsMap;
use crate::planned::Makers;
use crate::texture::image::{png_size, Image};
use crate::texture::paint::raster::tiles_of;
use crate::texture::paint::shape_mask;
use crate::texture::paint::sha256::{hex, sha256, sha256_text, Sha256};
use crate::texture::sheets::draw::{draw_recipe, recipe_color_names, recipe_key, recipe_trouble, RecipeTrouble};
use crate::texture::surface_state::{faces_by_slot, has_image, in_rect};
use crate::vec3::{Vec2, Vec3};
use std::borrow::Cow;
use std::collections::HashSet;
use std::sync::{Arc, Mutex, OnceLock, PoisonError, Weak};

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// How far, in texels, a face-set mask and a gradient run on past the faces: the planner's mip gutter (PLANNER_GUTTER_PX).
const MASK_GUTTER_PX: usize = 8;

/// A tile's side in texels.
const SIDE: usize = 64;

/// What keeps a stack from being drawn, and the layers it is about (by id, bottom first; none when it is the stack as a whole).
#[derive(Clone)]
pub struct LayerTrouble {
    /// 'gone': no such stack; 'unknown': kept as read; 'missing': pixels not loaded; 'size': pixels of another size; 'color': a design color that is gone.
    pub kind: LayerTroubleKind,
    pub layers: Vec<String>,
    /// The end of a sentence about the texture.
    pub why: String,
}

named! {
    /// What keeps a stack from being drawn, and the layers it is about (by id, bottom first; none when it is the stack as a whole).
    pub enum LayerTroubleKind {
        Gone = "gone",
        Unknown = "unknown",
        Missing = "missing",
        Size = "size",
        Color = "color",
        Recipe = "recipe",
    }
}

/// A triangle of a texture's face on its picture: its corners in px (x right, y down) and in feet.
#[derive(Clone)]
pub struct SheetTri {
    pub px: [Vec2; 3],
    pub at: [Vec3; 3],
    /// The mark key of its face (part, state, corners).
    pub face: Arc<str>,
    pub on: MeshRef,
    /// The normals its corners store.
    pub n: [Vec3; 3],
}

/// A layer's face-set mask (a byte a texel) and gradient (RGBA), worked out over the whole picture, row by row.
#[derive(Clone, Default)]
pub struct LaidLayer {
    pub mask: Option<Arc<Vec<u8>>>,
    pub fill: Option<Arc<Vec<u8>>>,
}

#[derive(Clone)]
pub struct LaidLayersResult {
    pub key: String,
    /// None when the caller has them already (`have`).
    pub layers: Option<JsMap<String, LaidLayer>>,
}

/// A stack's tiles drawn one at a time (stack_tile_drawer).
pub struct TileDrawer<'a> {
    pub w: u32,
    pub h: u32,
    /// How many tiles the picture has.
    pub count: f64,
    /// Tile `i` (by place, row by row) as straight RGBA, TILE_PX texels to a row, its texels outside the picture clear; a new buffer each call.
    pub draw: Box<dyn Fn(u32) -> Vec<u8> + 'a>,
}

#[derive(Clone, Default)]
pub struct StackTileDrawerO {
    pub design: Option<Arc<Design>>,
    pub laid: Option<JsMap<String, LaidLayer>>,
}

#[derive(Clone, Default)]
pub struct StackImageO {
    pub tiles: Option<Vec<f64>>,
    pub design: Option<Arc<Design>>,
}

// ------------------------------------------------------------------ why a stack can't be drawn

fn gradient_of(l: &PaintLayer) -> Option<&Gradient> {
    if let Some(LayerFill::Gradient(g)) = &l.fill { Some(g) } else { None }
}

/// The set of faces a layer's mask names, alone or among the rules of a mask by shape.
fn mask_faces(l: &PaintLayer) -> Option<&[FaceOwn]> {
    l.mask.as_ref().and_then(LayerMask::faces).map(Vec::as_slice)
}

/// Whether a layer's mask is worked out from where the faces' texels lie.
fn lies_by_faces(l: &PaintLayer) -> bool {
    matches!(l.mask, Some(LayerMask::Faces(_) | LayerMask::Shape(_)))
}

/// Whether a layer adds anything to the picture.
pub fn drawn(l: &PaintLayer) -> bool {
    l.visible && l.opacity > 0.0
}

/// Whether the picture of `s` depends on where the faces' texels lie (a face-set mask, a gradient laid in feet).
pub fn reads_faces(s: &Arc<PaintStack>) -> bool {
    s.layers.iter().any(|l| drawn(l) && (lies_by_faces(l) || gradient_of(l).is_some()))
}

/// The design colors a fill names.
pub fn color_names_in(f: Option<&LayerFill>) -> Vec<Text> {
    let of = |c: &LayerColor| if let LayerColor::Name(n) = c { Some(n.clone()) } else { None };
    match f {
        None => vec![],
        Some(LayerFill::Color(c)) => of(c).into_iter().collect(),
        Some(LayerFill::Gradient(g)) => g.colors.iter().filter_map(of).collect(),
    }
}

/// The design colors a layer names: its fill's, its text's and its strips'.
pub fn layer_color_names(l: &PaintLayer) -> Vec<Text> {
    let mut names = color_names_in(l.fill.as_ref());
    names.extend(recipe_color_names(l));
    names
}

/// The pictures of a layer's strips that aren't loaded. Their sizes are their own, so they are no rasters of the stack's.
fn absent_pictures<'a>(entry: &'a Arc<SurfaceEntry>, l: &'a PaintLayer) -> impl Iterator<Item = &'a Text> {
    l.recipe.iter().flat_map(|r| r.pictures()).map(|p| &p.file).filter(|f| pixels_at(entry, f).is_none())
}

/// The raster files of a layer, without a copy.
fn files_of(l: &PaintLayer) -> impl Iterator<Item = &Text> {
    l.file.iter().chain(if let Some(LayerMask::File { file, .. }) = &l.mask { Some(file) } else { None })
}

/// The raster files of a layer: its pixels' and its painted mask's.
pub fn rasters_of(l: &PaintLayer) -> Vec<String> {
    files_of(l).map(Text::to_string).collect()
}

/// Why the pixels of `layers` can't all be used, as the end of a sentence, or None when they can: a layer's file isn't loaded, or is of another size than the stack. (`layers` is s.layers when left out.)
pub fn pixel_trouble(entry: &Arc<SurfaceEntry>, s: &Arc<PaintStack>, layers: Option<&[PaintLayer]>) -> Option<String> {
    trouble_with(entry, s, &layers.unwrap_or(&s.layers).iter().collect::<Vec<_>>())
}

fn trouble_with(entry: &Arc<SurfaceEntry>, s: &PaintStack, layers: &[&PaintLayer]) -> Option<String> {
    let files = || layers.iter().flat_map(|l| files_of(l));
    let mut missing: Vec<String> = files().filter(|f| pixels_at(entry, f).is_none()).map(Text::to_string).collect();
    for f in layers.iter().flat_map(|l| absent_pictures(entry, l)).map(Text::to_string) {
        if !missing.contains(&f) {
            missing.push(f);
        }
    }
    if !missing.is_empty() {
        let what = if missing.len() == 1 { "a layer file isn't".to_owned() } else { format!("{} layer files aren't", missing.len()) };
        return Some(format!("{what} loaded ({})", missing.join(", ")));
    }
    let [w, h] = s.size.map(u32::from);
    let (odd, r) = files().filter_map(|f| Some((f, pixels_at(entry, f)?))).find(|(_, r)| r.w != w || r.h != h)?;
    Some(format!("the layer file {odd} is {} x {} px, and the layers are {w} x {h}", r.w, r.h))
}

/// What keeps stack `id` from being drawn, or None when it can be: the one rule for core and for a screen. Hidden layers don't count.
pub fn layer_trouble(entry: &Arc<SurfaceEntry>, id: &str) -> Option<LayerTrouble> {
    trouble_but(entry, id, &|_| false)
}

/// layer_trouble, with the recipe layers `drawn_already` passes over taken as drawn: their pictures are given, at whatever size.
fn trouble_but(entry: &Arc<SurfaceEntry>, id: &str, drawn_already: &dyn Fn(&PaintLayer) -> bool) -> Option<LayerTrouble> {
    let whole = |kind, why: &str| Some(LayerTrouble { kind, layers: vec![], why: why.to_owned() });
    let Some(s) = stack_at(entry, &Text::from(id)) else { return whole(LayerTroubleKind::Gone, "its layers aren't in the companion file") };
    if s.as_read.is_some() {
        return whole(LayerTroubleKind::Unknown, "its layers hold something this version of Drydock can't use");
    }
    let shown: Vec<&PaintLayer> = s.layers.iter().filter(|l| drawn(l)).collect();
    let ids = |test: &dyn Fn(&PaintLayer) -> bool| -> Vec<String> { shown.iter().filter(|l| test(l)).map(|l| l.id.to_string()).collect() };
    if let Some(why) = trouble_with(entry, &s, &shown) {
        let missing = ids(&|l| files_of(l).any(|f| pixels_at(entry, f).is_none()) || absent_pictures(entry, l).next().is_some());
        return Some(if missing.is_empty() {
            LayerTrouble { kind: LayerTroubleKind::Size, layers: ids(&|l| trouble_with(entry, &s, &[l]).is_some()), why }
        } else {
            LayerTrouble { kind: LayerTroubleKind::Missing, layers: missing, why }
        });
    }
    let bad: Vec<(&PaintLayer, RecipeTrouble)> = shown.iter().filter(|l| !drawn_already(l)).filter_map(|l| Some((*l, recipe_trouble(entry, &s, l)?))).collect();
    let of = |kind, missing: bool| {
        let these: Vec<&(&PaintLayer, RecipeTrouble)> = bad.iter().filter(|x| x.1.missing == missing).collect();
        let why = these.first()?.1.why.clone();
        Some(LayerTrouble { kind, layers: these.iter().map(|x| x.0.id.to_string()).collect(), why })
    };
    if let Some(t) = of(LayerTroubleKind::Missing, true) {
        return Some(t);
    }
    if let Some(lost) = shown.iter().flat_map(|l| layer_color_names(l)).find(|n| !has_color(entry, n)) {
        let layers = ids(&|l| !layer_color_names(l).iter().all(|n| has_color(entry, n)));
        let named = stringify(&string_value(&lost.to_units()), None);
        return Some(LayerTrouble { kind: LayerTroubleKind::Color, layers, why: format!("it uses the design color {named}, which the design doesn't have") });
    }
    of(LayerTroubleKind::Recipe, false)
}

fn has_color(entry: &SurfaceEntry, name: &Text) -> bool {
    entry.colors.as_ref().is_some_and(|c| c.get(name).is_some())
}

/// Whether the design has every color a layer's fill names.
fn knows_colors(entry: &SurfaceEntry, l: &PaintLayer) -> bool {
    color_names_in(l.fill.as_ref()).iter().all(|n| has_color(entry, n))
}

/// Why stack `id` can't be drawn, as the end of a sentence about its texture, or None when it can (layer_trouble).
pub fn stack_trouble(entry: &Arc<SurfaceEntry>, id: &str) -> Option<String> {
    layer_trouble(entry, id).map(|t| t.why)
}

// ------------------------------------------------------------------ the faces' texels

/// A face's key as a face-set mask names it.
fn key_of(on: &MeshRef, at: &[Vec3]) -> String {
    format!("{}/{}/{}", on.part, on.state.map_or_else(String::new, |s| s.to_string()), corners_key(at))
}

pub(super) fn named_faces(faces: &[FaceOwn]) -> HashSet<String> {
    faces.iter().map(|x| key_of(&x.on_mesh, &x.at)).collect()
}

/// A texture's triangles, and a hash of the text each kind of ToLay's key begins with, which holds every one of them: the
/// same for all the layers of a stack, and whatever is done to a layer.
#[derive(Default)]
pub(super) struct SheetTris {
    all: Vec<SheetTri>,
    mask: OnceLock<Sha256>,
    gradient: OnceLock<Sha256>,
}

impl std::ops::Deref for SheetTris {
    type Target = [SheetTri];
    fn deref(&self) -> &[SheetTri] {
        &self.all
    }
}

impl SheetTris {
    pub(super) fn new(all: Vec<SheetTri>) -> SheetTris {
        SheetTris { all, ..SheetTris::default() }
    }

    /// Whether `faces` names the face of each triangle.
    pub(super) fn named(&self, faces: &[FaceOwn]) -> Vec<bool> {
        let named = named_faces(faces);
        self.all.iter().map(|x| named.contains(&*x.face)).collect()
    }

    /// `["mask",[w,h],` and the triangles' corners on the picture, then a comma.
    pub(super) fn mask_head(&self, size: [u32; 2]) -> Sha256 {
        self.mask.get_or_init(|| self.head("mask", size)).clone()
    }

    /// The same for `"gradient"`, with their corners in feet after that.
    pub(super) fn gradient_head(&self, size: [u32; 2]) -> Sha256 {
        let made = || {
            let mut h = self.head("gradient", size);
            hash_list(&mut h, &self.all, |s, x| put_list(s, &x.at, |s, p| put_nums(s, p)));
            h
        };
        self.gradient.get_or_init(made).clone()
    }

    fn head(&self, what: &str, [w, h]: [u32; 2]) -> Sha256 {
        let mut out = Sha256::default();
        out.add_text(&format!("[\"{what}\",[{w},{h}],"));
        hash_list(&mut out, &self.all, |s, x| put_list(s, &x.px, |s, q| put_nums(s, q)));
        out.add_text(",");
        out
    }
}

pub(super) type Tris = Arc<SheetTris>;
/// The picture's size, and the texture's slot and piece.
type TrisKey = ([u32; 2], u16, Option<[u16; 4]>);

/// The triangles laid out for the last design asked about, so drawing a stack tile by tile lays its faces once.
static TRIS_HELD: Mutex<(Weak<Design>, Vec<(TrisKey, Tris)>)> = Mutex::new((Weak::new(), Vec::new()));

/// The triangles of every face on texture `t`, on a picture of `size`.
fn sheet_tris(d: &Arc<Design>, t: &SurfaceTexture, size: [u32; 2]) -> Result<Tris, SohError> {
    let Some(place) = t.place else { return Ok(Arc::default()) };
    let key = (size, place.slot, place.rect);
    let of = Arc::downgrade(d);
    {
        let held = TRIS_HELD.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, tris)) = held.1.iter().find(|(k, _)| held.0.ptr_eq(&of) && *k == key) {
            return Ok(tris.clone());
        }
    }
    let tris = Arc::new(SheetTris::new(sheet_tris_now(d, place.slot, place.rect, size.map(f64::from))?));
    let mut held = TRIS_HELD.lock().unwrap_or_else(PoisonError::into_inner);
    if !held.0.ptr_eq(&of) {
        *held = (of, vec![]);
    }
    held.1.push((key, tris.clone()));
    Ok(tris)
}

/// sheet_tris at a size nobody draws, so not kept.
pub(super) fn texels_of_faces(d: &Arc<Design>, t: &SurfaceTexture, size: [u32; 2]) -> Result<Tris, SohError> {
    let Some(place) = t.place else { return Ok(Arc::default()) };
    Ok(Arc::new(SheetTris::new(sheet_tris_now(d, place.slot, place.rect, size.map(f64::from))?)))
}

fn sheet_tris_now(d: &Arc<Design>, slot: u16, rect: Option<[u16; 4]>, size: Vec2) -> Result<Vec<SheetTri>, SohError> {
    let slot = usize::from(slot);
    let Some(png) = d.head.header.slots.get(slot).filter(|s| has_image(s)).and_then(|s| s.image.as_ref()) else { return Ok(vec![]) };
    let r = rect.map(|r| r.map(f64::from));
    let [sw, sh] = png_size(&png.png.bytes)?;
    let [x0, y0, w, h] = r.unwrap_or([0.0, 0.0, sw, sh]);
    let mut out = vec![];
    for x in &faces_by_slot(d, "can't draw the layers")?[slot] {
        if r.is_some_and(|r| !in_rect(x, &r, sw, sh)) {
            continue;
        }
        let m = &x.f.mesh;
        let on = MeshRef { part: x.part, state: x.state };
        let face: Arc<str> = key_of(&on, &face_corners((m, x.f.face))).into();
        let nrm = m.nrm.view();
        let tris = m.tris(x.f.face);
        for (k, at) in tris.clone().zip(m.shape.pos.view().tris_of(tris)) {
            let px = [0, 1, 2].map(|c| {
                let [u, v] = m.uv.at(k * 3 + c);
                [((u * sw - x0) / w) * size[0], (((1.0 - v) * sh - y0) / h) * size[1]]
            });
            out.push(SheetTri { px, at: at.map(|p| *p), face: face.clone(), on, n: [0, 1, 2].map(|c| *nrm.at(k * 3 + c)) });
        }
    }
    Ok(out)
}

/// The point of a triangle nearest (x, y), as barycentric weights.
pub(super) fn nearest(p: &[Vec2; 3], x: f64, y: f64) -> [f64; 3] {
    let [a, b, c] = p;
    let d = (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1]);
    if d.abs() > 1e-18 {
        let v = ((x - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (y - a[1])) / d;
        let w = ((b[0] - a[0]) * (y - a[1]) - (x - a[0]) * (b[1] - a[1])) / d;
        if v >= 0.0 && w >= 0.0 && v + w <= 1.0 {
            return [1.0 - v - w, v, w];
        }
    }
    let (mut best, mut bd) = ([1.0, 0.0, 0.0], f64::INFINITY);
    for [i, j] in [[0, 1], [1, 2], [2, 0]] {
        let (q, r) = (p[i], p[j]);
        let (dx, dy) = (r[0] - q[0], r[1] - q[1]);
        let l = dx * dx + dy * dy;
        let k = if l > 0.0 { js_max(0.0, js_min(1.0, ((x - q[0]) * dx + (y - q[1]) * dy) / l)) } else { 0.0 };
        let (ex, ey) = (q[0] + k * dx - x, q[1] + k * dy - y);
        let e = ex * ex + ey * ey;
        if e < bd {
            bd = e;
            best = [0.0; 3];
            best[i] = 1.0 - k;
            best[j] = k;
        }
    }
    best
}

/// A triangle over more than this many times the picture's area shows every texel of it; one more than this many repeats tall is read that far.
const MANY_REPEATS: f64 = 64.0;

fn wrap(v: f64, n: f64) -> f64 {
    ((v % n) + n) % n
}

/// The next texel of a row with no owner from `x` on, itself when it has none; `next` is the row's, and is shortened on the way.
fn free(next: &mut [u32], x: usize) -> usize {
    let mut at = x;
    while next[at] as usize != at {
        next[at] = next[next[at] as usize];
        at = next[at] as usize;
    }
    at
}

/// Which triangle each texel of a `w` x `h` picture belongs to, as its place in `tris` plus 1 (0: none): the one holding its
/// center, the faces `first` names before any other; else one crossing it (a sliver between centers); else, for
/// MASK_GUTTER_PX rings out, its neighbor's. A triangle past the picture's edge is taken wrapped round, as the game repeats a
/// slot's image. With `bare`, only the first of the three. An owned texel is never looked at again (`next` steps over it), and
/// the work ends when the picture is full, so repeats cost their rows and not their texels. `over`, two numbers a texel, is
/// filled with the repeat of the picture, across and down, the triangle was found on there.
pub fn owners_of(tris: &[SheetTri], w: u32, h: u32, first: &dyn Fn(&SheetTri) -> bool, bare: bool, mut over: Option<&mut [i32]>) -> Vec<i32> {
    let (wn, hn) = (w as usize, h as usize);
    let (w, h) = (f64::from(w), f64::from(h));
    let mut own = vec![0i32; wn * hn];
    let (mut order, rest): (Vec<usize>, Vec<usize>) = (0..tris.len()).partition(|i| first(&tris[*i]));
    order.extend(rest);
    let mut left = wn * hn;
    let mut row_left = vec![wn; hn];
    // w + 1 places a row, the last one the row's end.
    let mut next: Vec<u32> = (0..hn).flat_map(|_| 0..=wn as u32).collect();
    let reaches: &[f64] = if bare { &[1e-6] } else { &[1e-6, 0.5 - 1e-6] };
    for &reach in reaches {
        for &i in &order {
            if left == 0 {
                return own;
            }
            let p = &tris[i].px;
            if !p.iter().flatten().all(|v| v.is_finite()) {
                continue;
            }
            let least = |k: usize| js_min(js_min(p[0][k], p[1][k]), p[2][k]);
            let most = |k: usize| js_max(js_max(p[0][k], p[1][k]), p[2][k]);
            let x0 = least(0).floor();
            let x1 = js_max(x0 + 1.0, most(0).ceil());
            let y0 = least(1).floor();
            let y1 = js_max(y0 + 1.0, most(1).ceil());
            let mark = i as i32 + 1;
            if (x1 - x0) * (y1 - y0) > MANY_REPEATS * w * h {
                let at = [(p[0][0] + p[1][0] + p[2][0]) / 3.0 / w, (p[0][1] + p[1][1] + p[2][1]) / 3.0 / h].map(|v| to_int32(v.floor()));
                for (k, o) in own.iter_mut().enumerate().filter(|(_, o)| **o == 0) {
                    *o = mark;
                    if let Some(over) = over.as_deref_mut() {
                        over[k * 2..k * 2 + 2].copy_from_slice(&at);
                    }
                }
                return own;
            }
            let end = js_min(y1, y0 + MANY_REPEATS * h);
            let mut y = y0;
            while y < end && left > 0 {
                let row = wrap(y, h);
                let ry = row as usize;
                if row_left[ry] == 0 {
                    y += 1.0;
                    continue;
                }
                // The texels of this row the triangle can reach: it, cut to the row, and one to each side.
                let (lo, hi) = (y - 1e-3, y + 1.0 + 1e-3);
                let (mut a, mut b) = (f64::INFINITY, f64::NEG_INFINITY);
                for e in 0..3 {
                    let (q, r) = (&p[e], &p[(e + 1) % 3]);
                    if q[1] >= lo && q[1] <= hi {
                        a = js_min(a, q[0]);
                        b = js_max(b, q[0]);
                    }
                    for line in [lo, hi] {
                        if (q[1] < line) != (r[1] < line) {
                            let x = q[0] + ((r[0] - q[0]) * (line - q[1])) / (r[1] - q[1]);
                            a = js_min(a, x);
                            b = js_max(b, x);
                        }
                    }
                }
                let to = js_min(x1, b.ceil() + 1.0);
                let next = &mut next[ry * (wn + 1)..(ry + 1) * (wn + 1)];
                // Repeat by repeat: the first that lies wholly inside takes all that is left of the row.
                let mut x = js_max(x0, a.floor() - 1.0);
                while x < to && row_left[ry] > 0 {
                    let base = x - wrap(x, w);
                    let stop = js_min(to, base + w) - base;
                    let mut at = free(next, (x - base) as usize);
                    while (at as f64) < stop {
                        let (cx, cy) = (base + at as f64 + 0.5, y + 0.5);
                        let c = nearest(p, cx, cy);
                        let ex = (c[0] * p[0][0] + c[1] * p[1][0] + c[2] * p[2][0] - cx).abs();
                        let ey = (c[0] * p[0][1] + c[1] * p[1][1] + c[2] * p[2][1] - cy).abs();
                        if !(ex > reach || ey > reach) {
                            let k = ry * wn + at;
                            own[k] = mark;
                            if let Some(over) = over.as_deref_mut() {
                                over[k * 2] = to_int32(base / w);
                                over[k * 2 + 1] = to_int32((y - row) / h);
                            }
                            next[at] = at as u32 + 1;
                            row_left[ry] -= 1;
                            left -= 1;
                        }
                        at = free(next, at + 1);
                    }
                    x = base + w;
                }
                y += 1.0;
            }
        }
    }
    if bare || left == 0 {
        return own;
    }
    let mut front: Vec<usize> = (0..own.len()).filter(|k| own[*k] != 0).collect();
    for _ in 0..MASK_GUTTER_PX {
        if front.is_empty() {
            break;
        }
        let mut grown = vec![];
        for &k in &front {
            let (x, y) = (k % wn, k / wn);
            let beside = [(x > 0).then(|| k - 1), (x + 1 < wn).then(|| k + 1), (y > 0).then(|| k - wn), (y + 1 < hn).then(|| k + wn)];
            for to in beside.into_iter().flatten() {
                if own[to] != 0 {
                    continue;
                }
                own[to] = own[k];
                if let Some(over) = over.as_deref_mut() {
                    over.copy_within(k * 2..k * 2 + 2, to * 2);
                }
                grown.push(to);
            }
        }
        front = grown;
    }
    own
}

/// A mask (a byte a texel) or a gradient (RGBA) worked out over a whole picture, and its hash once asked for.
struct Laid {
    data: Arc<Vec<u8>>,
    hash: OnceLock<String>,
}

impl Laid {
    fn hash(&self) -> &str {
        self.hash.get_or_init(|| sha256(&self.data))
    }
}

/// The masks and gradients last worked out, by a hash of all that goes into them, the longest unused first: an edit that
/// moves none of their texels finds them again. LAID_BYTES at most are kept, and the last one always.
static LAID: Mutex<Vec<(String, Arc<Laid>)>> = Mutex::new(Vec::new());
const LAID_BYTES: usize = 64 * 1024 * 1024;

fn laid_once(key: &str, make: &dyn Fn() -> Vec<u8>) -> Arc<Laid> {
    let lock = || LAID.lock().unwrap_or_else(PoisonError::into_inner);
    let had = lock().iter().find(|(k, _)| k == key).map(|(_, x)| x.clone());
    let x = had.unwrap_or_else(|| Arc::new(Laid { data: Arc::new(make()), hash: OnceLock::new() }));
    let mut all = lock();
    all.retain(|(k, _)| k != key);
    all.push((key.to_owned(), x.clone()));
    let mut bytes: usize = all.iter().map(|(_, y)| y.data.len()).sum();
    while bytes > LAID_BYTES && all.len() > 1 {
        bytes -= all.remove(0).1.data.len();
    }
    x
}

/// A mask or a gradient to be worked out: what it is known by (a hash of all that goes into it), and it.
struct ToLay<'a> {
    key: String,
    make: Making<'a>,
}

enum Making<'a> {
    /// At one go.
    Whole(Box<dyn Fn() -> Vec<u8> + 'a>),
    /// A slice at a time.
    Shape(Arc<shape_mask::Plan>),
}

impl ToLay<'_> {
    fn lay(&self) -> Arc<Laid> {
        match &self.make {
            Making::Whole(make) => laid_once(&self.key, make),
            Making::Shape(p) => laid_once(&self.key, &|| shape_mask::whole(p)),
        }
    }

    fn is_held(&self) -> bool {
        LAID.lock().unwrap_or_else(PoisonError::into_inner).iter().any(|(k, _)| *k == self.key)
    }

    /// One slice more of the work, and how much of it is done after that, 0 to 1.
    fn step(&self) -> f64 {
        let Making::Shape(p) = &self.make else {
            self.lay();
            return 1.0;
        };
        match shape_mask::step(p) {
            None => shape_mask::share_done(p),
            Some(data) => {
                let data = std::cell::Cell::new(data);
                laid_once(&self.key, &|| data.take());
                1.0
            }
        }
    }
}

/// Numbers as JSON text writes them.
fn put_nums(out: &mut String, l: &[f64]) {
    out.push('[');
    for (i, x) in l.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&if x.is_finite() { to_js_string(*x) } else { "null".to_owned() });
    }
    out.push(']');
}

/// A list as JSON text, each item written by `put`.
fn put_list<T>(out: &mut String, l: &[T], mut put: impl FnMut(&mut String, &T)) {
    out.push('[');
    for (i, x) in l.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        put(out, x);
    }
    out.push(']');
}

/// put_list's text added to a hash, an item at a time, so that the whole of it is never held.
fn hash_list<T>(out: &mut Sha256, l: &[T], mut put: impl FnMut(&mut String, &T)) {
    let mut s = "[".to_owned();
    for (i, x) in l.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        put(&mut s, x);
        out.add_text(&s);
        s.clear();
    }
    s.push(']');
    out.add_text(&s);
}

/// What layer `l`'s face-set mask and gradient are on texture `t`'s picture of `size`, where its faces lie in `d`, worked out
/// when asked; None for each it hasn't.
fn to_lay<'a>(entry: &Arc<SurfaceEntry>, d: &Arc<Design>, t: Option<&SurfaceTexture>, size: [u32; 2], l: &'a PaintLayer) -> Result<[Option<ToLay<'a>>; 2], SohError> {
    let g = gradient_of(l);
    if !lies_by_faces(l) && g.is_none() {
        return Ok([None, None]);
    }
    let [w, h] = size;
    let tris = t.map_or_else(|| Ok(Arc::default()), |t| sheet_tris(d, t, size))?;
    let key = |mut head: Sha256, rest: &str| {
        head.add_text(rest);
        hex(&head.digest())
    };
    let faces_alone = |faces: &[FaceOwn]| {
        let named = named_faces(faces);
        let on: Vec<bool> = tris.iter().map(|x| named.contains(&*x.face)).collect();
        let mut s = String::new();
        put_list(&mut s, &on, |s, x| s.push(if *x { '1' } else { '0' }));
        s.push(']');
        let key = key(tris.mask_head(size), &s);
        let tris = tris.clone();
        let make = move || owners_of(&tris, w, h, &|x| named.contains(&*x.face), false, None).into_iter().map(|i| if i != 0 && on[i as usize - 1] { 255 } else { 0 }).collect();
        ToLay { key, make: Making::Whole(Box::new(make)) }
    };
    let mask = match &l.mask {
        Some(LayerMask::Faces(faces)) => Some(faces_alone(faces)),
        Some(LayerMask::Shape(s)) => {
            let p = shape_mask::plan(d, entry, size, &tris, s)?;
            Some(ToLay { key: p.key.clone(), make: Making::Shape(p) })
        }
        _ => None,
    };
    let fill = g.map(|g| {
        let colors = [&g.colors[0], &g.colors[1]].map(|c| rgba_of(entry, c));
        let mut s = if g.radial { ",\"radial\"," } else { ",\"linear\"," }.to_owned();
        put_nums(&mut s, &g.from);
        s.push(',');
        put_nums(&mut s, &g.to);
        s.push(',');
        put_list(&mut s, &colors, |s, c| put_nums(s, &c.map(f64::from)));
        s.push(']');
        let key = key(tris.gradient_head(size), &s);
        let tris = tris.clone();
        ToLay { key, make: Making::Whole(Box::new(move || gradient_texels(g, colors, &tris, w, h))) }
    });
    Ok([mask, fill])
}

/// to_lay's two, worked out.
fn laid_of(entry: &Arc<SurfaceEntry>, d: &Arc<Design>, t: Option<&SurfaceTexture>, size: [u32; 2], l: &PaintLayer) -> Result<[Option<Arc<Laid>>; 2], SohError> {
    Ok(to_lay(entry, d, t, size, l)?.map(|x| x.map(|x| x.lay())))
}

/// A mask that a user is still choosing: layers are laid out as if layer `layer` had it, at `size` when that is given (a
/// smaller picture is there sooner).
#[derive(Clone)]
pub struct LaidAsIf {
    pub layer: Text,
    pub mask: Option<LayerMask>,
    pub size: Option<[u32; 2]>,
}

/// The layers of a stack and the size of their picture, with `as_if` in them.
fn shown_as<'a>(s: &'a PaintStack, as_if: Option<&LaidAsIf>) -> (Cow<'a, [PaintLayer]>, [u32; 2]) {
    let size = s.size.map(u32::from);
    let Some(x) = as_if else { return (Cow::Borrowed(&s.layers), size) };
    let mut layers = s.layers.clone();
    layers.iter_mut().filter(|l| l.id == x.layer).for_each(|l| l.mask.clone_from(&x.mask));
    (Cow::Owned(layers), x.size.unwrap_or(size))
}

/// The face-set masks and gradients of texture `t`'s layers, and the pictures of its recipe layers (as their `fill`, at the
/// stack's own size whatever `as_if` says), by layer id, for a caller to work out in one place and draw
/// with in another (stack_tile_drawer's `laid`), and a key that is another whenever a texel of them can be. Those of every
/// layer that isn't hidden, at opacity 0 too, as a slider can bring one up. With `have` the key they have now, `layers` is
/// None and nothing is worked out. None for a stack that has none, or can't be drawn. `as_if`: with one mask as it isn't set.
pub fn laid_layers(entry: &Arc<SurfaceEntry>, d: &Arc<Design>, t: &SurfaceTexture, have: Option<&str>, as_if: Option<&LaidAsIf>) -> Result<Option<LaidLayersResult>, SohError> {
    let TextureSource::Stack(id) = &t.source else { return Ok(None) };
    if stack_trouble(entry, &id.to_string()).is_some() {
        return Ok(None);
    }
    let Some(s) = stack_at(entry, id) else { return Ok(None) };
    let (layers, size) = shown_as(&s, as_if);
    let mut all = vec![];
    for l in layers.iter().filter(|l| l.visible && knows_colors(entry, l)) {
        let mut x = to_lay(entry, d, Some(t), size, l)?;
        if let Some(recipe) = recipe_key(entry, s.size, l) {
            let (s, key) = (&s, format!("recipe {}", sha256_text(&recipe)));
            let make = move || draw_recipe(entry, s, l).ok().flatten().map_or_else(Vec::new, |i| i.data.clone());
            x[1] = Some(ToLay { key, make: Making::Whole(Box::new(make)) });
        }
        if x.iter().any(Option::is_some) {
            all.push((&l.id, x));
        }
    }
    if all.is_empty() {
        return Ok(None);
    }
    let mut text = String::new();
    put_list(&mut text, &all, |s, (id, x)| {
        s.push('[');
        s.push_str(&stringify(&string_value(&id.to_units()), None));
        for x in x {
            s.push(',');
            put_hash(s, x.as_ref().map(|x| &*x.key));
        }
        s.push(']');
    });
    let key = sha256_text(&text);
    if have == Some(&key) {
        return Ok(Some(LaidLayersResult { key, layers: None }));
    }
    let layers = all.iter().map(|(id, [mask, fill])| {
        let data = |x: &Option<ToLay>| x.as_ref().map(|x| x.lay().data.clone());
        (id.to_string(), LaidLayer { mask: data(mask), fill: data(fill) })
    });
    Ok(Some(LaidLayersResult { key, layers: Some(layers.collect()) }))
}

/// Works out one slice more of what laid_layers would give for texture `t`, and says how much is done, of how much. A
/// host with a user waiting asks until all of it is, looks in between whether the answer is still wanted, and then asks
/// laid_layers, commit_mark or a commit, which find it done; one that stops asking has stopped the work. (1, 1) for a
/// texture with nothing to lay out.
pub fn lay_step(entry: &Arc<SurfaceEntry>, d: &Arc<Design>, t: &SurfaceTexture, as_if: Option<&LaidAsIf>) -> Result<(f64, f64), SohError> {
    let TextureSource::Stack(id) = &t.source else { return Ok((1.0, 1.0)) };
    let Some(s) = stack_at(entry, id).filter(|_| stack_trouble(entry, &id.to_string()).is_none()) else { return Ok((1.0, 1.0)) };
    // Only the masks by shape go in slices; the rest is left to laid_layers.
    let (layers, size) = shown_as(&s, as_if);
    let shapes: Vec<&PaintLayer> = layers.iter().filter(|l| l.visible && knows_colors(entry, l) && matches!(l.mask, Some(LayerMask::Shape(_)))).collect();
    // More than are kept at once would push one another out, and the work would never end.
    if shapes.is_empty() || shapes.len() * size[0] as usize * size[1] as usize > LAID_BYTES / 2 {
        return Ok((1.0, 1.0));
    }
    let of = shapes.len() as f64;
    for (i, l) in shapes.into_iter().enumerate() {
        let [Some(x), _] = to_lay(entry, d, Some(t), size, l)? else { continue };
        if !x.is_held() {
            // Those after it are asked about by the next call.
            return Ok((i as f64 + x.step(), of));
        }
    }
    Ok((of, of))
}

fn put_hash(out: &mut String, hash: Option<&str>) {
    match hash {
        Some(h) => {
            out.push('"');
            out.push_str(h);
            out.push('"');
        }
        None => out.push_str("null"),
    }
}

/// A hash of every face-set mask and gradient stack `s` of texture `t` draws with, as they come out texel by texel: where a face is doesn't count, only what its texels get. Call only when stack_trouble passed.
pub fn laid_hash(entry: &Arc<SurfaceEntry>, d: &Arc<Design>, t: &SurfaceTexture, s: &Arc<PaintStack>) -> Result<String, SohError> {
    let mut all = vec![];
    for l in s.layers.iter().filter(|l| drawn(l)) {
        all.push(laid_of(entry, d, Some(t), s.size.map(u32::from), l)?);
    }
    let mut text = String::new();
    put_list(&mut text, &all, |out, x| put_list(out, x, |out, x| put_hash(out, x.as_ref().map(|x| x.hash()))));
    Ok(sha256_text(&text))
}

// ------------------------------------------------------------------ drawing

/// A layer color as straight RGBA; call only when stack_trouble passed (a color the design hasn't is clear).
fn rgba_of(entry: &SurfaceEntry, c: &LayerColor) -> [u8; 4] {
    match c {
        LayerColor::Rgba(c) => *c,
        LayerColor::Name(n) => entry.colors.as_ref().and_then(|c| c.get(n)).map_or([0; 4], |[r, g, b]| [*r, *g, *b, 255]),
    }
}

/// The B(Cb, Cs) of a blend mode, each 0 to 1 (W3C Compositing and Blending Level 1, separable blend modes).
pub fn blended(mode: Blend, cb: f32, cs: f32) -> f32 {
    match mode {
        Blend::Multiply => cb * cs,
        Blend::Screen => (cb + cs) - (cb * cs),
        // Overlay is hard light with the two swapped: multiply on a dark backdrop, screen on a light one.
        Blend::Overlay if cb <= 0.5 => cs * (2.0 * cb),
        Blend::Overlay => blended(Blend::Screen, cs, 2.0 * cb - 1.0),
        Blend::Normal => cs,
    }
}

/// Each byte as a 32-bit fraction of 255.
static UNITS: [f32; 256] = {
    let mut all = [0.0; 256];
    let mut i = 0;
    while i < all.len() {
        all[i] = i as f32 / 255.0;
        i += 1;
    }
    all
};

#[inline]
fn unit(b: u8) -> f32 {
    UNITS[usize::from(b)]
}

/// What a layer gives a tile: its color there (a tile, one color, or a whole picture's RGBA).
enum Source<'a> {
    Tile(&'a [u8; TILE_BYTES]),
    Whole(&'a [u8]),
    Color([u8; 4]),
}

/// A layer's mask on a tile: a tile's alpha, or a byte a texel of the whole picture.
enum Mask<'a> {
    None,
    Tile(&'a [u8; TILE_BYTES]),
    Whole(&'a [u8]),
}

/// Where a tile lies on a picture `w` texels wide: its first texel, and how many of its columns and rows are on it.
struct Spot {
    x0: usize,
    y0: usize,
    cols: usize,
    rows: usize,
    w: usize,
}

fn spot(i: usize, w: u32, h: u32) -> Spot {
    let tw = tiles_of(w, h)[0] as usize;
    let (x0, y0) = (i % tw * SIDE, i / tw * SIDE);
    Spot { x0, y0, cols: SIDE.min(w as usize - x0), rows: SIDE.min(h as usize - y0), w: w as usize }
}

/// Lays one layer's tile on the sums `acc` (r, g, b, a, 0 to 1, straight).
fn lay_on(acc: &mut [[f32; 4]], src: &Source, mask: &Mask, l: &PaintLayer, at: &Spot) {
    // What each texel's alpha is weighed by: the opacity, and the mask after it.
    let opacity = l.opacity as f32;
    let mut masked = [0f32; SIDE];
    for y in 0..at.rows {
        let (row, from) = (y * SIDE, (at.y0 + y) * at.w + at.x0);
        let acc = &mut acc[row..row + at.cols];
        let weigh = &mut masked[..at.cols];
        match mask {
            Mask::Tile(t) => weigh.iter_mut().zip(&t.as_chunks::<4>().0[row..]).for_each(|(w, m)| *w = unit(m[3])),
            Mask::Whole(m) => weigh.iter_mut().zip(&m[from..]).for_each(|(w, m)| *w = unit(*m)),
            Mask::None => weigh.fill(1.0),
        }
        let mut lay = |texels: &[[u8; 4]]| acc.iter_mut().zip(texels).zip(&*weigh).for_each(|((to, s), m)| lay_texel(to, s, opacity, *m, l.blend));
        match src {
            Source::Tile(t) => lay(&t.as_chunks::<4>().0[row..]),
            Source::Whole(b) => lay(&b.as_chunks::<4>().0[from..]),
            Source::Color(c) => lay(&[*c; SIDE]),
        }
    }
}

#[inline]
fn lay_texel(to: &mut [f32; 4], s: &[u8; 4], opacity: f32, mask: f32, blend: Blend) {
    let color = [unit(s[0]), unit(s[1]), unit(s[2]), 0.0];
    if s[3] == 0 {
        // Nothing to lay. Color kept under a clear texel stays there, so a sheet that isn't painted on comes back as it was.
        if *to == [0.0; 4] {
            *to = color;
        }
        return;
    }
    let a = unit(s[3]) * opacity * mask;
    if a == 0.0 {
        return;
    }
    let ab = to[3];
    if ab == 0.0 || (a == 1.0 && blend == Blend::Normal) {
        *to = [color[0], color[1], color[2], a];
        return;
    }
    let under = ab * (1.0 - a);
    let ao = a + under;
    let mixed = if blend == Blend::Normal { color } else { std::array::from_fn(|k| (1.0 - ab) * color[k] + ab * blended(blend, to[k], color[k])) };
    // All four at once, the alpha put right after.
    *to = std::array::from_fn(|k| (a * mixed[k] + under * to[k]) / ao);
    to[3] = ao;
}

/// A gradient's colors over the whole picture: each texel's by its place on the hull, in feet, on the repeat of the picture
/// its triangle lies on (the first found, for faces that repeat it). Its colors are mixed weighed by their alpha, so one that
/// fades to clear keeps its color on the way, whatever color the clear end holds.
fn gradient_texels(g: &Gradient, colors: [[u8; 4]; 2], tris: &[SheetTri], w: u32, h: u32) -> Vec<u8> {
    let texels = w as usize * h as usize;
    let mut over = vec![0; texels * 2];
    let own = owners_of(tris, w, h, &|_| false, false, Some(&mut over));
    let mut out = vec![0; texels * 4];
    let [c0, c1] = colors.map(|c| c.map(f32::from));
    let run = [0, 1, 2].map(|k| g.to[k] - g.from[k]);
    let len2 = 0.0 + run[0] * run[0] + run[1] * run[1] + run[2] * run[2];
    let (wf, hf) = (f64::from(w), f64::from(h));
    for (p, px) in out.as_chunks_mut::<4>().0.iter_mut().enumerate().filter(|(p, _)| own[*p] != 0) {
        let t = &tris[own[p] as usize - 1];
        let (x, y) = ((p % w as usize) as f64, (p / w as usize) as f64);
        let b = nearest(&t.px, f64::from(over[p * 2]) * wf + x + 0.5, f64::from(over[p * 2 + 1]) * hf + y + 0.5);
        let (mut dot, mut far2) = (0.0, 0.0);
        for k in 0..3 {
            let q = b[0] * t.at[0][k] + b[1] * t.at[1][k] + b[2] * t.at[2][k] - g.from[k];
            dot += q * run[k];
            far2 += q * q;
        }
        let m = if len2 > 0.0 { js_max(0.0, js_min(1.0, if g.radial { (far2 / len2).sqrt() } else { dot / len2 })) as f32 } else { 1.0 };
        let (a0, a1) = ((1.0 - m) * c0[3], m * c1[3]);
        let a = a0 + a1;
        for k in 0..3 {
            // Clear all through: there is no color to weigh, so the two are mixed as they are.
            let v = if a > 0.0 { (a0 * c0[k] + a1 * c1[k]) / a } else { c0[k] + m * (c1[k] - c0[k]) };
            px[k] = js_round(f64::from(v)) as u8;
        }
        px[3] = js_round(f64::from(a)) as u8;
    }
    out
}

/// A layer as the drawer keeps it.
struct Shown {
    l: PaintLayer,
    raster: Option<Arc<crate::companion::Raster>>,
    mask: Option<Arc<crate::companion::Raster>>,
    mask_whole: Option<Arc<Vec<u8>>>,
    whole: Option<Arc<Vec<u8>>>,
    color: Option<[u8; 4]>,
}

/// Stack `stack` of the list as a drawer of its tiles: what stack_image draws, a tile at a time, so a caller can draw some
/// now and the rest later. The faces' texels a face-set mask and a gradient need are worked out once, here, or taken from
/// `laid` (laid_layers, which must hold each one at the stack's size) when it is given. None when it can't be drawn, as
/// stack_image's.
pub fn stack_tile_drawer(entry: &Arc<SurfaceEntry>, stack: &str, o: &StackTileDrawerO) -> Result<Option<TileDrawer<'static>>, SohError> {
    let id = Text::from(stack);
    // A recipe's picture that `laid` holds is drawn already, and may be of another size than the sheet it was laid on: a page
    // that draws its layers smaller for a while shrinks it with them.
    let held = |l: &PaintLayer| {
        let Some((laid, s)) = o.laid.as_ref().zip(stack_at(entry, &id)) else { return false };
        let texels = usize::from(s.size[0]) * usize::from(s.size[1]);
        l.recipe.is_some() && laid.get(&l.id.to_string()).and_then(|x| x.fill.as_ref()).is_some_and(|x| x.len() == texels * 4)
    };
    if trouble_but(entry, stack, &held).is_some() {
        return Ok(None);
    }
    let Some(s) = stack_at(entry, &id) else { return Ok(None) };
    if reads_faces(&s) && o.design.is_none() && o.laid.is_none() {
        return Ok(None);
    }
    let size = s.size.map(u32::from);
    let [w, h] = size;
    let texels = w as usize * h as usize;
    let t = entry.textures.iter().find(|x| matches!(&x.source, TextureSource::Stack(x) if *x == id));
    let mut layers = vec![];
    for l in s.layers.iter().filter(|l| drawn(l)) {
        let [mask_whole, whole] = if let Some(laid) = &o.laid {
            let given = laid.get(&l.id.to_string()).cloned().unwrap_or_default();
            let fits = |x: &Option<Arc<Vec<u8>>>, n: usize| x.as_ref().is_some_and(|x| x.len() == n);
            if (lies_by_faces(l) && !fits(&given.mask, texels)) || (gradient_of(l).is_some() && !fits(&given.fill, texels * 4)) {
                return Ok(None);
            }
            [given.mask, given.fill]
        } else if let Some(d) = &o.design {
            laid_of(entry, d, t, size, l)?.map(|x| x.map(|x| x.data.clone()))
        } else {
            [None, None]
        };
        let whole = match &l.recipe {
            Some(_) if held(l) => o.laid.as_ref().and_then(|laid| laid.get(&l.id.to_string())).and_then(|x| x.fill.clone()),
            Some(_) => {
                let Some(picture) = draw_recipe(entry, &s, l)? else { return Ok(None) };
                Some(Arc::new(picture.data.clone()))
            }
            None => whole,
        };
        layers.push(Shown {
            raster: l.file.as_ref().and_then(|f| pixels_at(entry, f)),
            mask: if let Some(LayerMask::File { file, .. }) = &l.mask { pixels_at(entry, file) } else { None },
            mask_whole,
            whole,
            color: if let Some(LayerFill::Color(c)) = &l.fill { Some(rgba_of(entry, c)) } else { None },
            l: l.clone(),
        });
    }
    let [tw, th] = tiles_of(w, h);
    let count = tw * th;
    let draw = move |i: u32| {
        let mut out = vec![0; TILE_BYTES];
        if i < count {
            draw_tile(&layers, i as usize, &spot(i as usize, w, h), &mut out);
        }
        out
    };
    Ok(Some(TileDrawer { w, h, count: f64::from(count), draw: Box::new(draw) }))
}

/// A texel's sums as bytes, each rounded half up.
#[cfg(target_arch = "wasm32")]
#[inline]
fn texel_of(&[r, g, b, a]: &[f32; 4]) -> [u8; 4] {
    use core::arch::wasm32::{f32x4, f32x4_add, f32x4_mul, f32x4_splat, i16x8_narrow_i32x4, i32x4_trunc_sat_f32x4, u32x4_extract_lane, u8x16_narrow_i16x8};
    let v = i32x4_trunc_sat_f32x4(f32x4_add(f32x4_mul(f32x4(r, g, b, a), f32x4_splat(255.0)), f32x4_splat(0.5)));
    let v = i16x8_narrow_i32x4(v, v);
    u32x4_extract_lane::<0>(u8x16_narrow_i16x8(v, v)).to_le_bytes()
}
#[cfg(not(target_arch = "wasm32"))]
fn texel_of(sum: &[f32; 4]) -> [u8; 4] {
    sum.map(|v| (v * 255.0 + 0.5) as u8)
}

fn draw_tile(layers: &[Shown], i: usize, at: &Spot, out: &mut [u8]) {
    let mut acc = vec![[0f32; 4]; SIDE * SIDE];
    let mut any = false;
    for x in layers {
        // A tile with nothing on it: the layer, or its mask, is clear here.
        let mask = match (&x.mask, &x.mask_whole) {
            (Some(m), _) => match &m.tiles[i] {
                Some(t) => Mask::Tile(&t.px),
                None => continue,
            },
            (None, Some(m)) => Mask::Whole(m),
            (None, None) => Mask::None,
        };
        let src = match (&x.raster, &x.whole, x.color) {
            (Some(r), ..) => match &r.tiles[i] {
                Some(t) => Source::Tile(&t.px),
                None => continue,
            },
            (None, Some(b), _) => Source::Whole(b),
            (None, None, Some(c)) => Source::Color(c),
            (None, None, None) => continue,
        };
        lay_on(&mut acc, &src, &mask, &x.l, at);
        any = true;
    }
    if !any {
        return;
    }
    for y in 0..at.rows {
        let row = y * SIDE..y * SIDE + at.cols;
        for (px, sum) in out.as_chunks_mut::<4>().0[row.clone()].iter_mut().zip(&acc[row]) {
            *px = texel_of(sum);
        }
    }
}

/// Stack `stack` of the list drawn to one picture, in full color; with `tiles`, only those tiles of it (by place, row by
/// row), the rest clear. None when it can't be drawn: a layer's pixels aren't loaded, or another of stack_trouble's reasons. A
/// face-set mask and a gradient lie where the faces' texels do, so a stack with one is drawn from the `design` given, and is
/// None without it.
pub fn stack_image(entry: &Arc<SurfaceEntry>, stack: &str, o: &StackImageO) -> Result<Option<Image>, SohError> {
    let Some(drawer) = stack_tile_drawer(entry, stack, &StackTileDrawerO { design: o.design.clone(), laid: None })? else { return Ok(None) };
    let mut out = Image::new(f64::from(drawer.w), f64::from(drawer.h), None)?;
    let mut put = |i: u32| {
        let tile = (drawer.draw)(i);
        let at = spot(i as usize, drawer.w, drawer.h);
        for y in 0..at.rows {
            out.data[((at.y0 + y) * at.w + at.x0) * 4..][..at.cols * 4].copy_from_slice(&tile[y * SIDE * 4..][..at.cols * 4]);
        }
    };
    match &o.tiles {
        None => (0..drawer.count as u32).for_each(put),
        Some(tiles) => tiles.iter().filter(|i| i.fract() == 0.0 && (0.0..drawer.count).contains(*i)).for_each(|i| put(*i as u32)),
    }
    Ok(Some(out))
}

fn size_of(size: &Vec2) -> [u32; 2] {
    size.map(|x| x as u32)
}

/// How many of the faces layer `l`'s mask names texture `t` has no face for: they cover nothing.
pub fn lost_mask_faces(d: &Arc<Design>, t: &SurfaceTexture, size: &Vec2, l: &PaintLayer) -> Result<f64, SohError> {
    let Some(faces) = mask_faces(l) else { return Ok(0.0) };
    let tris = sheet_tris(d, t, size_of(size))?;
    let there: HashSet<&str> = tris.iter().map(|x| &*x.face).collect();
    Ok(faces.iter().filter(|x| !there.contains(&*key_of(&x.on_mesh, &x.at))).count() as f64)
}

/// How much of each triangle of another face counts as showing a masked texel: its border, which neighbors share, doesn't.
const INNER: f64 = 0.95;

impl SheetTri {
    /// The triangle without its border on the picture.
    pub(super) fn inner(&self) -> SheetTri {
        let c = [0, 1].map(|k| (self.px[0][k] + self.px[1][k] + self.px[2][k]) / 3.0);
        SheetTri { px: self.px.map(|q| [c[0] + (q[0] - c[0]) * INNER, c[1] + (q[1] - c[1]) * INNER]), ..self.clone() }
    }
}

/// Whether faces layer `l`'s mask doesn't name show texels of texture `t` that the faces it names show: the layer shows on them too.
pub fn mask_is_shared(d: &Arc<Design>, t: &SurfaceTexture, size: &Vec2, l: &PaintLayer) -> Result<bool, SohError> {
    let Some(faces) = mask_faces(l) else { return Ok(false) };
    let named = named_faces(faces);
    let [w, h] = size_of(size);
    let (mine, rest): (Vec<SheetTri>, Vec<SheetTri>) = sheet_tris(d, t, [w, h])?.iter().map(SheetTri::inner).partition(|x| named.contains(&*x.face));
    if mine.is_empty() || rest.is_empty() {
        return Ok(false);
    }
    let [a, b] = [&mine, &rest].map(|l| owners_of(l, w, h, &|_| true, true, None));
    Ok(a.iter().zip(&b).any(|(a, b)| *a != 0 && *b != 0))
}

/// What to say of layer `l`'s face-set mask when other faces show its texels too.
pub fn shared_mask_note(t: &SurfaceTexture, l: &PaintLayer) -> String {
    format!(
        "Some other faces show the same texels of {} as the faces in the mask of {}, so {} shows on them too. Texels of their own for the masked faces would keep it off the rest.",
        t.name, l.name, l.name
    )
}
