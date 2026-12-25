// SPDX-License-Identifier: MIT
//! Texture generators (texture/generators.ts): hull plating, grating, window strips, stripes and bands, lettering and decal
//! sheets, drawn on image.rs's surface. Each is deterministic for its options (the seed included) and suggests a tile_ft:
//! how many feet one repeat of the image should cover on a face, across its width. The tiling ones draw with `wrap` on, so
//! they repeat without seams, and they keep to at most 256 colors, so `to_png` with the depth left to choose writes them as
//! palette PNGs at a quarter of the memory cost (an eighth of that again for two colors).

#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::format::errors::SohError;
use crate::format::header::IMAGE_WRITE_LIMIT_PX;
use crate::js::jsmath::hypot2;
use crate::js::jsnum::{js_max, js_min, js_round, to_js_string};
use crate::js::jsstr::to_upper_case;
use crate::js::map::JsMap;
use crate::model::args::in_front;
use crate::planned::Makers;
use crate::texture::font::{
    drawn_text, excerpt, fill_text_rows, glyphs, layout_text, load_font, require_glyphs, require_ink, text_edges, text_width, Coverage, FontChoice, OutlineFont, TextEdgesOpts, ADVANCE, MAX_MASK_PX, TEXT_HEIGHT,
};
use crate::texture::image::{Image, Rgba};
use crate::texture::materials::index::{grating_pattern, plating_pattern, render_pattern, window_pattern, GratingPatternO, PlatingOptions, WindowOptions};
use std::collections::HashSet;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

const LIMIT: f64 = IMAGE_WRITE_LIMIT_PX as f64;
const CLEAR: Rgba = Rgba { rgb: [0.0; 3], a: Some(0.0) };

const fn solid(r: f64, g: f64, b: f64) -> Rgba {
    Rgba { rgb: [r, g, b], a: None }
}

/// A generated texture and the feet one repeat of it should cover across its width.
#[derive(Clone)]
pub struct Generated {
    pub image: Image,
    pub tile_ft: f64,
}

pub struct TileCellsO<'a> {
    pub size: f64,
    pub height_px: Option<f64>,
    pub given: Option<f64>,
    pub dflt: f64,
    pub name: String,
    pub cell: String,
    pub ok: Box<dyn Fn(f64) -> bool + 'a>,
}

#[derive(Clone)]
pub struct TileCellsResult {
    pub across: f64,
    pub up: f64,
}

#[derive(Clone, Default)]
pub struct HullPlatingOpts {
    pub panel_ft: Option<f64>,
    pub seed: Option<f64>,
    pub tone: Option<Rgba>,
    pub panels: Option<f64>,
    pub size_px: Option<f64>,
    pub height_px: Option<f64>,
}

#[derive(Clone, Default)]
pub struct GratingOpts {
    pub seed: Option<f64>,
    pub tone: Option<Rgba>,
    pub cells: Option<f64>,
    pub cell_ft: Option<f64>,
    pub size_px: Option<f64>,
    pub height_px: Option<f64>,
}

#[derive(Clone, Default)]
pub struct WindowStripOpts {
    pub seed: Option<f64>,
    pub hull: Option<Rgba>,
    pub glow: Option<Rgba>,
    pub dark: Option<Rgba>,
    pub windows: Option<f64>,
    pub lit: Option<f64>,
    pub window_ft: Option<f64>,
    pub size_px: Option<f64>,
    pub height_px: Option<f64>,
}

#[derive(Clone)]
pub struct StripesOpts {
    pub colors: Vec<Rgba>,
    pub widths: Option<Vec<f64>>,
    pub direction: Option<StripesOptsDirection>,
    pub size_px: Option<f64>,
    pub height_px: Option<f64>,
    pub tile_ft: Option<f64>,
}

named! {
    pub enum StripesOptsDirection {
        Diagonal = "diagonal",
        Horizontal = "horizontal",
        Vertical = "vertical",
    }
}

/// Lettering's options; see lettering.
#[derive(Clone, Default)]
pub struct LetteringOptions {
    /// 'sans' (Inter, the default), 'lcars' (Antonio), 'pixel' (the 5×7 font), or a TrueType or CFF font's bytes.
    pub font: Option<FontChoice>,
    pub color: Option<Rgba>,
    pub background: Option<Rgba>,
    pub outline: Option<Option<Rgba>>,
    /// Outline fonts: the outline's width in pixels (default about a sixteenth of the cap height, at least 1).
    pub outline_px: Option<f64>,
    /// Outline fonts: a copy of the text (and outline) in `color`, `dx`, `dy` pixels right and down, under it.
    pub shadow: Option<Option<LetteringOptionsShadow>>,
    /// Outline fonts: the height of the capital letters in pixels (default 48).
    pub size_px: Option<f64>,
    /// Outline fonts: the height of the capital letters in feet; sets tileFt (default 1.5, unless heightFt is given).
    pub size_ft: Option<f64>,
    /// Outline fonts: ems of extra space between letters (default 0; LCARS lettering reads well at 0.02-0.05).
    pub tracking: Option<f64>,
    /// Outline fonts: false thresholds the edges at 50%, so the text and background are two flat colors.
    pub antialias: Option<bool>,
    /// Draw the text upper-cased (outline fonts; the pixel font always is).
    pub upper: Option<bool>,
    pub padding_px: Option<f64>,
    /// The image's height in feet (instead of sizeFt).
    pub height_ft: Option<f64>,
    /// Pixel font: pixels a dot.
    pub scale: Option<f64>,
    /// Pixel font: rounded, antialiased dots.
    pub smooth: Option<bool>,
    /// Bolder strokes above 1: the pixel font's smooth dots, or an outline font's glyphs grown by (weight − 1) × 6% of the cap height.
    pub weight: Option<f64>,
}

#[derive(Clone)]
pub struct LetteringOptionsShadow {
    pub color: Rgba,
    pub dx: f64,
    pub dy: f64,
}

#[derive(Clone)]
pub struct TextMasksO {
    pub cap_px: f64,
    pub pad: f64,
    pub tracking: Option<f64>,
    pub weight: Option<f64>,
    pub outline_px: Option<f64>,
    pub outline: Option<bool>,
    pub antialias: Option<bool>,
    pub max_width_px: Option<f64>,
    pub max_height_px: Option<f64>,
}

#[derive(Clone)]
pub struct TextMasksResult {
    pub fill: Coverage,
    pub ring: Option<Coverage>,
    pub baseline: f64,
    pub advance: f64,
    pub left: f64,
}

