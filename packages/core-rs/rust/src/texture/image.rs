// SPDX-License-Identifier: MIT
//! A small RGBA drawing surface for palette images: fills, rectangles, lines, polygons, gradients, seeded noise and text
//! in the 5×7 bitmap font (font.rs). With `wrap` on, drawing that runs past an edge continues on the opposite edge, so a
//! texture tiles without seams. Pixel (0, 0) is the top-left; the game puts v = 0 at the image's bottom row
//! (OpenShoresMain@5972fc2 src/lib/graphics/augleffects.cpp:3915-3922). Writes RGBA PNGs, or palette PNGs (color type
//! 3): 8-bit ones decode to one byte a pixel in the game, a quarter of RGBA's four, and 1-bit ones to one bit
//! (checks/memory.rs). `quantised` reduces an image to at most 256 colors (median cut, optionally dithered) so it can be
//! written indexed.

use crate::companion::Depth;
use crate::format::errors::SohError;
use crate::format::header::{IMAGE_LIMIT_WHY, IMAGE_WRITE_LIMIT_PX};
use crate::geometry::picture;
use crate::geometry::png::{decode_png, pixel_rgba};
use crate::geometry::png_encode::{encode_png, encode_png_indexed, encode_png_rgba, EncodePngRgbaO};
use crate::js::jsnum::{js_max, js_min, js_round, to_fixed, to_int32, to_js_string, to_locale_en_us, to_uint32};
use crate::planned::Makers;
use crate::texture::font::{drawn_text, glyph, ADVANCE};
use crate::vec3::Vec2;
use std::collections::{HashMap, HashSet};
use std::ops::Range;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// The most pixels one call may decode from the PNGs it is given, together with the sheets it draws from them
/// (markingLayer's and bakeAtlas's sheet, fitToReference's drawings): 2^26, four 4,096 px squares or sixteen 2,048 px
/// ones, 256 MiB as RGBA. Every image call but the palette planner's keeps it (PLANNER_CALL_PIXELS). A PNG is small
/// beside what it decodes to (a 4,083 px square 1-bit PNG is about 2 KB, 64 MiB as RGBA), so the count is made from each
/// PNG's header before any is decoded.
pub const IMAGE_CALL_PIXELS: f64 = 67108864.0;

/// The palette planner's own budget (planPalette, planPack, packPalette): a full palette's sources, 15 images of the
/// game's 2048 px a side (IMAGE_WRITE_LIMIT_PX; 15 x 2048 x 2048 is about 63 million pixels, under the 120,000,000-byte
/// memory limit as indexed images), plus as many pixels of drawn sheets.
pub const PLANNER_CALL_PIXELS: f64 = 2.0 * 15.0 * 2048.0 * 2048.0;

/// The largest source, each way, that resize_to_limit reads; the decoder's own budget holds too.
pub const RESIZE_SOURCE_LIMIT_PX: f64 = 8192.0;

/// The largest limit resize_to_limit takes: 4096, the side the app keeps a reference picture at. Reference pictures are
/// never palette images (they stay in Drydock's companion files and are drawn only in Drydock), so the game's 2048 px
/// palette limit doesn't apply to them; a palette image is brought down with the default, IMAGE_WRITE_LIMIT_PX.
pub const RESIZE_LIMIT_MAX_PX: f64 = 4096.0;

const WRITE_LIMIT: f64 = IMAGE_WRITE_LIMIT_PX as f64;

/// A seeded pseudo-random generator (mulberry32): the same seed gives the same numbers in [0, 1) everywhere.
pub fn rng(seed: f64) -> Box<dyn FnMut() -> f64> {
    let mut a = to_uint32(seed.floor()) ^ 0x9e37_79b9;
    Box::new(move || {
        a = a.wrapping_add(0x6d2b_79f5);
        let mut t = a;
        t = (t ^ (t >> 15)).wrapping_mul(t | 1);
        t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
        f64::from(t ^ (t >> 14)) / 4294967296.0
    })
}

/// A hash of (seed, x, y) to [0, 1): the same lattice value wherever it is asked for.
fn hash3(seed: i32, x: u32, y: u32) -> f64 {
    let mut h = (seed as u32).wrapping_mul(0x27d4_eb2d) ^ x.wrapping_mul(0x1656_67b1) ^ y.wrapping_mul(0x9e37_79b1);
    h = (h ^ (h >> 15)).wrapping_mul(0x85eb_ca6b);
    h = (h ^ (h >> 13)).wrapping_mul(0xc2b2_ae35);
    f64::from(h ^ (h >> 16)) / 4294967296.0
}

/// The nearest byte; 0 for NaN.
pub(crate) fn byte_of(v: f64) -> u8 {
    js_round(v) as u8
}

/// An RGBA picture, 4 bytes a pixel, row by row from the top.
#[derive(Clone)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
    /// Drawing past an edge comes back in on the other side.
    pub wrap: bool,
    /// The first drawing call that was refused; nothing is drawn after it. `refused` and `to_png` give it.
    fault: Option<Box<SohError>>,
}

/// The drawing calls change the picture in place and give it back, so they chain. One given a color or a size that is
/// none draws nothing, and the picture then refuses to be written: `refused` says so sooner.
impl Image {
    /// `w` x `h`, transparent black. Each side at most `max_px`, by default IMAGE_WRITE_LIMIT_PX, a palette image's most;
    /// resize_to_limit makes a reference picture (never a palette image) at up to RESIZE_LIMIT_MAX_PX.
    pub fn new(w: f64, h: f64, max_px: Option<f64>) -> Result<Image, SohError> {
        let max_px = max_px.unwrap_or(WRITE_LIMIT);
        let (wt, ht) = (to_js_string(w), to_js_string(h));
        if ![w, h].iter().all(|x| x.is_finite() && x.trunc() == *x && *x >= 1.0) {
            return Err(SohError::new(format!("an image is a whole number of pixels each way, at least 1; not {wt}x{ht}")));
        }
        if w > max_px || h > max_px {
            let most = to_js_string(max_px);
            // A reference picture's larger limit (resize_to_limit) has its own words; the palette's names the game's reason.
            return Err(SohError::new(if max_px == WRITE_LIMIT {
                format!("palette images can be at most {most}x{most} pixels ({IMAGE_LIMIT_WHY}); not {wt}x{ht}")
            } else {
                format!("pictures can be at most {most}x{most} pixels here; not {wt}x{ht}")
            }));
        }
        Ok(Image::blank(w as u32, h as u32))
    }

