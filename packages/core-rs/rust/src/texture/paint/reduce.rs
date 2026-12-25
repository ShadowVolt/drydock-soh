// SPDX-License-Identifier: MIT
//! What a stack's picture becomes at its sheet's depth (texture/paint/reduce.ts): the one rule for every edit that stores a
//! texture painted in layers (a commit, Pack, Merge, Put on slot, a re-lay). The promise it keeps: a texel whose color didn't
//! change stores the same color, and no paint is lost, unless a note says so. In this order:
//!   1. every color fits beside what must stay: stored exactly (1 bit when that is two colors);
//!   2. else the colors the sheet still uses stay, and the free places go to the new colors furthest from them, so the worst
//!      error is as small as they can make it;
//!   3. only when that shows and reducing the whole sheet again is clearly better does the sheet get a new palette.
//!
//! So a sheet that came out of here with a place left in its palette holds its layers' colors exactly (but for texels that
//! show a picture an import reduced: `kept_texels`). A reduction always ends by giving each texel the nearest color of the
//! palette, so doing it again changes nothing.
//!
//! The original tells pictures apart as objects; here one is the same when its pixels are.

use crate::checks::memory::png_q_image_depth;
use crate::companion::surface_paint::{pixels_at, stack_of};
use crate::companion::{Depth as CompanionDepth, Raster, SurfaceEntry, SurfaceTexture};
use crate::format::errors::SohError;
use crate::format::header::Slot;
use crate::js::jsnum::js_max;
use crate::planned::Makers;
use crate::texture::image::{color_histogram_of, thousands, Image};
use crate::texture::paint::raster::{image_of, tiles_of};
use crate::texture::preview::{gradient_mask, ordered_offset, reduce_colors, stored_image, GRADIENT_WEIGHT, SHOWN_ALPHA, VISIBLE_OFF, VISIBLE_SCORE, VISIBLE_SHARE};
use crate::texture::surface_state::{gutter_box, has_image, piece_of};
use std::collections::HashSet;
use std::sync::{Arc, Mutex, OnceLock, PoisonError, Weak};

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// How far a reduced picture is from the layers' own.
#[derive(Clone)]
pub struct Shown {
    /// The visible-error rule's answer (preview.rs visible_error) for the whole picture.
    pub visible: bool,
    /// The same rule taken tile by tile: how many times its limit each tile is at, 1 being the limit. Over a whole sheet the rule would pass a small stroke lost altogether, as it is a small share of it.
    pub tiles: Vec<f64>,
    /// The worst and mean channel error over the texels that show, in either picture.
    pub worst: f64,
    pub mean: f64,
}

pub type Depth = CompanionDepth;

/// What to say of a stack's picture as an edit stored it.
#[derive(Clone)]
pub struct Stored {
    /// What the user should know: colors that moved, paint that isn't stored as it is.
    pub notes: Vec<String>,
    /// Whether sharing a sheet's palette with other pieces changed it by more than NOTED_OFF, or a note says it isn't its layers' picture.
    pub shows: bool,
}

/// The layers' picture as it is to be stored (reduce_stack).
pub struct StackSheet<'a> {
    pub img: Image,
    /// The depth asked for or set, and the one `img` is stored at.
    pub depth: CompanionDepth,
    pub stored_at: Box<dyn Fn(&Image) -> f64 + 'a>,
    /// The sheet as it was, or None when there was none to go by.
    pub held: Option<Held>,
    /// The picture on the palette the sheet has, when `img` has a new one: what stands in where that can't be used.
    pub kept: Option<Image>,
    /// How far a picture of the sheet is from the layers'.
    pub error: Box<dyn Fn(&Image) -> Shown + 'a>,
    /// What to say when the sheet comes out as `img`: this one, or it reduced once more with the pieces it shares a sheet with.
    pub stored: Box<dyn Fn(&Image) -> Stored + 'a>,
}

/// What a texture's sheet holds now.
#[derive(Clone)]
pub struct Held {
    /// The texture's picture there.
    pub img: Image,
    /// Every color of it, and the colors the rest of a shared sheet holds (its other pieces and their gutters), ascending.
    pub colors: Vec<u32>,
    pub others: Vec<u32>,
    /// 1, 8 or 32.
    pub depth: f64,
}

#[derive(Clone, Default)]
pub struct ReduceStackO {
    pub depth: Option<CompanionDepth>,
    pub dither: Option<bool>,
    pub prior: Option<Image>,
    pub fresh: Option<bool>,
}

/// The most colors one palette PNG holds.
const PALETTE_COLORS: usize = 256;
/// How far off its layers, on any channel of 255, a painted texel may be stored before a note says so: the look gate's 4.
const NOTED_OFF: u8 = 4;

type Px = [u8; 4];

fn texels(img: &Image) -> &[Px] {
    img.data.as_chunks::<4>().0
}

fn key(p: &Px) -> u32 {
    u32::from_be_bytes(*p)
}

