// SPDX-License-Identifier: MIT
//! Procedural materials: every tiling texture as a function of where a point lies (s across, t up, in feet) and how many
//! texels a foot the sheet has, so the same material is drawn crisp as a tile image (render_pattern) and in an atlas bake
//! (pattern_material, a ../atlas material). Each has panel seams with an edge highlight and shadow (a bevel read under the
//! game's lighting), layered tone between panels, optional fine weathering, rivets and fasteners at real sizes, and glows
//! with soft falloff. Every line is at least a texel wide at any px per ft, and detail finer than that fades out instead
//! of breaking up. Colors keep to a ladder of lightness steps of a few base tones, so an image stays at 256 colors or
//! fewer. Deterministic for the seed. Original drawings in the Starfleet style; no artwork is copied.

use crate::format::errors::SohError;
use crate::js::jsmath::{cos, exp, hypot2, pow, sin};
use crate::js::jsnum::{js_max as max, js_min as min, js_round as round, to_int32, to_js_string};
use crate::js::map::JsMap;
use crate::planned::Makers;
use crate::texture::atlas::{triplanar, Material, MaterialFn};
use crate::texture::image::{rng, Image, Rgba};
use crate::vec3::{clamp, Vec2};
use std::f64::consts::{PI, SQRT_2};

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// A material as a repeating 2D pattern.
pub struct Pattern<'a> {
    /// One repeat, in feet: [across, up].
    pub period_ft: Vec2,
    /// The color at (s, t) feet (s across, t up) on a sheet of `pxPerFt` texels a foot.
    pub at: Box<dyn Fn(f64, f64, f64) -> Rgba + 'a>,
    /// The widths, in feet, of the pattern's narrowest drawn lines at `pxPerFt` (each at least a texel).
    pub features: Box<dyn Fn(f64) -> JsMap<String, f64> + 'a>,
}

/// How a panel's edges read: the seam's lightness, and what the lit and shaded bevels add.
#[derive(Clone, Copy)]
pub struct EdgeLook {
    pub seam: f64,
    pub lit: f64,
    pub shade: f64,
}

/// Options for platingPattern.
#[derive(Clone, Default)]
pub struct PlatingOptions {
    /// A plate's side in feet (default 4).
    pub panel_ft: Option<f64>,
    /// Plates across one repeat each way (default 4); with an even count every other row is offset by half a plate.
    pub panels: Option<f64>,
    /// Plates up one repeat (as many as across by default): rows are offset only when an even number of them repeats.
    pub rows: Option<f64>,
    pub seed: Option<f64>,
    pub tone: Option<Rgba>,
    /// Rivets along the plates' edges (default true).
    pub rivets: Option<bool>,
    /// The share of plates with an access hatch (default 0.2).
    pub hatches: Option<f64>,
    /// Weathering strength, 0 for none (default 0.03).
    pub weathering: Option<f64>,
    /// How far plate tones spread, as a lightness change (default 0.05).
    pub tone_variation: Option<f64>,
    /// Seam and bevel widths in feet (defaults panelFt / 64 and panelFt / 48).
    pub seam_ft: Option<f64>,
    pub bevel_ft: Option<f64>,
    pub edge: Option<EdgeLook>,
}

#[derive(Clone, Default)]
pub struct SmoothHullPatternO {
    pub seed: Option<f64>,
    pub tone: Option<Rgba>,
    pub panels: Option<f64>,
    pub rows: Option<f64>,
    pub panel_ft: Option<f64>,
    pub weathering: Option<f64>,
}

/// An aztec layout: a grid `side` quanta across and `tall` up (4 a cell), each quantum's plate, and each plate's sheen, body and strake.
#[derive(Clone)]
pub struct AztecLayout {
    pub side: usize,
    pub tall: usize,
    /// Each quantum's plate, row by row from the top.
    pub id: Vec<u32>,
    /// Each plate's sheen: whole steps from the base tone, -3 to 3, cancelling along the grid's rows and columns.
    pub sheen: Vec<i32>,
    /// Each plate's body [x, y, w, h] in quanta: the rectangle below its top edge's lowest step.
    pub box_: Vec<[i64; 4]>,
    /// Each plate's strake, counted from the top.
    pub strake: Vec<u32>,
}

/// Options for aztecPattern.
#[derive(Clone, Default)]
pub struct AztecOptions {
    pub seed: Option<f64>,
    pub tone: Option<Rgba>,
    /// Cells across one repeat each way (default 32).
    pub cells: Option<f64>,
    /// Cells up one repeat (as many as across by default).
    pub rows: Option<f64>,
    /// A cell's side in feet (instead of scale).
    pub cell_ft: Option<f64>,
    /// How large the plates are: 'fine' (1 ft cells), 'standard' (1.5 ft, the default) or 'broad' (3 ft).
    pub scale: Option<AztecOptionsScale>,
    /// How far tones, seams and details stand out, 0 (none) to 3 (default 1).
    pub contrast: Option<f64>,
    /// The strength of the fine grain, 0 for none (default 0.01).
    pub weathering: Option<f64>,
    /// The share of plates with a detail, an inset access panel or a row of fasteners (default 0.22).
    pub insets: Option<f64>,
    /// Which way the strakes run in the image: 'across' (along s, the default) or 'up' (along t).
    pub run: Option<AztecOptionsRun>,
}

named! {
    /// Options for aztecPattern.
    pub enum AztecOptionsScale {
        Broad = "broad",
        Fine = "fine",
        Standard = "standard",
    }
}

named! {
    /// Options for aztecPattern.
    pub enum AztecOptionsRun {
        Across = "across",
        Up = "up",
    }
}

#[derive(Clone, Default)]
pub struct GratingPatternO {
    pub seed: Option<f64>,
    pub tone: Option<Rgba>,
    pub cells: Option<f64>,
    pub rows: Option<f64>,
    pub cell_ft: Option<f64>,
    pub weathering: Option<f64>,
}

#[derive(Clone, Default)]
pub struct NacelleGrillePatternO {
    pub slats: Option<f64>,
    pub rows: Option<f64>,
    pub slat_ft: Option<f64>,
    pub glow: Option<Rgba>,
    pub seed: Option<f64>,
}

/// Options for windowPattern.
#[derive(Clone, Default)]
pub struct WindowOptions {
    pub seed: Option<f64>,
    pub hull: Option<Rgba>,
    pub glow: Option<Rgba>,
    pub dark: Option<Rgba>,
    /// Windows across one repeat (default 8), each `windowFt` feet of hull (default 3).
    pub windows: Option<f64>,
    pub window_ft: Option<f64>,
    /// The share of windows lit (default 0.7).
    pub lit: Option<f64>,
    /// The share of lit windows with someone's silhouette in them (default 0.2).
    pub silhouettes: Option<f64>,
    pub weathering: Option<f64>,
}

/// Escape pod hatch options; see escapePodPattern.
#[derive(Clone, Default)]
pub struct HatchOptions {
    pub tone: Option<Rgba>,
    /// The hatch's width in feet, one repeat (default 5).
    pub width_ft: Option<f64>,
    /// The thin outline ring's color (default a Starfleet red), or null for none.
    pub accent: Option<Option<Rgba>>,
    pub weathering: Option<f64>,
}

#[derive(Clone, Default)]
pub struct DeckPatternO {
    pub seed: Option<f64>,
    pub tone: Option<Rgba>,
    pub tiles: Option<f64>,
    pub rows: Option<f64>,
    pub tile_ft: Option<f64>,
    pub weathering: Option<f64>,
}

#[derive(Clone, Default)]
pub struct WallPatternO {
    pub seed: Option<f64>,
    pub wall: Option<Rgba>,
    pub accent: Option<Rgba>,
    pub kick: Option<Rgba>,
    pub panels: Option<f64>,
    pub panel_ft: Option<f64>,
    pub wall_ft: Option<f64>,
    pub floor_ft: Option<f64>,
    pub weathering: Option<f64>,
}

#[derive(Clone, Default)]
pub struct BussardPatternO {
    pub color: Option<BussardPatternOColor>,
    pub diameter_ft: Option<f64>,
}

named! {
    pub enum BussardPatternOColor {
        Red = "red",
        Orange = "orange",
    }
}

#[derive(Clone, Default)]
pub struct DeflectorPatternO {
    pub color: Option<DeflectorPatternOColor>,
    pub diameter_ft: Option<f64>,
}

named! {
    pub enum DeflectorPatternOColor {
        Blue = "blue",
        Amber = "amber",
    }
}

/// A pattern as a material for bake_atlas: projected along the face's dominant axis, as a MaterialSpec is.
pub fn pattern_material<'a>(p: Pattern<'a>) -> MaterialFn<'a> {
    Box::new(move |pos, n, px_per_ft| {
        let [s, t] = triplanar(pos, n);
        Material::Rgba((p.at)(s, t, px_per_ft))
    })
}