    fn blank(width: u32, height: u32) -> Image {
        Image { width, height, data: vec![0; width as usize * height as usize * 4], wrap: false, fault: None }
    }

    /// An Image of a PNG's pixels (any color type the decoder reads), at its size; refuses one over the write limit.
    pub fn from_png(png: &[u8]) -> Result<Image, SohError> {
        let [w, h] = png_size(png)?;
        let mut img = Image::new(w, h, None)?; // refuses a size over the write limit before anything is decoded
        let d = decode_png(png, None)?;
        if d.width != img.width || d.height != img.height {
            return Err(SohError::new("the PNG does not match its own IHDR header"));
        }
        for (i, px) in img.data.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            // 0-1 each
            *px = pixel_rgba(&d, i as u32 % d.width, i as u32 / d.width).map(|v| js_round(v * 255.0) as u8);
        }
        Ok(img)
    }

    /// The refusal of a drawing call that was given something it can't draw.
    pub fn refused(&self) -> Result<(), SohError> {
        self.fault.as_ref().map_or(Ok(()), |e| Err((**e).clone()))
    }

    /// The pixel at (x, y) as [r, g, b, a]; wraps or clips like drawing (a clipped pixel is [0, 0, 0, 0]).
    pub fn get(&self, x: f64, y: f64) -> [u8; 4] {
        self.index(x.floor() as i64, y.floor() as i64).map_or([0; 4], |i| [self.data[i], self.data[i + 1], self.data[i + 2], self.data[i + 3]])
    }

    /// The byte offset of pixel (x, y), wrapped when `wrap` is on; None when it is off the image.
    fn index(&self, x: i64, y: i64) -> Option<usize> {
        let (w, h) = (i64::from(self.width), i64::from(self.height));
        let (x, y) = if self.wrap {
            (x.rem_euclid(w), y.rem_euclid(h))
        } else if x < 0 || y < 0 || x >= w || y >= h {
            return None;
        } else {
            (x, y)
        };
        Some((y * w + x) as usize * 4)
    }

    /// The pixels from `a` up to `b` along a side of `size` that a drawing call has to look at: those off it only when it wraps.
    fn along(&self, a: f64, b: f64, size: u32) -> Range<i64> {
        let (a, b) = (a as i64, b as i64);
        if self.wrap { a..b } else { a.max(0)..b.min(i64::from(size)) }
    }

    /// Paints `c` over pixel (x, y), blended by its alpha times `cover` (0-1).
    fn plot(&mut self, x: i64, y: i64, c: &Rgba, cover: f64) {
        let Some(i) = self.index(x, y) else { return };
        let a = (c.a.unwrap_or(255.0) / 255.0) * cover;
        if a <= 0.0 {
            return;
        }
        let d = &mut self.data[i..i + 4];
        if a >= 1.0 {
            for k in 0..3 {
                d[k] = byte_of(c.rgb[k]);
            }
            d[3] = 255;
            return;
        }
        // Source over: the result's alpha, and its color weighted by what each layer contributes.
        let da = f64::from(d[3]) / 255.0;
        let oa = a + da * (1.0 - a);
        for k in 0..3 {
            d[k] = byte_of((c.rgb[k] * a + f64::from(d[k]) * da * (1.0 - a)) / oa);
        }
        d[3] = byte_of(oa * 255.0);
    }

    /// Whether a call may draw: none before it was refused, and these are colors.
    fn may(&mut self, what: &str, colors: &[&Rgba]) -> bool {
        let good = |v: &f64| *v >= 0.0 && *v <= 255.0;
        if !colors.iter().all(|c| c.rgb.iter().chain(&c.a).all(good)) {
            self.refuse(format!("{what}: a color is [r, g, b] or [r, g, b, a], each 0 to 255"));
        }
        self.fault.is_none()
    }

    fn refuse(&mut self, why: impl Into<String>) -> &mut Self {
        self.fault.get_or_insert_with(|| Box::new(SohError::new(why)));
        self
    }

    /// Sets every pixel to `c` (replacing, not blending).
    pub fn fill(&mut self, c: &Rgba) -> &mut Self {
        if self.may("fill", &[c]) {
            let [r, g, b] = c.rgb.map(byte_of);
            self.data.as_chunks_mut::<4>().0.fill([r, g, b, byte_of(c.a.unwrap_or(255.0))]);
        }
        self
    }

    /// Paints the rectangle from (x, y), w by h pixels (rounded to whole pixels).
    pub fn rect(&mut self, x: f64, y: f64, w: f64, h: f64, c: &Rgba) -> &mut Self {
        if self.may("rect", &[c]) {
            for py in self.along(js_round(y), js_round(y + h), self.height) {
                for px in self.along(js_round(x), js_round(x + w), self.width) {
                    self.plot(px, py, c, 1.0);
                }
            }
        }
        self
    }

    /// A line `width` pixels wide (1 when left out), with square-cut ends, antialiased.
    pub fn line(&mut self, from: Vec2, to: Vec2, c: &Rgba, width: Option<f64>) -> &mut Self {
        let width = width.unwrap_or(1.0);
        if !self.may("line", &[c]) {
            return self;
        }
        if width.is_nan() || width <= 0.0 {
            return self.refuse("line: the width is a number of pixels above 0");
        }
        let ([x0, y0], [x1, y1]) = (from, to);
        let r = width / 2.0;
        let (dx, dy) = (x1 - x0, y1 - y0);
        let len2 = dx * dx + dy * dy;
        let span = |a: f64, b: f64| ((js_min(a, b) - r - 1.0).floor(), (js_max(a, b) + r + 1.0).ceil() + 1.0);
        let ((min_x, end_x), (min_y, end_y)) = (span(x0, x1), span(y0, y1));
        for py in self.along(min_y, end_y, self.height) {
            for px in self.along(min_x, end_x, self.width) {
                let (cx, cy) = (px as f64 + 0.5 - x0, py as f64 + 0.5 - y0);
                let t = if len2 > 0.0 { js_max(0.0, js_min(1.0, (cx * dx + cy * dy) / len2)) } else { 0.0 };
                let (ex, ey) = (cx - t * dx, cy - t * dy);
                let cover = js_max(0.0, js_min(1.0, r + 0.5 - (ex * ex + ey * ey).sqrt()));
                if cover > 0.0 {
                    self.plot(px, py, c, if cover >= 0.999 { 1.0 } else { js_round(cover * 4.0) / 4.0 });
                }
            }
        }
        self
    }

    /// Fills the polygon through `pts` (even-odd rule, sampled at pixel centers).
    pub fn poly(&mut self, pts: &[Vec2], c: &Rgba) -> &mut Self {
        if !self.may("poly", &[c]) {
            return self;
        }
        if pts.len() < 3 {
            return self.refuse("poly: a polygon needs at least 3 points");
        }
        if !pts.iter().flatten().all(|x| x.is_finite()) {
            return self.refuse("poly: each point is [x, y]");
        }
        let (min_y, max_y) = pts.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), p| (js_min(a, p[1]), js_max(b, p[1])));
        let mut xs: Vec<f64> = Vec::new();
        for py in self.along(min_y.floor(), max_y.ceil() + 1.0, self.height) {
            let sy = py as f64 + 0.5;
            xs.clear();
            for (i, a) in pts.iter().enumerate() {
                let b = &pts[(i + 1) % pts.len()];
                if (a[1] <= sy) != (b[1] <= sy) {
                    xs.push(a[0] + ((sy - a[1]) / (b[1] - a[1])) * (b[0] - a[0]));
                }
            }
            xs.sort_by(f64::total_cmp);
            for [a, b] in xs.as_chunks::<2>().0 {
                for px in self.along((a - 0.5).ceil(), (b - 0.5).ceil(), self.width) {
                    self.plot(px, py, c, 1.0);
                }
            }
        }
        self
    }

    /// A linear gradient over the whole image, from color `c0` at point `from` to `c1` at `to` (held beyond them),
    /// painted over what is there. `steps` (0 when left out: smooth) bands it into that many flat steps.
    pub fn gradient(&mut self, from: Vec2, to: Vec2, c0: &Rgba, c1: &Rgba, steps: Option<f64>) -> &mut Self {
        if !self.may("gradient", &[c0, c1]) {
            return self;
        }
        let steps = steps.unwrap_or(0.0);
        let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
        let len2 = dx * dx + dy * dy;
        let (a0, a1) = (c0.a.unwrap_or(255.0), c1.a.unwrap_or(255.0));
        for y in 0..self.height {
            for x in 0..self.width {
                let mut t = if len2 > 0.0 { js_max(0.0, js_min(1.0, ((f64::from(x) - from[0]) * dx + (f64::from(y) - from[1]) * dy) / len2)) } else { 0.0 };
                if steps > 1.0 {
                    t = js_round(t * (steps - 1.0)) / (steps - 1.0);
                }
                let rgb = [0, 1, 2].map(|k: usize| c0.rgb[k] + (c1.rgb[k] - c0.rgb[k]) * t);
                self.plot(i64::from(x), i64::from(y), &Rgba { rgb, a: Some(a0 + (a1 - a0) * t) }, 1.0);
            }
        }
        self
    }

    /// Seeded grain: brightens or darkens each pixel by up to `amount` (0-1) of full scale, mixing fine speckle with
    /// soft blotches on a lattice that divides the image, so the noise tiles. The offset is stepped in eighths of
    /// `amount`, which keeps the color count low enough for a palette PNG. Alpha is kept.
    pub fn noise(&mut self, seed: f64, amount: f64) -> &mut Self {
        if self.fault.is_some() {
            return self;
        }
        if !seed.is_finite() {
            return self.refuse("noise: the seed is a number");
        }
        if !(0.0..=1.0).contains(&amount) {
            return self.refuse("noise: the amount is from 0 to 1");
        }
        let cell = |n: u32| [32, 16, 8, 4, 2].into_iter().find(|c| n.is_multiple_of(*c) && n / c >= 2).unwrap_or(n);
        let (cw, ch) = (cell(self.width), cell(self.height));
        let (gw, gh) = (self.width / cw, self.height / ch);
        let s = to_int32(seed.floor());
        let smooth = |t: f64| t * t * (3.0 - 2.0 * t);
        let speckle = s ^ 0x5bd1_e995;
        let width = self.width;
        for (i, px) in self.data.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (x, y) = (i as u32 % width, i as u32 / width);
            let (ix, iy) = (x / cw, y / ch);
            let (fx, fy) = (smooth(f64::from(x) / f64::from(cw) - f64::from(ix)), smooth(f64::from(y) / f64::from(ch) - f64::from(iy)));
            let v = |a: u32, b: u32| hash3(s, a % gw, b % gh);
            let blotch = (v(ix, iy) * (1.0 - fx) + v(ix + 1, iy) * fx) * (1.0 - fy) + (v(ix, iy + 1) * (1.0 - fx) + v(ix + 1, iy + 1) * fx) * fy;
            let n = 0.6 * (blotch * 2.0 - 1.0) + 0.4 * (hash3(speckle, x, y) * 2.0 - 1.0);
            let off = (js_round(n * 8.0) / 8.0) * amount * 255.0;
            for b in &mut px[..3] {
                *b = byte_of(f64::from(*b) + off);
            }
        }
        self
    }

    /// Draws `s` (upper-cased; unknown characters as '?') in the 5×7 font, its top-left at (x, y), `scale` pixels a dot
    /// (1 when left out).
    pub fn text(&mut self, s: &str, x: f64, y: f64, c: &Rgba, scale: Option<f64>) -> &mut Self {
        let scale = scale.unwrap_or(1.0);
        if !self.may("text", &[c]) {
            return self;
        }
        if !(scale.is_finite() && scale.trunc() == scale && scale >= 1.0) {
            return self.refuse("text: the scale is a whole number from 1");
        }
        let (x0, y0) = (js_round(x), js_round(y));
        for (n, unit) in drawn_text(s).encode_utf16().enumerate() {
            let g = glyph(unit);
            for (r, row) in g.iter().enumerate() {
                for col in 0..5 {
                    if (row >> (4 - col)) & 1 != 0 {
                        self.rect(x0 + (n as f64 * ADVANCE + f64::from(col)) * scale, y0 + r as f64 * scale, scale, scale, c);
                    }
                }
            }
        }
        self
    }

    /// The number of distinct [r, g, b, a] colors: a palette PNG holds up to 256.
    pub fn color_count(&self) -> usize {
        color_histogram_of(&[self]).keys.len()
    }

    fn keys(&self) -> impl Iterator<Item = u32> + '_ {
        self.data.as_chunks::<4>().0.iter().map(|p| u32::from_be_bytes(*p))
    }

    /// The image's colors and each pixel's number among them, or None if there are more than `max`.
    fn palette(&self, max: usize) -> Option<Indexed> {
        let mut seen: HashMap<u32, u8> = HashMap::new();
        let mut table: Vec<u8> = Vec::new();
        let mut indices: Vec<u8> = Vec::with_capacity(self.data.len() / 4);
        let mut last: Option<(u32, u8)> = None;
        for key in self.keys() {
            let k = match last {
                Some((was, k)) if was == key => k,
                _ => match seen.get(&key) {
                    Some(k) => *k,
                    None => {
                        let k = seen.len();
                        if k >= max {
                            return None;
                        }
                        seen.insert(key, k as u8);
                        table.extend(key.to_be_bytes());
                        k as u8
                    }
                },
            };
            last = Some((key, k));
            indices.push(k);
        }
        Some(Indexed { table, indices })
    }

    /// The image reduced to `max` colors when it has more, by number.
    fn indexed(&self, max: usize, dither: bool) -> Result<Indexed, SohError> {
        if let Some(p) = self.palette(max) {
            return Ok(p);
        }
        self.quantised(max as f64, Some(dither))?.palette(max).ok_or_else(|| SohError::new("the image has more colors than it was reduced to"))
    }

    /// PNG bytes of the image (see PngOptions). In the game's memory limit a 1-bit PNG costs 1 bit a pixel, an 8-bit
    /// palette PNG 1 byte and RGBA 4 (checks/memory.rs).
    pub fn to_png(&self, opts: &PngOptions) -> Result<Vec<u8>, SohError> {
        self.refused()?;
        let dither = opts.dither == Some(true);
        let write = |p: &Indexed, bits: f64| encode_png_indexed(self.width, self.height, &p.indices, &p.table, Some(bits));
        let whole = || encode_png_rgba(self.width, self.height, &self.data, &EncodePngRgbaO::default());
        match opts.depth.unwrap_or(Depth::ThirtyTwo) {
            Depth::ThirtyTwo => whole(),
            Depth::One => write(&self.indexed(2, dither)?, 1.0),
            Depth::Eight => write(&self.indexed(256, dither)?, 8.0),
            Depth::Auto => {
                let p = if opts.quantise == Some(true) { Some(self.indexed(256, dither)?) } else { self.palette(256) };
                p.map_or_else(whole, |p| write(&p, if p.table.len() <= 8 { 1.0 } else { 8.0 }))
            }
        }
    }

    /// A copy reduced to at most `max` colors (1 to 256; at least 2 for an image with clear pixels) by median cut over
    /// red, green, blue and alpha, each color weighted by how many pixels have it. A box's color is its most common one
    /// when that holds at least a quarter of its pixels (so flat fills and lettering keep their exact colors), else its
    /// weighted mean. Fully transparent pixels keep one entry of their own when there are any (their most common color),
    /// so a marking sheet's background stays clear. With `dither` (off when left out), the error is diffused to
    /// neighboring pixels (Floyd-Steinberg), never into or out of fully transparent ones. An image with `max` colors or
    /// fewer comes back as an exact copy. Deterministic.
    pub fn quantised(&self, max: f64, dither: Option<bool>) -> Result<Image, SohError> {
        Ok(quantise_refs(&[self], max, dither == Some(true))?.remove(0))
    }
}