fn shows(p: &Px) -> bool {
    f64::from(p[3]) > SHOWN_ALPHA
}

fn is_same(a: &Image, b: &Image) -> bool {
    a.width == b.width && a.height == b.height && a.data == b.data
}

/// Whether two pictures have one size and the same pixels.
pub fn same_image(a: &Image, b: &Image) -> Result<bool, SohError> {
    Ok(is_same(a, b))
}

/// The largest difference of any channel between two texels; 0 when both are clear, whatever color they hold.
fn texel_off(a: &Px, b: &Px) -> u8 {
    if a[3] == 0 && b[3] == 0 {
        return 0;
    }
    a.iter().zip(b).fold(0, |m, (a, b)| m.max(a.abs_diff(*b)))
}

/// The largest texel_off of two pictures of one size.
fn worst_off(a: &Image, b: &Image) -> u8 {
    texels(a).iter().zip(texels(b)).fold(0, |m, (a, b)| m.max(texel_off(a, b)))
}

/// Whether a picture holds at most two colors, without counting them all.
pub fn is_two_colors(img: &Image) -> bool {
    let mut all = texels(img).iter();
    let Some(a) = all.next() else { return true };
    let mut b = a;
    for k in all {
        if k == a || k == b {
            continue;
        }
        if b != a {
            return false;
        }
        b = k;
    }
    true
}

// ------------------------------------------------------------------ the nearest color of a palette

/// A palette to match colors to: each color once, as its RGBA key, with the matches made so far in an open table.
struct Nearest {
    colors: Vec<u32>,
    rgba: Vec<[f64; 4]>,
    keys: Vec<u32>,
    /// 0: an empty place; else the palette's place + 2, or 1 for a color nothing matches.
    at: Vec<u16>,
    held: usize,
}

const FIRST_TABLE: usize = 1 << 12;

/// Where a color's search in a table of `n` places begins.
fn table_place(k: u32, n: usize) -> usize {
    ((k ^ (k >> 15)).wrapping_mul(0x9e37_79b1) >> 8) as usize & (n - 1)
}

impl Nearest {
    fn new(colors: Vec<u32>) -> Nearest {
        let rgba = colors.iter().map(|k| k.to_be_bytes().map(f64::from)).collect();
        Nearest { colors, rgba, keys: vec![0; FIRST_TABLE], at: vec![0; FIRST_TABLE], held: 0 }
    }

    /// The place of the color nearest (r, g, b, a) by squared difference over the four channels. A clear texel only matches a clear color, and the other way round.
    fn find(&self, [r, g, b, a]: [f64; 4]) -> Option<usize> {
        let (mut best, mut bd) = (None, f64::INFINITY);
        for (i, q) in self.rgba.iter().enumerate() {
            if (q[3] == 0.0) != (a == 0.0) {
                continue;
            }
            let [dr, dg, db, da] = [q[0] - r, q[1] - g, q[2] - b, q[3] - a];
            let d = dr * dr + dg * dg + db * db + da * da;
            if d < bd {
                bd = d;
                best = Some(i);
            }
        }
        best
    }

    /// find for a color's key, worked out once a color.
    fn of(&mut self, k: u32) -> Option<usize> {
        let n = self.keys.len();
        let mut p = table_place(k, n);
        while self.at[p] != 0 {
            if self.keys[p] == k {
                return (self.at[p] as usize).checked_sub(2);
            }
            p = (p + 1) & (n - 1);
        }
        let i = self.find(k.to_be_bytes().map(f64::from));
        self.keys[p] = k;
        self.at[p] = i.map_or(1, |i| i as u16 + 2);
        self.held += 1;
        if self.held * 2 >= n {
            self.grow();
        }
        i
    }

    /// The place of color `k` itself.
    fn exactly(&mut self, k: u32) -> Option<usize> {
        self.of(k).filter(|i| self.colors[*i] == k)
    }

    fn grow(&mut self) {
        let n = self.keys.len() * 4;
        let keys = std::mem::replace(&mut self.keys, vec![0; n]);
        let at = std::mem::replace(&mut self.at, vec![0; n]);
        for (k, a) in keys.into_iter().zip(at).filter(|(_, a)| *a != 0) {
            let mut p = table_place(k, n);
            while self.at[p] != 0 {
                p = (p + 1) & (n - 1);
            }
            self.keys[p] = k;
            self.at[p] = a;
        }
    }

    /// The colors asked for so far, ascending.
    fn asked(&self) -> Vec<u32> {
        let mut out: Vec<u32> = self.keys.iter().zip(&self.at).filter(|(_, a)| **a != 0).map(|(k, _)| *k).collect();
        out.sort_unstable();
        out
    }

    /// The place of the color nearest texel `p` once the ordered dither has moved it by `off`.
    fn dithered(&self, p: &Px, off: f64) -> Option<usize> {
        let [r, g, b, a] = p.map(f64::from);
        self.find([r + off, g + off, b + off, a])
    }
}