/// The pattern drawn on a tile image at `px_per_ft`, `w` × `h` texels (default one repeat), its top-left texel at the
/// repeat's top-left; each texel is the pattern at its center, as bake_atlas takes it. `span_ft`: the feet the image's
/// height covers, when they are not h / px_per_ft (a repeat that is no whole number of texels high, drawn to fit).
pub fn render_pattern(p: &Pattern<'_>, px_per_ft: f64, w: Option<f64>, h: Option<f64>, span_ft: Option<f64>) -> Result<Image, SohError> {
    if !(px_per_ft.is_finite() && px_per_ft > 0.0) {
        return Err(SohError::new("renderPattern: pxPerFt is a number above 0"));
    }
    let (w, h) = (w.unwrap_or_else(|| round(p.period_ft[0] * px_per_ft)), h.unwrap_or_else(|| round(p.period_ft[1] * px_per_ft)));
    let mut img = Image::new(w, h, None)?;
    img.wrap = true;
    let px_up = span_ft.map_or(px_per_ft, |span| h / span);
    let top = h / px_up;
    for (y, row) in img.data.chunks_exact_mut(w as usize * 4).enumerate() {
        let t = top - (y as f64 + 0.5) / px_up;
        for (x, px) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let c = (p.at)((x as f64 + 0.5) / px_per_ft, t, px_per_ft);
            for k in 0..3 {
                px[k] = to_int32(c.rgb[k]) as u8;
            }
            px[3] = to_int32(c.a.unwrap_or(255.0)) as u8;
        }
    }
    Ok(img)
}

// ------------------------------------------------------------------ shared pieces

/// Lightness steps a unit: colors are a base tone times a multiple of 1/STEPS, which keeps images indexed.
const STEPS: f64 = 48.0;

const fn solid(r: f64, g: f64, b: f64) -> Rgba {
    Rgba { rgb: [r, g, b], a: Some(255.0) }
}

fn modulo(a: f64, n: f64) -> f64 {
    ((a % n) + n) % n
}

/// `base` at lightness `l` (1 is the base itself), on the ladder.
fn lit(base: &Rgba, l: f64) -> Rgba {
    let q = round(clamp(l, 0.0, 3.0) * STEPS) / STEPS;
    Rgba { rgb: base.rgb.map(|c| min(255.0, round(c * q))), a: Some(255.0) }
}

fn mix(a: &Rgba, b: &Rgba, t: f64) -> Rgba {
    Rgba { rgb: std::array::from_fn(|k| round(a.rgb[k] + (b.rgb[k] - a.rgb[k]) * t)), a: Some(255.0) }
}

/// A line `ft` wide, at least a texel.
fn tx(ft: f64, px: f64) -> f64 {
    max(ft, 1.0 / px)
}

/// How much of a detail `ft` across to draw at `px`: none at half a texel, all from a texel and a half.
fn fade(ft: f64, px: f64) -> f64 {
    clamp(ft * px - 0.5, 0.0, 1.0)
}

/// A hash of three integers to [0, 1).
pub fn hash3(a: f64, b: f64, c: f64) -> f64 {
    let int = |x: f64| {
        let i = x as i32;
        (if f64::from(i) == x { i } else { to_int32(x) }) as u32
    };
    let mut h = int(a).wrapping_mul(0x27d4_eb2d) ^ int(b).wrapping_mul(0x1656_67b1) ^ int(c).wrapping_mul(0x9e37_79b9);
    h = (h ^ (h >> 15)).wrapping_mul(0x85eb_ca6b);
    h ^= h >> 13;
    h = h.wrapping_mul(0xc2b2_ae35);
    h ^= h >> 16;
    f64::from(h) / 4_294_967_296.0
}

/// Smooth value noise, 0-1, in cells about `cell_ft` across, repeating over `per`.
fn vnoise(s: f64, t: f64, cell_ft: f64, per: &Vec2, seed: f64) -> f64 {
    let (ns, nt) = (max(1.0, round(per[0] / cell_ft)), max(1.0, round(per[1] / cell_ft)));
    let (x, y) = ((s / per[0]) * ns, (t / per[1]) * nt);
    let (i, j) = (x.floor(), y.floor());
    let (fx, fy) = (x - i, y - j);
    let (i0, i1, j0, j1) = (modulo(i, ns), modulo(i + 1.0, ns), modulo(j, nt), modulo(j + 1.0, nt));
    let (sx, sy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let (h0, h1) = (hash3(i0, j0, seed), hash3(i0, j1, seed));
    let a = h0 + (hash3(i1, j0, seed) - h0) * sx;
    let b = h1 + (hash3(i1, j1, seed) - h1) * sx;
    a + (b - a) * sy
}

/// Weathering: a lightness change from low-contrast noise, broad blotches and a fine grain (the grain fading out when too fine).
fn grime(s: f64, t: f64, px: f64, per: &Vec2, seed: f64, amount: f64) -> f64 {
    if amount == 0.0 || amount.is_nan() {
        return 0.0;
    }
    let broad = vnoise(s, t, 3.0, per, seed + 11.0) - 0.5;
    let fine = (vnoise(s, t, 0.4, per, seed + 12.0) - 0.5) * fade(0.4, px);
    amount * (broad * 1.2 + fine * 0.9)
}

/// The lightness change at a point of a panel, from its distances to the panel's left, top, right and bottom edges (feet;
/// infinite where the edge isn't one): None in the groove along the top and left (the seam), the lit bevel beside it, the
/// shaded bevel along the bottom and right (light from the upper left).
fn panel_edge([dl, dt, dr, db]: [f64; 4], sw: f64, bw: f64, k: &EdgeLook) -> Option<f64> {
    if dl < sw || dt < sw {
        return None;
    }
    Some(if dl < sw + bw || dt < sw + bw {
        k.lit
    } else if dr < bw || db < bw {
        -k.shade
    } else {
        0.0
    })
}

/// The signed distance from (x, y) to a rounded rectangle centered at 0, half-size (hx, hy), corner radius r.
fn round_box(x: f64, y: f64, hx: f64, hy: f64, r: f64) -> f64 {
    let (qx, qy) = (x.abs() - (hx - r), y.abs() - (hy - r));
    hypot2(max(qx, 0.0), max(qy, 0.0)) + min(max(qx, qy), 0.0) - r
}

/// Real-world fastener sizes: a rivet head 1.5 in across, fasteners pitched a foot apart.
pub const RIVET_FT: f64 = 0.125;
pub const RIVET_PITCH_FT: f64 = 1.0;

pub(crate) fn positive(v: f64, what: &str) -> Result<(), SohError> {
    if v.is_finite() && v > 0.0 { Ok(()) } else { Err(SohError::new(format!("{what} is a number above 0"))) }
}

pub(crate) fn is_whole(v: f64) -> bool {
    v.is_finite() && v.fract() == 0.0
}

fn whole_from(v: f64, least: f64, what: &str) -> Result<(), SohError> {
    if is_whole(v) && v >= least { Ok(()) } else { Err(SohError::new(format!("{what} is a whole number from {}", to_js_string(least)))) }
}

/// A rivet line: whether (a along, b across) a plate's edge band falls on a rivet head, `n` heads spread from `inset` to
/// `len - inset` along it; gives [0-1 along, 0-1 across] in the head, or None.
fn on_rivet(a: f64, b: f64, len: f64, inset: f64, rv: f64) -> Option<Vec2> {
    if b < 0.0 || b >= rv {
        return None;
    }
    let span = len - 2.0 * inset - rv;
    if span <= 0.0 {
        return None;
    }
    let n = max(2.0, round(span / RIVET_PITCH_FT) + 1.0);
    let step = span / (n - 1.0);
    let k = round((a - inset) / step);
    if k < 0.0 || k >= n {
        return None;
    }
    let x = a - inset - k * step;
    (x >= 0.0 && x < rv).then(|| [x / rv, b / rv])
}

/// A rivet head's lightness change: a dark ring, lit on its upper left when it is two texels or more.
fn rivet_shade(at: Vec2, rv: f64, px: f64, f: f64) -> f64 {
    (if rv * px >= 2.0 && at[0] < 0.5 && at[1] < 0.5 { 0.16 } else { -0.16 }) * f
}

fn widths<const N: usize>(all: [(&str, f64); N]) -> JsMap<String, f64> {
    all.into_iter().map(|(k, v)| (k.to_string(), v)).collect()
}

// ------------------------------------------------------------------ plating

/// Hull plating: staggered plates in layered tones, seams with a bevel, rivet rows, the odd recessed hatch, weathering.
pub fn plating_pattern(o: &PlatingOptions) -> Result<Pattern<'static>, SohError> {
    let p = o.panel_ft.unwrap_or(4.0);
    let n = o.panels.unwrap_or(4.0);
    let (m, seed, base) = (o.rows.unwrap_or(n), o.seed.unwrap_or(1.0).floor(), o.tone.unwrap_or(solid(128.0, 132.0, 140.0)));
    positive(p, "plating: panelFt")?;
    whole_from(n, 1.0, "plating: panels")?;
    whole_from(m, 1.0, "plating: rows")?;
    let (rivets, hatch_share, wear, spread) = (o.rivets.unwrap_or(true), o.hatches.unwrap_or(0.2), o.weathering.unwrap_or(0.03), o.tone_variation.unwrap_or(0.05));
    let (seam_ft, bevel_ft, k) = (o.seam_ft.unwrap_or(p / 64.0), o.bevel_ft.unwrap_or(p / 48.0), o.edge.unwrap_or(EdgeLook { seam: 0.55, lit: 0.12, shade: 0.1 }));
    let per = [n * p, m * p];
    let stagger = n % 2.0 == 0.0 && m % 2.0 == 0.0;
    let at = move |s: f64, t: f64, px: f64| {
        let (sw, bw) = (tx(seam_ft, px), tx(bevel_ft, px));
        let row = (t / p).floor();
        let off = if stagger && modulo(row, 2.0) != 0.0 { p / 2.0 } else { 0.0 };
        let col = ((s - off) / p).floor();
        let (u, v) = (s - off - col * p, (row + 1.0) * p - t); // from the plate's left edge and its top
        let (r, c) = (modulo(row, m), modulo(col, n));
        let g = grime(s, t, px, &per, seed, wear);
        let Some(e) = panel_edge([u, v, p - u, p - v], sw, bw, &k) else { return lit(&base, k.seam + g * 0.5) };
        let mut l = 1.0 + e + g + spread * ((hash3(r, c, seed * 2.0) * 7.0).floor() - 3.0) / 3.0 + 0.05 * (vnoise(s, t, 2.0 * p, &per, seed + 3.0) - 0.5);
        if rivets {
            let (rv, f, inset) = (tx(RIVET_FT, px), fade(RIVET_FT, px), max(0.25, sw + bw + 1.0 / px));
            let hit = on_rivet(u, v - inset, p, inset, rv)
                .or_else(|| on_rivet(u, v - (p - inset - rv), p, inset, rv))
                .or_else(|| on_rivet(v, u - inset, p, inset, rv))
                .or_else(|| on_rivet(v, u - (p - inset - rv), p, inset, rv));
            if let Some(hit) = hit.filter(|_| f > 0.0) {
                return lit(&base, l + rivet_shade(hit, rv, px, f));
            }
        }
        if hash3(r, c, seed * 2.0 + 1.0) < hatch_share {
            // A recessed hatch: its groove on the top and left, the lit edge on its bottom and right.
            let (hw, hh) = (p * 0.35, p * 0.25);
            let (hu, hv) = (u - (p - hw) / 2.0, v - (p - hh) / 2.0);
            if hu >= 0.0 && hu < hw && hv >= 0.0 && hv < hh {
                if hu < sw || hv < sw {
                    return lit(&base, k.seam + g * 0.5);
                }
                if hu < sw + bw || hv < sw + bw {
                    return lit(&base, l - k.shade);
                }
                if hw - hu < bw || hh - hv < bw {
                    return lit(&base, l + k.lit);
                }
                l -= 0.03;
            }
        }
        lit(&base, l)
    };
    let features = move |px: f64| widths([("seam", tx(seam_ft, px)), ("bevel", tx(bevel_ft, px)), ("rivet", tx(RIVET_FT, px))]);
    Ok(Pattern { period_ft: per, at: Box::new(at), features: Box::new(features) })
}