/// An image by color number: `table` has four bytes a color.
struct Indexed {
    table: Vec<u8>,
    indices: Vec<u8>,
}

/// Red, green, blue and alpha from 0 to 255 as a caller gives them; alpha is 255 when left out.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Rgba {
    pub rgb: [f64; 3],
    pub a: Option<f64>,
}

/// How toPng writes an image.
#[derive(Clone, Default)]
pub struct PngOptions {
    pub depth: Option<Depth>,
    pub quantise: Option<bool>,
    pub dither: Option<bool>,
}

/// How far an image is from another of its size: the largest difference of any channel of any pixel (0-255), and the mean.
#[derive(Clone)]
pub struct ColorError {
    pub worst: f64,
    /// The mean difference over every pixel's four channels.
    pub mean: f64,
}

#[derive(Clone)]
pub struct ColorHistogramResult {
    pub keys: Vec<u32>,
    pub counts: Vec<f64>,
}

#[derive(Clone, Default)]
pub struct QuantiseTogetherOpts {
    pub dither: Option<bool>,
}

#[derive(Clone)]
pub struct QuantisedPngResult {
    pub png: Vec<u8>,
    pub notes: Vec<String>,
}

/// Counts the pixels one call reads and draws, and refuses past the limit, each picture once.
pub struct ImageBudget {
    what: String,
    limit: f64,
    used: f64,
    /// The PNGs counted already, by the address and length of their bytes.
    seen: HashSet<(usize, usize)>,
}

