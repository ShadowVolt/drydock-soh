// SPDX-License-Identifier: MIT
//! Textures as the renderer samples them: a palette's images and library textures decoded as the game loads them, their mip
//! levels, nearest and trilinear texels, the effects' frames and the game's own pictures.

use crate::format::design::{Design, DesignType};
use crate::format::errors::SohError;
use crate::format::header::{Png, Slot, PALETTE_SIZE};
use crate::format::props::{decode_props, DesignProps};
use crate::geometry::png::{decode_png, pixel_rgba, PNG_DECODE_LIMIT_PIXELS};
use crate::js::jsmath;
use crate::js::jsnum::{fround, js_max, js_min, js_round};
use crate::planned::Makers;
use crate::render::effect_clock::{effect_image, EffectClock, EffectDesign, EffectState, EFFECT_CLOCK_START};
use crate::render::library::{bundled_library_texture, bundled_picture, library_texture_rule, LibraryTextureRuleWrapV};
use crate::render::lighting::DISCARD_ALPHA;
use crate::render::textures::{DECALS_ID, DECALS_THUMB, DECALS_THUMB_SIZE, LIBRARY_COLORS};
use crate::vec3::{each, Vec3};
use std::sync::{Arc, Mutex, OnceLock, PoisonError, Weak};

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// The most bytes a palette's custom images may take as textures (RGBA): 2^30, every slot a 4096x4096 image and 64 MiB
/// more. Drydock writes palette images of at most 2048 px, but a file made elsewhere may hold larger ones (the game scales
/// them down when it opens the design), and those still show. A slot past it shows its library texture, as one that
/// doesn't decode does.
pub const PALETTE_TEXTURE_LIMIT_BYTES: f64 = 1073741824.0;

/// What a palette slot shows, by the palette's bytes alone (slot_sources).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum SlotSource {
    /// The slot's custom image. `fallback` is what the slot shows if it doesn't decode: its library texture, slot 1 the hull
    /// material's plate (OpenShoresMain@ae5f268 src/lib/data/designs/auscdesign.cpp:1765-1777).
    Image { slot: u8, fallback: SlotLibrary },
    Library(SlotLibrary),
    /// The design has no palette entry for the slot.
    None,
}

/// Library texture `id`, the id shown (library_texture_rule); `plate`: slot 1's hull-material plate.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct SlotLibrary {
    pub id: u16,
    pub plate: bool,
}

/// One mip level: RGBA, top row first.
#[derive(Clone)]
pub struct Level {
    pub w: u32,
    pub h: u32,
    pub px: Arc<[u8]>,
}

/// A decoded texture. Held as an `Arc<Texture>`.
#[derive(Clone)]
pub struct Texture {
    pub w: u32,
    pub h: u32,
    /// RGBA bytes, top row first.
    pub px: Arc<[u8]>,
    /// The alpha-weighted average color (0..1).
    pub avg: Vec3,
    /// Some texel has alpha at or below the game's discard threshold (0.01, OpenShoresMain@5972fc2
    /// src/lib/atom/entities/design/dadesigner.cpp:3183).
    pub cut: bool,
    /// UVs past the top or bottom show the edge row instead of repeating (library ids 122 to 128: clampEdges 3,
    /// OpenShoresMain@5972fc2 src/lib/graphics/augleffects.cpp:672-693, 1196-1200).
    pub clamp_v: bool,
    /// UVs past the left or right show the edge column (text and screens: CreateTextureFromBitmap's clampEdges,
    /// OpenShoresMain@5972fc2 src/lib/graphics/augleffects.cpp:1190-1195).
    pub clamp_u: bool,
    /// No mip levels: GL_LINEAR however small it is drawn (NameAndBind without mipMap, OpenShoresMain@5972fc2
    /// src/lib/graphics/augleffects.cpp:4031-4037).
    pub no_mips: bool,
    /// Its levels, once asked for.
    mips: OnceLock<Vec<Level>>,
    /// Itself clamped both ways, without levels, or both (as_drawn), so each one's levels are made once.
    drawn: [OnceLock<Arc<Texture>>; 3],
}