/// How far the ordered dither moves texel `p` of a picture `w` wide.
fn offset_at(p: usize, w: usize) -> f64 {
    ordered_offset((p % w) as u32, (p / w) as u32)
}

/// The squared difference of color `k` from texel `p` moved by `off` on its color channels; Infinity between a clear one and a shown one.
fn far_from(p: &Px, k: u32, off: f64) -> f64 {
    let (p, k) = (p.map(f64::from), k.to_be_bytes().map(f64::from));
    if (p[3] == 0.0) != (k[3] == 0.0) {
        return f64::INFINITY;
    }
    let [r, g, b, a] = [p[0] + off - k[0], p[1] + off - k[1], p[2] + off - k[2], p[3] - k[3]];
    r * r + g * g + b * b + a * a
}

/// Whether color `s` is as near as any of `near`'s to texel `p` of `src`, as it is or (with `dither`) once the ordered dither has moved it: what storing the texel on that palette can give, whichever of two equals it took.
fn as_near(near: &mut Nearest, src: &[Px], p: usize, w: usize, s: u32, dither: bool) -> bool {
    let px = &src[p];
    let Some(m) = near.of(key(px)) else { return false };
    let m = near.colors[m];
    if m == s || far_from(px, s, 0.0) <= far_from(px, m, 0.0) {
        return true;
    }
    if !dither || px[3] == 0 {
        return false;
    }
    let off = offset_at(p, w);
    near.dithered(px, off).is_some_and(|i| far_from(px, s, off) <= far_from(px, near.colors[i], off))
}

/// Above this many new colors, one of each small box of colors stands for the rest when places are given out.
const MANY_COLORS: usize = 1 << 16;

/// Up to `places` of `colors` (ascending keys) to add to `base`: each time the one furthest from every color there is by now,
/// so the largest error left is about as small as that many places can make it (the farthest-first choice of k-center).
/// Colors already in `base` are never taken.
fn furthest(colors: &[u32], base: &[u32], places: usize) -> Vec<u32> {
    if places == 0 || colors.is_empty() {
        return vec![];
    }
    let mut boxes = vec![];
    if colors.len() > MANY_COLORS {
        let mut seen = vec![false; 1 << 19];
        for k in colors {
            let at = ((k >> 27) << 14 | (k >> 19 & 31) << 9 | (k >> 11 & 31) << 4 | (k >> 4 & 15)) as usize;
            if !std::mem::replace(&mut seen[at], true) {
                boxes.push(*k);
            }
        }
    }
    let from = if !boxes.is_empty() && boxes.len() >= places * 4 { &boxes[..] } else { colors };
    let channels = |k: u32| k.to_be_bytes().map(i32::from);
    let of: Vec<[i32; 4]> = from.iter().map(|k| channels(*k)).collect();
    let mut far = vec![i32::MAX; from.len()];
    let toward = |far: &mut [i32], k: u32| {
        let [r, g, b, a] = channels(k);
        for (f, q) in far.iter_mut().zip(&of) {
            // A clear color stands for no shown one, nor a shown one for it.
            if (q[3] == 0) != (a == 0) {
                continue;
            }
            let [dr, dg, db, da] = [q[0] - r, q[1] - g, q[2] - b, q[3] - a];
            *f = (*f).min(dr * dr + dg * dg + db * db + da * da);
        }
    };
    base.iter().for_each(|k| toward(&mut far, *k));
    let mut out = vec![];
    while out.len() < places {
        let (mut best, mut bd) = (None, 0);
        for (i, f) in far.iter().enumerate() {
            if *f > bd {
                bd = *f;
                best = Some(i);
            }
        }
        let Some(i) = best else { break };
        out.push(from[i]);
        toward(&mut far, from[i]);
    }
    out
}

/// How `mapped` treats some of its texels.
#[derive(Clone, Copy, Default)]
struct Mapping<'a> {
    /// The texels of smooth gradients, which the ordered dither moves.
    grad: Option<&'a [u8]>,
    /// The texels that come from `kept` as they are.
    keep: Option<&'a [u8]>,
    kept: Option<&'a Image>,
    /// What the sheet holds, whose colors stay where they are as near as any.
    stored: Option<&'a Image>,
}