pub(crate) fn thousands(n: f64) -> String {
    to_locale_en_us(js_round(n), 0, 3)
}

impl ImageBudget {
    /// `limit` is IMAGE_CALL_PIXELS when left out.
    pub fn new(what: &str, limit: Option<f64>) -> ImageBudget {
        ImageBudget { what: what.to_owned(), limit: limit.unwrap_or(IMAGE_CALL_PIXELS), used: 0.0, seen: HashSet::new() }
    }

    /// Counts `pngs` (each new one by its header) all at once, refusing before any is decoded.
    pub fn pngs(&mut self, pngs: &[&[u8]]) -> Result<(), SohError> {
        let mut more = 0.0;
        let mut fresh: HashSet<(usize, usize)> = HashSet::new();
        for p in pngs {
            let at = (p.as_ptr() as usize, p.len());
            if self.seen.contains(&at) || fresh.contains(&at) {
                continue;
            }
            let Some(n) = png_pixels(p) else { continue };
            fresh.insert(at);
            more += n;
        }
        if self.used + more > self.limit {
            return Err(SohError::new(format!(
                "{}: the images come to {} pixels once decoded, and one call may decode and draw at most {} pixels. Nothing was decoded. Pass fewer or smaller images, or split the work over several calls",
                self.what,
                thousands(self.used + more),
                thousands(self.limit)
            )));
        }
        self.seen.extend(fresh);
        self.used += more;
        Ok(())
    }

