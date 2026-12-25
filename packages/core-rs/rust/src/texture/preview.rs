// SPDX-License-Identifier: MIT
//! What an image becomes when it comes in: scaled to the game's size, reduced to a palette PNG's colors, whether that
//! shows, and what it costs in the game's two limits.

use crate::checks::memory::palette_image_bytes;
use crate::companion::Depth;
use crate::format::errors::SohError;
use crate::format::header::IMAGE_WRITE_LIMIT_PX;
use crate::js::jsnum::{js_max, js_min, js_round, to_fixed, to_js_string};
use crate::planned::Makers;
use crate::texture::image::{area_resize, png_size, resize_to_limit, thousands, Image, PngOptions};
use crate::vec3::Vec2;
use std::collections::HashSet;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// The zstd level of the game's compressed estimate (OpenShoresMain@1c4a45c src/lib/data/designs/aubpv2.h:51-54).
pub const PREVIEW_ZSTD_LEVEL: f64 = 3.0;

/// A pixel shows when its alpha is above 0.01.
pub const SHOWN_ALPHA: f64 = 0.01 * 255.0;

/// How much more a gradient pixel's error counts.
pub const GRADIENT_WEIGHT: f64 = 4.0;

/// The weighted mean channel error over which a change shows.
pub const VISIBLE_SCORE: f64 = 1.5;

/// A change shows, too, when more than this share of shown pixels is off by more than VISIBLE_OFF on any channel.
pub const VISIBLE_SHARE: f64 = 0.005;

pub const VISIBLE_OFF: f64 = 24.0;

/// A compressor as the game's v2 size check calls zstd for its estimate: the compressed frame of `bytes` at `level` (OpenShoresMain@1c4a45c src/lib/data/designs/aubpv2.cpp:291-309). previewImage takes one through `compress`.
pub type ImageCompressor<'a> = Box<dyn Fn(&[u8], f64) -> Vec<u8> + 'a>;

/// What an image becomes at a depth, whether that shows, and what it costs.
#[derive(Clone)]
pub struct ImagePreview {
    /// The image as it would be stored (downscaled, then reduced to the depth).
    pub image: Image,
    /// Its PNG at the depth: what a slot would store.
    pub png: Vec<u8>,
    pub size: ImagePreviewSize,
    pub colors: ImagePreviewColors,
    /// Over shown pixels only (alpha above 0.01): the mean channel error and the largest, 0-255.
    pub error: ImagePreviewError,
    /// The visible-error rule's verdict on the change (visibleError).
    pub visible: bool,
    /// The image has smooth gradients, where banding shows first.
    pub smooth_gradients: bool,
    /// What the stored PNG costs in the game's memory limit (paletteImageBytes).
    pub decoded_bytes: f64,
    pub png_bytes: f64,
    /// The stored PNG compressed as the game's estimate does (zstd level 3).
    pub compressed_bytes: f64,
    /// Its colors lie between two (antialiased edges count), so 1-bit keeps it.
    pub two_tone: bool,
    pub kind: ImagePreviewKind,
    pub default_depth: f64,
    /// Set when indexed color would visibly change it: full color keeps every color.
    pub suggest_full: Option<ImagePreviewSuggestFull>,
    pub notes: Vec<String>,
}

#[derive(Clone)]
pub struct ImagePreviewSize {
    pub from: Vec2,
    pub to: Vec2,
}

#[derive(Clone)]
pub struct ImagePreviewColors {
    pub before: f64,
    pub after: f64,
}

#[derive(Clone)]
pub struct ImagePreviewError {
    pub mean: f64,
    pub worst: f64,
}

named! {
    /// What an image becomes at a depth, whether that shows, and what it costs.
    pub enum ImagePreviewKind {
        Surface = "surface",
        Picture = "picture",
    }
}

#[derive(Clone)]
pub struct ImagePreviewSuggestFull {
    pub colors: f64,
    pub worst: f64,
    pub note: String,
}

#[derive(Clone)]
pub struct VisibleErrorResult {
    pub score: f64,
    pub visible: bool,
    pub smooth_gradients: bool,
}

named! {
    pub enum GuessKindResult {
        Surface = "surface",
        Picture = "picture",
    }
}

named! {
    pub enum ReduceColorsMethod {
        Ordered = "ordered",
        FloydSteinberg = "floyd-steinberg",
    }
}

#[derive(Clone)]
pub enum PreviewImageSrc {
    U8s(Vec<u8>),
    WH { w: u32, h: u32, rgba: Vec<u8> },
}