/// Starfleet's smooth hull: big light plates with faint lines and a soft bevel, no rivets, a rare hatch.
pub fn smooth_hull_pattern(o: &SmoothHullPatternO) -> Result<Pattern<'static>, SohError> {
    let p = o.panel_ft.unwrap_or(6.0);
    plating_pattern(&PlatingOptions {
        panel_ft: Some(p),
        panels: Some(o.panels.unwrap_or(4.0)),
        rows: o.rows,
        seed: Some(o.seed.unwrap_or(1.0)),
        tone: Some(o.tone.unwrap_or(solid(206.0, 208.0, 212.0))),
        rivets: Some(false),
        hatches: Some(0.08),
        weathering: Some(o.weathering.unwrap_or(0.02)),
        tone_variation: Some(0.025),
        seam_ft: Some(p / 128.0),
        bevel_ft: Some(p / 96.0),
        edge: Some(EdgeLook { seam: 0.86, lit: 0.035, shade: 0.04 }),
    })
}

// ------------------------------------------------------------------ aztec

/// Quanta a cell each way: the grid seams lie on.
const AZTEC_Q: usize = 4;
/// A strake's height and a plate's length, least and most, in quanta.
const STRAKE: (i64, i64) = (5, 11);
const PLATE: (i64, i64) = (16, 44);
/// How many sheens plates are dealt before they are settled.
const AZTEC_SHEENS: usize = 9;
/// Plates' tones are whole steps of 1/255 from the base tone, -3 to 3, a hair: how many plates in 16 get each.
const AZTEC_DEAL: [f64; 7] = [1.0, 2.0, 3.0, 4.0, 3.0, 2.0, 1.0];
/// An access panel's outline is drawn in full from 1.5 texels to this many feet, and not at all under half a texel.
const INSET_FT: f64 = 0.2;
/// How many other plates each is tried swapping with, a pass.
const AZTEC_TRIES: usize = 24;

type Rand<'r> = &'r mut dyn FnMut() -> f64;

/// A whole number from 0 to `n` less 1.
fn below(rand: Rand<'_>, n: usize) -> usize {
    (rand() * n as f64).floor() as usize
}

fn shuffle<T>(v: &mut [T], rand: Rand<'_>) {
    for i in (1..v.len()).rev() {
        v.swap(i, below(rand, i + 1));
    }
}

/// `total` cut into whole lengths from `least` to `most` (one length when it is under two of the least), shuffled.
fn lengths(total: i64, (least, most): (i64, i64), rand: Rand<'_>) -> Vec<i64> {
    let mut out = vec![];
    let mut left = total;
    if total >= 2 * least {
        while left > most {
            let mut l = least + below(rand, (most - least + 1) as usize) as i64;
            if left - l < least {
                l = left - least;
            }
            out.push(l);
            left -= l;
        }
    }
    out.push(left);
    shuffle(&mut out, rand);
    out
}