/// A mark's cell on a decal sheet, in pixels from the top-left.
#[derive(Clone)]
pub struct DecalBox {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// Refuses a number that isn't above 0.
fn positive(v: f64, what: &str) -> Result<(), SohError> {
    if v.is_finite() && v > 0.0 { Ok(()) } else { Err(SohError::new(format!("{what} is a number above 0"))) }
}

fn whole(v: f64) -> bool {
    v.is_finite() && v.fract() == 0.0
}

/// Refuses an image side that isn't a whole number of pixels from `min` (1 when left out: no image is too small) to the
/// game's limit.
pub fn size_ok(n: f64, what: &str, min: Option<f64>) -> Result<(), SohError> {
    let min = min.unwrap_or(1.0);
    if !whole(n) || n < min || n > LIMIT {
        return Err(SohError::new(format!("{what} is a whole number of pixels from {} to {}", to_js_string(min), to_js_string(LIMIT))));
    }
    Ok(())
}

/// The cells (plates, openings, slats) across and up a tile `size` px wide and `height_px` high (square when left out), so
/// that it repeats without a seam either way. `given` cells across keep their pixels up the image too; left out, the
/// fewest from `dflt` whose pixels `ok` takes and that fill both sides.
pub fn tile_cells(what: &str, o: &TileCellsO<'_>) -> Result<TileCellsResult, SohError> {
    let size = o.size;
    let Some(h) = o.height_px else {
        let n = o.given.unwrap_or(o.dflt);
        return Ok(TileCellsResult { across: n, up: n });
    };
    size_ok(h, &format!("{what}: heightPx"), None)?;
    let s = to_js_string;
    if let Some(given) = o.given {
        let px = size / given;
        // A count that doesn't suit the width is the caller's own refusal.
        if !whole(px) || !(o.ok)(px) {
            return Ok(TileCellsResult { across: given, up: given });
        }
        if h % px != 0.0 {
            return Err(SohError::new(format!("{what}: heightPx is a multiple of {}, a {}'s pixels at {} px across {} {}, so the tile repeats", s(px), o.cell, s(size), s(given), o.name)));
        }
        return Ok(TileCellsResult { across: given, up: h / px });
    }
    let mut n = o.dflt;
    while n <= size {
        let px = size / n;
        if whole(px) && (o.ok)(px) && h % px == 0.0 {
            return Ok(TileCellsResult { across: n, up: h / px });
        }
        n += 1.0;
    }
    Err(SohError::new(format!("{what}: no whole number of {}s fills {} x {} px both ways; choose a width and height that share a larger divisor, or give {}", o.cell, s(size), s(h), o.name)))
}

/// Hull plating: `panels` × `panels` plates a `panel_ft` feet square, every other row offset by half a plate (for an even
/// `panels`), each plate a slightly different shade of `tone`, with grain, recessed seams lit along one side, rivets at the
/// plate corners and the odd access hatch. Tiles; tile_ft = panel_ft × panels. `height_px` (square by default) holds whole
/// rows of plates; left to choose, `panels` is the fewest from 4 whose plates fill both sides.
pub fn hull_plating(opts: &HullPlatingOpts) -> Result<Generated, SohError> {
    let (panel_ft, size) = (opts.panel_ft.unwrap_or(4.0), opts.size_px.unwrap_or(256.0));
    positive(panel_ft, "hullPlating: panelFt")?;
    size_ok(size, "hullPlating: sizePx", None)?;
    let cells = TileCellsO { size, height_px: opts.height_px, given: opts.panels, dflt: 4.0, name: "panels".to_owned(), cell: "plate".to_owned(), ok: Box::new(|px| px % 2.0 == 0.0) };
    let TileCellsResult { across: panels, up: rows } = tile_cells("hullPlating", &cells)?;
    if !whole(panels) || panels < 1.0 || size % panels != 0.0 || (size / panels) % 2.0 != 0.0 {
        return Err(SohError::new(format!("hullPlating: panels is a whole number that divides {} into an even number of pixels", to_js_string(size))));
    }
    let tile_ft = panel_ft * panels;
    let p = plating_pattern(&PlatingOptions {
        panel_ft: Some(panel_ft),
        panels: Some(panels),
        rows: Some(rows),
        seed: Some(opts.seed.unwrap_or(1.0)),
        tone: Some(opts.tone.unwrap_or(solid(128.0, 132.0, 140.0))),
        ..PlatingOptions::default()
    })?;
    Ok(Generated { image: render_pattern(&p, size / tile_ft, Some(size), Some(opts.height_px.unwrap_or(size)), None)?, tile_ft })
}

/// Grating: a square mesh of flat bars over dark openings, the bars lit along one edge and shaded along the other. `cells`
/// openings each way (default 4), each `cell_ft` feet (default 0.5). Tiles; tile_ft = cells × cell_ft. `height_px` (square
/// by default) holds whole rows of cells.
pub fn grating(opts: &GratingOpts) -> Result<Generated, SohError> {
    let (cell_ft, size) = (opts.cell_ft.unwrap_or(0.5), opts.size_px.unwrap_or(128.0));
    positive(cell_ft, "grating: cellFt")?;
    size_ok(size, "grating: sizePx", None)?;
    let o = TileCellsO { size, height_px: opts.height_px, given: opts.cells, dflt: 4.0, name: "cells".to_owned(), cell: "cell".to_owned(), ok: Box::new(|px| px >= 6.0) };
    let TileCellsResult { across: cells, up: rows } = tile_cells("grating", &o)?;
    if !whole(cells) || cells < 1.0 || size % cells != 0.0 || size / cells < 6.0 {
        return Err(SohError::new(format!("grating: cells is a whole number that divides {} into cells of 6 pixels or more", to_js_string(size))));
    }
    let tile_ft = cells * cell_ft;
    let p = grating_pattern(&GratingPatternO {
        seed: Some(opts.seed.unwrap_or(1.0)),
        tone: Some(opts.tone.unwrap_or(solid(104.0, 108.0, 112.0))),
        cells: Some(cells),
        rows: Some(rows),
        cell_ft: Some(cell_ft),
        ..GratingPatternO::default()
    })?;
    Ok(Generated { image: render_pattern(&p, size / tile_ft, Some(size), Some(opts.height_px.unwrap_or(size)), None)?, tile_ft })
}

/// A window strip: a row of `windows` framed windows in a band of hull, a share `lit` of them (chosen by the seed) glowing
/// in a few tints of `glow`, the rest dark glass with a sheen. Tiles across; tile_ft = windows × window_ft. The image is a
/// quarter as high as it is wide; when that is no whole number of pixels, its whole repeats are stretched or squeezed up it
/// to fit (250×63 by 0.8%; a width that 4 divides, and 32 or more, not at all). `height_px` draws it to another height the
/// same way.
pub fn window_strip(opts: &WindowStripOpts) -> Result<Generated, SohError> {
    let (windows, lit, window_ft) = (opts.windows.unwrap_or(8.0), opts.lit.unwrap_or(0.7), opts.window_ft.unwrap_or(3.0));
    let w = opts.size_px.unwrap_or(256.0);
    positive(window_ft, "windowStrip: windowFt")?;
    size_ok(w, "windowStrip: sizePx", None)?;
    if let Some(h) = opts.height_px {
        size_ok(h, "windowStrip: heightPx", None)?;
    }
    if !(0.0..=1.0).contains(&lit) {
        return Err(SohError::new("windowStrip: lit is the share of windows lit, from 0 to 1"));
    }
    if !whole(windows) || windows < 1.0 || w % windows != 0.0 || w / windows < 8.0 {
        return Err(SohError::new(format!("windowStrip: windows is a whole number that divides {} into windows of 8 pixels or more", to_js_string(w))));
    }
    let tile_ft = windows * window_ft;
    let h = opts.height_px.unwrap_or_else(|| js_max(8.0, js_round(w / 4.0)));
    let p = window_pattern(&WindowOptions {
        seed: Some(opts.seed.unwrap_or(1.0)),
        hull: Some(opts.hull.unwrap_or(solid(122.0, 126.0, 134.0))),
        glow: Some(opts.glow.unwrap_or(solid(255.0, 222.0, 150.0))),
        dark: Some(opts.dark.unwrap_or(solid(26.0, 34.0, 48.0))),
        windows: Some(windows),
        window_ft: Some(window_ft),
        lit: Some(lit),
        ..WindowOptions::default()
    })?;
    // A whole number of repeats up the image: drawn to fit when a quarter of the width is no whole number of pixels.
    let repeats = js_max(1.0, js_round((4.0 * h) / w));
    let span = (4.0 * h != repeats * w).then(|| repeats * p.period_ft[1]);
    Ok(Generated { image: render_pattern(&p, w / tile_ft, Some(w), Some(h), span)?, tile_ft })
}

/// Stripes and bands: `colors` in turn, each as wide as its entry in `widths` (relative; equal by default). 'diagonal' runs
/// them at 45 degrees (hazard stripes), 'horizontal' stacks bands down the image, 'vertical' side by side. Tiles; tile_ft
/// is given (default 4). `height_px` (square by default) makes a long or thin one; its diagonals run as near 45 degrees as
/// whole stripes both ways allow.
pub fn stripes(opts: &StripesOpts) -> Result<Generated, SohError> {
    let colors = &opts.colors;
    if colors.len() < 2 {
        return Err(SohError::new("stripes: colours lists at least 2 colors"));
    }
    let widths = opts.widths.clone().unwrap_or_else(|| vec![1.0; colors.len()]);
    if widths.len() != colors.len() || !widths.iter().all(|v| v.is_finite() && *v > 0.0) {
        return Err(SohError::new("stripes: widths gives a number above 0 for each color"));
    }
    let (dir, size, tile_ft) = (opts.direction.unwrap_or(StripesOptsDirection::Diagonal), opts.size_px.unwrap_or(128.0), opts.tile_ft.unwrap_or(4.0));
    size_ok(size, "stripes: sizePx", None)?;
    let high = opts.height_px.unwrap_or(size);
    size_ok(high, "stripes: heightPx", None)?;
    positive(tile_ft, "stripes: tileFt")?;
    let total = widths.iter().fold(0.0, |a, b| a + b);
    let mut acc = 0.0;
    let ends: Vec<f64> = widths
        .iter()
        .map(|v| {
            acc += v;
            acc / total
        })
        .collect();
    // Diagonal periods across and up the image: one along the shorter side, and the whole number nearest as long along the
    // longer, so both ways repeat without a seam.
    let (nx, ny) = (js_max(1.0, js_round(size / high)), js_max(1.0, js_round(high / size)));
    let full = 2.0 * size * high;
    let mut img = Image::new(size, high, None)?;
    img.wrap = true;
    for y in 0..img.height {
        for x in 0..img.width {
            let (x, y) = (f64::from(x), f64::from(y));
            // Position along the stripe pattern, 0-1, one period across the image (so it tiles).
            let t = match dir {
                StripesOptsDirection::Horizontal => (y + 0.5) / high,
                StripesOptsDirection::Vertical => (x + 0.5) / size,
                StripesOptsDirection::Diagonal => (((2.0 * x + 1.0) * nx * high + (2.0 * y + 1.0) * ny * size) % full) / full,
            };
            let k = ends.iter().position(|e| t < *e).unwrap_or(colors.len() - 1);
            img.rect(x, y, 1.0, 1.0, &colors[k]);
        }
    }
    img.refused()?;
    Ok(Generated { image: img, tile_ft })
}

/// A box blur of a w×h coverage mask, radius r each way (two passes, near a Gaussian).
fn blur_mask(m: &[f32], w: usize, h: usize, r: f64) -> Vec<f32> {
    let mut a = m.to_vec();
    if r < 1.0 {
        return a;
    }
    let (r, n) = (r as usize, 2.0 * r + 1.0);
    let mut b = vec![0f32; a.len()];
    let mut sums = vec![0f64; w];
    let back = |v: usize| v.saturating_sub(r);
    for _ in 0..2 {
        for (from, to) in a.chunks_exact(w).zip(b.chunks_exact_mut(w)) {
            let mut s = 0.0;
            // The r + 1 at and before the row's start all read its first.
            (0..=r).for_each(|_| s += f64::from(from[0]));
            (1..=r).for_each(|x| s += f64::from(from[x.min(w - 1)]));
            for x in 0..w {
                to[x] = (s / n) as f32;
                s += f64::from(from[(x + r + 1).min(w - 1)]) - f64::from(from[back(x)]);
            }
        }
        std::mem::swap(&mut a, &mut b);
        // Down the columns, all of them a row at a time (each column's running sum is the same; memory is read in order).
        sums.fill(0.0);
        for y in std::iter::repeat_n(0, r + 1).chain((1..=r).map(|y| y.min(h - 1))) {
            sums.iter_mut().zip(&a[y * w..]).for_each(|(s, v)| *s += f64::from(*v));
        }
        for y in 0..h {
            let (add, drop) = ((y + r + 1).min(h - 1) * w, back(y) * w);
            for x in 0..w {
                b[y * w + x] = (sums[x] / n) as f32;
                sums[x] += f64::from(a[add + x]) - f64::from(a[drop + x]);
            }
        }
        std::mem::swap(&mut a, &mut b);
    }
    a
}

/// The most pixels smooth lettering may have: it is drawn at 64 samples a pixel.
const MAX_SMOOTH_PX: f64 = 1_000_000.0;

/// Smooth lettering's letters: how they are placed, and their colors.
struct Smooth<'a> {
    text: &'a str,
    pad: f64,
    scale: f64,
    color: Rgba,
    outline: Option<Rgba>,
    weight: f64,
}