/// `flat` with every texel the nearest of `near`'s colors; those `keep` marks come from `kept` as they are, and one whose
/// color in `stored` is as near as any keeps it. With `grad`, a texel it marks whose color the palette doesn't hold is moved by
/// the ordered dither first; one stored as either gives stays so, as paint beside it can change which it is. None when a texel
/// matches none (a clear one on a palette with no clear color).
fn mapped(flat: &Image, near: &mut Nearest, o: Mapping) -> Result<Option<Image>, SohError> {
    let mut out = Image::new(f64::from(flat.width), f64::from(flat.height), None)?;
    let (src, w) = (texels(flat), flat.width as usize);
    let (was, kept) = (o.stored.map(texels), o.kept.map(texels));
    for (p, to) in out.data.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        if let (Some(keep), Some(kept)) = (o.keep, kept) {
            if keep[p] != 0 {
                *to = kept[p];
                continue;
            }
        }
        let k = key(&src[p]);
        let Some(mut m) = near.of(k) else { return Ok(None) };
        if near.colors[m] != k {
            let stays = was.and_then(|was| near.exactly(key(&was[p]))).filter(|i| {
                let s = near.colors[*i];
                as_near(near, src, p, w, s, o.grad.is_some())
            });
            if let Some(i) = stays {
                m = i;
            } else if o.grad.is_some_and(|g| g[p] != 0) && src[p][3] != 0 {
                m = near.dithered(&src[p], offset_at(p, w)).unwrap_or(m);
            }
        }
        *to = near.colors[m].to_be_bytes();
    }
    Ok(Some(out))
}

/// `flat` on `base` and the colors of `fresh` furthest from it, `most` between them (`others`: the colors a shared sheet holds
/// besides, which take places of its 256 too). A color of `base` that no texel comes out in gives its place to another, until
/// every place is in use or every color is held: so a picture with a place left is exact.
fn on_places(flat: &Image, base: &[u32], fresh: &[u32], most: usize, others: &[u32], o: Mapping) -> Result<Option<Image>, SohError> {
    // A piece held to two colors matches only its own; else any color of the sheet will do.
    let any_color = most == PALETTE_COLORS;
    let mut mine = base.to_vec();
    loop {
        let mut sheet = mine.clone();
        let has: HashSet<u32> = mine.iter().copied().collect();
        sheet.extend(others.iter().filter(|k| !has.contains(k)));
        let on_sheet = sheet.len();
        let from = if any_color { sheet } else { mine.clone() };
        let more = furthest(fresh, &from, most.saturating_sub(from.len()).min(PALETTE_COLORS.saturating_sub(on_sheet)));
        let all: Vec<u32> = from.iter().chain(&more).copied().collect();
        let taken: HashSet<u32> = all.iter().copied().collect();
        let Some(out) = mapped(flat, &mut Nearest::new(all), o)? else { return Ok(None) };
        let used = color_histogram_of(&[&out]).keys;
        let left: Vec<u32> = mine.iter().chain(&more).filter(|k| used.binary_search(k).is_ok()).copied().collect();
        if left.len() == mine.len() + more.len() || fresh.iter().all(|k| taken.contains(k)) {
            return Ok(Some(out));
        }
        mine = left;
    }
}

// ------------------------------------------------------------------ whether a reduction shows

/// How `after` shows its change from `before`, whose smooth gradients `grad` marks (gradient_mask).
fn shown_between(before: &Image, grad: &[u8], after: &Image) -> Shown {
    const SIDE: usize = 64;
    let (w, h, a, b) = (before.width as usize, before.height as usize, texels(before), texels(after));
    let [tw, th] = tiles_of(before.width, before.height).map(|n| n as usize);
    let mut tiles = vec![0.0; tw * th];
    let (mut sum, mut weight, mut shown, mut off, mut plain, mut worst) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    for (t, tile) in tiles.iter_mut().enumerate() {
        let (x0, y0) = (t % tw * SIDE, t / tw * SIDE);
        let (mut s, mut n, mut c, mut o) = (0.0, 0.0, 0.0, 0.0);
        for y in y0..h.min(y0 + SIDE) {
            for x in x0..w.min(x0 + SIDE) {
                let p = y * w + x;
                let g = if grad[p] != 0 { GRADIENT_WEIGHT } else { 1.0 };
                // A picture of another size has no texel here: the sums are no number then, as in the original.
                let Some(q) = b.get(p) else {
                    (s, plain) = (f64::NAN, f64::NAN);
                    n += g;
                    c += 1.0;
                    continue;
                };
                if !shows(&a[p]) && !shows(q) {
                    continue;
                }
                c += 1.0;
                let d = [0, 1, 2, 3].map(|k| a[p][k].abs_diff(q[k]));
                let e: f64 = d.iter().map(|d| f64::from(*d)).sum();
                let most = f64::from(d.into_iter().fold(0, u8::max));
                s += (e / 4.0) * g;
                n += g;
                plain += e;
                if most > VISIBLE_OFF {
                    o += 1.0;
                }
                if most > worst {
                    worst = most;
                }
            }
        }
        if c > 0.0 {
            *tile = js_max(s / n / VISIBLE_SCORE, o / c / VISIBLE_SHARE);
        }
        sum += s;
        weight += n;
        shown += c;
        off += o;
    }
    let visible = (weight > 0.0 && sum / weight > VISIBLE_SCORE) || (shown > 0.0 && off / shown > VISIBLE_SHARE);
    Shown { visible, tiles, worst, mean: if shown > 0.0 { plain / shown / 4.0 } else { 0.0 } }
}

// ------------------------------------------------------------------ what the sheet holds now