/// The aztec layout: strakes, as a hull is plated. The grid (n cells of 4 quanta a side; it wraps) is cut into rows of
/// uneven height, 5 to 11 quanta, and each row into plates of uneven length, 16 to 44 quanta, so every plate is longer
/// than it is high and none stands on end: nothing to read as a weave. A row's butt joints keep clear of those of the
/// rows next to it. The seam under a row is no straight line: each plate's lower edge lies on one of two levels, so the
/// seam steps up or down every plate or two and no line crosses the tile. Sheens are dealt evenly and settled (settle),
/// so that seen through a blur they cancel along every row, down every column and over every patch. The grid is n cells
/// along the strakes and `m` across them (n when left out).
pub fn aztec_layout(n: usize, seed: f64, m: Option<usize>) -> AztecLayout {
    let mut random = rng(seed * 7919.0 + 17.0);
    let rand: Rand<'_> = &mut random;
    let (g, gh) = (n * AZTEC_Q, m.unwrap_or(n) * AZTEC_Q);
    let (gi, ghi) = (g as i64, gh as i64);
    // Strakes: neighbors of unlike height where the count allows.
    let mut high = lengths(ghi, STRAKE, rand);
    let alike = |h: &[i64]| if h.len() > 1 { (0..h.len()).filter(|&i| h[i] == h[(i + 1) % h.len()]).count() } else { 0 };
    for _ in 0..16 {
        if alike(&high) == 0 {
            break;
        }
        let next = lengths(ghi, STRAKE, rand);
        if alike(&next) < alike(&high) {
            high = next;
        }
    }
    let b = high.len();
    let top: Vec<i64> = (0..b).map(|i| high[..i].iter().sum()).collect();
    // The step of the seam under each strake: up or down, by as much as leaves the strakes either side 3 quanta high.
    let step: Vec<i64> = (0..b)
        .map(|i| {
            let most = if b > 1 { 3.min((high[i].min(high[(i + 1) % b]) - 3).div_euclid(2)) } else { 0 };
            if most <= 0 {
                return 0;
            }
            let by = 1 + below(rand, most as usize) as i64;
            if rand() < 0.5 { -by } else { by }
        })
        .collect();
    // Each strake's joints (where its plates start), and which of the two levels each plate's lower edge lies on.
    let (mut joints, mut low): (Vec<Vec<i64>>, Vec<Vec<i64>>) = (vec![], vec![]);
    for (i, step) in step.iter().enumerate() {
        // The strakes whose joints these keep clear of: the one above, and the first when this is the last (the tile wraps).
        let (mut best, mut clear) = (vec![], -1);
        for _ in 0..32 {
            if clear >= 4 {
                break;
            }
            let len = lengths(gi, PLATE, rand);
            let mut x = below(rand, g) as i64;
            let at: Vec<i64> = len
                .iter()
                .map(|l| {
                    x += l;
                    (x - l) % gi
                })
                .collect();
            let mut c = gi;
            for other in [i.checked_sub(1), (i == b - 1 && b > 2).then_some(0)].into_iter().flatten() {
                for a in &joints[other] {
                    for q in &at {
                        c = c.min((a - q).rem_euclid(gi)).min((q - a).rem_euclid(gi));
                    }
                }
            }
            if c > clear {
                (best, clear) = (at, c);
            }
        }
        let n = best.len();
        joints.push(best);
        let mut on = rand() < 0.5;
        let mut lv: Vec<i64> = Vec::with_capacity(n);
        for j in 0..n {
            if j > 0 && rand() < 0.55 {
                on = !on;
            }
            lv.push(if on { *step } else { 0 });
        }
        // No three plates running on one level (round the wrap), and two plates on one each: the seam never runs straight
        // for more than two plates.
        let other = |v: i64| if v != 0 { 0 } else { *step };
        if n == 2 && lv[0] == lv[1] {
            lv[0] = other(lv[0]);
        }
        if n >= 3 {
            for j in 0..2 * n {
                if lv[j % n] == lv[(j + 1) % n] && lv[j % n] == lv[(j + 2) % n] {
                    lv[(j + 1) % n] = other(lv[(j + 1) % n]);
                }
            }
        }
        low.push(lv);
    }
    // The plate of a strake a column lies in.
    let plate_at = |i: usize, x: i64| {
        let (mut k, mut far) = (0, gi + 1);
        for (j, at) in joints[i].iter().enumerate() {
            let d = (x - at).rem_euclid(gi);
            if d < far {
                (k, far) = (j, d);
            }
        }
        k
    };
    let mut id = vec![0u32; gh * g];
    let (mut box_, mut strake) = (vec![], vec![]);
    let mut first = 0;
    for i in 0..b {
        let (above, js) = ((i + b - 1) % b, &joints[i]);
        let mut tops = vec![i64::MIN; js.len()];
        for x in 0..gi {
            let k = plate_at(i, x);
            let (from, to) = (top[i] + low[above][plate_at(above, x)], top[i] + high[i] + low[i][k]);
            for y in from..to {
                id[y.rem_euclid(ghi) as usize * g + x as usize] = (first + k) as u32;
            }
            tops[k] = tops[k].max(from);
        }
        for (k, x) in js.iter().enumerate() {
            let w = if js.len() > 1 { (js[(k + 1) % js.len()] - x).rem_euclid(gi) } else { gi };
            let bottom = top[i] + high[i] + low[i][k];
            box_.push([*x, tops[k].rem_euclid(ghi), w, bottom.wrapping_sub(tops[k])]);
            strake.push(i as u32);
        }
        first += js.len();
    }
    let sheen = settle(g, gh, &id, box_.len(), rand);
    AztecLayout { side: g, tall: gh, id, sheen, box_, strake }
}

/// `src` averaged over a box of 2rx+1 by 2ry+1 quanta, round the wrap (the whole row or column when the box is wider).
fn box_blur(src: &[f64], g: usize, gh: usize, rx: usize, ry: usize) -> Vec<f64> {
    let pass = |a: &[f64], r: usize, across: bool| {
        let (along, lines) = if across { (g, gh) } else { (gh, g) };
        let mut out = vec![0.0; gh * g];
        let w = (2 * r + 1).min(along);
        let r0 = (w - 1) / 2;
        for line in 0..lines {
            // `k` is counted from r0 before the line's start.
            let at = |k: usize| {
                let k = k % along;
                if across { line * g + k } else { k * g + line }
            };
            let start = along - r0;
            let mut s = 0.0;
            for k in 0..w {
                s += a[at(start + k)];
            }
            for k in 0..along {
                out[at(k)] = s / w as f64;
                s += a[at(k + w - r0)] - a[at(start + k)];
            }
        }
        out
    };
    pass(&pass(src, rx, true), ry, false)
}

/// The blurs sheens are settled through, as box half-sizes in quanta [across, up]: a patch, a row, a column, a larger patch.
const AZTEC_BLURS: [[usize; 2]; 4] = [[8, 8], [48, 1], [3, 32], [16, 16]];

/// The sheens that cancel through a blur: dealt evenly and shuffled, then each plate takes off what the plates about it
/// leave in it, through each blur in turn: over a patch a few plates across, along its row (so no strake is lighter or
/// darker than the next: no lines to the unfocused eye) and down its column. After a few rounds they are dealt evenly
/// again in the order they came to, so no plate is an outlier that would mark the repeat.
fn settle(g: usize, gh: usize, id: &[u32], plates: usize, rand: Rand<'_>) -> Vec<i32> {
    let mut v: Vec<f64> = (0..plates).map(|p| ((p % AZTEC_SHEENS) as f64 / (AZTEC_SHEENS as f64 - 1.0)) * 2.0 - 1.0).collect();
    shuffle(&mut v, rand);
    let mut area = vec![0.0; plates];
    for p in id {
        area[*p as usize] += 1.0;
    }
    // Bounded work: fewer rounds for a very large grid.
    let rounds = max(1.0, min(8.0, (1e7 / (gh * g) as f64).floor())) as usize;
    for _ in 0..rounds {
        for [rx, ry] in AZTEC_BLURS {
            let sheet: Vec<f64> = id.iter().map(|p| v[*p as usize]).collect();
            let blurred = box_blur(&sheet, g, gh, rx, ry);
            let mut take = vec![0.0; plates];
            for (p, f) in id.iter().zip(&blurred) {
                take[*p as usize] += f;
            }
            for p in 0..plates {
                v[p] -= take[p] / area[p];
            }
        }
    }
    // In whole steps: dealt again in the order they came to, most plates near the base tone and few far from it.
    let mut order: Vec<usize> = (0..plates).collect();
    order.sort_by(|a, b| v[*a].partial_cmp(&v[*b]).unwrap_or(std::cmp::Ordering::Equal).then(a.cmp(b)));
    let all: f64 = AZTEC_DEAL.iter().sum();
    let mut k = vec![0i64; plates];
    for (i, p) in order.iter().enumerate() {
        let share = (i as f64 + 0.5) / plates as f64;
        let mut sum = 0.0;
        let at = AZTEC_DEAL.iter().position(|d| {
            sum += d;
            share <= sum / all
        });
        k[*p] = at.map_or(-1, |a| a as i64) - (AZTEC_DEAL.len() as i64 - 1) / 2;
    }
    // Then swapped between plates while that leaves less in the rows and columns of the grid: what the eye, unfocused,
    // would find as a line along the hull or across it. All of it is whole numbers, so the order of sums is no matter.
    let mut sums = vec![0i64; gh + g];
    let mut lines: Vec<Vec<(usize, i64)>> = vec![vec![]; plates];
    let mut count = |p: usize, line: usize| match lines[p].iter_mut().find(|l| l.0 == line) {
        Some(l) => l.1 += 1,
        None => lines[p].push((line, 1)),
    };
    for (c, p) in id.iter().enumerate() {
        let p = *p as usize;
        for line in [c / g, gh + c % g] {
            count(p, line);
            sums[line] += k[p];
        }
    }
    // Changes plate p by d steps; gives the change in the sum of the squares of the rows' and columns' sums.
    let mut bump = |k: &mut [i64], p: usize, d: i64| {
        let mut e = 0;
        for (line, n) in &lines[p] {
            let (was, is) = (sums[*line], sums[*line] + d * n);
            e += is * is - was * was;
            sums[*line] = is;
        }
        k[p] += d;
        e
    };
    let passes = max(1.0, min(12.0, (4e7 / (plates as f64 * AZTEC_TRIES as f64 * 4.0 * (g as f64).sqrt() * 8.0)).floor())) as usize;
    for _ in 0..passes {
        let mut moved = false;
        for p in 0..plates {
            for _ in 0..AZTEC_TRIES {
                let q = below(rand, plates);
                let d = k[q] - k[p];
                if d == 0 {
                    continue;
                }
                if bump(&mut k, p, d) + bump(&mut k, q, -d) < 0 {
                    moved = true;
                } else {
                    bump(&mut k, q, d);
                    bump(&mut k, p, -d);
                }
            }
        }
        if !moved {
            break;
        }
    }
    k.into_iter().map(|k| k as i32).collect()
}