/// Smooth lettering over `img`: drawn K× larger, rounded by blurring and re-thresholding, then box-averaged down.
fn draw_smooth(img: &mut Image, s: &Smooth) {
    const K: usize = 8;
    let k = K as f64;
    let (iw, ih) = (img.width as usize, img.height as usize);
    let (w, h) = (iw * K, ih * K);
    let mut dots = vec![0f32; w * h];
    let (pad, d) = (s.pad as usize * K, s.scale as usize * K);
    let all = glyphs();
    // The characters as JavaScript has them: a pair of surrogates is two, each drawn as '?'.
    for (n, unit) in drawn_text(s.text).encode_utf16().enumerate() {
        let known = char::from_u32(u32::from(unit)).and_then(|c| all.get(&c.to_string()));
        let Some(g) = known.or_else(|| all.get(&"?".to_owned())) else { continue };
        for (r, dots_of) in g.iter().enumerate().take(TEXT_HEIGHT as usize) {
            for col in 0..5 {
                if (*dots_of as u32 >> (4 - col)) & 1 == 0 {
                    continue;
                }
                let (x0, y0) = (pad + (n * ADVANCE as usize + col) * d, pad + r * d);
                for y in y0..h.min(y0 + d) {
                    let to = w.min(x0 + d);
                    if x0 < to {
                        dots[y * w + x0..y * w + to].fill(1.0);
                    }
                }
            }
        }
    }
    let cut = js_max(0.1, js_min(0.9, 0.5 / s.weight));
    let over = |m: Vec<f32>, cut: f64| -> Vec<f32> { m.into_iter().map(|v| if f64::from(v) > cut { 1.0 } else { 0.0 }).collect() };
    let fill = over(blur_mask(&dots, w, h, js_round(s.scale * k * 0.3)), cut);
    let ring = s.outline.map(|_| over(blur_mask(&fill, w, h, js_max(k, js_round((s.scale * k) / 3.0))), 0.02));
    let share = |m: &[f32], x: usize, y: usize| (0..K).map(|j| m[(y * K + j) * w + x * K..][..K].iter().map(|v| f64::from(*v)).sum::<f64>()).sum::<f64>() / (k * k);
    for y in 0..ih {
        for x in 0..iw {
            let (f, o) = (share(&fill, x, y), ring.as_ref().map_or(0.0, |r| share(r, x, y)));
            let px = &mut img.data[(y * iw + x) * 4..][..4];
            // Premultiplied: the background, the outline over it, the letters over that.
            let mut a = f64::from(px[3]) / 255.0;
            let mut c = [0, 1, 2].map(|ch| f64::from(px[ch]) * a);
            for (col, cov) in [(s.outline, o), (Some(s.color), f)] {
                let Some(col) = col.filter(|_| cov > 0.0) else { continue };
                let ca = (cov * col.a.unwrap_or(255.0)) / 255.0;
                for ch in 0..3 {
                    c[ch] = col.rgb[ch] * ca + c[ch] * (1.0 - ca);
                }
                a = ca + a * (1.0 - ca);
            }
            for ch in 0..3 {
                px[ch] = if a > 0.0 { byte(js_round(c[ch] / a)) } else { 0 };
            }
            px[3] = byte(js_round(a * 255.0));
        }
    }
}