pub struct PreviewImageOpts<'a> {
    pub depth: Option<Depth>,
    pub dither: Option<bool>,
    pub max_px: Option<f64>,
    pub compress: Option<Box<dyn Fn(&[u8], f64) -> Vec<u8> + 'a>>,
}

/// The compressor preview_image uses when none is given: the game's own, zstd 1.5.7, called as the game calls it
/// (OpenShoresMain@1c4a45c src/lib/data/designs/aubpv2.cpp:291-299). The module has only the size of what it makes, from
/// the host, so this gives as many bytes, all 0.
pub fn game_compressor(bytes: &[u8], level: f64) -> Vec<u8> {
    vec![0; zstd_len(bytes, level).unwrap_or_else(|e| panic!("{}", e.message))]
}

fn zstd_len(bytes: &[u8], level: f64) -> Result<usize, SohError> {
    crate::boundary::zstd_size(bytes, level as i32)?.ok_or_else(|| SohError::new("the image's bytes can't be compressed"))
}

/// A pixel is on a smooth gradient when its largest channel step to any of its 8 neighbors is from 1 to 6 of 255.
const GRADIENT_STEP: std::ops::RangeInclusive<u8> = 1..=6;
/// An image has smooth gradients when at least this share of its shown pixels is on one.
const GRADIENT_SHARE: f64 = 0.05;

fn pixels(img: &Image) -> &[[u8; 4]] {
    img.data.as_chunks::<4>().0
}

/// Whether a pixel's alpha is above 0.01.
fn shows(p: &[u8; 4]) -> bool {
    f64::from(p[3]) > SHOWN_ALPHA
}

/// The largest difference of two pixels on any channel, and all four together.
fn differ(p: &[u8; 4], q: &[u8; 4]) -> (u8, u32) {
    let d = [0, 1, 2, 3].map(|k: usize| p[k].abs_diff(q[k]));
    (d.into_iter().fold(0, u8::max), d.into_iter().map(u32::from).sum())
}

/// Which pixels of `img` are on a smooth gradient (GRADIENT_STEP), one byte a pixel.
pub fn gradient_mask(img: &Image) -> Result<Vec<u8>, SohError> {
    let (w, h, px) = (img.width as usize, img.height as usize, pixels(img));
    let mut out = vec![0; w * h];
    for y in 0..h {
        let ys = y.saturating_sub(1)..(y + 2).min(h);
        for x in 0..w {
            let p = &px[y * w + x];
            let mut step = 0;
            // The pixel itself is among them, and no step from itself.
            for row in ys.clone() {
                for q in &px[row * w + x.saturating_sub(1)..row * w + (x + 2).min(w)] {
                    for k in 0..3 {
                        step = step.max(p[k].abs_diff(q[k]));
                    }
                }
            }
            out[y * w + x] = u8::from(GRADIENT_STEP.contains(&step));
        }
    }
    Ok(out)
}

/// Whether changing `before` into `after` (the same size) shows: over shown pixels of `before` (alpha above 0.01), the
/// mean channel error with pixels on a smooth gradient weighted 4 is the score, and the change shows when the score is
/// over 1.5, or when more than 0.5% of shown pixels are off by more than 24 on any channel. `smooth_gradients` says
/// whether at least 5% of the shown pixels are on a gradient.
pub fn visible_error(before: &Image, after: &Image) -> Result<VisibleErrorResult, SohError> {
    if before.width != after.width || before.height != after.height {
        return Err(SohError::new("visibleError: the two images must be the same size"));
    }
    Ok(scored(before, &gradient_mask(before)?, after))
}

/// visible_error with `before`'s gradient mask already made, so one preview makes it once.
fn scored(before: &Image, grad: &[u8], after: &Image) -> VisibleErrorResult {
    let (mut sum, mut weight, mut shown, mut off, mut on_gradient) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for ((p, q), g) in pixels(before).iter().zip(pixels(after)).zip(grad) {
        if !shows(p) {
            continue;
        }
        shown += 1.0;
        let (worst, e) = differ(p, q);
        let w = if *g != 0 { GRADIENT_WEIGHT } else { 1.0 };
        on_gradient += f64::from(*g);
        sum += (f64::from(e) / 4.0) * w;
        weight += w;
        if f64::from(worst) > VISIBLE_OFF {
            off += 1.0;
        }
    }
    let score = if weight != 0.0 { sum / weight } else { 0.0 };
    VisibleErrorResult { score, visible: score > VISIBLE_SCORE || (shown > 0.0 && off / shown > VISIBLE_SHARE), smooth_gradients: shown > 0.0 && on_gradient / shown >= GRADIENT_SHARE }
}