    /// Counts sheets of `pixels` in all that the call would draw, refusing before any is drawn.
    pub fn sheets(&mut self, count: f64, pixels: f64) -> Result<(), SohError> {
        if self.used + pixels > self.limit {
            return Err(SohError::new(format!(
                "{}: it would draw {} of {} pixels in all, and with the {} pixels of its images that is over the {} one call may decode and draw. Nothing was drawn. Pass fewer or smaller images, or plan them in several calls",
                self.what,
                crate::given::plural(count, "sheet", "sheets"),
                thousands(pixels),
                thousands(self.used),
                thousands(self.limit)
            )));
        }
        self.used += pixels;
        Ok(())
    }

    /// The pixels counted so far.
    pub fn pixels(&self) -> f64 {
        self.used
    }

    /// Counts a texture the call will generate, `name` in the refusal, at `pixels` worked out from its options; refuses
    /// before it is drawn. A host counts every texture a call generates this way before drawing the first.
    pub fn draw(&mut self, name: &str, pixels: f64) -> Result<(), SohError> {
        if !pixels.is_finite() || pixels < 0.0 {
            return Err(SohError::new(format!("{}: {name} has no usable pixel count ({}), so it can't be counted. Nothing was drawn", self.what, to_js_string(pixels))));
        }
        if self.used + pixels > self.limit {
            return Err(SohError::new(format!(
                "{}: {name} would draw {} pixels, and with the {} already counted in this call that is over the {} pixels one call may decode and draw. Nothing was drawn. Ask for fewer or smaller textures, or split them over several calls",
                self.what,
                thousands(pixels),
                thousands(self.used),
                thousands(self.limit)
            )));
        }
        self.used += pixels;
        Ok(())
    }

    /// Puts a drawn texture's real size, `actual` pixels, in place of the `estimate` draw counted. A texture larger than
    /// its options suggested (lettering, whose width follows from its text) can take the call over its budget only once:
    /// the refusal comes straight after that texture is drawn.
    pub fn drawn(&mut self, name: &str, estimate: f64, actual: f64) -> Result<(), SohError> {
        if !estimate.is_finite() || !actual.is_finite() || actual < 0.0 {
            return Err(SohError::new(format!("{}: {name} has no usable pixel count ({}), so it can't be counted. Nothing more was drawn", self.what, to_js_string(actual))));
        }
        self.used += actual - estimate;
        if self.used > self.limit {
            return Err(SohError::new(format!(
                "{}: {name} came to {} pixels, more than the {} its options suggested, which takes this call to {} pixels, over the {} one call may decode and draw. Nothing more was drawn. Ask for fewer or smaller textures, or split them over several calls",
                self.what,
                thousands(actual),
                thousands(estimate),
                thousands(self.used),
                thousands(self.limit)
            )));
        }
        Ok(())
    }
}

#[derive(Clone)]
pub struct ResizeToLimitResult {
    pub png: Vec<u8>,
    pub from: Vec2,
    pub to: Vec2,
}

/// The difference between images and their quantised copies, pair by pair, all counted together. A pixel fully
/// transparent in both counts as no difference, whatever its hidden color.
pub fn color_error(pairs: &[[Image; 2]]) -> Result<ColorError, SohError> {
    Ok(error_between(pairs.iter().map(|[a, b]| (a, b))))
}

pub(crate) fn error_between<'a>(pairs: impl Iterator<Item = (&'a Image, &'a Image)>) -> ColorError {
    let (mut worst, mut sum, mut n) = (0u8, 0u64, 0u64);
    for (a, b) in pairs {
        for (p, q) in a.data.as_chunks::<4>().0.iter().zip(b.data.as_chunks::<4>().0) {
            n += 4;
            if p[3] == 0 && q[3] == 0 {
                continue;
            }
            for k in 0..4 {
                let e = p[k].abs_diff(q[k]);
                sum += u64::from(e);
                worst = worst.max(e);
            }
        }
    }
    ColorError { worst: f64::from(worst), mean: if n > 0 { sum as f64 / n as f64 } else { 0.0 } }
}

/// Every distinct RGBA color of `images` (its key, as the big-endian 32-bit word of its bytes) with how many pixels have
/// it, the keys ascending. Counted by sorting a copy of the pixels, not in a map: the same counts, several times faster
/// on an image of many colors.
pub fn color_histogram(images: &[Image]) -> Result<ColorHistogramResult, SohError> {
    Ok(color_histogram_of(&images.iter().collect::<Vec<_>>()))
}

pub(crate) fn color_histogram_of(images: &[&Image]) -> ColorHistogramResult {
    let mut all: Vec<u32> = Vec::with_capacity(images.iter().map(|im| im.data.len() / 4).sum());
    images.iter().for_each(|im| all.extend(im.keys()));
    all.sort_unstable();
    let (mut keys, mut counts) = (Vec::new(), Vec::new());
    for run in all.chunk_by(|a, b| a == b) {
        keys.push(run[0]);
        counts.push(run.len() as f64);
    }
    ColorHistogramResult { keys, counts }
}

/// Copies of the images reduced together to one set of at most `max` colors, so they can share one palette PNG: median
/// cut over all their pixels at once, as `Image.quantised` does for one (its rules hold for the whole group: one clear
/// entry, exact copies when they already hold `max` colors or fewer between them). In the images' order. Deterministic.
pub fn quantise_together(images: &[Image], max: f64, opts: &QuantiseTogetherOpts) -> Result<Vec<Image>, SohError> {
    quantise_refs(&images.iter().collect::<Vec<_>>(), max, opts.dither == Some(true))
}