/// Texture `t`'s sheet as it is stored, or None when it has no slot, or its slot holds no image.
fn held_sheet(entry: &Arc<SurfaceEntry>, t: &SurfaceTexture, palette: &[Slot]) -> Result<Option<Held>, SohError> {
    let Some(place) = &t.place else { return Ok(None) };
    let Some(png) = palette.get(usize::from(place.slot)).filter(|s| has_image(s)).and_then(|s| s.image.as_ref()).map(|i| &i.png.bytes) else { return Ok(None) };
    let whole = Image::from_png(png)?;
    let img = piece_of(&whole, place.rect.map(|r| r.map(f64::from)).as_ref())?;
    let mut others = vec![];
    if let Some([x0, y0, x1, y1]) = gutter_box(entry, t) {
        // Its own box is drawn anew with its gutters (slots.rs redraw_texture), so only what lies off it counts.
        for (yy, row) in texels(&whole).chunks_exact(whole.width as usize).enumerate() {
            let yy = yy as f64;
            let inside = yy >= y0 && yy < y1;
            for (xx, p) in row.iter().enumerate() {
                let (xx, k) = (xx as f64, key(p));
                if !(inside && xx >= x0 && xx < x1) && others.last() != Some(&k) {
                    others.push(k);
                }
            }
        }
        others.sort_unstable();
        others.dedup();
    }
    let q = png_q_image_depth(png);
    let colors = color_histogram_of(&[&img]).keys;
    Ok(Some(Held { img, colors, others, depth: if q == 1.0 || q == 8.0 { q } else { 32.0 } }))
}

/// A bottom layer reduced alone.
struct Bottom {
    of: Weak<Raster>,
    depth: Depth,
    dither: bool,
    img: Arc<Image>,
}

/// The last bottom layer reduced alone (see `kept_texels`), so a run of commits reduces it once.
static BOTTOM_HELD: Mutex<Option<Bottom>> = Mutex::new(None);

fn bottom_alone(of: &Arc<Raster>, bottom: &Image, depth: Depth, dither: bool) -> Result<Arc<Image>, SohError> {
    let lock = || BOTTOM_HELD.lock().unwrap_or_else(PoisonError::into_inner);
    let this = Arc::downgrade(of);
    if let Some(b) = lock().as_ref().filter(|b| b.of.ptr_eq(&this) && b.depth == depth && b.dither == dither) {
        return Ok(b.img.clone());
    }
    // stored_image, not the rule here: it is what an import of that picture did.
    let img = Arc::new(stored_image(bottom, depth, dither)?);
    *lock() = Some(Bottom { of: this, depth, dither, img: img.clone() });
    Ok(img)
}

/// The texels a test holds for, a byte each, or None for none.
fn marks(n: usize, test: impl Fn(usize) -> bool) -> Option<Vec<u8>> {
    let first = (0..n).find(|p| test(*p))?;
    let mut out = vec![0; n];
    for (p, o) in out.iter_mut().enumerate().skip(first) {
        *o = u8::from(test(p));
    }
    Some(out)
}

/// The texels whose stored color stands whatever the palette's nearest is, a byte each, or None for none: the layers show
/// there what the stored sheet was made from. `prior` is that picture when the caller has it. Else it is the bottom layer: a
/// stack begins on the sheet it found, which A's reduction mapped box by box, not to the nearest color, so a texel that shows
/// the bottom layer alone and is stored as reducing that layer alone gives was never painted.
fn kept_texels(flat: &Image, stored: &Image, prior: Option<&Image>, bottom: Option<&Arc<Raster>>, t: &SurfaceTexture) -> Result<Option<Vec<u8>>, SohError> {
    let of = |x: &Image| x.width == flat.width && x.height == flat.height;
    if !of(stored) {
        return Ok(None);
    }
    let (f, s) = (texels(flat), texels(stored));
    if let Some(prior) = prior {
        let was = texels(prior);
        return Ok(if of(prior) { marks(f.len(), |i| f[i] == was[i]) } else { None });
    }
    let Some(raster) = bottom.filter(|b| b.w == flat.width && b.h == flat.height) else { return Ok(None) };
    let picture = image_of(raster)?;
    let b = texels(&picture);
    if !(0..f.len()).any(|i| f[i] == b[i] && f[i] != s[i]) {
        return Ok(None);
    }
    let alone = bottom_alone(raster, &picture, t.depth, t.dither)?;
    let alone = texels(&alone);
    Ok(marks(f.len(), |i| f[i] == b[i] && s[i] == alone[i]))
}

// ------------------------------------------------------------------ the rule

/// The distinct colors of `flat`, those of `stored` at the texels `keep` marks, or None when there are more than `most`.
fn colors_up_to(most: usize, flat: &Image, keep: Option<&[u8]>, stored: Option<&Image>) -> Option<HashSet<u32>> {
    let mut out = HashSet::new();
    let mut last = None;
    let stored = stored.map(texels);
    for (p, px) in texels(flat).iter().enumerate() {
        let k = key(match (keep, stored) {
            (Some(keep), Some(stored)) if keep[p] != 0 => &stored[p],
            _ => px,
        });
        if last == Some(k) {
            continue;
        }
        last = Some(k);
        if out.len() < most {
            out.insert(k);
        } else if !out.contains(&k) {
            return None;
        }
    }
    Some(out)
}