impl Texture {
    /// The texture clamped both ways (`clamp`) or without mip levels (`no_mips`), one of each kept with it.
    pub(crate) fn as_drawn(self: &Arc<Texture>, clamp: bool, no_mips: bool) -> Arc<Texture> {
        let Some(at) = (usize::from(clamp) + 2 * usize::from(no_mips)).checked_sub(1) else { return self.clone() };
        let made = || Arc::new(Texture { clamp_u: self.clamp_u || clamp, clamp_v: self.clamp_v || clamp, no_mips: self.no_mips || no_mips, ..self.bare() });
        self.drawn[at].get_or_init(made).clone()
    }

    /// The same picture with nothing worked out from it yet.
    fn bare(&self) -> Texture {
        Texture { px: self.px.clone(), mips: OnceLock::new(), drawn: Default::default(), ..*self }
    }
}

#[derive(Clone, Default)]
pub struct SlotTextures {
    /// One texture per palette slot (15).
    pub slots: Vec<Arc<Texture>>,
    /// Per slot, whether it shows the Decals atlas (whose flat color is sampled at a triangle's UV centroid).
    pub atlas: Vec<bool>,
    /// Whether a library texture was asked for and the library was not found (its average color stands in).
    pub library_missing: bool,
    /// The slots whose custom image doesn't decode, or is too large to, so their library texture stands in.
    pub undecoded: Vec<u8>,
    /// The slots whose custom image would take the palette's textures past their total, so their library texture stands in.
    pub over_total: Vec<u8>,
    /// What each slot draws: slot_sources', with the library texture of a slot whose custom image stands down.
    pub sources: Vec<SlotSource>,
}

/// A library texture's pixels as the game loads it, at the mip level that fits (library_texture_image).
#[derive(Clone)]
pub struct LibraryTextureImage {
    pub id: u16,
    pub shown_id: u16,
    pub w: u32,
    pub h: u32,
    /// RGBA, top row first, the rule's cut applied.
    pub px: Arc<[u8]>,
    /// 0, or the mip level used to fit the size asked.
    pub level: usize,
    pub wrap_v: LibraryTextureRuleWrapV,
}

/// A texture of RGBA bytes, repeating both ways, with mip levels.
pub fn from_rgba(w: u32, h: u32, px: impl Into<Arc<[u8]>>) -> Texture {
    let px = px.into();
    let (mut sum, mut a, mut cut) = ([0.0; 3], 0.0, false);
    for p in px.as_chunks::<4>().0 {
        let alpha = f64::from(p[3]);
        cut |= alpha <= (DISCARD_ALPHA * 255.0).floor();
        for k in 0..3 {
            sum[k] += f64::from(p[k]) * alpha;
        }
        a += alpha;
    }
    let avg = if a > 0.0 { sum.map(|s| s / a / 255.0) } else { [0.5; 3] };
    Texture { w, h, px, avg, cut, clamp_v: false, clamp_u: false, no_mips: false, mips: OnceLock::new(), drawn: Default::default() }
}

/// A flat one-texel texture of color c (0..255).
pub fn solid_texture(c: &Vec3) -> Texture {
    from_rgba(1, 1, [c[0] as u8, c[1] as u8, c[2] as u8, 255])
}

/// PNG bytes decoded to a texture; refuses bytes that don't decode.
pub fn decode_texture(png: &[u8]) -> Result<Texture, SohError> {
    let img = decode_png(png, None)?;
    let (w, h) = (img.width, img.height);
    let mut px = vec![0; w as usize * h as usize * 4];
    let mut texels = px.as_chunks_mut::<4>().0.iter_mut();
    for y in 0..h {
        for (x, to) in (0..w).zip(&mut texels) {
            *to = each(pixel_rgba(&img, x, y), |v| js_round(v * 255.0) as u8);
        }
    }
    Ok(from_rgba(w, h, px))
}

/// A coordinate within a repeat, or held at the edges.
fn within(x: f64, clamp: bool) -> f64 {
    if clamp { js_max(0.0, js_min(1.0, x)) } else { x - x.floor() }
}

/// The texel at (u, v), nearest, as r, g, b, a (0..1). UVs repeat; v runs up from the bottom row. A coordinate that isn't
/// finite gives the texture's average color, opaque.
pub fn sample(t: &Texture, u: f64, v: f64) -> [f64; 4] {
    if !u.is_finite() || !v.is_finite() {
        return [t.avg[0], t.avg[1], t.avg[2], 1.0];
    }
    let (fu, fv) = (u - u.floor(), within(v, t.clamp_v));
    let x = ((fu * f64::from(t.w)).floor() as usize).min(t.w as usize - 1);
    let y = (((1.0 - fv) * f64::from(t.h)).floor() as usize).min(t.h as usize - 1);
    each(t.px.as_chunks::<4>().0[y * t.w as usize + x], |v| f64::from(v) / 255.0)
}