/// A number as a Uint8ClampedArray or a Uint8Array takes one of 0 to 255.
fn byte(x: f64) -> u8 {
    x as u8
}

/// Above this many taps in all, or a radius over 4, a dilation is done by distances (dilate_wide) instead of tap by tap,
/// with the same result to the last bit.
pub const PLAIN_DILATE_TAPS: f64 = 10_000_000.0;
/// The most pixel pairs (and rows of them) a dilation by distances may look at, counted before it looks at any. An
/// antialiased edge is next to solid ink, which is nearer to almost every pixel, so no lettering found is refused.
const DILATE_PAIRS: f64 = 300_000_000.0;

/// `cov` grown by `r` pixels (a soft-edged disc dilation: each pixel the most any pixel within r + 0.5 covers it).
pub fn dilate(cov: Coverage, r: f64) -> Result<Coverage, SohError> {
    if !r.is_finite() {
        return Err(SohError::new("the pixels to grow a mask by is a number"));
    }
    if !(r > 0.0) {
        return Ok(cov);
    }
    let reach = r.ceil();
    if !(cov.w * cov.h <= MAX_MASK_PX) {
        return Err(SohError::new(format!("a mask of {}x{} pixels is too large to grow", to_js_string(cov.w), to_js_string(cov.h))));
    }
    if r > 4.0 || cov.w * cov.h * ((2.0 * reach + 1.0) * (2.0 * reach + 1.0)) > PLAIN_DILATE_TAPS {
        return dilate_wide(&cov, r);
    }
    let (w, h, reach) = (cov.w as i64, cov.h as i64, reach as i64);
    let mut taps: Vec<(i64, i64, f64)> = vec![];
    for dy in -reach..=reach {
        for dx in -reach..=reach {
            let k = js_max(0.0, js_min(1.0, r + 0.5 - hypot2(dx as f64, dy as f64)));
            if k > 0.0 {
                taps.push((dx, dy, k));
            }
        }
    }
    let mut out = Vec::with_capacity(cov.a.len());
    for y in 0..h {
        for x in 0..w {
            let mut m = 0.0;
            for (dx, dy, k) in &taps {
                let (x, y) = (x + dx, y + dy);
                if x < 0 || y < 0 || x >= w || y >= h {
                    continue;
                }
                let v = f64::from(cov.a[(y * w + x) as usize]) * k;
                if v > m {
                    m = v;
                }
            }
            out.push(m as f32);
        }
    }
    Ok(Coverage { a: out, ..cov })
}

/// The distance whose square is the index, as Math.hypot gives it (a hair off the square root for some, such as 18): up to
/// 4 pixels, dilate's answers are the same by either way, to the last bit.
fn hypots() -> [f64; 21] {
    std::array::from_fn(|d2| {
        let sides = (0..=4usize).flat_map(|x| (0..=4usize).map(move |y| (x, y)));
        sides.into_iter().find(|(x, y)| x * x + y * y == d2).map_or_else(|| (d2 as f64).sqrt(), |(x, y)| hypot2(x as f64, y as f64))
    })
}