/// aztec_pattern's `scale`: the feet of a cell.
pub fn aztec_scale_ft(s: AztecOptionsScale) -> f64 {
    match s {
        AztecOptionsScale::Fine => 1.0,
        AztecOptionsScale::Standard => 1.5,
        AztecOptionsScale::Broad => 3.0,
    }
}

/// Aztec plating: a hull plated in strakes. An n×n grid (default 32) of cells (default 1.5 ft) holds rows of plates of
/// uneven height, each plate longer than high, their butt joints staggered from row to row and the seams between rows
/// stepped, so no line runs across the tile (aztec_layout). Plates differ in tone by a hair, each settled against its
/// neighbors: from afar, or to the unfocused eye, the hull is one even tone with no rows, blotches or repeat. A seam is a
/// groove with a lit edge beside it, as dark as the edge is light, so it too is gone from afar and leaves no line. A few
/// plates have an inset access panel or a row of fasteners, drawn the same way, fading out when the sheet is too coarse
/// for them. Weathering is a faint fine grain. Lines are whole texels wide, at least one, and the fainter when the true
/// line is finer.
pub fn aztec_pattern(o: &AztecOptions) -> Result<Pattern<'static>, SohError> {
    if o.scale.is_some() && o.cell_ft.is_some() {
        return Err(SohError::new("aztec: give cellFt or scale, not both"));
    }
    let (seed, base, n) = (o.seed.unwrap_or(1.0).floor(), o.tone.unwrap_or(solid(190.0, 194.0, 200.0)).rgb, o.cells.unwrap_or(32.0));
    let (m, cf, contrast) = (o.rows.unwrap_or(n), o.cell_ft.unwrap_or_else(|| aztec_scale_ft(o.scale.unwrap_or(AztecOptionsScale::Standard))), o.contrast.unwrap_or(1.0));
    positive(cf, "aztec: cellFt")?;
    whole_from(n, 2.0, "aztec: cells")?;
    whole_from(m, 1.0, "aztec: rows")?;
    if !(0.0..=3.0).contains(&contrast) {
        return Err(SohError::new("aztec: contrast is a number from 0 to 3"));
    }
    let (wear, share, up) = (o.weathering.unwrap_or(0.01), o.insets.unwrap_or(0.22), o.run == Some(AztecOptionsRun::Up));
    // The layout runs along its strakes: across the image, or up it.
    let (along_n, across_n) = if up { (m, n) } else { (n, m) };
    let layout = aztec_layout(along_n as usize, seed, Some(across_n as usize));
    let per = [n * cf, m * cf];
    let along = if up { [per[1], per[0]] } else { per };
    let q = cf / AZTEC_Q as f64;
    const SEAM_FT: f64 = 0.05;
    // A line `ft` wide as whole texels (in feet), and how strong it is drawn.
    let line = |ft: f64, px: f64| {
        let w = max(1.0, round(ft * px));
        (w / px, clamp((ft * px) / w, 0.4, 1.0))
    };
    // Each plate's detail, if it has one: 1 an access panel, 2 a row of fasteners.
    let detail: Vec<u8> = layout
        .box_
        .iter()
        .enumerate()
        .map(|(p, [_, _, w, h])| {
            let r = hash3(p as f64, seed, 7.0);
            if r >= share || *h < 4 || *w < 8 {
                0
            } else if r < share * 0.6 {
                1
            } else {
                2
            }
        })
        .collect();
    let at = move |s0: f64, t0: f64, px: f64| {
        let (g, gh) = (layout.side as i64, layout.tall as i64);
        let plate = |x: i64, y: i64| layout.id[(y.rem_euclid(gh) * g + x.rem_euclid(g)) as usize] as usize;
        let (s, t) = if up { (t0, s0) } else { (s0, t0) };
        let (sw, sk) = line(SEAM_FT, px);
        let groove = 0.14 * contrast * sk;
        let (gx, gy) = ((s / q).floor(), (-t / q).floor());
        let (fx, fy) = (s - gx * q, -t - gy * q);
        let (ix, iy) = (gx as i64, gy as i64);
        let p = plate(ix, iy);
        let color = |l: f64| {
            let add = round(f64::from(layout.sheen[p]) * contrast);
            Rgba { rgb: base.map(|c| clamp(round((c + add) * l), 0.0, 255.0)), a: Some(255.0) }
        };
        let dl = if plate(ix - 1, iy) != p { fx } else { f64::INFINITY };
        let dt = if plate(ix, iy - 1) != p { fy } else { f64::INFINITY };
        let d = min(min(dl, dt), if plate(ix - 1, iy - 1) != p { max(fx, fy) } else { f64::INFINITY });
        // The seam: a groove along the plate's top and left, and its lit edge beside it where the grid has room for both.
        if d < sw {
            return color(1.0 - groove);
        }
        if d < 2.0 * sw && 2.0 * sw <= q + 1e-9 {
            return color(1.0 + groove);
        }
        let ([bx, by, bw, bh], kind) = (layout.box_[p], detail[p]);
        if kind != 0 {
            let (u, v) = ((ix - bx).rem_euclid(g) as f64 * q + fx, (iy - by).rem_euclid(gh) as f64 * q + fy);
            let (w, h) = (bw as f64 * q, bh as f64 * q);
            let pf = p as f64;
            if kind == 1 {
                // An access panel: an outline a quantum or more inside the plate, at one end, its lit edge inside it.
                let (lw, f, r) = (sw, fade(INSET_FT, px) * 0.6 * groove, hash3(pf, seed, 8.0));
                let pw = max(4.0, round(bw as f64 * (0.25 + 0.2 * r))) * q;
                let ph = (bh - 2 - (if r < 0.5 && bh >= 6 { 2 } else { 0 })) as f64 * q;
                let (x0, y0) = (if hash3(pf, seed, 9.0) < 0.5 { 1.5 * q } else { w - 1.5 * q - pw }, h - q - ph);
                let e = min(min(min(u - x0, v - y0), x0 + pw - u), y0 + ph - v);
                if f > 0.0 && e >= 0.0 && e < lw {
                    return color(1.0 - f);
                }
                if f > 0.0 && e >= lw && e < 2.0 * lw {
                    return color(1.0 + f);
                }
            } else {
                // Fasteners: heads a quantum apart in a row along the plate's lower edge, each dark with a lit texel after it.
                let (rv, f, pitch) = (tx(RIVET_FT, px), fade(RIVET_FT, px) * 0.1 * contrast, max(q, 0.375));
                let (a, b) = (u - 1.5 * q, v - (h - q));
                let x = a - (a / pitch).floor() * pitch;
                if f > 0.0 && a >= 0.0 && u < w - 1.5 * q && b >= 0.0 && b < rv && pitch >= 3.0 * rv {
                    if x < rv {
                        return color(1.0 - f);
                    }
                    if x < 2.0 * rv {
                        return color(1.0 + f);
                    }
                }
            }
        }
        // A faint fine grain, in five steps.
        let grain = if wear != 0.0 { (round((vnoise(s, t, 0.4, &along, seed + 12.0) - 0.5) * 4.0) / 4.0) * wear * fade(0.4, px) } else { 0.0 };
        color(1.0 + grain)
    };
    let features = move |px: f64| widths([("seam", line(SEAM_FT, px).0), ("rivet", tx(RIVET_FT, px))]);
    Ok(Pattern { period_ft: per, at: Box::new(at), features: Box::new(features) })
}

// ------------------------------------------------------------------ grating

/// A grating bar's width as a share of its cell.
const GRATE_BAR: f64 = 0.1875;
/// The lightness of a grating's openings, and how much darker the shadow along their top and left is.
const GRATE_OPEN: f64 = 0.4;
const GRATE_SHADOW: f64 = 0.13;