/// The mean and largest channel error over the pixels of `before` that show.
fn shown_error(before: &Image, after: &Image) -> ImagePreviewError {
    let (mut sum, mut n, mut worst) = (0.0, 0.0, 0);
    for (p, q) in pixels(before).iter().zip(pixels(after)).filter(|(p, _)| shows(p)) {
        let (w, e) = differ(p, q);
        sum += f64::from(e);
        worst = worst.max(w);
        n += 4.0;
    }
    ImagePreviewError { mean: if n > 0.0 { sum / n } else { 0.0 }, worst: f64::from(worst) }
}

// ------------------------------------------------------------------ the kind guess and the two-tone test

/// The smallest side, in pixels, an image offered as a Surface has.
const SURFACE_MIN_PX: u32 = 16;
/// Opposite edges match when their mean channel difference is under this.
const EDGE_MATCH: f64 = 8.0;
/// An image wraps across an edge when the step from its last column (row) to its first is no more than this times the
/// largest step between neighboring columns (rows) inside it: a panel seam on one edge is a step the image already has.
const WRAP_SLACK: f64 = 1.1;
/// ...and no more than this times the largest step within EDGE_BAND pixels of the edges: a wrap-around jump between ends
/// that are smooth (a render's sky above and ground below) is where the ends don't meet, not a seam.
const NEAR_FACTOR: f64 = 8.0;
const EDGE_BAND: usize = 2;

/// Whether every border pixel of `img` is within EDGE_MATCH of its first pixel's color while some pixel is further off: a
/// picture on a plain field.
fn framed(img: &Image) -> bool {
    let (w, h, px) = (img.width as usize, img.height as usize, pixels(img));
    let off = |p: &[u8; 4]| f64::from(differ(p, &px[0]).0) > EDGE_MATCH;
    let border = (0..w).flat_map(|x| [x, (h - 1) * w + x]).chain((0..h).flat_map(|y| [y * w, y * w + w - 1]));
    !border.into_iter().any(|i| off(&px[i])) && px.iter().any(off)
}

/// 'surface' for an image that tiles: at least 16 px each way, each wrap-around step (the mean channel difference from
/// the last column to the first, and the last row to the first) under 8 or no more than 1.1 times the largest step between
/// neighboring columns (rows) inside it, so a seam on one edge counts, and no more than 8 times the largest step within 2
/// px of the edges, and not a picture on a plain field (every border pixel one color with something else inside: a sign, a
/// decal or a logo, which tiles only as a grid of copies). Anything else is a 'picture'.
pub fn guess_kind(img: &Image) -> Result<GuessKindResult, SohError> {
    if img.width < SURFACE_MIN_PX || img.height < SURFACE_MIN_PX {
        return Ok(GuessKindResult::Picture);
    }
    let (w, h, px) = (img.width as usize, img.height as usize, pixels(img));
    // The mean channel difference between two columns, and two rows.
    let mean = |n: usize, at: &dyn Fn(usize) -> (usize, usize)| -> f64 {
        let sum: u64 = (0..n).map(at).map(|(p, q)| u64::from(differ(&px[p], &px[q]).1)).sum();
        sum as f64 / (n as f64 * 4.0)
    };
    let col = |a: usize, b: usize| mean(h, &|y| (y * w + a, y * w + b));
    let row = |a: usize, b: usize| mean(w, &|x| (a * w + x, b * w + x));
    // The wrap-around step against the largest step between neighbors inside.
    let wraps = |n: usize, at: &dyn Fn(usize, usize) -> f64| -> bool {
        let step = at(n - 1, 0);
        let (mut most, mut near) = (0.0, 0.0);
        for i in 0..n - 1 {
            let d = at(i, i + 1);
            most = js_max(most, d);
            if i < EDGE_BAND || i + 1 >= n - EDGE_BAND {
                near = js_max(near, d);
            }
        }
        step < EDGE_MATCH || (step <= most * WRAP_SLACK && step <= near * NEAR_FACTOR)
    };
    Ok(if wraps(w, &col) && wraps(h, &row) && !framed(img) { GuessKindResult::Surface } else { GuessKindResult::Picture })
}

/// How far, on any channel, a two-tone image's pixel may be from the blend of its two colors.
const TWO_TONE_OFF: f64 = 12.0;
/// The share of shown pixels allowed further off than that.
const TWO_TONE_SHARE: f64 = 0.002;

