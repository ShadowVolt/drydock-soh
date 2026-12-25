// SPDX-License-Identifier: MIT
//! Trim sheets: where the strips lie, their drawing, and the faces on them when they change. SHEETS.md has the sizes worked by hand.
//! The edit that changes a sheet's strips is `strips_edit.rs`.

use crate::build::hull::faces::faces_of;
use crate::build::hull::welded_view::welded_view;
use crate::companion::surface_paint::pixels_at;
use crate::companion::surface_sheets::{LineKind, PatternKind, Recipe, StripPicture, TrimLine, TrimPattern, TrimRecipe, TrimStrip};
use crate::companion::{LayerColor, PaintStack, Rec, SurfaceEntry, SurfaceTexture, Text, UvLayer};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::header::IMAGE_WRITE_LIMIT_PX;
use crate::format::parts::PartId;
use crate::given::{plural, OrAuto};
use crate::js::jsnum::{js_max, js_min, js_round, parse_js_number, to_fixed, to_js_string};
use crate::planned::Makers;
use crate::texture::auto_density::{thousands, up8};
use crate::texture::image::{byte_of, Image};
use crate::texture::look::resized;
use crate::texture::pack_islands::by_mesh;
use crate::texture::paint::raster::image_of;
use crate::texture::surface_state::{faces_by_slot, write_shown, FaceAt, WriteFacesChange};
use crate::texture::uv_edits::{moved_pins, uvs_on, LaidFace};
use crate::vec3::Vec2;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

pub fn register(makers: &mut Makers) {
    super::strips_edit::register(makers);
}

const MOST_PX: f64 = IMAGE_WRITE_LIMIT_PX as f64;
/// Rows of its own edge above and below each strip, so that no smaller picture of the sheet down to an eighth mixes two strips.
pub(super) const EDGE: f64 = 8.0;
/// The most strips a sheet has room for, at 8 rows each and the edges.
pub const MOST_STRIPS: usize = 85;

/// Where a strip lies.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct TrimRow {
    /// Its first row from the top of the sheet, without the 8 rows of its own edge above it.
    pub y: u16,
    pub h: u16,
    /// The feet one width of the sheet covers along it.
    pub repeat_ft: f64,
}