/// dilate by distances, for a large radius or mask. What the fully covered pixels do for a pixel depends only on the
/// nearest of them, so an exact distance transform gives it at a fixed cost a pixel. The part-covered ones are looked at
/// one by one, but only for the pixels where the nearest covered pixel of either kind could do better; those pairs are
/// counted first, and too many of them (coverage with no solid ink in it) are refused.
fn dilate_wide(cov: &Coverage, r: f64) -> Result<Coverage, SohError> {
    let (w, h, a) = (cov.w as usize, cov.h as usize, &cov.a);
    let reach = r.ceil() as usize;
    let cap = 0xfffe.min(reach + 1) as u16;
    let near = hypots();
    let small = r <= 4.0;
    let dist = |d2: f64| if small && d2 <= 20.0 { near[d2 as usize] } else { d2.sqrt() };
    let full = column_distances(a, w, cap, |v| v >= 1.0);
    let some = column_distances(a, w, cap, |v| v > 0.0);
    // The part-covered pixels' columns, row by row, and how many of them come before each pixel: a run of a row's are
    // part[before[from]] up to part[before[to]]. Rows py0 to py1 are the ones with any.
    let mut before: Vec<u32> = Vec::with_capacity(w * h + 1);
    let mut part: Vec<u32> = vec![];
    let (mut py0, mut py1) = (h as i64, -1i64);
    for (i, v) in a.iter().enumerate() {
        before.push(part.len() as u32);
        if *v > 0.0 && *v < 1.0 {
            part.push((i % w) as u32);
            py1 = (i / w) as i64;
            py0 = py0.min(py1);
        }
    }
    before.push(part.len() as u32);
    let mut env = Envelope { v: vec![0; w], z: vec![0.0; w + 1] };
    let (mut d_full, mut d_some) = (vec![0.0; w], vec![0.0; w]);
    let edge = r + 0.5;
    let cover = |d: f64| if d >= edge { 0.0 } else if d <= edge - 1.0 { 1.0 } else { edge - d };
    // First what the full ones do, and which pixels the part-covered ones in reach could still raise: counted, with a step
    // for each row, before any is looked at. `band` holds how many part-covered pixels each column has in reach of the row,
    // and `up_to` how many the columns to the left of each pixel have.
    let mut out = vec![0f32; w * h];
    let mut todo = vec![false; w * h];
    let mut band = vec![0i64; w];
    let mut up_to = vec![0i64; w + 1];
    let add_row = |band: &mut [i64], y: usize, sign: i64| {
        for x in &part[before[y * w] as usize..before[(y + 1) * w] as usize] {
            band[*x as usize] += sign;
        }
    };
    (0..h.min(reach)).for_each(|y| add_row(&mut band, y, 1));
    let mut pairs = 0.0;
    let r_i = reach as i64;
    for y in 0..h {
        if y + reach < h {
            add_row(&mut band, y + reach, 1);
        }
        if y > reach {
            add_row(&mut band, y - reach - 1, -1);
        }
        for x in 0..w {
            up_to[x + 1] = up_to[x] + band[x];
        }
        let rows = (py1.min(y as i64 + r_i) - py0.max(y as i64 - r_i) + 1).max(0);
        env.row_distances(&full[y * w..(y + 1) * w], cap, &mut d_full);
        env.row_distances(&some[y * w..(y + 1) * w], cap, &mut d_some);
        for x in 0..w {
            let m = cover(dist(d_full[x]));
            out[y * w + x] = m as f32;
            if !(cover(dist(d_some[x])) > m) {
                continue;
            }
            todo[y * w + x] = true;
            pairs += (rows + up_to[w.min(x + reach + 1)] - up_to[x.saturating_sub(reach)]) as f64;
        }
        if pairs > DILATE_PAIRS {
            return Err(SohError::new(format!("lettering with this much detail can't be grown by {} pixels; use a smaller outlinePx, weight or sizePx", to_js_string(js_max(1.0, js_round(r))))));
        }
    }
    for y in 0..h {
        let row = y as i64;
        let (near, far) = (0.max(py0 - row).max(row - py1), r_i.min((row - py0).max(py1 - row)));
        for x in 0..w {
            if !todo[y * w + x] {
                continue;
            }
            let (x0, x1) = (x.saturating_sub(reach), w.min(x + reach + 1));
            let mut m = f64::from(out[y * w + x]);
            let mut d = near;
            while d <= far && cover(d as f64) > m {
                // The row d below, and the one d above when it is another.
                for at in [row + d, row - d].into_iter().take(if d == 0 { 1 } else { 2 }) {
                    if at < py0 || at > py1 {
                        continue;
                    }
                    let at = at as usize * w;
                    for px in &part[before[at + x0] as usize..before[at + x1] as usize] {
                        let c = f64::from(a[at + *px as usize]);
                        if c <= m {
                            continue;
                        }
                        let dx = f64::from(*px) - x as f64;
                        let q = c * cover(dist(dx * dx + (d * d) as f64));
                        if q > m {
                            m = q;
                        }
                    }
                }
                d += 1;
            }
            out[y * w + x] = m as f32;
        }
    }
    Ok(Coverage { w: cov.w, h: cov.h, a: out })
}

/// Each pixel's distance up or down its column to the nearest pixel `is` takes, at most `cap` (which means none that near).
fn column_distances(a: &[f32], w: usize, cap: u16, is: impl Fn(f32) -> bool) -> Vec<u16> {
    let mut d: Vec<u16> = Vec::with_capacity(a.len());
    for (i, v) in a.iter().enumerate() {
        d.push(if is(*v) { 0 } else if i < w { cap } else { cap.min(d[i - w] + 1) });
    }
    for i in (0..a.len().saturating_sub(w)).rev() {
        d[i] = d[i].min(d[i + w] + 1);
    }
    d
}

/// The working rows of `row_distances`.
struct Envelope {
    v: Vec<usize>,
    z: Vec<f64>,
}

impl Envelope {
    /// The squares of a row's distances to the nearest pixel, from column_distances': the lower envelope of a parabola a
    /// column (Felzenszwalb and Huttenlocher).
    fn row_distances(&mut self, col: &[u16], cap: u16, out: &mut [f64]) {
        let Envelope { v, z } = self;
        // How many parabolas the envelope has.
        let mut n = 0;
        for (q, g) in col.iter().enumerate().filter(|c| *c.1 < cap) {
            let (g, qf) = (f64::from(*g), q as f64);
            let f = g * g + qf * qf;
            let mut s = f64::NEG_INFINITY;
            while n > 0 {
                let (p, gp) = (v[n - 1] as f64, f64::from(col[v[n - 1]]));
                s = (f - (gp * gp + p * p)) / (2.0 * (qf - p));
                if s > z[n - 1] {
                    break;
                }
                n -= 1;
            }
            v[n] = q;
            z[n] = if n == 0 { f64::NEG_INFINITY } else { s };
            n += 1;
        }
        if n == 0 {
            return out.fill(f64::INFINITY);
        }
        let mut j = 0;
        for (x, o) in out.iter_mut().enumerate() {
            let x = x as f64;
            while j + 1 < n && z[j + 1] < x {
                j += 1;
            }
            let (p, g) = (v[j] as f64, f64::from(col[v[j]]));
            *o = g * g + (x - p) * (x - p);
        }
    }
}