/// Grating: flat bars round open cells, a lit edge along each bar's top or left and a shaded one along its bottom or
/// right, the bars across a shade lower than the bars up; the openings dark, not black, with the bars' soft shadow along
/// their top and left and the bars' inner faces along their right and bottom. `cells` openings each way (default 4), each
/// `cell_ft` feet (default 0.5). A bar is drawn a whole number of texels wide, the fainter for being wider, and cells
/// under four texels fade to the average tone, all of the way at two, so it never beats with the texels.
pub fn grating_pattern(o: &GratingPatternO) -> Result<Pattern<'static>, SohError> {
    let (seed, base, n) = (o.seed.unwrap_or(1.0).floor(), o.tone.unwrap_or(solid(104.0, 108.0, 112.0)), o.cells.unwrap_or(4.0));
    let (m, cf) = (o.rows.unwrap_or(n), o.cell_ft.unwrap_or(0.5));
    positive(cf, "grating: cellFt")?;
    whole_from(n, 1.0, "grating: cells")?;
    whole_from(m, 1.0, "grating: rows")?;
    let wear = o.weathering.unwrap_or(0.04);
    let (per, bar_ft, open) = ([n * cf, m * cf], cf * GRATE_BAR, (1.0 - GRATE_BAR) * (1.0 - GRATE_BAR));
    let wide = move |px: f64| max(1.0, round(bar_ft * px)) / px;
    let (reach, wall_ft, mean) = (cf * 0.14, cf * 0.1, (1.0 - open) * 1.01 + open * (GRATE_OPEN - 0.01));
    let at = move |s: f64, t: f64, px: f64| {
        let (bar, e) = (wide(px), tx(bar_ft / 5.0, px));
        let edged = bar >= 4.0 * e - 1e-9;
        // A bar lies half on each side of its cell's edge, so the halves of a cell average alike: the mip level with two
        // texels a cell is flat, and nothing is left to beat with the screen's pixels.
        let half = ((bar * px) / 2.0 + 1e-9).floor() / px;
        let (u, v) = (modulo(s + half, cf), modulo(half - t, cf));
        let (up, across) = (u < bar, v < bar);
        let g = grime(s, t, px, &per, seed, wear);
        let l = if up || across {
            let mut l = if up { 1.08 } else { 1.0 };
            // Edges only where a bar borders an opening, not where another crosses it.
            if edged && up != across {
                let x = if up { u } else { v };
                l += if x < e {
                    0.14
                } else if bar - x <= e {
                    -0.3
                } else {
                    0.0
                };
            }
            GRATE_OPEN + (l - GRATE_OPEN) * (bar_ft / bar)
        } else {
            // The far inner faces of the bars, on the right and below, catch a little light, less the deeper they go.
            let wall = min(cf - u, cf - v);
            GRATE_OPEN - GRATE_SHADOW * exp(-min(u - bar, v - bar) / reach) + (if wall < wall_ft { 0.08 + 0.12 * (1.0 - wall / wall_ft) } else { 0.0 })
        };
        lit(&base, mean + (l - mean) * clamp((cf * px) / 2.0 - 1.0, 0.0, 1.0) + g * (if up || across { 1.0 } else { 0.5 }))
    };
    let features = move |px: f64| widths([("bar", wide(px)), ("edge", tx(bar_ft / 5.0, px))]);
    Ok(Pattern { period_ft: per, at: Box::new(at), features: Box::new(features) })
}

// ------------------------------------------------------------------ lights

/// A glow ramp from `rim` (0) through `mid` to `core` (1), in STEPS×1.5 steps.
fn ramp([rim, mid, core]: &[Rgba; 3], t: f64) -> Rgba {
    let q = round(clamp(t, 0.0, 1.0) * STEPS * 1.5) / (STEPS * 1.5);
    if q < 0.5 { mix(rim, mid, q * 2.0) } else { mix(mid, core, (q - 0.5) * 2.0) }
}

/// A nacelle grille: glowing slats across, each brightest along its middle with a soft falloff to its edges, between dark
/// ribs whose edges catch the glow, frame posts every quarter repeat that shadow the glow softly, and segments a little
/// brighter or dimmer. `slats` slats `slat_ft` feet apart each way, or `rows` of them up it.
pub fn nacelle_grille_pattern(o: &NacelleGrillePatternO) -> Result<Pattern<'static>, SohError> {
    let n = o.slats.unwrap_or(8.0);
    let (m, sf, glow, seed) = (o.rows.unwrap_or(n), o.slat_ft.unwrap_or(0.75), o.glow.unwrap_or(solid(70.0, 140.0, 255.0)), o.seed.unwrap_or(1.0).floor());
    positive(sf, "nacelleGrille: slatFt")?;
    whole_from(n, 1.0, "nacelleGrille: slats")?;
    whole_from(m, 1.0, "nacelleGrille: rows")?;
    let per = [n * sf, m * sf];
    let post_gap = per[0] / 4.0;
    let colors = [lit(&glow, 0.32), glow, mix(&glow, &solid(235.0, 245.0, 255.0), 0.78)];
    let rib = solid(26.0, 34.0, 52.0);
    const POST_FT: f64 = 0.08;
    let at = move |s: f64, t: f64, px: f64| {
        let (rw, pw, e) = (tx(sf * 0.18, px), tx(POST_FT, px), 1.0 / px);
        let (v, u, slat, seg) = (modulo(-t, sf), modulo(s, post_gap), (-t / sf).floor(), (s / post_gap).floor());
        if u < pw {
            return if u >= pw - e && pw >= 2.0 * e { mix(&rib, &glow, 0.25) } else { lit(&rib, 0.8) };
        }
        if v < rw {
            // The rib: its top in shadow, its lower edge lit by the slat below.
            return if v < e {
                lit(&rib, 0.55)
            } else if v >= rw - e && rw >= 2.0 * e {
                mix(&rib, &glow, 0.3)
            } else {
                rib
            };
        }
        // Across the slat in steps a texel wide, so its brightest line is never under a texel.
        let steps = max(1.0, round((sf - rw) * px));
        let x = (min(steps - 1.0, (((v - rw) / (sf - rw)) * steps).floor()) + 0.5) / steps;
        let mut i = pow(sin(PI * x), 1.4);
        let dp = min(u - pw, post_gap - u);
        i *= 1.0 - 0.3 * exp(-dp / 0.25);
        i *= 0.94 + 0.12 * hash3(modulo(slat, m), modulo(seg, 4.0), seed);
        ramp(&colors, i)
    };
    let features = move |px: f64| widths([("rib", tx(sf * 0.18, px)), ("post", tx(POST_FT, px))]);
    Ok(Pattern { period_ft: per, at: Box::new(at), features: Box::new(features) })
}

/// A row of windows in a band of hull plating: each window in a dark gasket and a bevelled frame; lit ones in a few tints
/// of `glow`, brighter toward the ceiling and the middle, some with a soft silhouette; dark ones with a sheen. The band is
/// a quarter of the repeat high.
pub fn window_pattern(o: &WindowOptions) -> Result<Pattern<'static>, SohError> {
    let seed = o.seed.unwrap_or(1.0).floor();
    let (hull, glow, dark) = (o.hull.unwrap_or(solid(122.0, 126.0, 134.0)), o.glow.unwrap_or(solid(255.0, 222.0, 150.0)), o.dark.unwrap_or(solid(26.0, 34.0, 48.0)));
    let (n, wf, lit_share, people, wear) = (o.windows.unwrap_or(8.0), o.window_ft.unwrap_or(3.0), o.lit.unwrap_or(0.7), o.silhouettes.unwrap_or(0.2), o.weathering.unwrap_or(0.025));
    positive(wf, "windowRow: windowFt")?;
    whole_from(n, 1.0, "windowRow: windows")?;
    if !(0.0..=1.0).contains(&lit_share) {
        return Err(SohError::new("windowRow: lit is the share of windows lit, from 0 to 1"));
    }
    let per = [n * wf, (n * wf) / 4.0];
    let h = per[1];
    let (ww, wh) = (wf * 0.62, h * 0.46);
    let (wy, rr) = ((h - wh) / 2.0, min(ww, wh) * 0.12);
    let tints = [glow, lit(&glow, 0.92), mix(&glow, &solid(255.0, 250.0, 240.0), 0.35)];
    let k = EdgeLook { seam: 0.6, lit: 0.1, shade: 0.08 };
    let at = move |s: f64, t: f64, px: f64| {
        let (gw, fw, sw, bw) = (tx(0.05, px), tx(0.12, px), tx(0.06, px), tx(0.08, px));
        let (i, u, v) = (modulo((s / wf).floor(), n), modulo(s, wf), modulo(-t, h));
        let (x, y) = (u - wf / 2.0, v - h / 2.0);
        let d = round_box(x, y, ww / 2.0, wh / 2.0, rr);
        let g = grime(s, t, px, &per, seed, wear);
        if d > fw {
            // The hull band: plates the height of the window line, seams every two windows.
            let (top, bot, pu) = (wy - 0.5, wy + wh + 0.5, modulo(s, 2.0 * wf));
            let pv = if v < top {
                v + (h - bot)
            } else if v < bot {
                v - top
            } else {
                v - bot
            };
            let ph = if v < top || v >= bot { h - (bot - top) } else { bot - top };
            return match panel_edge([pu, pv, 2.0 * wf - pu, ph - pv], sw, bw, &k) {
                None => lit(&hull, k.seam + g * 0.5),
                Some(e) => lit(&hull, 1.0 + e + g),
            };
        }
        if d > 0.0 {
            return lit(&hull, (if y < 0.0 { 1.12 } else { 0.9 }) + g); // the frame, lit along its top
        }
        if d > -gw {
            return lit(&hull, 0.32);
        }
        let (gy, gx) = ((v - wy) / wh, (u - (wf - ww) / 2.0) / ww);
        if hash3(i, seed, 1.0) < lit_share {
            let tint = tints[(hash3(i, seed, 2.0) * 3.0).floor() as usize];
            let side = (gx - 0.5).abs() * 2.0;
            let mut l = 1.0 - 0.22 * gy - 0.1 * (side * side) + (if gy < 0.1 { 0.04 } else { 0.0 });
            if hash3(i, seed, 3.0) < people {
                // Someone inside: a head and shoulders, softly darker than the room.
                let (hx, hy, hr) = (ww * (0.3 + 0.4 * hash3(i, seed, 4.0)), wh * 0.5, min(0.32, wh * 0.13));
                let (lx, ly) = (u - (wf - ww) / 2.0, v - wy);
                let head = hypot2(lx - hx, ly - hy) - hr;
                let body = hypot2((lx - hx) / (hr * 2.4), (ly - hy - hr * 2.6) / (hr * 1.6)) - 1.0;
                if head < 0.0 || body < 0.0 {
                    l *= 0.62;
                }
            }
            return lit(&tint, l);
        }
        let sheen = (gx * ww - ww * 0.62 + gy * wh * 0.5).abs() < tx(0.15, px) / 2.0;
        lit(&dark, if sheen { 1.9 } else { 1.25 - 0.35 * gy })
    };
    let features = |px: f64| widths([("gasket", tx(0.05, px)), ("frame", tx(0.12, px)), ("seam", tx(0.06, px)), ("bevel", tx(0.08, px)), ("sheen", tx(0.15, px))]);
    Ok(Pattern { period_ft: per, at: Box::new(at), features: Box::new(features) })
}