impl TrimRow {
    /// Its rows as V on a sheet `height` px high: its bottom's and its top's.
    pub fn v(&self, height: u16) -> Vec2 {
        let (y, h, all) = (f64::from(self.y), f64::from(self.h), f64::from(height));
        [1.0 - (y + h) / all, 1.0 - y / all]
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct TrimLayout {
    pub size: [u16; 2],
    pub px_per_ft: f64,
    /// By strip id.
    pub rows: Rec<TrimRow>,
    pub notes: Vec<String>,
}

/// A number of feet or px as a note gives it.
pub(super) fn short(x: f64) -> String {
    to_js_string(parse_js_number(&to_fixed(x, 2)))
}

/// How far along a strip its pattern or picture comes again; None for one that is the same all along.
fn spacing(s: &TrimStrip) -> Option<f64> {
    s.pattern.as_ref().map(|p| p.spacing_ft).or(s.picture.as_ref().map(|p| p.width_ft))
}

fn rows_of(height_ft: f64, d: f64) -> f64 {
    js_max(EDGE, up8(js_round(height_ft * d)))
}

/// Why these strips can't be laid on a sheet, as the end of a sentence, or None when they can. For a recipe read from a file too.
pub fn trim_trouble(recipe: &TrimRecipe) -> Option<String> {
    laid_out(recipe, recipe.px_per_ft).err()
}

/// `auto`: px a foot for density 'auto'. Drawing passes the recipe's own `px_per_ft`, so a sheet is laid as it was last.
pub fn trim_layout(recipe: &TrimRecipe, auto: f64) -> Result<TrimLayout, SohError> {
    laid_out(recipe, auto).map_err(|why| SohError::new(format!("the strips can't be laid on a sheet: {why}.")))
}

pub(super) fn laid_out(recipe: &TrimRecipe, auto: f64) -> Result<TrimLayout, String> {
    let strips = &recipe.strips;
    if strips.is_empty() {
        return Err("a trim sheet needs at least one strip".to_owned());
    }
    if strips.len() > MOST_STRIPS {
        return Err(format!("a sheet has room for {MOST_STRIPS} strips, and these are {}. Put some on another sheet", strips.len()));
    }
    let asked = if let OrAuto::Is(x) = recipe.density { x } else { auto };
    let tall = |d: f64| strips.iter().map(|s| rows_of(s.height_ft, d) + 2.0 * EDGE).sum::<f64>();
    let mut notes = vec![];
    let mut d = asked;
    if tall(d) > MOST_PX {
        // The rows grow with the density, so the largest that fits is found by halving.
        let (mut fits, mut over) = (0.0, asked);
        for _ in 0..60 {
            let mid = (fits + over) / 2.0;
            if tall(mid) <= MOST_PX { fits = mid } else { over = mid }
        }
        d = fits;
        if d < 0.01 {
            return Err("the strips are too tall for one sheet together. Put some on another".to_owned());
        }
        notes.push(format!("At {} px a foot the strips would need {} rows, more than the {} a sheet may have, so they are drawn at {} px a foot.", short(asked), thousands(tall(asked)), thousands(MOST_PX), short(d)));
    }
    // ---- the width
    let given = if let OrAuto::Is(ft) = recipe.width_ft { Some(ft) } else { None };
    let most = strips.iter().filter_map(spacing).fold(0.0, js_max);
    let wanted = match given {
        Some(ft) => js_max(1.0, js_round(ft * d)),
        None if most > 0.0 => js_max(EDGE, up8(most * d)),
        None => EDGE,
    };
    let w = js_min(MOST_PX, wanted);
    if wanted > w {
        notes.push(format!("Along the strips the picture has {} px a foot, as a sheet is at most {} px wide.", short(w / given.unwrap_or(most)), thousands(MOST_PX)));
    }
    let repeat = |s: &TrimStrip| match (spacing(s), given) {
        (Some(each), Some(ft)) => js_max(1.0, js_round(ft / each)) * each,
        (Some(each), None) => js_max(1.0, (w / (each * d) + 1e-9).floor()) * each,
        (None, Some(ft)) => ft,
        (None, None) => s.height_ft,
    };
    // ---- the rows
    let mut y = EDGE;
    let mut rows = Rec::new();
    for s in strips {
        let h = rows_of(s.height_ft, d);
        rows.insert(s.id.clone(), TrimRow { y: y as u16, h: h as u16, repeat_ft: repeat(s) });
        y += h + 2.0 * EDGE;
    }
    Ok(TrimLayout { size: [w as u16, (y - EDGE) as u16], px_per_ft: d, rows, notes })
}

/// The strips of a stack and their layer's place in it, when it is a trim sheet's.
pub fn strips_of(s: &PaintStack) -> Option<(usize, &TrimRecipe)> {
    s.layers.iter().enumerate().find_map(|(i, l)| if let Some(Recipe::Strips(t)) = &l.recipe { Some((i, t)) } else { None })
}

// ------------------------------------------------------------------ drawing

/// Red, green, blue (0 to 255, times the alpha) and alpha (0 to 1).
type Px = [f64; 4];

/// `tone`: -1 black to 1 white, mixed with what is there.
fn toned(p: Px, tone: f64, share: f64) -> Px {
    let to = if tone > 0.0 { 255.0 * p[3] } else { 0.0 };
    let k = tone.abs() * share;
    [p[0] + (to - p[0]) * k, p[1] + (to - p[1]) * k, p[2] + (to - p[2]) * k, p[3]]
}

/// The strips on a picture of `size`. Called by draw.rs, which keeps it.
pub fn draw_strips(entry: &Arc<SurfaceEntry>, size: [u16; 2], recipe: &TrimRecipe) -> Result<Image, SohError> {
    let l = trim_layout(recipe, recipe.px_per_ft)?;
    let [w, h] = l.size.map(usize::from);
    let mut img = Image::new(w as f64, h as f64, None)?;
    for s in &recipe.strips {
        let Some(row) = l.rows.get(&s.id) else { continue };
        let drawn = draw_strip(entry, s, row, w)?;
        let (y, n, edge) = (usize::from(row.y), usize::from(row.h), EDGE as usize);
        for to in y - edge..y + n + edge {
            let from = to.saturating_sub(y).min(n - 1);
            img.data[to * w * 4..(to + 1) * w * 4].copy_from_slice(&drawn[from * w * 4..(from + 1) * w * 4]);
        }
    }
    // A sheet given another size keeps its strips where the faces' UVs look for them.
    if l.size == size { Ok(img) } else { resized(&img, f64::from(size[0]), f64::from(size[1])) }
}

fn color_of(entry: &SurfaceEntry, s: &TrimStrip) -> Result<Px, SohError> {
    let [r, g, b, a] = match &s.color {
        LayerColor::Rgba(c) => *c,
        LayerColor::Name(n) => {
            let c = entry.colors.as_ref().and_then(|c| c.get(n));
            let [r, g, b] = c.ok_or_else(|| SohError::new(format!("the strip {} is in the design color {n}, which the list doesn't have.", s.name)))?;
            [*r, *g, *b, 255]
        }
    };
    let a = f64::from(a) / 255.0;
    Ok([f64::from(r) * a, f64::from(g) * a, f64::from(b) * a, a])
}

/// A strip's rows, top first, without its edges.
fn draw_strip(entry: &Arc<SurfaceEntry>, s: &TrimStrip, row: &TrimRow, w: usize) -> Result<Vec<u8>, SohError> {
    let base = color_of(entry, s)?;
    let h = usize::from(row.h);
    let mut px = vec![base; w * h];
    if let Some(p) = &s.picture {
        lay_picture(entry, s, p, row, w, &mut px)?;
    }
    if let Some(p) = &s.pattern {
        lay_pattern(p, s.height_ft, row, w, &mut px);
    }
    for l in &s.lines {
        lay_line(l, s.height_ft, w, &mut px);
    }
    Ok(px.into_iter().flat_map(|[r, g, b, a]| if a > 0.0 { [byte_of(r / a), byte_of(g / a), byte_of(b / a), byte_of(a * 255.0)] } else { [0; 4] }).collect())
}

/// A line on whole rows, one at least, so that it is as sharp as the sheet can show it and adds one color, not a blur of several. One
/// at the strip's edge lies inside it.
fn lay_line(l: &TrimLine, height_ft: f64, w: usize, px: &mut [Px]) {
    let h = (px.len() / w) as f64;
    let thick = js_round(l.width_ft / height_ft * h).clamp(1.0, h);
    let first = js_round((1.0 - l.at) * h - thick / 2.0).clamp(0.0, h - thick) as usize;
    // A highlight line is the lighter one, whichever sign its tone was given.
    let tone = if l.kind == LineKind::Highlight { l.tone.abs() } else { l.tone };
    px[first * w..(first + thick as usize) * w].iter_mut().for_each(|p| *p = toned(*p, tone, 1.0));
}

/// Parts of a px each way, where the edge of a hole crosses it.
const FINE: usize = 8;

/// Holes and rivets are round in feet, whatever the sheet's px a foot each way; ribs run up the whole strip.
fn lay_pattern(p: &TrimPattern, height_ft: f64, row: &TrimRow, w: usize, px: &mut [Px]) {
    let h = px.len() / w;
    let (fx, fy) = (row.repeat_ft / w as f64, height_ft / h as f64);
    let r = p.size_ft / 2.0;
    // From the middle of the nearest one, which are half a spacing in from the sheet's side.
    let off = |x: f64| x - ((x / p.spacing_ft).floor() + 0.5) * p.spacing_ft;
    let sub = |i: usize| (i as f64 + 0.5) / FINE as f64;
    if p.kind == PatternKind::Ribs {
        for x in 0..w {
            // How much of the column lies on a rib, by the ribs' length up to a place.
            let on = |x: f64| {
                let n = (x / p.spacing_ft).floor();
                n * js_min(p.size_ft, p.spacing_ft) + (x - (n + 0.5) * p.spacing_ft + r).clamp(0.0, js_min(p.size_ft, p.spacing_ft))
            };
            let share = ((on((x + 1) as f64 * fx) - on(x as f64 * fx)) / fx).clamp(0.0, 1.0);
            if share > 1e-6 {
                (0..h).for_each(|y| px[y * w + x] = toned(px[y * w + x], p.tone, share));
            }
        }
        return;
    }
    let disc = |r: f64, x: usize, y: usize| {
        let up = height_ft - (y as f64 + 0.5) * fy - p.at * height_ft;
        let (mid, half) = (off((x as f64 + 0.5) * fx).hypot(up), fx.hypot(fy) / 2.0);
        if mid >= r + half {
            return 0.0;
        }
        if mid <= r - half {
            return 1.0;
        }
        let hit = |i: usize, j: usize| {
            let (dx, dy) = (off((x as f64 + sub(i)) * fx), height_ft - (y as f64 + sub(j)) * fy - p.at * height_ft);
            dx * dx + dy * dy <= r * r
        };
        (0..FINE * FINE).filter(|k| hit(k % FINE, k / FINE)).count() as f64 / (FINE * FINE) as f64
    };
    for y in 0..h {
        if (height_ft - (y as f64 + 0.5) * fy - p.at * height_ft).abs() > r + fy {
            continue;
        }
        for x in 0..w {
            let all = disc(r, x, y);
            if all <= 0.0 {
                continue;
            }
            let at = &mut px[y * w + x];
            *at = if p.kind == PatternKind::Rivets {
                // Its head, in an outline of the other tone, by which it isn't taken for a hole.
                let head = disc(r * 0.75, x, y);
                toned(toned(*at, -p.tone / 2.0, all - head), p.tone, head)
            } else {
                toned(*at, p.tone, all)
            };
        }
    }
}

/// The texels from `from` to `to` of a row of `n` that comes again and again, each with its share.
fn taps(from: f64, to: f64, n: usize) -> Vec<(usize, f64)> {
    let (from, to) = if to - from >= n as f64 { (0.0, n as f64) } else { (from, to) };
    let mut out = vec![];
    let mut k = from.floor();
    while k < to {
        let share = js_min(k + 1.0, to) - js_max(k, from);
        if share > 1e-9 {
            out.push(((k as i64).rem_euclid(n as i64) as usize, share / (to - from)));
        }
        k += 1.0;
    }
    out
}

/// The strip's picture over its color, repeated along it and up it from its bottom. Made smaller, each px has the mean of what it covers;
/// made larger, it runs smoothly from texel to texel.
fn lay_picture(entry: &Arc<SurfaceEntry>, s: &TrimStrip, p: &StripPicture, row: &TrimRow, w: usize, px: &mut [Px]) -> Result<(), SohError> {
    let raster = pixels_at(entry, &p.file).ok_or_else(|| SohError::new(format!("the picture of the strip {} ({}) isn't loaded.", s.name, p.file)))?;
    let pic = image_of(&raster)?;
    let (pw, ph, h) = (pic.width as usize, pic.height as usize, px.len() / w);
    // The whole number of times that comes nearest its own width.
    let times = js_max(1.0, js_round(row.repeat_ft / p.width_ft));
    let texel = row.repeat_ft / times / pw as f64;
    let (sx, sy) = (row.repeat_ft / w as f64 / texel, s.height_ft / h as f64 / texel);
    let around = |mid: f64, step: f64, n| {
        let half = js_max(1.0, step) / 2.0;
        taps(mid - half, mid + half, n)
    };
    let across: Vec<Vec<(usize, f64)>> = (0..w).map(|x| around((x as f64 + 0.5) * sx, sx, pw)).collect();
    // The picture's rows as wide as the sheet, those the last row of the strip used.
    let mut wide: HashMap<usize, Vec<Px>> = HashMap::new();
    for y in 0..h {
        let up = around(ph as f64 - (h as f64 - y as f64 - 0.5) * sy, sy, ph);
        wide.retain(|k, _| up.iter().any(|(r, _)| r == k));
        for (r, _) in &up {
            wide.entry(*r).or_insert_with(|| {
                let line = pic.data[r * pw * 4..(r + 1) * pw * 4].as_chunks::<4>().0;
                let mean = |t: &Vec<(usize, f64)>| {
                    t.iter().fold([0.0; 4], |sum: Px, (k, share)| {
                        let [r, g, b, a] = line[*k].map(f64::from);
                        let a = a / 255.0 * share;
                        [sum[0] + r * a, sum[1] + g * a, sum[2] + b * a, sum[3] + a]
                    })
                };
                across.iter().map(mean).collect()
            });
        }
        for x in 0..w {
            let over = up.iter().fold([0.0; 4], |sum: Px, (r, share)| {
                let q = wide[r][x];
                std::array::from_fn(|k| sum[k] + q[k] * share)
            });
            let under = px[y * w + x];
            px[y * w + x] = std::array::from_fn(|k| over[k] + under[k] * (1.0 - over[3]));
        }
    }
    Ok(())
}

// ------------------------------------------------------------------ the faces on the strips

/// Which strip a face is on.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct OnStrip {
    /// The strip's place in the recipe.
    pub strip: usize,
    /// It shows nothing of another strip: part of the strip, or all of it, upside down or as it lies, with some of its own edge.
    pub whole: bool,
    /// How many whole sheets up it lies.
    pub up: f64,
}

/// The strip that UVs are on: the one under their middle. None for UVs that are no numbers.
pub fn strip_of_uvs<'a>(uvs: impl Iterator<Item = &'a Vec2>, recipe: &TrimRecipe, l: &TrimLayout) -> Option<OnStrip> {
    let (lo, hi) = uvs.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (js_min(lo, p[1]), js_max(hi, p[1])));
    if !lo.is_finite() || !hi.is_finite() {
        return None;
    }
    let all = f64::from(l.size[1]);
    let up = ((lo + hi) / 2.0).floor();
    let (top, bottom) = ((1.0 - (hi - up)) * all, (1.0 - (lo - up)) * all);
    let mid = (top + bottom) / 2.0;
    // Half a texel over is rounding.
    let near = |r: &TrimRow| (f64::from(r.y) - EDGE, f64::from(r.y) + f64::from(r.h) + EDGE);
    let strip = recipe.strips.iter().position(|s| l.rows.get(&s.id).is_some_and(|r| mid <= near(r).1)).unwrap_or(recipe.strips.len() - 1);
    let (from, to) = near(l.rows.get(&recipe.strips[strip].id)?);
    Some(OnStrip { strip, whole: top >= from - 0.5 && bottom <= to + 0.5, up })
}