/// What a group of images is reduced to: a clear entry first when there is one, and the visible colors with each one's entry.
struct Reduced {
    table: Vec<[u8; 4]>,
    clear: bool,
    keys: Vec<u32>,
    entry: Vec<u16>,
}

pub(crate) fn quantise_refs(images: &[&Image], max: f64, dither: bool) -> Result<Vec<Image>, SohError> {
    if max.trunc() != max || !(1.0..=256.0).contains(&max) {
        return Err(SohError::new("quantised: the color count is a whole number from 1 to 256"));
    }
    images.iter().try_for_each(|im| im.refused())?;
    let max = max as usize;
    let all = color_histogram_of(images);
    if all.keys.len() <= max {
        return Ok(images.iter().map(|im| (*im).clone()).collect());
    }
    let is_clear = |k: u32| k & 0xff == 0;
    if max < 2 && all.keys.iter().any(|k| is_clear(*k)) {
        return Err(SohError::new("quantised: an image with clear pixels needs at least 2 colors, one of them clear"));
    }
    // The palette: one clear entry when there are clear pixels, the rest by median cut over the visible colors. The keys
    // come ascending, so the visible colors are already in the fixed order the cut needs.
    let mut clear: Option<(u32, f64)> = None;
    let (mut keys, mut counts) = (Vec::new(), Vec::new());
    for (&k, &c) in all.keys.iter().zip(&all.counts) {
        if !is_clear(k) {
            keys.push(k);
            counts.push(c);
        } else if clear.is_none_or(|b| c > b.1) {
            clear = Some((k, c));
        }
    }
    let mut table: Vec<[u8; 4]> = clear.iter().map(|(k, _)| k.to_be_bytes()).collect();
    let mut entry = vec![0u16; keys.len()];
    if !keys.is_empty() {
        for b in median_cut(&keys, &counts, (max - table.len()).max(1)) {
            for p in &b {
                entry[*p as usize] = table.len() as u16;
            }
            table.push(box_color(&b, &keys, &counts));
        }
    }
    let r = Reduced { table, clear: clear.is_some(), keys, entry };
    Ok(images.iter().map(|im| if dither { r.dithered(im) } else { r.mapped(im) }).collect())
}

impl Reduced {
    fn blank_like(im: &Image) -> Image {
        Image { wrap: im.wrap, ..Image::blank(im.width, im.height) }
    }

    fn mapped(&self, im: &Image) -> Image {
        let mut out = Reduced::blank_like(im);
        let mut last: Option<(u32, [u8; 4])> = None;
        for (key, px) in im.keys().zip(out.data.as_chunks_mut::<4>().0) {
            *px = match last {
                Some((was, c)) if was == key => c,
                _ if key & 0xff == 0 => self.table[0],
                _ => self.table[self.entry[self.keys.partition_point(|k| *k < key)] as usize],
            };
            last = Some((key, *px));
        }
        out
    }

    /// Floyd-Steinberg over two rows of error; the nearest visible entry by squared RGBA distance, kept for each color.
    fn dithered(&self, im: &Image) -> Image {
        let mut out = Reduced::blank_like(im);
        let w = im.width as usize;
        let mut cur = vec![[0f32; 4]; w + 2];
        let mut next = cur.clone();
        let mut nearest: HashMap<[u8; 4], [u8; 4]> = HashMap::new();
        let visible = &self.table[usize::from(self.clear)..];
        for (src, dst) in im.data.as_chunks::<4>().0.chunks_exact(w).zip(out.data.as_chunks_mut::<4>().0.chunks_exact_mut(w)) {
            for x in 0..w {
                if src[x][3] == 0 {
                    dst[x] = self.table[0];
                    continue;
                }
                let mut v = [0, 1, 2, 3].map(|k: usize| byte_of(f64::from(src[x][k]) + f64::from(cur[x + 1][k])));
                v[3] = v[3].max(1); // stays visible: the clear entry is for pixels that were clear
                if nearest.len() > 1 << 20 {
                    nearest.clear();
                }
                let c = *nearest.entry(v).or_insert_with(|| {
                    let far = |c: &[u8; 4]| -> i32 { (0..4).map(|k| (i32::from(c[k]) - i32::from(v[k])).pow(2)).sum() };
                    visible.iter().min_by_key(|c| far(c)).copied().unwrap_or_default()
                });
                dst[x] = c;
                for k in 0..4 {
                    let err = f64::from(v[k]) - f64::from(c[k]);
                    if err == 0.0 {
                        continue;
                    }
                    let add = |to: &mut f32, share: f64| *to = (f64::from(*to) + (err * share) / 16.0) as f32;
                    if x + 1 < w {
                        add(&mut cur[x + 2][k], 7.0);
                        add(&mut next[x + 2][k], 1.0);
                    }
                    if x > 0 {
                        add(&mut next[x][k], 3.0);
                    }
                    add(&mut next[x + 1][k], 5.0);
                }
            }
            std::mem::swap(&mut cur, &mut next);
            next.fill([0.0; 4]);
        }
        out
    }
}

/// The PNG of an image that may be quantised to fit a palette PNG (`to_png` with `quantise`), with a note when that
/// changed anything that shows: the colors before and after and the error. Every place that makes a PNG this way gives
/// the note on. (`depth` is 'auto' when left out, `what` is 'the image' when left out.)
pub fn quantised_png(img: &Image, depth: Option<Depth>, what: Option<&str>) -> Result<QuantisedPngResult, SohError> {
    let depth = depth.unwrap_or(Depth::Auto);
    let opts = PngOptions { depth: Some(depth), ..PngOptions::default() };
    let most = if depth == Depth::One { 2 } else { 256 };
    let colors = if depth == Depth::ThirtyTwo { 0 } else { img.color_count() };
    if colors <= most {
        return Ok(QuantisedPngResult { png: img.to_png(&opts)?, notes: vec![] });
    }
    let q = img.quantised(most as f64, None)?;
    let e = error_between(std::iter::once((img, &q)));
    let png = q.to_png(&opts)?;
    if e.worst == 0.0 {
        return Ok(QuantisedPngResult { png, notes: vec![] }); // only clear pixels' hidden colors: nothing that shows
    }
    let note = format!(
        "{} had {} colors and was quantized to {}, as a palette PNG holds (worst {} of 255 on any channel, mean {})",
        what.unwrap_or("the image"),
        thousands(colors as f64),
        q.color_count(),
        to_js_string(e.worst),
        to_fixed(e.mean, 3)
    );
    Ok(QuantisedPngResult { png, notes: vec![note] })
}