/// An escape pod hatch on a patch of hull: a rounded square door in a dark recessed groove, bevelled, a thin accent ring
/// round it, a dark marking band across its lower third (for lettering), a handle recess and four corner bolts.
pub fn escape_pod_pattern(o: &HatchOptions) -> Result<Pattern<'static>, SohError> {
    let (base, w) = (o.tone.unwrap_or(solid(200.0, 203.0, 208.0)), o.width_ft.unwrap_or(5.0));
    let accent = o.accent.unwrap_or(Some(solid(176.0, 40.0, 44.0)));
    positive(w, "escapePodHatch: widthFt")?;
    let (wear, band) = (o.weathering.unwrap_or(0.02), solid(52.0, 56.0, 66.0));
    let m = w * 0.1;
    let (a, r) = (w / 2.0 - m, w * 0.14);
    let at = move |s: f64, t: f64, px: f64| {
        let (sw, bw, aw) = (tx(w / 40.0, px), tx(w * 0.03, px), tx(w * 0.025, px));
        let (u, v) = (modulo(s, w), modulo(-t, w));
        let (x, y) = (u - w / 2.0, v - w / 2.0);
        let d = round_box(x, y, a, a, r);
        let g = grime(s, t, px, &[w, w], 1.0, wear);
        if d > sw {
            if let Some(accent) = &accent {
                if d > sw + w * 0.05 && d <= sw + w * 0.05 + aw {
                    return lit(accent, 1.0);
                }
            }
            return lit(&base, 1.0 + g);
        }
        if d > 0.0 {
            return lit(&base, 0.3);
        }
        let l0 = 1.04 + g;
        if -d < bw {
            let lighter = if y.abs() * a > x.abs() * a { y < 0.0 } else { x < 0.0 };
            return lit(&base, l0 + (if lighter { 0.08 } else { -0.1 }));
        }
        if v >= w * 0.62 && v < w * 0.82 {
            return lit(&band, 1.0);
        }
        let hy = v - (m + w * 0.08 + w * 0.035);
        if round_box(x, hy, w * 0.12, w * 0.035, w * 0.035) < 0.0 {
            return lit(&base, if hy > w * 0.035 - 1.0 / px { 0.8 } else { 0.55 });
        }
        let (bo, br, f) = (a - w * 0.09, tx(w * 0.05, px) / 2.0, fade(w * 0.05, px));
        if f > 0.0 {
            for [bx, by] in [[-bo, -bo], [bo, -bo], [-bo, bo], [bo, bo]] {
                if hypot2(x - bx, y - by) < br {
                    return lit(&base, l0 + (if x < bx && y < by && br * px >= 1.0 { 0.12 } else { -0.2 }) * f);
                }
            }
        }
        lit(&base, l0)
    };
    let features = move |px: f64| widths([("groove", tx(w / 40.0, px)), ("bevel", tx(w * 0.03, px)), ("accent", tx(w * 0.025, px)), ("bolt", tx(w * 0.05, px))]);
    Ok(Pattern { period_ft: [w, w], at: Box::new(at), features: Box::new(features) })
}

// ------------------------------------------------------------------ interiors

/// Deck plating, for floors: square tiles `tile_ft` feet (default 2) with bevelled seams, a raised tread of dots (which
/// fades out when too fine for the sheet), a fastener at each corner and scuffed weathering.
pub fn deck_pattern(o: &DeckPatternO) -> Result<Pattern<'static>, SohError> {
    let (seed, base, n) = (o.seed.unwrap_or(1.0).floor(), o.tone.unwrap_or(solid(96.0, 100.0, 110.0)), o.tiles.unwrap_or(4.0));
    let (m, w) = (o.rows.unwrap_or(n), o.tile_ft.unwrap_or(2.0));
    positive(w, "deckPlating: tileFt")?;
    whole_from(n, 1.0, "deckPlating: tiles")?;
    whole_from(m, 1.0, "deckPlating: rows")?;
    let (wear, per) = (o.weathering.unwrap_or(0.045), [n * w, m * w]);
    let k = EdgeLook { seam: 0.5, lit: 0.12, shade: 0.12 };
    const DOT_FT: f64 = 0.1;
    const PITCH: f64 = 0.25;
    let at = move |s: f64, t: f64, px: f64| {
        let (sw, bw) = (tx(w / 48.0, px), tx(w / 40.0, px));
        let (c, r) = ((s / w).floor(), (-t / w).floor());
        let (u, v) = (s - c * w, -t - r * w);
        let g = grime(s, t, px, &per, seed, wear);
        let Some(e) = panel_edge([u, v, w - u, w - v], sw, bw, &k) else { return lit(&base, k.seam + g * 0.5) };
        let mut l = 1.0 + e + g + 0.04 * ((hash3(modulo(c, n), modulo(r, m), seed) * 5.0).floor() - 2.0) / 2.0;
        let (rv, f, in0) = (tx(RIVET_FT, px), fade(RIVET_FT, px), max(0.12, sw + bw + 1.0 / px));
        if f > 0.0 {
            for fx in [in0, w - in0 - rv] {
                for fy in [in0, w - in0 - rv] {
                    if u >= fx && u < fx + rv && v >= fy && v < fy + rv {
                        return lit(&base, l + rivet_shade([(u - fx) / rv, (v - fy) / rv], rv, px, f));
                    }
                }
            }
        }
        let df = fade(DOT_FT, px);
        if df > 0.0 && e == 0.0 {
            // The tread: dots on a diamond grid.
            let du = modulo(u + (if modulo((v / PITCH).floor(), 2.0) != 0.0 { PITCH / 2.0 } else { 0.0 }), PITCH);
            let (dv, dw) = (modulo(v, PITCH), tx(DOT_FT, px));
            if du < dw && dv < dw {
                l += (if dv < dw / 2.0 { 0.1 } else { 0.04 }) * df;
            }
        }
        lit(&base, l)
    };
    let features = move |px: f64| widths([("seam", tx(w / 48.0, px)), ("bevel", tx(w / 40.0, px)), ("dot", tx(DOT_FT, px)), ("fastener", tx(RIVET_FT, px))]);
    Ok(Pattern { period_ft: per, at: Box::new(at), features: Box::new(features) })
}