/// How many colors two sets hold between them.
fn together(a: &HashSet<u32>, b: &[u32]) -> usize {
    a.len() + b.iter().filter(|k| !a.contains(k)).count()
}

/// What a reduction starts from.
struct Start {
    name: String,
    flat: Image,
    grad: OnceLock<Vec<u8>>,
    depth: Depth,
    /// Whether the caller asked for a depth of its own.
    asked: bool,
    /// The texture's own dither.
    dither: bool,
    held: Option<Held>,
    /// Whether what the sheet holds is an earlier picture of this texture, at its size.
    earlier: bool,
    keep: Option<Vec<u8>>,
    bottom: Option<Arc<Raster>>,
}

/// What it came to.
struct Reduced {
    img: Arc<Image>,
    /// The picture on the sheet's own palette, when `img` has another.
    kept: Option<Arc<Image>>,
    /// Whether the sheet's palette was given up for a new one.
    afresh: bool,
    /// The errors worked out on the way.
    errors: Vec<(Arc<Image>, Shown)>,
}

/// All that a reduction's questions are answered from (StackSheet's `stored_at`, `error` and `stored`).
struct Reduction {
    of: Start,
    to: Reduced,
}

impl Reduced {
    fn exact(img: Image) -> Reduced {
        Reduced { img: Arc::new(img), kept: None, afresh: false, errors: vec![] }
    }
}

impl Start {
    fn stored_img(&self) -> Option<&Image> {
        self.held.as_ref().filter(|_| self.earlier).map(|h| &h.img)
    }

    fn grad(&self) -> &[u8] {
        // The mask is refused to no picture.
        self.grad.get_or_init(|| gradient_mask(&self.flat).unwrap_or_default())
    }

    fn stored_at(&self, img: &Image) -> f64 {
        match self.depth {
            Depth::Auto if is_two_colors(img) => 1.0,
            Depth::Auto | Depth::Eight => 8.0,
            Depth::One => 1.0,
            Depth::ThirtyTwo => 32.0,
        }
    }

    fn error(&self, img: &Image) -> Shown {
        if is_same(img, &self.flat) { Shown { visible: false, tiles: vec![], worst: 0.0, mean: 0.0 } } else { shown_between(&self.flat, self.grad(), img) }
    }
}

impl Reduction {
    fn error(&self, img: &Image) -> Shown {
        let known = self.to.errors.iter().find(|(x, _)| is_same(x, img));
        known.map_or_else(|| self.of.error(img), |(_, e)| e.clone())
    }

    fn stored(&self, out: &Image) -> Stored {
        let moved = self.moved_note(out);
        // A picture kept in full color may still have been reduced, to share an indexed sheet.
        let off = off_note(&self.of.name, &self.of.flat, out, self.of.keep.as_deref(), self.error(out).visible);
        let img = &self.to.img;
        let shows = off.is_some() || (out.data.len() == img.data.len() && worst_off(img, out) > NOTED_OFF);
        Stored { notes: moved.into_iter().chain(off).collect(), shows }
    }

    /// The note for texels whose stored color moved though nobody painted them. Sure: those known to show what they did
    /// (`keep`), and those stored exactly in the color they still have. One stored off its color was painted, or was stored so
    /// before: by a reduction of the picture at the bottom (a color near the bottom layer's own there), or for want of places,
    /// and then the sheet's palette was full, its other pieces' colors counted. Painted or not can't be told apart, so the note
    /// says only what is true of both. How far a color moved isn't said: only the sure ones could be measured, and another may
    /// have moved further.
    fn moved_note(&self, out: &Image) -> Option<String> {
        let of = &self.of;
        let (held, stored) = (of.held.as_ref()?, of.stored_img()?);
        let other_depth = of.asked && of.stored_at(out) != held.depth;
        if of.depth == Depth::ThirtyTwo || held.depth == 32.0 || other_depth || out.data.len() != of.flat.data.len() {
            return None;
        }
        let own = if of.depth == Depth::One { 2 } else { PALETTE_COLORS };
        let room_before = together(&held.colors.iter().copied().collect(), &held.others) < own;
        let afresh = self.to.afresh && !self.to.kept.as_ref().is_some_and(|k| is_same(k, out));
        let [f, s, x] = [&of.flat, stored, out].map(texels);
        let bottom = of.bottom.as_ref().filter(|b| b.w == of.flat.width && b.h == of.flat.height).and_then(|b| image_of(b).ok());
        let bottom = bottom.as_ref().map(texels);
        let (mut sure, mut perhaps, mut unsure) = (false, false, vec![]);
        for p in 0..f.len() {
            let moved = texel_off(&s[p], &x[p]) > 0;
            if of.keep.as_ref().is_some_and(|k| k[p] != 0) || f[p] == s[p] {
                sure = moved;
                if sure {
                    break;
                }
                continue;
            }
            if !moved || perhaps {
                continue;
            }
            if bottom.is_some_and(|b| f[p] == b[p]) && f64::from(texel_off(&f[p], &s[p])) <= VISIBLE_OFF {
                perhaps = true;
            } else if !room_before {
                unsure.push(p);
            }
        }
        let own = owned_by(&of.name);
        if sure && afresh {
            return Some(format!("{own} palette couldn't hold the change without it showing, so the whole sheet got a new one, and some colors shifted where nothing was painted."));
        }
        if sure {
            return Some(format!("Some of {own} colors shifted where nothing was painted, to share one palette with the other pieces of its sheet."));
        }
        if !perhaps && !unsure.is_empty() {
            let near = &mut Nearest::new(held.colors.clone());
            let w = of.flat.width as usize;
            perhaps = unsure.iter().any(|p| as_near(near, f, *p, w, key(&s[*p]), of.dither));
        }
        perhaps.then(|| format!("Where {own} sheet held only a near match of its layers' colors, that match may have changed."))
    }
}