/// Median cut: splits the colors `keys` (ascending) into at most `boxes` boxes, each a list of places among them. Each
/// step takes the box with the largest widest-channel range times the square root of its pixel count, and cuts it on
/// that channel at the weighted median. A color's place follows its key, so ordering by channel and then place is
/// ordering by channel and then key. A box's widest channel and total are worked out once, when it is made.
fn median_cut(keys: &[u32], counts: &[f64], boxes: usize) -> Vec<Vec<u32>> {
    struct Cut {
        places: Vec<u32>,
        ch: usize,
        score: f64,
        total: f64,
    }
    let chan = |p: u32, ch: usize| keys[p as usize].to_be_bytes()[ch];
    let summary = |places: Vec<u32>| -> Cut {
        let total = places.iter().fold(0.0, |t, p| t + counts[*p as usize]);
        if places.len() < 2 {
            return Cut { places, ch: 0, score: -1.0, total };
        }
        let (mut lo, mut hi) = ([255u8; 4], [0u8; 4]);
        for p in &places {
            let c = keys[*p as usize].to_be_bytes();
            for k in 0..4 {
                lo[k] = lo[k].min(c[k]);
                hi[k] = hi[k].max(c[k]);
            }
        }
        let mut ch = 0;
        for k in 1..4 {
            if hi[k] - lo[k] > hi[ch] - lo[ch] {
                ch = k;
            }
        }
        Cut { places, ch, score: f64::from(hi[ch] - lo[ch]) * total.sqrt(), total }
    };
    let mut out = vec![summary((0..keys.len() as u32).collect())];
    while out.len() < boxes {
        let (mut pick, mut score) = (None, 0.0);
        for (b, s) in out.iter().enumerate() {
            if s.score > score {
                (pick, score) = (Some(b), s.score);
            }
        }
        let Some(pick) = pick else { break };
        let Cut { mut places, ch, total, .. } = out.remove(pick);
        places.sort_unstable_by_key(|p| (chan(*p, ch), *p));
        let mut acc = 0.0;
        let mut cut = 1;
        for (i, p) in places[..places.len() - 1].iter().enumerate() {
            acc += counts[*p as usize];
            cut = i + 1;
            if acc * 2.0 >= total {
                break;
            }
        }
        let rest = places.split_off(cut);
        out.splice(pick..pick, [summary(places), summary(rest)]);
    }
    out.into_iter().map(|s| s.places).collect()
}

/// A box's color: its most common one when that holds at least a quarter of its pixels, else the weighted mean.
fn box_color(places: &[u32], keys: &[u32], counts: &[f64]) -> [u8; 4] {
    let mut total = 0.0;
    let mut top = places[0] as usize;
    let mut sum = [0.0; 4];
    for &p in places {
        let p = p as usize;
        total += counts[p];
        if counts[p] > counts[top] {
            top = p;
        }
        for (s, c) in sum.iter_mut().zip(keys[p].to_be_bytes()) {
            *s += f64::from(c) * counts[p];
        }
    }
    if counts[top] * 4.0 >= total { keys[top].to_be_bytes() } else { sum.map(|x| byte_of(x / total)) }
}

const PNG_SIGNATURE: [u8; 8] = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];

/// The width and height in a PNG's IHDR, after checking the signature and that the first chunk is IHDR.
pub fn png_size(png: &[u8]) -> Result<Vec2, SohError> {
    if png.len() < 24 || png[..8] != PNG_SIGNATURE {
        return Err(SohError::new("the image must be a PNG"));
    }
    if &png[12..16] != b"IHDR" {
        return Err(SohError::new("the PNG has no IHDR header"));
    }
    let at = |i: usize| f64::from(u32::from_be_bytes([png[i], png[i + 1], png[i + 2], png[i + 3]]));
    Ok([at(16), at(20)])
}

/// A PNG's width times height from its header; None for bytes that aren't a PNG with IHDR first (the decoder says why).
pub fn png_pixels(png: &[u8]) -> Option<f64> {
    png_size(png).ok().map(|[w, h]| w * h)
}

/// A `w` x `h` picture scaled to `tw` x `th` (each at most RESIZE_LIMIT_MAX_PX): each new pixel is the premultiplied
/// area average of the source pixels it covers. `read` gives the source pixel (x, y) as RGBA, each 0-1.
pub fn area_resize(w: u32, h: u32, read: &mut dyn FnMut(u32, u32) -> [f64; 4], tw: f64, th: f64) -> Result<Image, SohError> {
    let mut out = Image::new(tw, th, Some(RESIZE_LIMIT_MAX_PX))?;
    let (sx, sy) = (f64::from(w) / tw, f64::from(h) / th);
    // Each source pixel is weighted by how much of it falls in the target pixel.
    for (i, px) in out.data.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (tx, ty) = (i as u32 % out.width, i as u32 / out.width);
        let (x0, y0) = (f64::from(tx) * sx, f64::from(ty) * sy);
        let (x1, y1) = (x0 + sx, y0 + sy);
        let (mut r, mut g, mut b, mut a, mut area) = (0.0, 0.0, 0.0, 0.0, 0.0);
        // The least of the two: rounding can put the last pixel's far edge a hair past the source's (1026 / 7 * 7 > 1026).
        for y in y0 as u32..h.min(y1.ceil() as u32) {
            let fy = f64::from(y);
            let wy = js_min(fy + 1.0, y1) - js_max(fy, y0);
            for x in x0 as u32..w.min(x1.ceil() as u32) {
                let fx = f64::from(x);
                let wgt = (js_min(fx + 1.0, x1) - js_max(fx, x0)) * wy;
                let p = read(x, y);
                let pa = p[3] * wgt;
                r += p[0] * 255.0 * pa;
                g += p[1] * 255.0 * pa;
                b += p[2] * 255.0 * pa;
                a += pa;
                area += wgt;
            }
        }
        if a > 0.0 {
            px[..3].copy_from_slice(&[byte_of(r / a), byte_of(g / a), byte_of(b / a)]);
        }
        px[3] = byte_of((a / area) * 255.0);
    }
    Ok(out)
}