/// Interior wall panels: `panel_ft`-wide panels (default 2.5) a deck `wall_ft` high (default 8), in a light wall tone with
/// a trim band at the top, an inset recessed panel, an accent stripe at waist height, a ribbed lower panel and a dark kick
/// plate; vertical seams bevelled between panels. `floor_ft` lifts the pattern to a deck's floor.
pub fn wall_pattern(o: &WallPatternO) -> Result<Pattern<'static>, SohError> {
    let seed = o.seed.unwrap_or(1.0).floor();
    let (wall, accent, kick) = (o.wall.unwrap_or(solid(198.0, 192.0, 182.0)), o.accent.unwrap_or(solid(118.0, 124.0, 140.0)), o.kick.unwrap_or(solid(64.0, 66.0, 74.0)));
    let (n, w, hw, z0, wear) = (o.panels.unwrap_or(4.0), o.panel_ft.unwrap_or(2.5), o.wall_ft.unwrap_or(8.0), o.floor_ft.unwrap_or(0.0), o.weathering.unwrap_or(0.015));
    positive(w, "wallPanels: panelFt")?;
    positive(hw, "wallPanels: wallFt")?;
    whole_from(n, 1.0, "wallPanels: panels")?;
    let per = [n * w, hw];
    let k = EdgeLook { seam: 0.62, lit: 0.08, shade: 0.08 };
    // From the top (v, as a share of the wall's height): trim, upper panel, accent stripe, ribbed lower panel, kick plate.
    const TRIM: f64 = 0.06;
    const STRIPE0: f64 = 0.6;
    const STRIPE1: f64 = 0.675;
    const KICK0: f64 = 0.94;
    let at = move |s: f64, t: f64, px: f64| {
        let (sw, bw) = (tx(w / 64.0, px), tx(w / 48.0, px));
        let (u, v) = (modulo(s, w), modulo(-(t - z0), hw));
        let q = v / hw;
        let g = grime(s, t, px, &per, seed, wear);
        // A band's bevel: lit along its top, shaded along its bottom, when it is three bevels high or more.
        let edge = |y: f64, h: f64| {
            if h < 3.0 * bw {
                0.0
            } else if y < bw {
                0.12
            } else if h - y < bw {
                -0.2
            } else {
                0.0
            }
        };
        if q < TRIM {
            return lit(&accent, 1.0 + edge(v, TRIM * hw) + g);
        }
        if q >= KICK0 {
            return lit(&kick, 1.0 + edge(v - KICK0 * hw, (1.0 - KICK0) * hw) + g);
        }
        if (STRIPE0..STRIPE1).contains(&q) {
            return lit(&accent, 1.0 + edge(v - STRIPE0 * hw, (STRIPE1 - STRIPE0) * hw) + g);
        }
        let Some(e) = panel_edge([u, f64::INFINITY, w - u, f64::INFINITY], sw, bw, &k) else { return lit(&wall, k.seam) };
        let mut l = 1.0 + e + g + 0.02 * (hash3(modulo((s / w).floor(), n), seed, 9.0) - 0.5);
        if q < STRIPE0 {
            // The upper panel's recess: shaded along its top and left, lit along its bottom and right.
            let m = max(0.3, sw + bw + 1.0 / px);
            let (x, y, iw, ih) = (u - m, v - TRIM * hw - m, w - 2.0 * m, (STRIPE0 - TRIM) * hw - 2.0 * m);
            if x >= 0.0 && y >= 0.0 && x < iw && y < ih {
                l += if x < bw || y < bw {
                    -0.1
                } else if iw - x < bw || ih - y < bw {
                    0.07
                } else {
                    -0.03
                };
            }
        } else {
            // The lower panel: horizontal ribs half a foot apart.
            let (rv, rw) = (modulo(v - STRIPE1 * hw, 0.5), tx(0.06, px));
            if rv < rw {
                l -= 0.1 * max(fade(0.06, px), 0.6);
            } else if rv < 2.0 * rw {
                l += 0.05;
            }
            l -= 0.06;
        }
        lit(&wall, l)
    };
    let features = move |px: f64| widths([("seam", tx(w / 64.0, px)), ("bevel", tx(w / 48.0, px)), ("rib", tx(0.06, px))]);
    Ok(Pattern { period_ft: per, at: Box::new(at), features: Box::new(features) })
}

// ------------------------------------------------------------------ glows

/// Smoothly 0 to 1 from `a` to `b`.
fn smooth(a: f64, b: f64, x: f64) -> f64 {
    let t = clamp((x - a) / (b - a), 0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// How far each side of the glass's edge (a share of the radius, and at least so many texels) it melts into its housing.
const MELT: f64 = 0.06;
const MELT_PX: f64 = 3.0;

/// A round glow in a housing: one per repeat, `d` feet across, its brightness from `i` (r 0-1). `soft`: the glass melts
/// into a dark gasket and that into the ring, with no step anywhere. Projected flat on a dome's steep side the texels are
/// drawn out several times, and a hard edge between two colors shows each of them as a stair.
fn radial_pattern(d: f64, edge: f64, housing: Rgba, colors: [Rgba; 3], i: fn(f64) -> f64, soft: bool) -> Result<Pattern<'static>, SohError> {
    positive(d, "glow: diameterFt")?;
    let at = move |s: f64, t: f64, px: f64| {
        let (x, y) = (modulo(s, d) - d / 2.0, modulo(t, d) - d / 2.0);
        let far = hypot2(x, y);
        let r = far / (d / 2.0);
        let facing = || (-x + y) / (if far == 0.0 { 1.0 } else { far }) / SQRT_2;
        if soft {
            let (w, q) = (max(MELT, MELT_PX / (px * (d / 2.0))), clamp((r - edge) / (1.0 - edge), 0.0, 1.0));
            if r <= edge - w {
                return ramp(&colors, i(r / edge));
            }
            // The ring: from the dark gasket up to its crest, lit on the side toward the light, and down beyond it.
            let glass = ramp(&colors, i(min(1.0, r / edge)));
            let k = round(smooth(edge - w, edge + w, r) * 16.0) / 16.0;
            if k == 0.0 {
                return glass;
            }
            let turn = sin(PI * q);
            let ring = lit(&housing, 0.55 + 0.4 * smooth(0.0, 0.6, q) - 0.2 * smooth(0.6, 1.0, q) + 0.18 * facing() * (turn * turn));
            return mix(&glass, &ring, k);
        }
        if r > edge {
            // The housing: a ring bevelled toward the light at the upper left, darker beyond it.
            let lip = tx(d * 0.03, px) / (d / 2.0);
            if r > 1.0 {
                return lit(&housing, 0.8);
            }
            return lit(&housing, if r < edge + lip { 1.0 - 0.35 * facing() } else { 1.0 + 0.25 * facing() });
        }
        ramp(&colors, i(r / edge))
    };
    let features = move |px: f64| widths([("lip", tx(d * 0.03, px))]);
    Ok(Pattern { period_ft: [d, d], at: Box::new(at), features: Box::new(features) })
}

/// A bussard collector: red (or 'orange'), a soft dome of light the same all the way round: a hot core falling smoothly to
/// a deep glow at the rim, which melts into a dark housing with no hard edge.
pub fn bussard_pattern(o: &BussardPatternO) -> Result<Pattern<'static>, SohError> {
    let colors = match o.color.unwrap_or(BussardPatternOColor::Red) {
        BussardPatternOColor::Red => [solid(90.0, 8.0, 6.0), solid(235.0, 40.0, 20.0), solid(255.0, 222.0, 180.0)],
        BussardPatternOColor::Orange => [solid(120.0, 44.0, 0.0), solid(255.0, 140.0, 20.0), solid(255.0, 244.0, 200.0)],
    };
    let i = |r: f64| {
        let x = clamp((r - 0.7) / 0.3, 0.0, 1.0); // toward the rim of the glass, where it curves away
        (0.16 + 0.84 * exp(-r * r * 2.2)) * (1.0 - 0.75 * x * x * (3.0 - 2.0 * x))
    };
    radial_pattern(o.diameter_ft.unwrap_or(6.0), 0.88, solid(58.0, 52.0, 54.0), colors, i, true)
}

/// A navigational deflector: blue (or 'amber') with soft concentric dish rings round a bright core, in a grey rim.
pub fn deflector_pattern(o: &DeflectorPatternO) -> Result<Pattern<'static>, SohError> {
    let colors = match o.color.unwrap_or(DeflectorPatternOColor::Blue) {
        DeflectorPatternOColor::Blue => [solid(16.0, 34.0, 100.0), solid(60.0, 130.0, 255.0), solid(228.0, 242.0, 255.0)],
        DeflectorPatternOColor::Amber => [solid(110.0, 54.0, 0.0), solid(255.0, 170.0, 40.0), solid(255.0, 246.0, 205.0)],
    };
    let i = |r: f64| {
        let mut i = 0.14 + 0.86 * exp(-r * r * 1.7);
        i *= 1.0 - 0.2 * pow(cos(PI * r * 4.0).abs(), 6.0);
        if r < 0.1 { max(i, 0.98) } else { i }
    };
    radial_pattern(o.diameter_ft.unwrap_or(10.0), 0.9, solid(96.0, 100.0, 110.0), colors, i, false)
}