/// Whether every pixel of `img` is close to a blend of its two most common colors, compared premultiplied by alpha (so a
/// clear background with ink of one color counts): black text on white with antialiased edges does, a photo doesn't. One
/// color counts too.
pub fn is_two_tone(img: &Image) -> bool {
    let premultiplied = |p: &[u8; 4]| [0, 1, 2, 3].map(|k: usize| if k == 3 { f64::from(p[3]) } else { (f64::from(p[k]) * f64::from(p[3])) / 255.0 });
    // The premultiplied colors counted by sorting their keys, and the two most common taken, ties to the lower key.
    let mut keys: Vec<u32> = pixels(img).iter().map(|p| u32::from_be_bytes(premultiplied(p).map(|v| js_round(v) as u8))).collect();
    keys.sort_unstable();
    let mut distinct = 0;
    let mut top = [(0u32, 0usize); 2];
    for run in keys.chunk_by(|a, b| a == b) {
        distinct += 1;
        let new = (run[0], run.len());
        if new.1 > top[0].1 {
            top = [new, top[0]];
        } else if new.1 > top[1].1 {
            top[1] = new;
        }
    }
    if distinct <= 2 {
        return true;
    }
    let [a, b] = top.map(|t| t.0.to_be_bytes().map(f64::from));
    let ab = [0, 1, 2, 3].map(|k: usize| b[k] - a[k]);
    let len2 = ab.iter().fold(0.0, |s, x| s + x * x);
    let far = pixels(img)
        .iter()
        .filter(|px| {
            let p = premultiplied(px);
            let p = [0, 1, 2, 3].map(|k: usize| p[k] - a[k]);
            let t = js_max(0.0, js_min(1.0, (0..4).fold(0.0, |s, k| s + p[k] * ab[k]) / len2));
            (0..4).fold(0.0, |m, k| js_max(m, (p[k] - t * ab[k]).abs())) > TWO_TONE_OFF
        })
        .count();
    far as f64 / keys.len() as f64 <= TWO_TONE_SHARE
}

// ------------------------------------------------------------------ dithering

/// The 4 x 4 Bayer matrix, 0-15.
const BAYER4: [f64; 16] = [0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0];
/// How far, per channel, the ordered dither moves a gradient pixel before it is matched: about one palette step.
const ORDERED_SPREAD: f64 = 8.0;

/// The ordered dither's offset, per channel, for the pixel at (x, y): the Bayer 4 x 4 matrix scaled to ORDERED_SPREAD.
pub fn ordered_offset(x: u32, y: u32) -> f64 {
    ((BAYER4[((y & 3) * 4 + (x & 3)) as usize] + 0.5) / 16.0 - 0.5) * ORDERED_SPREAD
}

/// `quantised` (the image reduced without dither) redone with an ordered (Bayer 4 x 4) dither on the pixels of `src` that
/// are on a smooth gradient: each is offset by the matrix before the nearest color of `quantised` is picked. Flat areas
/// keep their mapped color, so no noise is added where there was none.
fn ordered_on_gradients(src: &Image, quantised: Image) -> Result<Image, SohError> {
    let mut seen: HashSet<[u8; 4]> = HashSet::new();
    let table: Vec<[u8; 4]> = pixels(&quantised).iter().filter(|p| p[3] != 0 && seen.insert(**p)).copied().collect();
    let grad = gradient_mask(src)?;
    let mut out = quantised;
    out.wrap = false;
    for (n, (s, to)) in pixels(src).iter().zip(out.data.as_chunks_mut::<4>().0).enumerate() {
        if grad[n] == 0 || s[3] == 0 {
            continue;
        }
        let off = ordered_offset(n as u32 % src.width, n as u32 / src.width);
        let want = [f64::from(s[0]) + off, f64::from(s[1]) + off, f64::from(s[2]) + off, f64::from(s[3])];
        let mut nearest = f64::INFINITY;
        for c in &table {
            let d = (0..4).fold(0.0, |d, k| {
                let e = f64::from(c[k]) - want[k];
                d + e * e
            });
            if d < nearest {
                nearest = d;
                *to = *c;
            }
        }
    }
    Ok(out)
}

/// Which dither `dither: true` uses: the ordered dither on gradient pixels only ('ordered'), or Floyd-Steinberg over the
/// whole image ('floyd-steinberg', image.rs quantise_together). Picked by the lower visible-error score on a smooth
/// colorful display.
pub const PREVIEW_DITHER: ReduceColorsMethod = ReduceColorsMethod::Ordered;