/// Paints `color` over `img` by `cov`'s coverage (source over), its pixel (0, 0) at (ox, oy); wraps when the image does.
pub fn paint_coverage(img: &mut Image, cov: &Coverage, ox: f64, oy: f64, color: &Rgba) -> Result<(), SohError> {
    let ca = color.a.unwrap_or(255.0) / 255.0;
    let (w, h) = (f64::from(img.width), f64::from(img.height));
    let cw = cov.w as usize;
    for (i, c) in cov.a.iter().enumerate() {
        let c = f64::from(*c) * ca;
        if c <= 0.0 {
            continue;
        }
        let (mut x, mut y) = ((i % cw) as f64 + ox, (i / cw) as f64 + oy);
        if img.wrap {
            x = ((x % w) + w) % w;
            y = ((y % h) + h) % h;
        } else if x < 0.0 || y < 0.0 || x >= w || y >= h {
            continue;
        }
        let d = &mut img.data[(y * w + x) as usize * 4..][..4];
        let da = f64::from(d[3]) / 255.0;
        let oa = c + da * (1.0 - c);
        for k in 0..3 {
            d[k] = byte(js_round((color.rgb[k] * c + f64::from(d[k]) * da * (1.0 - c)) / oa));
        }
        d[3] = byte(js_round(oa * 255.0));
    }
    Ok(())
}

/// Ink too faint to see.
const FAINT: f64 = 0.004;

/// A mask in two values: pixels at least half covered. A patch of ink with none (a dot or a stroke thinner than a pixel)
/// keeps its most covered ones, so nothing drawn is lost.
fn threshold(c: &Coverage) -> Coverage {
    let (w, h) = (c.w as usize, c.h as usize);
    let mut a: Vec<f32> = c.a.iter().map(|v| if *v >= 0.5 { 1.0 } else { 0.0 }).collect();
    let mut seen = vec![false; w * h];
    let mut patch: Vec<usize> = vec![];
    let ink = |i: usize| f64::from(c.a[i]) > FAINT;
    for i in 0..w * h {
        if seen[i] || !ink(i) {
            continue;
        }
        patch.clear();
        patch.push(i);
        seen[i] = true;
        let mut most = 0.0;
        let mut q = 0;
        while q < patch.len() {
            let p = patch[q];
            q += 1;
            let (x, y) = (p % w, p / w);
            most = js_max(most, f64::from(c.a[p]));
            for y in y.saturating_sub(1)..=(h - 1).min(y + 1) {
                for x in x.saturating_sub(1)..=(w - 1).min(x + 1) {
                    let j = y * w + x;
                    if !seen[j] && ink(j) {
                        seen[j] = true;
                        patch.push(j);
                    }
                }
            }
        }
        if most < 0.5 {
            for p in patch.iter().filter(|p| f64::from(c.a[**p]) >= most * 0.75) {
                a[*p] = 1.0;
            }
        }
    }
    Coverage { w: c.w, h: c.h, a }
}

/// An outline font's text as coverage masks: the letters, cropped to the ink and the cap box, `pad` pixels round. Refused: a
/// mask over max_width_px or max_height_px (default the write limit), before it is drawn, and characters the font has no
/// glyph for (or one that leaves no ink, for a letter, digit, punctuation mark or symbol).
///
/// The rows are the ink's, whatever the font's ascender and descender say. The columns are the advance widths', and more
/// where the ink goes past them and `pad`: `left` of them before the text's start, which is otherwise `pad`, the weight and
/// the outline in from the mask's left edge.
pub fn text_masks(text: &str, font: &Arc<OutlineFont>, o: &TextMasksO) -> Result<TextMasksResult, SohError> {
    let (weight, track_em) = (o.weight.unwrap_or(1.0), o.tracking.unwrap_or(0.0));
    for (ok, what) in [
        (o.cap_px.is_finite() && o.cap_px > 0.0, "capPx is a number of pixels above 0"),
        (whole(o.pad) && o.pad >= 0.0, "pad is a whole number of pixels from 0"),
        (weight.is_finite(), "weight is a number"),
        (track_em.is_finite(), "tracking is a number of ems"),
        (o.outline_px.is_none_or(|p| p.is_finite() && p >= 0.0), "outlinePx is a number of pixels from 0"),
    ] {
        if !ok {
            return Err(SohError::new(format!("textMasks: {what}")));
        }
    }
    require_glyphs(font, text)?;
    let em_px = (o.cap_px * font.units_per_em) / font.cap_height;
    let grow = js_max(0.0, (weight - 1.0) * 0.06 * o.cap_px);
    let ring_px = if o.outline == Some(true) { o.outline_px.unwrap_or_else(|| js_max(1.0, js_round(o.cap_px / 16.0))) } else { 0.0 };
    let pad = o.pad + (grow + ring_px).ceil();
    let (max_w, max_h) = (o.max_width_px.unwrap_or(LIMIT), o.max_height_px.unwrap_or(LIMIT));
    let s = to_js_string;
    let too_big = |size: String, max: f64| {
        let round = 2.0 * pad > max / 4.0;
        let (of, less) = if round { (format!(" ({} of them paddingPx, outlinePx and weight's)", s(2.0 * pad)), "paddingPx, outlinePx or weight, a smaller ") } else { (String::new(), "") };
        SohError::new(format!("{} at sizePx {} is {size}, over {}{of}; use a smaller {less}sizePx or shorter text", excerpt(text), s(o.cap_px), s(max)))
    };
    // The masks are as wide as text_edges makes them: checked before anything is laid out in memory.
    let w0 = js_max(1.0, layout_text(font, text, em_px, Some(track_em))?.width.ceil() + 2.0 * pad);
    if !(w0 <= max_w) {
        return Err(too_big(format!("{} pixels wide", s(w0)), max_w));
    }
    let t = text_edges(font, text, &TextEdgesOpts { em_px, pad: Some(pad), track_em: Some(track_em), draws: Some(true) })?;
    // Ink may go into the caller's own pad, but not past it into what the weight and outline need (a 250th of a pixel past,
    // which shows nowhere, is rounding).
    let grown = pad - o.pad;
    let past = |v: f64| if v > FAINT { v.ceil() } else { 0.0 };
    let (left, right) = (past(grown - t.x0), past(t.x1 - (w0 - grown)));
    let w = w0 + left + right;
    if !(w <= max_w) {
        return Err(too_big(format!("{} pixels wide", s(w)), max_w));
    }
    // Rows: the ink and the cap box [baseline − cap_px, baseline], each grown by `pad`. The edges' rows are the ink's, give
    // or take a faint row each way, so masks over the limit are refused before they are drawn.
    let cap_top = t.baseline - o.cap_px.ceil();
    let rough = js_max(t.baseline, t.bottom) - js_min(cap_top, t.top) + 2.0 * pad;
    if !t.edges.is_empty() && !(rough <= max_h + 8.0) {
        return Err(too_big(format!("{}x{} pixels", s(w), s(rough)), max_h));
    }
    require_ink(&t)?;
    let raw = fill_text_rows(&t, Some(left), Some(right))?;
    let cols = w as usize;
    let (mut top, mut bot) = (cap_top, t.baseline);
    for (y, row) in raw.a.chunks_exact(cols).enumerate() {
        if row.iter().any(|v| f64::from(*v) > FAINT) {
            top = js_min(top, t.top + y as f64);
            bot = js_max(bot, t.top + y as f64 + 1.0);
        }
    }
    let h = bot - top + 2.0 * pad;
    if !(h <= max_h) {
        return Err(too_big(format!("{}x{} pixels", s(w), s(h)), max_h));
    }
    // The rows of the ink's mask that fall in it.
    let mut fill = Coverage { w, h, a: vec![0.0; cols * h as usize] };
    let at = t.top - (top - pad);
    let (from, to) = (js_max(0.0, -at), js_min(raw.h, h - at));
    if from < to {
        let start = (at + from) as usize * cols;
        let rows = &raw.a[from as usize * cols..to as usize * cols];
        fill.a[start..start + rows.len()].copy_from_slice(rows);
    }
    fill = dilate(fill, grow)?;
    let mut ring = if ring_px > 0.0 { Some(dilate(fill.clone(), ring_px)?) } else { None };
    if o.antialias == Some(false) {
        fill = threshold(&fill);
        ring = ring.map(|r| threshold(&r));
    }
    Ok(TextMasksResult { fill, ring, baseline: t.baseline - (top - pad), advance: t.text_width, left })
}