/// A texture's levels, 0 first, each half the last (rounded down, at least 1), the mean of the texels it covers:
/// glGenerateMipmap's box filter, color and alpha apart.
pub fn mip_levels(t: &Texture) -> &[Level] {
    t.mips.get_or_init(|| {
        let mut levels = vec![Level { w: t.w, h: t.h, px: t.px.clone() }];
        while let Some(a) = levels.last().filter(|a| !t.no_mips && (a.w, a.h) != (1, 1)) {
            let (w, h, from) = ((a.w >> 1).max(1), (a.h >> 1).max(1), a.px.as_chunks::<4>().0);
            let mut px = Vec::with_capacity(w as usize * h as usize * 4);
            for y in 0..h {
                let rows = each([2 * y, 2 * y + 1], |y| y.min(a.h - 1) as usize * a.w as usize);
                for x in 0..w {
                    let [x0, x1] = each([2 * x, 2 * x + 1], |x| x.min(a.w - 1) as usize);
                    let four = [from[rows[0] + x0], from[rows[0] + x1], from[rows[1] + x0], from[rows[1] + x1]];
                    px.extend_from_slice(&each([0, 1, 2, 3], |k| ((u32::from(four[0][k]) + u32::from(four[1][k]) + u32::from(four[2][k]) + u32::from(four[3][k]) + 2) >> 2) as u8));
                }
            }
            levels.push(Level { w, h, px: px.into() });
        }
        levels
    })
}

/// The level of detail of a pixel's footprint, given how u and v change over a pixel across and a pixel down: log2 of its
/// longer side in texels.
pub fn lod_of(t: &Texture, dudx: f64, dvdx: f64, dudy: f64, dvdy: f64) -> f64 {
    let (w, h) = (f64::from(t.w), f64::from(t.h));
    let (ax, ay, bx, by) = (dudx * w, dvdx * h, dudy * w, dvdy * h);
    let m = js_max(ax * ax + ay * ay, bx * bx + by * by);
    if m > 0.0 { jsmath::log2(m) / 2.0 } else { f64::NEG_INFINITY }
}

/// GL_LINEAR in one level, added into out times k, each sum kept by `kept`; u and v are within a repeat.
fn add_linear(t: &Texture, (w, h, px): (u32, u32, &[u8]), [u, v]: [f64; 2], k: f64, out: &mut [f64; 4], kept: &impl Fn(f64) -> f64) {
    let wrap = |i: i64, n: i64, clamp: bool| (if clamp { i.clamp(0, n - 1) } else if i < 0 { i + n } else if i >= n { i - n } else { i }) as usize;
    let (fx, fy) = (u * f64::from(w) - 0.5, (1.0 - v) * f64::from(h) - 0.5);
    let (ix, iy) = (fx.floor(), fy.floor());
    let (ax, ay) = (fx - ix, fy - iy);
    let xs = each([ix as i64, ix as i64 + 1], |x| wrap(x, i64::from(w), t.clamp_u));
    let ys = each([iy as i64, iy as i64 + 1], |y| wrap(y, i64::from(h), t.clamp_v) * w as usize);
    let px = px.as_chunks::<4>().0;
    let [p, q, r, s] = each([px[ys[0] + xs[0]], px[ys[0] + xs[1]], px[ys[1] + xs[0]], px[ys[1] + xs[1]]], |p| each(p, f64::from));
    let (a, b, c, d) = (((1.0 - ax) * (1.0 - ay) * k) / 255.0, (ax * (1.0 - ay) * k) / 255.0, ((1.0 - ax) * ay * k) / 255.0, (ax * ay * k) / 255.0);
    for m in 0..4 {
        out[m] = kept(out[m] + p[m] * a + q[m] * b + r[m] * c + s[m] * d);
    }
}