/// `img` reduced to at most `max` colors, dithered as `method` (PREVIEW_DITHER when left out) does when `dither` is on.
pub fn reduce_colors(img: &Image, max: f64, dither: bool, method: Option<ReduceColorsMethod>) -> Result<Image, SohError> {
    if dither && method.unwrap_or(PREVIEW_DITHER) == ReduceColorsMethod::FloydSteinberg {
        return img.quantised(max, Some(true));
    }
    let plain = img.quantised(max, None)?;
    if !dither || img.color_count() as f64 <= max { Ok(plain) } else { ordered_on_gradients(img, plain) }
}

/// `img` as preview_image stores it at `depth` (with `dither`): 32 keeps it; 8 reduces it to 256 colors when it holds
/// more; 1 to two; 'auto' is 1-bit for two tones whose reduction doesn't show, else indexed. The same rule as
/// preview_image's, without the numbers, for the edits that redraw a picture from its source (packPalette).
pub fn stored_image(img: &Image, depth: Depth, dither: bool) -> Result<Image, SohError> {
    let colors = img.color_count();
    if depth == Depth::ThirtyTwo || colors <= 2 {
        return Ok(img.clone());
    }
    if depth == Depth::One {
        return reduce_colors(img, 2.0, dither, None);
    }
    if depth == Depth::Auto && is_two_tone(img) {
        let one = reduce_colors(img, 2.0, dither, None)?;
        if !visible_error(img, &one)?.visible {
            return Ok(one);
        }
    }
    if colors <= 256 { Ok(img.clone()) } else { reduce_colors(img, 256.0, dither, None) }
}

// ------------------------------------------------------------------ previewImage

/// The source as an Image at most `max_px` a side, and its size before.
fn source_image(src: &PreviewImageSrc, max_px: f64) -> Result<(Image, Vec2), SohError> {
    let (w, h, rgba) = match src {
        PreviewImageSrc::U8s(png) => {
            let [w, h] = png_size(png)?;
            let img = if w <= max_px && h <= max_px { Image::from_png(png)? } else { Image::from_png(&resize_to_limit(png, Some(max_px))?.png)? };
            return Ok((img, [w, h]));
        }
        PreviewImageSrc::WH { w, h, rgba } => (*w, *h, rgba),
    };
    if w < 1 || h < 1 || rgba.len() as u64 != u64::from(w) * u64::from(h) * 4 {
        return Err(SohError::new("previewImage: the image is a PNG (bytes) or { w, h, rgba } with rgba w x h x 4 bytes"));
    }
    let from = [f64::from(w), f64::from(h)];
    if from[0] <= max_px && from[1] <= max_px {
        let mut img = Image::new(from[0], from[1], None)?;
        img.data.copy_from_slice(rgba);
        return Ok((img, from));
    }
    if w > 8192 || h > 8192 {
        return Err(SohError::new(format!("previewImage reads images up to 8192x8192 pixels; this one is {w}x{h}")));
    }
    let k = max_px / js_max(from[0], from[1]);
    let [tw, th] = from.map(|x| js_max(1.0, js_min(max_px, js_round(x * k))));
    let px = rgba.as_chunks::<4>().0;
    let img = area_resize(w, h, &mut |x, y| px[y as usize * w as usize + x as usize].map(|v| f64::from(v) / 255.0), tw, th)?;
    Ok((img, from))
}

/// `before` reduced, and how much that shows. No image: it is `before` itself.
struct Change {
    image: Option<Image>,
    visible: bool,
    error: ImagePreviewError,
}