/// Lettering for registries, names and signs: `text` in `font` (default 'sans', the bundled Inter; 'lcars' is the bundled
/// Antonio, a condensed face in the LCARS style; 'pixel' the 5×7 font; or a TrueType or CFF font's bytes), in `color` on
/// `background` (transparent by default), with an optional `outline`. Not a tiling texture: its tile_ft is the width of the
/// image in feet. Text an outline font can't draw all of (it has no glyph for a character, or one that leaves no ink for a
/// letter, digit, punctuation mark or symbol) is refused, naming the characters; the pixel font draws '?' for those it
/// lacks. Text is one line: a tab, line break or other white space the font lacks is drawn as its space, and a zero-width
/// character it lacks (a joiner, a variation selector) as nothing.
///
/// Outline fonts are drawn from their glyph outlines, antialiased (or two flat colors with `antialias: false`): `size_px` is
/// the cap height in pixels (default 48) and `size_ft` in feet (default 1.5); `tracking` spaces the letters; `weight` above
/// 1 thickens them; `shadow` adds a drop shadow. The image is as wide as the glyphs' advance widths plus `padding_px`
/// (default size_px / 6) each side, wider where a letter reaches past those, and as tall as the ink or the cap height,
/// whichever is more.
///
/// The pixel font draws `text` upper-cased at `scale` pixels a dot (default 4); `height_ft` (default 2) is the image's
/// height in feet. With `smooth`, the text is drawn 8× larger, its dots' corners rounded and its steps filled, then
/// box-averaged down; `weight` (default 1; 1.3 is bolder) thickens the strokes, and the outline is about a third of a dot
/// wide. That is slow, so a smooth image has at most 1,000,000 pixels (MAX_SMOOTH_PX; scale 42 for 8 letters, 32 for 14):
/// use a smaller scale or an outline font for more.
pub fn lettering(text: &str, opts: &LetteringOptions) -> Result<Generated, SohError> {
    if text.is_empty() {
        return Err(SohError::new("lettering: the text is a non-empty string"));
    }
    let color = opts.color.unwrap_or(solid(240.0, 240.0, 240.0));
    let background = opts.background.unwrap_or(CLEAR);
    let font = opts.font.as_ref().unwrap_or(&FontChoice::Sans);
    if matches!(font, FontChoice::Pixel) { pixel_lettering(text, opts, color, background) } else { outline_lettering(text, opts, font, color, background) }
}

fn outline_lettering(text: &str, opts: &LetteringOptions, font: &FontChoice, color: Rgba, background: Rgba) -> Result<Generated, SohError> {
    let refuse = |why: &str| Err(SohError::new(format!("lettering: {why}")));
    for (k, given) in [("scale", opts.scale.is_some()), ("smooth", opts.smooth.is_some())] {
        if given {
            return refuse(&format!("{k} is for the 'pixel' font; outline fonts take sizePx (the cap height in pixels)"));
        }
    }
    if opts.height_ft.is_some() && opts.size_ft.is_some() {
        return refuse("give sizeFt (the cap height) or heightFt (the image height), not both");
    }
    let cap_px = opts.size_px.unwrap_or(48.0);
    let pad = opts.padding_px.unwrap_or_else(|| js_round(cap_px / 6.0));
    if !(1.0..=LIMIT).contains(&cap_px) {
        return refuse(&format!("sizePx is the cap height in pixels, from 1 to {}", to_js_string(LIMIT)));
    }
    if !whole(pad) || pad < 0.0 {
        return refuse("paddingPx is a whole number from 0");
    }
    let weight = opts.weight.unwrap_or(1.0);
    if !(1.0..=3.0).contains(&weight) {
        return refuse("weight is from 1 to 3 for an outline font");
    }
    let tracking = opts.tracking.unwrap_or(0.0);
    if !(-0.2..=1.0).contains(&tracking) {
        return refuse("tracking is ems between letters, from -0.2 to 1");
    }
    if let Some(px) = opts.outline_px {
        positive(px, "lettering: outlinePx")?;
    }
    let shadow = opts.shadow.as_ref().and_then(Option::as_ref);
    if shadow.is_some_and(|s| !(s.dx.abs() <= 256.0 && s.dy.abs() <= 256.0)) {
        return refuse("shadow is { colour, dx, dy }, dx and dy pixels within 256");
    }
    let f = load_font(font)?;
    let text = if opts.upper == Some(true) { to_upper_case(text) } else { text.to_owned() };
    let (sx, sy) = shadow.map_or((0.0, 0.0), |s| (js_round(s.dx), js_round(s.dy)));
    let outline = opts.outline.flatten();
    let masks = TextMasksO {
        cap_px,
        pad,
        tracking: Some(tracking),
        weight: Some(weight),
        outline_px: opts.outline_px,
        outline: Some(outline.is_some()),
        antialias: Some(opts.antialias.unwrap_or(true)),
        max_width_px: Some(LIMIT - sx.abs()),
        max_height_px: Some(LIMIT - sy.abs()),
    };
    let m = text_masks(&text, &f, &masks).map_err(|e| in_front("lettering", e))?;
    let (w, h) = (m.fill.w + sx.abs(), m.fill.h + sy.abs());
    let mut img = Image::new(w, h, None)?;
    img.fill(&background);
    img.refused()?;
    let (ox, oy) = (js_max(0.0, -sx), js_max(0.0, -sy));
    if let Some(s) = shadow {
        paint_coverage(&mut img, m.ring.as_ref().unwrap_or(&m.fill), ox + sx, oy + sy, &s.color)?;
    }
    if let (Some(ring), Some(c)) = (&m.ring, &outline) {
        paint_coverage(&mut img, ring, ox, oy, c)?;
    }
    paint_coverage(&mut img, &m.fill, ox, oy, &color)?;
    if let Some(height_ft) = opts.height_ft {
        positive(height_ft, "lettering: heightFt")?;
        return Ok(Generated { image: img, tile_ft: (height_ft * w) / h });
    }
    let size_ft = opts.size_ft.unwrap_or(1.5);
    positive(size_ft, "lettering: sizeFt")?;
    Ok(Generated { image: img, tile_ft: (w * size_ft) / cap_px })
}