fn filtered(t: &Texture, u: f64, v: f64, lod: f64, kept: impl Fn(f64) -> f64) -> [f64; 4] {
    if !u.is_finite() || !v.is_finite() {
        return each(sample(t, u, v), kept);
    }
    let mut out = [0.0; 4];
    let at = [within(u, t.clamp_u), within(v, t.clamp_v)];
    if lod.is_nan() || lod <= 0.0 || t.no_mips || (t.w == 1 && t.h == 1) {
        add_linear(t, (t.w, t.h, &t.px), at, 1.0, &mut out, &kept);
        return out;
    }
    let levels = mip_levels(t);
    let top = (levels.len() - 1) as f64;
    let l = js_min(top, lod);
    let i = js_min(top, l.floor());
    let f = l - i;
    let level = |i: usize| (levels[i].w, levels[i].h, &levels[i].px[..]);
    add_linear(t, level(i as usize), at, 1.0 - f, &mut out, &kept);
    if f > 0.0 {
        add_linear(t, level(i as usize + 1), at, f, &mut out, &kept);
    }
    out
}

/// The filtered texel at (u, v) at level of detail lod (lod_of): GL_LINEAR at level 0 when magnified (lod <= 0), else
/// GL_LINEAR_MIPMAP_LINEAR between the two nearest levels, as r, g, b, a (0..1). A coordinate that isn't finite gives the
/// texture's average color, opaque.
pub fn sample_filtered(t: &Texture, u: f64, v: f64, lod: f64) -> [f64; 4] {
    filtered(t, u, v, lod, |x| x)
}

/// The same with each level's share kept as a 32-bit float, as where the original writes into a Float32Array.
pub fn sample_filtered_f32(t: &Texture, u: f64, v: f64, lod: f64) -> [f32; 4] {
    each(filtered(t, u, v, lod, fround), |x| x as f32)
}

// ------------------------------------------------------------------ the library