/// `flat`, the layers of texture `t` drawn to one picture, reduced for its sheet by the rule at the head of this file.
/// `palette` is the design's, where its sheet is now. `depth` and `dither` stand in for the texture's own settings: 'auto'
/// stores at most two colors at 1 bit, else up to 256, and leaves a sheet stored in full color so. `prior`: the picture the
/// sheet was drawn from, when known. `fresh`: what the slot holds is no earlier picture of this texture.
pub fn reduce_stack(entry: &Arc<SurfaceEntry>, t: &SurfaceTexture, palette: &[Slot], flat: &Image, o: &ReduceStackO) -> Result<StackSheet<'static>, SohError> {
    let held = held_sheet(entry, t, palette)?;
    let fresh = o.fresh == Some(true);
    let dither = o.dither.unwrap_or(t.dither);
    let full = t.depth == Depth::Auto && !fresh && held.as_ref().is_some_and(|h| h.depth == 32.0);
    let depth = o.depth.unwrap_or(if full { Depth::ThirtyTwo } else { t.depth });
    let own = if depth == Depth::One { 2 } else { PALETTE_COLORS };
    let earlier = !fresh && held.as_ref().is_some_and(|h| h.img.width == flat.width && h.img.height == flat.height);
    let bottom = stack_of(entry, t).and_then(|s| pixels_at(entry, s.layers.first()?.file.as_ref()?));
    let mut of = Start {
        name: t.name.to_string(),
        flat: flat.clone(),
        grad: OnceLock::new(),
        depth,
        asked: o.depth.is_some(),
        dither: t.dither,
        held,
        earlier,
        keep: None,
        bottom,
    };
    if let Some(stored) = of.stored_img().filter(|_| depth != Depth::ThirtyTwo) {
        of.keep = kept_texels(flat, stored, o.prior.as_ref(), of.bottom.as_ref(), t)?;
    }
    let to = reduced(&of, own, dither, fresh)?;
    let r = Arc::new(Reduction { of, to });
    let (at, error, stored) = (r.clone(), r.clone(), r.clone());
    Ok(StackSheet {
        img: (*r.to.img).clone(),
        depth,
        stored_at: Box::new(move |img| at.of.stored_at(img)),
        held: if fresh { None } else { r.of.held.clone() },
        kept: r.to.kept.as_deref().cloned(),
        error: Box::new(move |img| error.error(img)),
        stored: Box::new(move |img| stored.stored(img)),
    })
}