fn pixel_lettering(text: &str, opts: &LetteringOptions, color: Rgba, background: Rgba) -> Result<Generated, SohError> {
    let scale = opts.scale.unwrap_or(4.0);
    let (pad, height_ft) = (opts.padding_px.unwrap_or(scale * 2.0), opts.height_ft.unwrap_or(2.0));
    if !whole(scale) || scale < 1.0 {
        return Err(SohError::new("lettering: scale is a whole number from 1"));
    }
    if !whole(pad) || pad < 0.0 {
        return Err(SohError::new("lettering: paddingPx is a whole number from 0"));
    }
    positive(height_ft, "lettering: heightFt")?;
    let (w, h) = (text_width(text, scale) + 2.0 * pad, TEXT_HEIGHT * scale + 2.0 * pad);
    let size = || format!("lettering: {} at scale {} is {}x{} pixels", excerpt(text), to_js_string(scale), to_js_string(w), to_js_string(h));
    if w > LIMIT || h > LIMIT {
        return Err(SohError::new(format!("{}, over {}; use a smaller scale or shorter text", size(), to_js_string(LIMIT))));
    }
    let mut img = Image::new(w, h, None)?;
    img.fill(&background);
    let outline = opts.outline.flatten();
    let tile_ft = (height_ft * w) / h;
    if opts.smooth == Some(true) {
        img.refused()?;
        let weight = opts.weight.unwrap_or(1.0);
        positive(weight, "lettering: weight")?;
        if w * h > MAX_SMOOTH_PX {
            return Err(SohError::new(format!("{}, more than smooth can draw ({} in all); use a smaller scale, or an outline font", size(), to_js_string(MAX_SMOOTH_PX))));
        }
        draw_smooth(&mut img, &Smooth { text, pad, scale, color, outline, weight });
        return Ok(Generated { image: img, tile_ft });
    }
    if let Some(c) = &outline {
        for [dx, dy] in [[-1.0, 0.0], [1.0, 0.0], [0.0, -1.0], [0.0, 1.0], [-1.0, -1.0], [1.0, -1.0], [-1.0, 1.0], [1.0, 1.0]] {
            img.text(text, pad + dx, pad + dy, c, Some(scale));
        }
    }
    img.text(text, pad, pad, &color, Some(scale));
    img.refused()?;
    Ok(Generated { image: img, tile_ft })
}

/// What draws a mark into its cell.
pub type DrawMark<'a> = Box<dyn FnMut(&mut Image, &DecalBox) -> Result<(), SohError> + 'a>;

/// One mark of a decal sheet.
pub struct DecalMark<'a> {
    pub name: String,
    pub draw: DrawMark<'a>,
}

#[derive(Clone, Default)]
pub struct DecalSheetOpts {
    pub cell_px: Option<f64>,
    pub columns: Option<f64>,
    pub background: Option<Rgba>,
}

pub struct DecalSheet {
    pub image: Image,
    /// Each mark's cell, [u0, v0, u1, v1].
    pub regions: JsMap<String, [f64; 4]>,
}

/// A decal sheet: each mark drawn by its `draw` into its own `cell_px` square cell, `columns` to a row (default: as square a
/// grid as fits), on `background` (transparent by default). `regions` gives each mark's cell as UVs [u0, v0, u1, v1], with
/// v = 0 at the image's bottom row as the game has it (OpenShoresMain@5972fc2 src/lib/graphics/augleffects.cpp:3915-3922).
/// A mark should draw inside its box: the sheet doesn't clip to it.
pub fn decal_sheet(marks: &mut [DecalMark<'_>], opts: &DecalSheetOpts) -> Result<DecalSheet, SohError> {
    let refuse = |why: String| Err(SohError::new(format!("decalSheet: {why}")));
    if marks.is_empty() {
        return refuse("marks lists at least one mark".to_owned());
    }
    let mut names: HashSet<&str> = HashSet::new();
    if let Some(m) = marks.iter().find(|m| !names.insert(&m.name)) {
        return refuse(format!("the name {} is used twice", excerpt(&m.name)));
    }
    let cell = opts.cell_px.unwrap_or(64.0);
    let cols = opts.columns.unwrap_or_else(|| (marks.len() as f64).sqrt().ceil());
    if !whole(cell) || cell < 1.0 {
        return refuse("cellPx is a whole number from 1".to_owned());
    }
    if !whole(cols) || cols < 1.0 {
        return refuse("columns is a whole number from 1".to_owned());
    }
    let rows = (marks.len() as f64 / cols).ceil();
    let (w, h) = (cols * cell, rows * cell);
    if w > LIMIT || h > LIMIT {
        let s = to_js_string;
        return refuse(format!("{}x{} cells of {} pixels is {}x{}, over {}; use smaller cells", s(cols), s(rows), s(cell), s(w), s(h), s(LIMIT)));
    }
    let mut image = Image::new(w, h, None)?;
    image.fill(&opts.background.unwrap_or(CLEAR));
    let mut regions = JsMap::new();
    for (i, m) in marks.iter_mut().enumerate() {
        let i = i as f64;
        let b = DecalBox { x: (i % cols) * cell, y: (i / cols).floor() * cell, w: cell, h: cell };
        (m.draw)(&mut image, &b)?;
        regions.set(m.name.clone(), [b.x / w, 1.0 - (b.y + b.h) / h, (b.x + b.w) / w, 1.0 - b.y / h]);
    }
    image.refused()?;
    Ok(DecalSheet { image, regions })
}