/// From one strip's rows to another's.
pub(super) struct Way {
    pub from: TrimRow,
    pub to: TrimRow,
    /// The two sheets' heights.
    pub tall: [f64; 2],
    /// Px a foot, the new over the old.
    denser: f64,
}

impl Way {
    fn stays(&self) -> bool {
        self.from == self.to && self.tall[0] == self.tall[1]
    }

    /// A row of the strip, counted from its top on the old sheet, on the new sheet. Rows in its edge stay as far off.
    fn row(&self, p: f64) -> f64 {
        let (h, to) = (f64::from(self.from.h), f64::from(self.to.h));
        let at = if p < 0.0 { js_max(p, -EDGE) } else if p > h { to + js_min(p - h, EDGE) } else { p * to / h };
        f64::from(self.to.y) + at
    }

    fn uv(&self, p: &Vec2, up: f64, whole: bool) -> Vec2 {
        let row = (1.0 - (p[1] - up)) * self.tall[0] - f64::from(self.from.y);
        let row = if whole {
            self.row(row)
        } else {
            // Over two strips: as large as it was in feet, about the middle of the strip it goes with.
            f64::from(self.to.y) + f64::from(self.to.h) / 2.0 + (row - f64::from(self.from.h) / 2.0) * self.denser
        };
        [p[0] * (self.from.repeat_ft / self.to.repeat_ft), up + 1.0 - row / self.tall[1]]
    }
}