fn reduced(r: &Start, own: usize, dither: bool, fresh: bool) -> Result<Reduced, SohError> {
    let (flat, stored, keep) = (&r.flat, r.stored_img(), r.keep.as_deref());
    if r.depth == Depth::ThirtyTwo {
        return Ok(Reduced::exact(flat.clone()));
    }
    // The sheet to go by: a full-color one holds any color, and one drawn for something else none that count.
    let held = r.held.as_ref().filter(|h| !fresh && h.depth != 32.0);
    // The colors a sheet shared with other pieces has to hold besides.
    let others: &[u32] = held.map_or(&[], |h| &h.others);
    if colors_up_to(own, flat, keep, stored).is_some_and(|exact| together(&exact, others) <= PALETTE_COLORS) {
        let mut img = flat.clone();
        if let (Some(keep), Some(stored)) = (keep, stored) {
            for ((to, from), _) in img.data.as_chunks_mut::<4>().0.iter_mut().zip(texels(stored)).zip(keep).filter(|(_, k)| **k != 0) {
                *to = *from;
            }
        }
        return Ok(Reduced::exact(img));
    }
    let dithers = dither.then(|| r.grad());
    let mut kept = None;
    if let Some(held) = held.filter(|h| h.colors.len() <= own) {
        let same = stored.filter(|_| dither == r.dither);
        let (colors, asked) = staying(flat, held, keep, stored, dither);
        kept = on_places(flat, &colors, &asked, own, others, Mapping { grad: dithers, keep, stored: same, kept: stored })?.map(Arc::new);
    }
    let was = kept.map(|k| {
        let e = r.error(&k);
        (k, e)
    });
    if let Some((k, e)) = &was {
        if !e.visible && !e.tiles.iter().any(|x| *x > 1.0) {
            return Ok(Reduced { img: k.clone(), kept: None, afresh: false, errors: vec![(k.clone(), e.clone())] });
        }
    }
    let again = Arc::new(afresh_on(flat, own, dithers)?);
    let now = r.error(&again);
    if let Some((k, e)) = was {
        // Afresh only where it helps: a busy sheet's reduction always shows a little, and doing it again wouldn't mend that.
        let better = e.tiles.iter().enumerate().any(|(i, x)| *x > 1.0 && now.tiles.get(i).copied().unwrap_or(0.0) <= x / 2.0) || (e.visible && !now.visible);
        let errors = vec![(k.clone(), e), (again.clone(), now)];
        let (img, kept) = if better { (again, Some(k)) } else { (k, None) };
        return Ok(Reduced { img, afresh: kept.is_some(), kept, errors });
    }
    Ok(Reduced { img: again.clone(), kept: None, afresh: r.held.is_some() && !fresh, errors: vec![(again, now)] })
}

/// The colors of a sheet that texels which may not have been painted are stored in, and every color the layers have now but
/// at the texels `keep` marks.
fn staying(flat: &Image, held: &Held, keep: Option<&[u8]>, stored: Option<&Image>, dither: bool) -> (Vec<u32>, Vec<u32>) {
    let mut near = Nearest::new(held.colors.clone());
    let mut used = vec![stored.is_none(); held.colors.len()];
    let (src, stored, w) = (texels(flat), stored.map(texels), flat.width as usize);
    for (p, px) in src.iter().enumerate() {
        let kept = keep.is_some_and(|k| k[p] != 0);
        if !kept {
            near.of(key(px));
        }
        let Some(stored) = stored else { continue };
        let s = key(&stored[p]);
        let Ok(at) = held.colors.binary_search(&s) else { continue };
        if !used[at] && (kept || as_near(&mut near, src, p, w, s, dither)) {
            used[at] = true;
        }
    }
    (held.colors.iter().zip(used).filter(|(_, u)| *u).map(|(k, _)| *k).collect(), near.asked())
}

/// `flat` on a palette of its own of at most `most` colors: the cut's (reduce_colors), and what places it leaves to the colors
/// furthest off.
fn afresh_on(flat: &Image, most: usize, dithers: Option<&[u8]>) -> Result<Image, SohError> {
    let keys = color_histogram_of(&[flat]).keys;
    if keys.len() <= most {
        return Ok(flat.clone());
    }
    let cut = color_histogram_of(&[&reduce_colors(flat, most as f64, false, None)?]).keys;
    let out = on_places(flat, &cut, &keys, most, &[], Mapping { grad: dithers, ..Mapping::default() })?;
    out.ok_or_else(|| SohError::arg("a reduced picture with no clear color for its clear texels"))
}

// ------------------------------------------------------------------ the notes

/// The note for texels stored further than NOTED_OFF from their layers' color, those known to be as they were aside, and for a
/// reduction that shows.
fn off_note(name: &str, flat: &Image, out: &Image, keep: Option<&[u8]>, visible: bool) -> Option<String> {
    let (mut n, mut worst) = (0usize, 0);
    if out.data.len() == flat.data.len() {
        for (p, (f, x)) in texels(flat).iter().zip(texels(out)).enumerate() {
            if keep.is_some_and(|k| k[p] != 0) || (!shows(f) && !shows(x)) {
                continue;
            }
            let off = texel_off(f, x);
            if off <= NOTED_OFF {
                continue;
            }
            n += 1;
            worst = worst.max(off);
        }
    }
    if n == 0 && !visible {
        return None;
    }
    let full = format!("ull color (depth 32) keeps all {} colors, at four times the memory of an indexed sheet.", thousands(flat.color_count() as f64));
    if n == 0 {
        return Some(format!("The reduction shows on {name}; f{full}"));
    }
    let (count, texel, show) = (thousands(n as f64), if n == 1 { "texel" } else { "texels" }, if n == 1 { "shows" } else { "show" });
    Some(format!("{count} {texel} of {name} {show} another color than its layers do, up to {worst} of 255 off, as its sheet has no room for every color. F{full}"))
}

/// `name` as the owner of what follows in a sentence: "Hull's", and "Hull plates'" for a name ending in s.
pub fn owned_by(name: &str) -> String {
    if name.ends_with(['s', 'S']) { format!("{name}'") } else { format!("{name}'s") }
}