/// pixelsPng(width, height, pixels, palette?): a PNG of pixels a caller worked out, rows from the top, so that a script
/// can draw a picture and hand it to a layer or a texture. How many bytes `pixels` holds for each pixel says what they
/// are: 4 is red, green, blue and alpha; 3 red, green and blue; 1 a gray, or with `palette` (red, green, blue and alpha
/// for each color, 256 at most) the number of a color in it. A gray picture and one with a palette are written with a
/// palette, 1 bit a pixel when it has two colors or one, so the game holds them at a byte or a bit a pixel. Each side is
/// from 1 to IMAGE_WRITE_LIMIT_PX, a palette image's most.
pub fn pixels_png(width: f64, height: f64, pixels: &[u8], palette: Option<&[u8]>) -> Result<Vec<u8>, SohError> {
    let side = |x: f64| x.trunc() == x && (1.0..=WRITE_LIMIT).contains(&x);
    if !side(width) || !side(height) {
        return Err(SohError::new(format!("pixelsPng: the width and the height are whole numbers of pixels from 1 to {IMAGE_WRITE_LIMIT_PX}")));
    }
    let (w, h) = (width as u32, height as u32);
    let n = w as usize * h as usize;
    let held = |each: &str| SohError::new(format!("pixelsPng: {} bytes is not a {w} x {h} picture: {each}", thousands(pixels.len() as f64)));
    match palette {
        Some(p) => {
            if p.is_empty() || p.len() % 4 != 0 || p.len() > 1024 {
                return Err(SohError::new("pixelsPng: the palette holds red, green, blue and alpha for each color, 1 to 256 colors".to_string()));
            }
            if pixels.len() != n {
                return Err(held("with a palette, a pixel is one byte, the number of its color"));
            }
            let colors = p.len() / 4;
            if let Some(i) = pixels.iter().find(|&&i| usize::from(i) >= colors) {
                return Err(SohError::new(format!("pixelsPng: a pixel names color {i}, and the palette has {colors}")));
            }
            encode_png_indexed(w, h, pixels, p, (colors <= 2).then_some(1.0))
        }
        None if pixels.len() == n => {
            let ramp: Vec<u8> = (0..=255u8).flat_map(|v| [v, v, v, 255]).collect();
            encode_png_indexed(w, h, pixels, &ramp, None)
        }
        None if pixels.len() == n * 3 => encode_png(w, h, pixels),
        None if pixels.len() == n * 4 => encode_png_rgba(w, h, pixels, &EncodePngRgbaO::default()),
        None => Err(held("a pixel is 1 byte (gray), 3 (red, green, blue) or 4 (with alpha)")),
    }
}

/// A PNG scaled down, keeping its aspect ratio, so neither side is over `limit` pixels (IMAGE_WRITE_LIMIT_PX when left
/// out): each new pixel is the area average of the source pixels it covers. A PNG already within the limit comes back as
/// it is (decoded all the same, so one whose data is cut short or broken is refused). The result is a palette PNG (1-bit
/// for two colors) when it has at most 256 colors, else RGBA. A JPEG comes back as a PNG, upright, whatever its size. `from` and `to` are [width, height].
pub fn resize_to_limit(png: &[u8], limit: Option<f64>) -> Result<ResizeToLimitResult, SohError> {
    let limit = limit.unwrap_or(WRITE_LIMIT);
    if limit.trunc() != limit || !(1.0..=RESIZE_LIMIT_MAX_PX).contains(&limit) {
        return Err(SohError::new(format!("resizeToLimit: the limit is a whole number of pixels from 1 to {RESIZE_LIMIT_MAX_PX}")));
    }
    if picture::is_jpeg(png) {
        let from = picture::picture_size(png)?;
        let p = picture::read_picture(png, None, Some(limit))?;
        let rgb: Vec<u8> = p.pixels.as_chunks::<4>().0.iter().flat_map(|c| [c[0], c[1], c[2]]).collect();
        return Ok(ResizeToLimitResult { png: encode_png(p.width, p.height, &rgb)?, from, to: [f64::from(p.width), f64::from(p.height)] });
    }
    let [w, h] = png_size(png)?;
    if ![w, h].iter().all(|x| (1.0..=RESIZE_SOURCE_LIMIT_PX).contains(x)) {
        return Err(SohError::new(format!("resizeToLimit reads images up to {RESIZE_SOURCE_LIMIT_PX}x{RESIZE_SOURCE_LIMIT_PX} pixels; this one is {w}x{h}")));
    }
    // Whatever its size: a PNG that can't be read isn't passed on as a good one. Its rows are read as they are, never
    // made RGBA, so any size above passes the decoder's pixel limit; its limit on the rows' bytes holds.
    let d = decode_png(png, Some(RESIZE_SOURCE_LIMIT_PX * RESIZE_SOURCE_LIMIT_PX))?;
    if w <= limit && h <= limit {
        return Ok(ResizeToLimitResult { png: png.to_vec(), from: [w, h], to: [w, h] });
    }
    let k = limit / js_max(w, h);
    let [tw, th] = [w, h].map(|x| js_max(1.0, js_min(limit, js_round(x * k))));
    let out = area_resize(w as u32, h as u32, &mut |x, y| pixel_rgba(&d, x, y), tw, th)?;
    Ok(ResizeToLimitResult { png: out.to_png(&PngOptions { depth: Some(Depth::Auto), ..PngOptions::default() })?, from: [w, h], to: [tw, th] })
}

/// Whether every texel of `img` holds the same color, alpha included (a uniform picture: one color everywhere).
pub fn is_uniform(img: &Image) -> Result<bool, SohError> {
    let px = img.data.as_chunks::<4>().0;
    Ok(px.first().is_some_and(|first| px.iter().all(|p| p == first)))
}