/// For each strip of `from`, where it goes; None for one that is gone.
pub(super) fn ways(from: &TrimRecipe, into: &Rec<Text>, a: &TrimLayout, b: &TrimLayout) -> Vec<Option<Way>> {
    let one = |s: &TrimStrip| {
        let row = b.rows.get(&s.id).or_else(|| b.rows.get(into.get(&s.id)?))?;
        Some(Way { from: *a.rows.get(&s.id)?, to: *row, tall: [a, b].map(|l| f64::from(l.size[1])), denser: b.px_per_ft / a.px_per_ft })
    };
    from.strips.iter().map(one).collect()
}

/// The faces on a trim sheet, by mesh; none for one that is on no slot.
fn faces_on(d: &Arc<Design>, texture: &SurfaceTexture) -> Result<Vec<FaceAt>, SohError> {
    let Some(place) = texture.place else { return Ok(vec![]) };
    if place.rect.is_some() {
        return Err(SohError::new(format!("{} is a piece of the sheet in slot {}, and strips need a slot of their own. Nothing was changed.", texture.name, place.slot)));
    }
    Ok(faces_by_slot(d, "can't move the faces on the strips")?.swap_remove(usize::from(place.slot)))
}

/// Each face and the strip it is on. The faces that the user sees as one go together: all by the strip under the middle of the whole.
/// A face whose UVs are no numbers is left out.
fn seen_on<'a>(faces: &'a [FaceAt], recipe: &TrimRecipe, l: &TrimLayout) -> (Vec<(&'a FaceAt, Vec<Vec2>, OnStrip)>, usize) {
    let mut out = vec![];
    let mut between = 0;
    for mesh in by_mesh(faces) {
        let from = out.len();
        for x in &mesh {
            let uvs = uvs_on(&x.f.mesh, x.face, UvLayer::Base);
            if let Some(on) = strip_of_uvs(uvs.iter(), recipe, l) {
                out.push((*x, uvs, on));
            }
        }
        let its = &mut out[from..];
        if its.iter().all(|x| x.2.whole) {
            continue;
        }
        let seen = faces_of(welded_view(&mesh[0].f.mesh));
        let mut by: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
        for (i, x) in its.iter().enumerate() {
            by.entry(seen.of(x.0.face).map_or(x.0.face, |f| f.number)).or_default().push(i);
        }
        for group in by.values() {
            if group.iter().all(|i| its[*i].2.whole) {
                continue;
            }
            between += 1;
            let whole = strip_of_uvs(group.iter().flat_map(|i| &its[*i].1), recipe, l);
            for i in group {
                its[*i].2 = OnStrip { whole: false, ..whole.unwrap_or(its[*i].2) };
            }
        }
    }
    (out, between)
}

/// How many faces show each strip of the trim sheet `texture`, by strip id: what stands in the way of leaving one out.
pub fn faces_on_strips(d: &Arc<Design>, texture: &SurfaceTexture, recipe: &TrimRecipe) -> Result<Rec<usize>, SohError> {
    let l = trim_layout(recipe, recipe.px_per_ft)?;
    let faces = faces_on(d, texture)?;
    let mut out: Rec<usize> = Rec::new();
    for (_, _, on) in seen_on(&faces, recipe, &l).0 {
        let id = &recipe.strips[on.strip].id;
        out.insert(id.clone(), out.get(id).copied().unwrap_or(0) + 1);
    }
    Ok(out)
}

/// The new UVs of the faces on a trim sheet, and how many lie across two strips.
pub struct Relaid {
    pub changes: Vec<WriteFacesChange>,
    pub between: usize,
}

/// Every face on `texture` taken from the layout of `from` to that of `to`, by strip id. `into`: a strip that is gone to the one its faces
/// go to. The faces of the parts `skip` stay.
///
/// V goes with the strip's rows, and U is scaled about 0 by the feet a width of the sheet covers along it, so faces that were joined stay
/// joined. A face across two strips goes with the one under its middle, as large as it was. Refused when faces show a strip that is gone
/// and `into` doesn't say where they go (`faces_on_strips` tells beforehand). `written` puts the answer on the design.
pub fn relay_faces(d: &Arc<Design>, texture: &SurfaceTexture, from: &TrimRecipe, to: &TrimRecipe, into: &Rec<Text>, skip: &HashSet<PartId>) -> Result<Relaid, SohError> {
    let (a, b) = (trim_layout(from, from.px_per_ft)?, trim_layout(to, to.px_per_ft)?);
    let ways = ways(from, into, &a, &b);
    if ways.iter().all(|w| w.as_ref().is_some_and(Way::stays)) {
        return Ok(Relaid { changes: vec![], between: 0 });
    }
    let mut faces = faces_on(d, texture)?;
    faces.retain(|x| !skip.contains(&x.part));
    let (seen, between) = seen_on(&faces, from, &a);
    let mut lost = vec![0; from.strips.len()];
    let mut changes = vec![];
    for (x, uvs, on) in seen {
        match &ways[on.strip] {
            None => lost[on.strip] += 1,
            Some(w) if w.stays() => {}
            Some(w) => changes.push(WriteFacesChange { at: x.clone(), slot: None, uvs: Some(uvs.iter().map(|p| w.uv(p, on.up, on.whole)).collect()) }),
        }
    }
    let lost: Vec<String> = from.strips.iter().zip(lost).filter(|(_, n)| *n > 0).map(|(s, n)| format!("{} on {} ({})", plural(n as f64, "face", "faces"), s.name, s.id)).collect();
    if !lost.is_empty() {
        return Err(SohError::new(format!("{} would lose their strip, which {} no longer has. Say in into which strip they go to, by the strips' ids, like {{ \"strip-2\": \"strip-1\" }}. Nothing was changed.", lost.join(" and "), texture.name)));
    }
    Ok(Relaid { changes, between })
}

/// The design with `changes` written, and the list with the UV pins of those faces taken along.
pub fn written(d: &Arc<Design>, entry: &Arc<SurfaceEntry>, changes: &[WriteFacesChange]) -> Result<(Arc<Design>, Arc<SurfaceEntry>), SohError> {
    let laid: Vec<LaidFace> = if entry.uv_pins.as_ref().is_some_and(|p| !p.is_empty()) {
        changes.iter().filter_map(|c| Some(LaidFace { at: c.at.clone(), uvs: c.uvs.clone()? })).collect()
    } else {
        vec![]
    };
    Ok((write_shown(d, changes)?, moved_pins(entry, &laid, d, UvLayer::Base)))
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::companion::surface_sheets::StripKind;

    /// Strips of these heights, each with holes every so many feet, or none; ids strip-1 on.
    pub fn recipe(strips: &[(f64, Option<f64>)], width_ft: OrAuto) -> TrimRecipe {
        let one = |(i, (height_ft, every)): (usize, &(f64, Option<f64>))| TrimStrip {
            id: Text::from(format!("strip-{}", i + 1)), name: Text::from(format!("Strip {}", i + 1)), kind: StripKind::Band, height_ft: *height_ft, color: LayerColor::Rgba([100, 100, 100, 255]),
            picture: None, lines: vec![], pattern: every.map(|spacing_ft| TrimPattern { kind: PatternKind::Holes, spacing_ft, size_ft: 0.1, at: 0.5, tone: -1.0 }),
        };
        TrimRecipe { strips: strips.iter().enumerate().map(one).collect(), density: OrAuto::Auto, width_ft, px_per_ft: 32.0 }
    }

    fn rows(l: &TrimLayout) -> Vec<(u16, u16, f64)> {
        l.rows.values().map(|r| (r.y, r.h, r.repeat_ft)).collect()
    }

    /// The four worked by hand in SHEETS.md.
    #[test]
    fn strips_lie_where_they_were_worked_out_by_hand() {
        let l = trim_layout(&recipe(&[(1.0, None), (0.5, None), (2.0, None), (0.25, None), (0.1, None)], OrAuto::Auto), 32.0).unwrap();
        assert_eq!((l.size, rows(&l)), ([8, 208], vec![(8, 32, 1.0), (56, 16, 0.5), (88, 64, 2.0), (168, 8, 0.25), (192, 8, 0.1)]));
        let l = trim_layout(&recipe(&[(1.0, Some(0.25)), (1.0, Some(0.4))], OrAuto::Auto), 32.0).unwrap();
        assert_eq!((l.size[0], l.rows.values().map(|r| r.repeat_ft).collect::<Vec<_>>()), (16, vec![0.5, 0.4]));
        let many = recipe(&[(3.0, None); 22], OrAuto::Auto);
        let l = trim_layout(&many, 32.0).unwrap();
        assert!(l.size[1] == 1936 && rows(&l)[0].1 == 72 && l.px_per_ft < 72.5 / 3.0 && l.px_per_ft > 24.16 && l.notes.len() == 1);
        // As it was laid last, it is laid again.
        assert_eq!(trim_layout(&many, l.px_per_ft).unwrap().rows, l.rows);
        let l = trim_layout(&recipe(&[(1.0, Some(0.3)), (1.0, None)], OrAuto::Is(4.0)), 32.0).unwrap();
        assert!(l.size[0] == 128 && (rows(&l)[0].2 - 3.9).abs() < 1e-9 && rows(&l)[1].2 == 4.0);
        assert!(trim_trouble(&recipe(&[], OrAuto::Auto)).is_some() && trim_trouble(&recipe(&[(0.1, None); 86], OrAuto::Auto)).is_some());
    }

    #[test]
    fn a_strip_is_drawn_with_its_own_edge_round_and_repeating() {
        let mut r = recipe(&[(1.0, Some(0.5)), (0.25, None)], OrAuto::Auto);
        r.strips[1].color = LayerColor::Rgba([200, 0, 0, 255]);
        r.strips[1].lines = vec![TrimLine { at: 0.0, width_ft: 0.03, kind: LineKind::Highlight, tone: 1.0 }];
        let img = draw_strips(&Arc::new(SurfaceEntry::default()), [16, 72], &r).unwrap();
        assert_eq!([img.width, img.height], [16, 72]);
        // The hole's middle, and the strip beside it.
        assert_eq!((img.get(7.0, 23.0)[0], img.get(0.0, 23.0)[0]), (0, 100));
        // The second strip's rows are 56 to 63: its line at its bottom goes on in the edge below, its color in the one above.
        assert_eq!([48, 62, 63, 71].map(|y| img.get(0.0, f64::from(y))), [[200, 0, 0, 255], [200, 0, 0, 255], [255; 4], [255; 4]]);
    }

    #[test]
    fn a_face_goes_with_its_strip_and_one_over_two_keeps_its_size() {
        let (from, mut to) = (recipe(&[(1.0, Some(0.5)), (1.0, None)], OrAuto::Auto), recipe(&[(1.0, Some(0.5)), (1.0, None)], OrAuto::Is(4.0)));
        to.strips.swap(0, 1);
        to.strips[1].height_ft = 2.0;
        let (a, b) = (trim_layout(&from, 32.0).unwrap(), trim_layout(&to, 32.0).unwrap());
        let ways = ways(&from, &Rec::new(), &a, &b);
        let (id, w) = (&from.strips[0].id, ways[0].as_ref().unwrap());
        let (old, new) = (a.rows.get(id).unwrap().v(a.size[1]), b.rows.get(id).unwrap().v(b.size[1]));
        // Upside down, one sheet up, and past U 1.
        let uvs = [[0.0, old[1] + 1.0], [3.0, old[0] + 1.0]];
        let on = strip_of_uvs(uvs.iter(), &from, &a).unwrap();
        assert_eq!(on, OnStrip { strip: 0, whole: true, up: 1.0 });
        let moved = uvs.map(|p| w.uv(&p, on.up, on.whole));
        // 0.5 ft a sheet before, 4 ft now.
        assert!((moved[1][0] - 3.0 * 0.5 / 4.0).abs() < 1e-12 && (moved[0][1] - new[1] - 1.0).abs() < 1e-12 && (moved[1][1] - new[0] - 1.0).abs() < 1e-12);
        let over = [[0.0, 0.2], [0.0, 0.9]];
        let on = strip_of_uvs(over.iter(), &from, &a).unwrap();
        assert!(!on.whole);
        let w = ways[on.strip].as_ref().unwrap();
        let tall = |p: [Vec2; 2], h: u16| (p[1][1] - p[0][1]) * f64::from(h);
        assert!((tall(over.map(|p| w.uv(&p, on.up, false)), b.size[1]) - tall(over, a.size[1])).abs() < 1e-9);
    }
}