fn base64(s: &str) -> Vec<u8> {
    let (mut out, mut acc, mut bits) = (vec![], 0u32, 0);
    for ch in s.bytes() {
        let v = match ch {
            b'A'..=b'Z' => ch - b'A',
            b'a'..=b'z' => ch - b'a' + 26,
            b'0'..=b'9' => ch - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => continue,
        };
        acc = (acc << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    out
}

/// The baked 64×64 Decals thumbnail, the stand-in for the atlas without the library.
fn decals_thumb() -> Arc<Texture> {
    static THUMB: OnceLock<Arc<Texture>> = OnceLock::new();
    let n = DECALS_THUMB_SIZE as u32;
    let made = || from_rgba(n, n, base64(DECALS_THUMB).as_chunks::<3>().0.iter().flat_map(|[r, g, b]| [*r, *g, *b, 255]).collect::<Vec<u8>>());
    THUMB.get_or_init(|| Arc::new(made())).clone()
}

const NEUTRAL8: Vec3 = [158.0; 3];

/// A library texture's image, decoded as the game loads id `id` (library_texture_rule): Old Spacecraft's texels at alpha 51
/// or below made clear, their RGB kept, before any mip level is made; ids 122 to 128 clamped up and down. Refuses one that
/// doesn't decode.
pub fn library_image(id: u16, png: &[u8]) -> Result<Texture, SohError> {
    let rule = library_texture_rule(id);
    let mut t = decode_texture(png)?;
    if let Some(clear) = rule.clear_at_or_below {
        let mut px = t.px.to_vec();
        px.as_chunks_mut::<4>().0.iter_mut().filter(|p| p[3] <= clear).for_each(|p| p[3] = 0);
        t = from_rgba(t.w, t.h, px);
    }
    t.clamp_v = rule.wrap_v == LibraryTextureRuleWrapV::Clamp;
    Ok(t)
}

/// A library texture by TEX_LIBRARY id, from the image bundled with the core (bundled_library_texture), loaded as the game
/// loads that id; an id past the end shows ConstructionZone. Only where the bundle wasn't given or can't be read is it the
/// id's baked average color (the Decals thumbnail for Decals), counted as the library missing: the answer's second is false.
pub fn library_texture(id: u16) -> (Arc<Texture>, bool) {
    let shown = library_texture_rule(id).shown_id;
    let file = bundled_library_texture(shown);
    if let Some(t) = file.and_then(|f| f.made.get_or_init(|| library_image(shown, &f.bytes).ok().map(Arc::new)).clone()) {
        return (t, true);
    }
    if f64::from(shown) == DECALS_ID {
        return (decals_thumb(), false);
    }
    (Arc::new(solid_texture(LIBRARY_COLORS.get(usize::from(shown)).unwrap_or(&NEUTRAL8))), false)
}

/// `png` decoded as the game loads id `id`, at the largest mip level whose sides are both at most `max_size` (no limit when
/// left out): the cut applied to the image first, then the levels made from it, as GL builds them after the upload.
/// Refuses one that doesn't decode.
pub fn library_texture_image(id: u16, png: &[u8], max_size: Option<f64>) -> Result<LibraryTextureImage, SohError> {
    let rule = library_texture_rule(id);
    let t = library_image(rule.shown_id, png)?;
    let max = max_size.unwrap_or(f64::INFINITY);
    let fits = |w: u32, h: u32| f64::from(w) <= max && f64::from(h) <= max;
    let made = |level: usize, w: u32, h: u32, px: &Arc<[u8]>| LibraryTextureImage { id, shown_id: rule.shown_id, w, h, px: px.clone(), level, wrap_v: rule.wrap_v };
    // The levels are made only when the image itself doesn't fit.
    if fits(t.w, t.h) {
        return Ok(made(0, t.w, t.h, &t.px));
    }
    let levels = mip_levels(&t);
    let level = levels.iter().position(|l| fits(l.w, l.h)).unwrap_or(levels.len() - 1);
    Ok(made(level, levels[level].w, levels[level].h, &levels[level].px))
}

// ------------------------------------------------------------------ the game's pictures

/// Whether effect `effect` shows a picture at all (effect_image names one in High).
pub fn effect_shows(effect: f64) -> bool {
    effect_image(effect, EffectState::High, &EFFECT_CLOCK_START, 0.0, &EffectDesign::default()).is_some()
}

/// The frame effect `effect` shows in state `state` at clock `clock` and time `ms` (effect_image, the one mapping of effect
/// numbers to the game's frame files), bundled with the core; None when it shows nothing (or the bundle can't be read).
/// Left out: High at the clock's start, the "…1.png" frame.
pub fn effect_texture(effect: f64, state: Option<EffectState>, clock: Option<&EffectClock>, ms: Option<f64>, design: &EffectDesign) -> Option<Arc<Texture>> {
    game_image(&effect_image(effect, state.unwrap_or(EffectState::High), clock.unwrap_or(&EFFECT_CLOCK_START), ms.unwrap_or(0.0), design)?)
}

/// `t` enlarged to w x h as Qt's QImage::scaled with Qt::SmoothTransformation enlarges an opaque image (the behavior, worked
/// from Qt 5's documented results, not its code): each destination pixel's center mapped back into the source with 16.16
/// fixed-point steps of sw / dw, offset half a source pixel, blended between the two nearest source pixels each way with
/// 8-bit weights (the fraction's top 8 bits; 0 at and past the edges, which repeat the edge pixel), each channel
/// (a x (256 - f) + b x f) >> 8, down then across. Matches the client's own Qt5Gui.dll (Qt 5.15.19) byte for byte on
/// ImperiumFlag.png to 512 x 328. For an opaque picture only: one with alpha would be premultiplied first, which this
/// doesn't do. Refuses to shrink.
pub fn smooth_enlarge(t: &Texture, w: u32, h: u32) -> Result<Texture, SohError> {
    if w < t.w || h < t.h {
        return Err(SohError::arg(format!("smoothEnlarge: {w} x {h} does not enlarge {} x {}", t.w, t.h)));
    }
    // Per destination index: the source index and the 8-bit weight of the next one.
    let steps = |s: u32, d: u32| -> Vec<(usize, u32)> {
        let (s, d) = (i64::from(s), i64::from(d));
        let (start, inc) = ((0x8000 * s) / d - 0x8000, (s * 65536) / d);
        (0..d)
            .map(|i| {
                let val = start + i * inc;
                let pos = val.div_euclid(65536);
                (pos.max(0) as usize, if pos < 0 || pos >= s - 1 { 0 } else { val.div_euclid(256).rem_euclid(256) as u32 })
            })
            .collect()
    };
    let (xs, ys, src, tw) = (steps(t.w, w), steps(t.h, h), t.px.as_chunks::<4>().0, t.w as usize);
    let mix = |a: u8, b: u8, f: u32| ((u32::from(a) * (256 - f) + u32::from(b) * f) >> 8) as u8;
    let mut out = Vec::with_capacity(w as usize * h as usize * 4);
    for (y, fy) in ys {
        // Down each column first, then across: the order the client's Qt blends a pixel between four (its result differs by
        // 1 in places from across-then-down).
        let down = |x: usize, k: usize| if fy > 0 { mix(src[y * tw + x][k], src[(y + 1) * tw + x][k], fy) } else { src[y * tw + x][k] };
        for (x, fx) in &xs {
            out.extend((0..4).map(|k| if *fx == 0 { down(*x, k) } else { mix(down(*x, k), down(x + 1, k), *fx) }));
        }
    }
    Ok(from_rgba(w, h, out))
}

/// DgEmpire::FlagImageMax (OpenShoresMain@1c4a45c src/lib/data/core/dgempire.h:1176-1179).
const FLAG_IMAGE_MAX: u32 = 512;

/// The single-user designer's flag as AuApp::InitDesignerMode makes it: the PNG scaled to fit 512 x 512, its aspect kept
/// (QSize::scaled's integer rule), with Qt::SmoothTransformation (OpenShoresMain@1c4a45c src/lib/client/core/auapp.cpp:
/// 915-916): ImperiumFlag.png's 64 x 41 becomes 512 x 328. A picture already past that is left as it is (the bundled one
/// never is). None when the bytes don't decode. The caller keeps the answer beside the flag.
pub fn designer_mode_flag(png: &[u8]) -> Option<Texture> {
    let small = decode_texture(png).ok()?;
    let across = (u64::from(FLAG_IMAGE_MAX) * u64::from(small.w) / u64::from(small.h)) as u32;
    let up = (u64::from(FLAG_IMAGE_MAX) * u64::from(small.h) / u64::from(small.w)) as u32;
    let (w, h) = if across > FLAG_IMAGE_MAX { (FLAG_IMAGE_MAX, up) } else { (across, FLAG_IMAGE_MAX) };
    if w >= small.w && h >= small.h { smooth_enlarge(&small, w, h).ok() } else { Some(small) }
}

/// One of the game's images drawn on or for a design (PICTURE_FILES), by its file name, decoded from the copy bundled with
/// the core (bundled_picture); None for another name, or when it wasn't given or doesn't decode.
pub fn game_image(f: &str) -> Option<Arc<Texture>> {
    let file = bundled_picture(f)?;
    file.made.get_or_init(|| if f.ends_with(".bmp") { decode_bmp(&file.bytes) } else { decode_texture(&file.bytes) }.ok().map(Arc::new)).clone()
}

/// An uncompressed BMP of 24 or 32 bits (the game's console pictures; the fourth byte says nothing); refuses what isn't one.
pub fn decode_bmp(b: &[u8]) -> Result<Texture, SohError> {
    let bad = || SohError::new("this BMP can't be read: only whole, uncompressed ones of 24 or 32 bits are");
    let u32_at = |i: usize| b.get(i..).and_then(|b| b.first_chunk::<4>()).map(|b| u32::from_le_bytes(*b)).ok_or_else(bad);
    if b.len() < 54 || !b.starts_with(b"BM") {
        return Err(bad());
    }
    let (at, w, rows) = (u32_at(10)? as usize, u32_at(18)? as i32, u32_at(22)? as i32);
    let h = rows.unsigned_abs();
    let bits = u16::from_le_bytes([b[28], b[29]]);
    if !matches!(bits, 24 | 32) || u32_at(30)? != 0 || w < 1 || h < 1 || f64::from(w) * f64::from(h) > PNG_DECODE_LIMIT_PIXELS {
        return Err(bad());
    }
    let (w, n) = (w as u32, h as usize);
    let each = usize::from(bits / 8);
    let stride = (w as usize * each).next_multiple_of(4);
    let rows_of = b.get(at..).filter(|b| b.len() >= stride * n).ok_or_else(bad)?;
    let mut px = Vec::with_capacity(w as usize * n * 4);
    for y in 0..n {
        let r = stride * if rows > 0 { n - 1 - y } else { y };
        px.extend(rows_of[r..r + each * w as usize].chunks_exact(each).flat_map(|p| [p[2], p[1], p[0], 255]));
    }
    Ok(from_rgba(w, h, px))
}

// ------------------------------------------------------------------ a palette

/// What an image of a palette knows of its texture. It doesn't hold it, as every undo step with the image would then hold it
/// too: the scenes drawn with it do, and PALETTE.
#[derive(Default)]
pub struct Decoded(Mutex<DecodedAs>);

#[derive(Default)]
enum DecodedAs {
    #[default]
    NotYet,
    /// It doesn't decode.
    Never,
    Was(Weak<Texture>),
}

/// A custom palette image, decoded once for as long as its texture is held; None when it doesn't decode.
fn custom_texture(png: &Png) -> Option<Arc<Texture>> {
    let mut known = png.memo.get_or_init(Box::default).texture.0.lock().unwrap_or_else(PoisonError::into_inner);
    let held = match &*known {
        DecodedAs::Never => return None,
        DecodedAs::Was(t) => t.upgrade(),
        DecodedAs::NotYet => None,
    };
    if held.is_some() {
        return held;
    }
    let t = decode_texture(&png.bytes).ok().map(Arc::new);
    *known = t.as_ref().map_or(DecodedAs::Never, |t| DecodedAs::Was(Arc::downgrade(t)));
    t
}

/// The custom images of the palette asked for last, so that the next version of a design finds them, and whether it was asked
/// for since cool_palette was here last.
static PALETTE: Mutex<(Vec<Arc<Texture>>, bool)> = Mutex::new((Vec::new(), false));

fn keep_palette(images: Vec<Arc<Texture>>) {
    let was = std::mem::replace(&mut *PALETTE.lock().unwrap_or_else(PoisonError::into_inner), (images, true));
    drop(was);
}

/// Lets go of the palette asked for last when nobody asked since the call before (own_textures.rs cool_pictures).
pub(crate) fn cool_palette() {
    let mut held = PALETTE.lock().unwrap_or_else(PoisonError::into_inner);
    let was = if held.1 { vec![] } else { std::mem::take(&mut held.0) };
    held.1 = false;
    drop(held);
    drop(was);
}

/// The hull material's plate (OpenShoresMain@ae5f268 src/lib/data/designs/auscdesign.cpp:1738-1763, ids at
/// OpenShoresMain@ae5f268 src/lib/graphics/augleffects.cpp:828-868), by hull module commodity id (OpenShoresMain@5972fc2
/// src/lib/global/world/dbcommodity.h:436, 479-480, 819-822). Unknown ids fall to wood, as the switch's default does.
fn plate_of(module: u16) -> u16 {
    match module {
        237 => 57,  // CID_MetalHullModule: MetalPlateBox
        280 => 108, // Magmium: MagmiumPlateBox
        281 => 111, // Vulcium: VulciumPlateBox
        636 => 103, // Lumber: WoodSiding
        637 => 116, // Stone: StoneWall
        638 => 117, // Adamantine: AdamantinePlateBox
        _ => 48,    // Wood: LogsRough
    }
}

/// The texture library id slot 1 shows when it has no custom image: the plate of the design's hull module.
pub fn hull_plate_id(d: &Design) -> u16 {
    plate_of(match decode_props(&d.head) {
        Ok(Some(DesignProps::Spacecraft(pre, _))) => pre.modules.hull,
        Ok(Some(DesignProps::Building(pre, _))) => pre.modules.hull,
        // Undecodable properties: a new design's module (Metal for spacecraft, OpenShoresMain@5972fc2
        // src/lib/data/designs/auscmodules.h:35; Stone for buildings, OpenShoresMain@5972fc2
        // src/lib/data/designs/aubdmodules.h:32).
        _ if d.head.design_type == DesignType::Spacecraft => 237,
        _ => 637,
    })
}

/// How a slot's custom image fares by its header: fits, past the decoder's limit, or past the palette's texture total.
#[derive(Clone, Copy, PartialEq)]
enum ImageFit {
    Fits,
    TooLarge,
    OverTotal,
}

/// Each slot's ImageFit (None without an image), in slot order, by the images' headers alone: an image past
/// PNG_DECODE_LIMIT_PIXELS can't decode; one that would take the images before it past `limit` (4 bytes a pixel, the same
/// bytes counted once) isn't drawn. An image that fits may still fail to decode: that is the renderer's to find.
fn image_fits(palette: &[Slot; PALETTE_SIZE], limit: f64) -> [Option<ImageFit>; PALETTE_SIZE] {
    let mut held: Vec<&Arc<Png>> = vec![];
    let mut total = 0.0;
    palette.each_ref().map(|s| {
        let png = &s.image.as_ref()?.png;
        let side = |at: usize| png.bytes.get(at..).and_then(|b| b.first_chunk::<4>()).map(|b| f64::from(u32::from_be_bytes(*b)));
        let px = side(16).zip(side(20)).map(|(w, h)| w * h);
        if px.is_some_and(|px| px > PNG_DECODE_LIMIT_PIXELS) {
            return Some(ImageFit::TooLarge);
        }
        let n = if held.iter().any(|h| Arc::ptr_eq(h, png)) { 0.0 } else { 4.0 * px.unwrap_or(0.0) };
        if total + n > limit {
            return Some(ImageFit::OverTotal);
        }
        held.push(png);
        total += n;
        Some(ImageFit::Fits)
    })
}

/// What each of the 15 palette slots shows, in ShaderTexturePalette's order (OpenShoresMain@ae5f268
/// src/lib/data/designs/auscdesign.cpp:1735-1779): a custom image wins, with the library texture it falls back to; slot 1
/// without one shows the hull material's plate (hull_plate_id); any other slot its library texture, an id past the end
/// shown as ConstructionZone. By the palette's bytes alone: an image whose header puts it past the decoder's limit, or the
/// images before it past `limit_bytes` (PALETTE_TEXTURE_LIMIT_BYTES when left out), shows its library texture here, as
/// slot_textures draws it; whether the rest decode is the renderer's to find.
pub fn slot_sources(d: &Arc<Design>, limit_bytes: Option<f64>) -> Vec<SlotSource> {
    sources_of(d, &image_fits(&d.head.header.slots, limit_bytes.unwrap_or(PALETTE_TEXTURE_LIMIT_BYTES)))
}

fn sources_of(d: &Design, fits: &[Option<ImageFit>; PALETTE_SIZE]) -> Vec<SlotSource> {
    let library = |i: usize, s: &Slot| SlotLibrary { id: library_texture_rule(if i == 1 { hull_plate_id(d) } else { s.tex_lib_id }).shown_id, plate: i == 1 };
    let source = |(i, s): (usize, &Slot)| match fits[i] {
        Some(ImageFit::Fits) => SlotSource::Image { slot: i as u8, fallback: library(i, s) },
        _ => SlotSource::Library(library(i, s)),
    };
    d.head.header.slots.iter().enumerate().map(source).collect()
}

/// The textures a design's palette shows, in slot order (slot_sources). A custom image that doesn't decode is as one that
/// isn't there: the game's reader gives a null QImage, and a slot with one shows its library texture
/// (OpenShoresMain@ae5f268 src/lib/data/designs/auscdesign.cpp:1768, 1775-1781; the comment at OpenShoresMain@ae5f268
/// src/lib/data/designs/auscdesign.cpp:1737 speaks of falling back to the hull plate, but nothing does).
pub fn slot_textures(d: &Arc<Design>, limit_bytes: Option<f64>) -> SlotTextures {
    let palette = &d.head.header.slots;
    let fits = image_fits(palette, limit_bytes.unwrap_or(PALETTE_TEXTURE_LIMIT_BYTES));
    let mut out = SlotTextures { slots: vec![], atlas: vec![], library_missing: false, undecoded: vec![], over_total: vec![], sources: vec![] };
    let mut images = vec![];
    for (i, source) in sources_of(d, &fits).into_iter().enumerate() {
        match fits[i] {
            Some(ImageFit::OverTotal) => out.over_total.push(i as u8),
            Some(ImageFit::TooLarge) => out.undecoded.push(i as u8),
            Some(ImageFit::Fits) => {
                if let Some(t) = palette[i].image.as_ref().and_then(|s| custom_texture(&s.png)) {
                    out.atlas.push(false);
                    images.push(t.clone());
                    out.slots.push(t);
                    out.sources.push(source);
                    continue;
                }
                out.undecoded.push(i as u8);
            }
            None => {}
        }
        let shown = match source {
            SlotSource::Image { fallback, .. } => SlotSource::Library(fallback),
            s => s,
        };
        out.sources.push(shown);
        let SlotSource::Library(l) = shown else {
            out.atlas.push(false);
            out.slots.push(Arc::new(solid_texture(&NEUTRAL8)));
            continue;
        };
        out.atlas.push(!l.plate && f64::from(l.id) == DECALS_ID);
        let (tex, from_library) = library_texture(l.id);
        out.library_missing |= !from_library;
        out.slots.push(tex);
    }
    keep_palette(images);
    out
}