/// What an image (a PNG, or RGBA pixels) becomes when it comes in at `opts.depth` ('auto' by default: 1-bit for two tones,
/// else indexed; 32 keeps full color), downscaled first to `opts.max_px` (the game's 2048 at most) with a note naming both
/// sizes. `dither` (off by default) dithers the reduction (PREVIEW_DITHER). Reports the error over shown pixels, whether
/// it shows (visible_error), what the stored PNG costs (memory, PNG bytes, the compressed estimate by `opts.compress`,
/// the game's zstd when left out), the kind guess, and, when indexed color would show, a suggestion of full color. A
/// reduction that changes anything shown is in the notes with its error.
pub fn preview_image(src: &PreviewImageSrc, opts: Option<&PreviewImageOpts<'_>>) -> Result<ImagePreview, SohError> {
    let depth = opts.and_then(|o| o.depth).unwrap_or(Depth::Auto);
    let limit = f64::from(IMAGE_WRITE_LIMIT_PX);
    let max_px = opts.and_then(|o| o.max_px).unwrap_or(limit);
    if max_px.trunc() != max_px || !(1.0..=limit).contains(&max_px) {
        return Err(SohError::new(format!("previewImage: maxPx is a whole number of pixels from 1 to {IMAGE_WRITE_LIMIT_PX}")));
    }
    let dither = opts.is_some_and(|o| o.dither == Some(true));
    let (before, from) = source_image(src, max_px)?;
    let to = [f64::from(before.width), f64::from(before.height)];
    let mut notes = Vec::new();
    if from != to {
        let [fw, fh, most, tw, th] = [from[0], from[1], max_px, to[0], to[1]].map(thousands);
        notes.push(format!("The image is {fw} x {fh} pixels, over the {most} pixel limit, so it comes in at {tw} x {th}."));
    }
    let colors = before.color_count();
    let grad = gradient_mask(&before)?;
    let two_tone = is_two_tone(&before);
    let smooth_gradients = scored(&before, &grad, &before).smooth_gradients;
    let same = || Change { image: None, visible: false, error: ImagePreviewError { mean: 0.0, worst: 0.0 } };
    let reduced = |max: usize| -> Result<Change, SohError> {
        if colors <= max {
            return Ok(same());
        }
        let image = reduce_colors(&before, max as f64, dither, None)?;
        Ok(Change { visible: scored(&before, &grad, &image).visible, error: shown_error(&before, &image), image: Some(image) })
    };
    // Indexed color: what it changes decides whether full color is suggested, whatever depth is asked for.
    let indexed = reduced(256)?;
    let suggest_full = indexed.visible.then(|| {
        let worst = to_js_string(indexed.error.worst);
        let note = format!("Indexed color changes this image where it shows (worst {worst} of 255 on a channel); full color keeps all {} colors at four times the memory.", thousands(colors as f64));
        ImagePreviewSuggestFull { colors: colors as f64, worst: indexed.error.worst, note }
    });
    // 1-bit is the default only for two tones whose reduction doesn't show: indexed is the default, and nothing visible
    // happens without asking; small antialiased lettering stays indexed, with 1-bit offered.
    let one = if depth == Depth::One || (two_tone && depth == Depth::Auto) { Some(reduced(2)?) } else { None };
    let one_by_default = two_tone && one.as_ref().is_some_and(|o| !o.visible);
    let stored = match depth {
        Depth::Auto if one_by_default => Depth::One,
        Depth::Auto => Depth::Eight,
        d => d,
    };
    let after = match (stored, one) {
        (Depth::ThirtyTwo, _) => same(),
        (Depth::One, Some(one)) => one,
        _ => indexed,
    };
    let Change { image, visible, error } = after;
    let after_colors = image.as_ref().map_or(colors, Image::color_count);
    let image = image.unwrap_or_else(|| before.clone());
    let png = image.to_png(&PngOptions { depth: Some(stored), ..PngOptions::default() })?;
    if error.worst > 0.0 {
        notes.push(format!(
            "It had {} colors and comes in with {} (worst {} of 255 on any channel, mean {}); the change {}.",
            thousands(colors as f64),
            thousands(after_colors as f64),
            to_js_string(error.worst),
            to_fixed(error.mean, 3),
            if visible { "shows" } else { "doesn't show" }
        ));
    }
    if stored != Depth::ThirtyTwo {
        notes.extend(suggest_full.iter().map(|s| s.note.clone()));
    }
    let compressed = match opts.and_then(|o| o.compress.as_ref()) {
        Some(c) => c(&png, PREVIEW_ZSTD_LEVEL).len(),
        None => zstd_len(&png, PREVIEW_ZSTD_LEVEL)?,
    };
    Ok(ImagePreview {
        size: ImagePreviewSize { from, to },
        colors: ImagePreviewColors { before: colors as f64, after: after_colors as f64 },
        error,
        visible,
        smooth_gradients,
        decoded_bytes: palette_image_bytes(Some(&png)),
        png_bytes: png.len() as f64,
        compressed_bytes: compressed as f64,
        two_tone,
        kind: if guess_kind(&before)? == GuessKindResult::Surface { ImagePreviewKind::Surface } else { ImagePreviewKind::Picture },
        default_depth: if one_by_default { 1.0 } else { 8.0 },
        suggest_full,
        notes,
        image,
        png,
    })
}
