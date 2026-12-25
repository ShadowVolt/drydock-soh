// SPDX-License-Identifier: MIT
//! Strips proposed for a finished picture: from the UVs of the faces that show it, else from the picture's own rows.

use super::bands::{shown_of, Shown};
use super::face_islands::face_islands;
use super::trim_use::on_ships;
use crate::checks::kept::{Kept, ALWAYS};
use crate::companion::surface::surface_of;
use crate::companion::surface_trim::{TrimBand, TrimBands, TrimBox, MOST_MARKED};
use crate::companion::{Companion, Text};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::parts::{PartId, StateId};
use crate::js::jsnum::{js_max, js_min, js_round};
use crate::planned::Makers;
use crate::rev::Rev;
use crate::texture::image::Image;
use crate::texture::image_size::shown_size;
use crate::texture::pack_islands::tri_area;
use crate::texture::surface_state::{faces_by_slot, picture_of, place_is_stale, FaceAt, SurfaceSources};
use crate::vec3::{cross, length_hypot, sub, Vec2};
use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

named! {
    pub enum ProposedFrom { Faces = "faces", Picture = "picture" }
}

#[derive(Clone, PartialEq, Debug)]
pub struct TrimProposal {
    pub from: ProposedFrom,
    /// Ready for setTrimBands.
    pub bands: TrimBands,
    /// The faces that show the picture, those that the strips were read from, and those left out: over several strips, or repeating it up and down.
    pub faces: usize,
    pub used: usize,
    pub across: usize,
    pub tiled: usize,
}

const WHAT: &str = "can't propose strips";

/// As many found strips make a texture a trim sheet; with fewer it is a picture.
pub(crate) const SHEET_STRIPS: usize = 3;

/// What a texture is by the strips and pieces found on it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Found {
    Sheet,
    /// A picture that has pieces: two or more, and no strip.
    Pieces,
    /// A picture. What was found on it isn't shown.
    Nothing,
}

impl Found {
    pub fn of(b: &TrimBands) -> Found {
        match (b.bands.len(), b.boxes.len()) {
            (SHEET_STRIPS.., _) => Found::Sheet,
            (0, 2..) => Found::Pieces,
            _ => Found::Nothing,
        }
    }
}

fn refuse(why: impl std::fmt::Display) -> SohError {
    SohError::new(format!("{WHAT}: {why}."))
}

/// `from`: that way alone. Without it the faces go first, and the picture where they give nothing.
pub fn propose_trim(d: &Arc<Design>, c: &Arc<Companion>, texture: &Text, from: Option<ProposedFrom>, sources: &SurfaceSources) -> Result<TrimProposal, SohError> {
    let entry = surface_of(d, c)?;
    let t = entry.textures.iter().find(|t| t.id == *texture).ok_or_else(|| refuse(format_args!("there is no texture {texture}")))?;
    let slots = &d.head.header.slots;
    let place = t.place.filter(|p| p.rect.is_none() && !place_is_stale(t, slots));
    let mut seen = vec![];
    let mut faces = 0;
    if let Some(p) = place {
        let size = shown_size(slots.get(usize::from(p.slot)), p.slot as u8);
        let all = shown_of(&on_ships(d, p.slot, &faces_by_slot(d, WHAT)?[usize::from(p.slot)]));
        faces = all.len();
        seen = measured(&all, &face_islands(&all, size), size);
        if from != Some(ProposedFrom::Picture) {
            let r = from_faces(&seen, size);
            if !r.bands.bands.is_empty() {
                return Ok(TrimProposal { from: ProposedFrom::Faces, bands: r.bands, faces, used: r.used, across: r.across, tiled: r.tiled });
            }
        }
    }
    if from == Some(ProposedFrom::Faces) {
        return Err(refuse(format_args!("no faces show strips of {}. Propose them from the picture", t.name)));
    }
    let picture = picture_of(t, slots, sources, &entry, d)?.ok_or_else(|| refuse(format_args!("the picture of {} isn't loaded", t.name)))?;
    let img = picture.raw.as_ref().unwrap_or(&picture.img);
    let bands = named(rows_of(img).into_iter().map(|[a, b]| [a as f64, b as f64]).collect());
    let size = [img.width as u16, img.height as u16];
    // The px a foot are counted on the picture in the slot, which may be a smaller one.
    let px_per_ft = density(&seen).zip(place).map(|(d, p)| d * f64::from(img.height) / shown_size(slots.get(usize::from(p.slot)), p.slot as u8)[1]);
    Ok(TrimProposal { from: ProposedFrom::Picture, bands: TrimBands { size, px_per_ft, bands, boxes: vec![] }, faces, used: 0, across: 0, tiled: 0 })
}

/// The faces of a sheet of `size` px as the strips are read from them. `islands`: each one's (face_islands.rs).
fn measured(all: &[Shown], islands: &[usize], size: Vec2) -> Vec<Face> {
    // The faces of a mesh stand together.
    let mut states: HashMap<PartId, HashSet<Option<StateId>>> = HashMap::new();
    all.chunk_by(|a, b| (a.part, a.state) == (b.part, b.state)).for_each(|l| {
        states.entry(l[0].part).or_default().insert(l[0].state);
    });
    let mut last = (None, 1.0);
    let one = |(f, island): (&Shown, &usize)| {
        let mut x = Face { island: *island, rows: [f64::INFINITY, f64::NEG_INFINITY], columns: [f64::INFINITY, f64::NEG_INFINITY], area: 0.0, px: 0.0 };
        for (n, uvs) in f.stored.iter().zip(&f.uvs) {
            for p in uvs {
                x.rows = [js_min(x.rows[0], (1.0 - p[1]) * size[1]), js_max(x.rows[1], (1.0 - p[1]) * size[1])];
                x.columns = [js_min(x.columns[0], p[0] * size[0]), js_max(x.columns[1], p[0] * size[0])];
            }
            x.px += uvs.as_chunks::<3>().0.iter().map(|[a, b, c]| tri_area(a, b, c)).sum::<f64>() * size[0] * size[1];
            x.area += area_of(f, *n);
        }
        // The faces of a door count once, not once for each of its states.
        if last.0 != Some(f.part) {
            last = (Some(f.part), states[&f.part].len() as f64);
        }
        (x.area, x.px) = (x.area / last.1, x.px / last.1);
        x
    };
    all.iter().zip(islands).map(one).collect()
}

/// The strips and pieces that the faces of a whole picture of `size` px show: what propose_trim reads from them, for who has the faces, and
/// its pieces also where there is no strip.
pub(super) fn guess(all: &[Shown], islands: &[usize], size: Vec2) -> TrimBands {
    #[cfg(test)]
    GUESSES.with(|n| n.set(n.get() + 1));
    from_faces(&measured(all, islands, size), size).bands
}

#[cfg(test)]
thread_local! {
    /// How often this thread guessed.
    pub(crate) static GUESSES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The guesses made last, by the parts that show the texture as they were then, its slot and the picture's size.
static GUESSED: Kept<Arc<TrimBands>, (Rev, u64)> = Kept::new(64);

/// `make`'s guess for the picture in `slot`, kept until one of `parts`, those that show it in the order of its faces, is another. So a step
/// elsewhere on the ship asks for no new one.
pub(super) fn guess_kept(d: &Design, slot: u16, size: Vec2, parts: impl Iterator<Item = PartId>, make: impl FnOnce() -> TrimBands) -> Arc<TrimBands> {
    let mut all = DefaultHasher::new();
    (slot, size.map(f64::to_bits)).hash(&mut all);
    let (mut first, mut last) = (None, None);
    for p in parts {
        if last.replace(p) != Some(p) {
            let rev = d.parts.held(p).map(|p| p.rev);
            first = first.or(rev);
            rev.hash(&mut all);
        }
    }
    let Some(first) = first else { return Arc::new(TrimBands { size: size.map(|x| x as u16), px_per_ft: None, bands: vec![], boxes: vec![] }) };
    let key = (first, all.finish());
    GUESSED.get(key, ALWAYS).unwrap_or_else(|| {
        let made = Arc::new(make());
        GUESSED.put(key, ALWAYS, made.clone());
        made
    })
}

/// The kept guess for the picture in `slot`, from the stored faces that show it on a finished ship.
pub(crate) fn guess_of(d: &Design, slot: u16, size: Vec2, faces: &[FaceAt]) -> Arc<TrimBands> {
    guess_kept(d, slot, size, faces.iter().map(|x| x.part), || {
        let all = shown_of(faces);
        guess(&all, &face_islands(&all, size), size)
    })
}

/// The area of a stored face, in square feet.
fn area_of(f: &Shown, stored: u32) -> f64 {
    f.mesh.shape.pos.view().tris_of(f.mesh.tris(stored)).map(|[a, b, c]| length_hypot(&cross(&sub(b, a), &sub(c, a))) / 2.0).sum()
}

fn named(rows: Vec<Vec2>) -> Vec<TrimBand> {
    let one = |(i, [a, b]): (usize, Vec2)| TrimBand { id: format!("band-{}", i + 1).into(), name: format!("Strip {}", i + 1).into(), top: a as u16, bottom: b as u16 };
    rows.into_iter().enumerate().map(one).collect()
}

// ------------------------------------------------------------------ from the faces

/// What a face shows, in px of the picture from its top left, and its area in square feet and in px.
#[derive(Clone, Copy)]
struct Face {
    /// The same number: joined on the ship and on the picture.
    island: usize,
    rows: Vec2,
    columns: Vec2,
    area: f64,
    px: f64,
}

struct FromFaces {
    bands: TrimBands,
    used: usize,
    across: usize,
    tiled: usize,
}

/// Faces laid by hand lie a px off here and there.
const TOL: f64 = 1.5;
/// The lowest strip read from faces.
const LEAST: usize = 4;
/// A row parts two strips when the faces over it have at most this share of the area there is on the emptier side of it.
const OVER: f64 = 0.1;

/// Sizes that differ by no more than this are one.
const ONE_SIZE: f64 = 1.1;

/// The px a foot of these faces: the size that most of their area has, as the rest was laid at whatever size fitted it. The middle of all
/// sizes is none of them on a real sheet.
fn density(faces: &[Face]) -> Option<f64> {
    let mut all: Vec<Vec2> = faces.iter().filter(|f| f.area > 1e-6 && f.px > 1e-6).map(|f| [(f.px / f.area).sqrt(), f.area]).collect();
    all.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let (mut best, mut most, mut sum, mut end) = (0..0, 0.0, 0.0, 0);
    for k in 0..all.len() {
        while end < all.len() && all[end][0] <= all[k][0] * ONE_SIZE {
            sum += all[end][1];
            end += 1;
        }
        if sum > most * (1.0 + 1e-9) {
            (best, most) = (k..end, sum);
        }
        sum -= all[k][1];
    }
    let mut up_to = 0.0;
    let d = all[best].iter().find(|x| {
        up_to += x[1];
        up_to >= most / 2.0
    })?[0];
    Some(js_round(d * 100.0) / 100.0).filter(|d| *d >= 0.001)
}

/// The strips by the extents of the faces in V. Where faces begin and end and none, or hardly any, lie over, a strip ends; so halves of a
/// strip and parts of it, which others lie over, are one. On a sheet whose strips stand apart, those that touch are one too: its faces use
/// parts of a strip that none lies over. A band of rows where no island of faces reaches a side of the picture is pieces.
fn from_faces(faces: &[Face], size: Vec2) -> FromFaces {
    let h = size[1] as usize;
    let (mut on, mut tiled, mut past) = (vec![], 0, 0);
    for f in faces.iter().filter(|f| f.rows[1] - f.rows[0] >= 0.5 && f.rows.iter().all(|x| x.is_finite())) {
        if f.rows[1] - f.rows[0] > size[1] + TOL {
            tiled += 1;
            continue;
        }
        // On the sheet its middle is on.
        let up = ((f.rows[0] + f.rows[1]) / 2.0 / size[1]).floor() * size[1];
        let rows = f.rows.map(|y| y - up);
        if rows[0] < -TOL || rows[1] > size[1] + TOL {
            past += 1;
            continue;
        }
        on.push(Face { rows: rows.map(|y| y.clamp(0.0, size[1])), ..*f });
    }
    // By row: the area of the faces that show it, of those that lie over its upper edge, and of those that begin or end there.
    let (mut shown, mut over, mut ends) = (vec![0.0; h + 2], vec![0.0; h + 2], vec![0.0; h + 2]);
    for f in &on {
        let [a, b] = f.rows;
        let (from, to) = ((a + TOL).ceil() as usize, (b - TOL).floor());
        if to >= from as f64 {
            over[from] += f.area;
            over[to as usize + 1] -= f.area;
        }
        let [a, b] = [a, b].map(|y| (js_round(y) as usize).min(h));
        shown[a] += f.area;
        shown[b] -= f.area;
        ends[a] += f.area;
        ends[b] += f.area;
    }
    let summed = |l: &mut Vec<f64>| {
        let mut sum = 0.0;
        l.iter_mut().for_each(|x| {
            sum += *x;
            // What rounding leaves of areas that came and went is none.
            *x = if sum > 1e-9 { sum } else { 0.0 };
        });
    };
    summed(&mut shown);
    summed(&mut over);
    let mut parts = vec![];
    let mut open = vec![[0, h]];
    // The most area on a row of the part from its top up to each row, and from each row on.
    let (mut above, mut below) = (vec![0.0; h + 1], vec![0.0; h + 1]);
    while let Some([a, b]) = open.pop() {
        (above[a], below[b]) = (0.0, 0.0);
        (a..b).for_each(|y| above[y + 1] = js_max(above[y], shown[y]));
        (a..b).rev().for_each(|y| below[y] = js_max(below[y + 1], shown[y]));
        // The row fewest faces lie over; of equal ones that where most begin or end.
        let share = |y: usize| {
            let m = js_min(above[y], below[y]);
            if m > 0.0 { over[y] / m } else { 0.0 }
        };
        let at = (a + LEAST..(b + 1).saturating_sub(LEAST)).filter(|y| ends[*y] > 0.0).map(|y| (share(y), y)).filter(|x| x.0 <= OVER);
        match at.min_by(|x, y| x.0.total_cmp(&y.0).then(ends[y.1].total_cmp(&ends[x.1]))) {
            Some((_, y)) => open.extend([[y, b], [a, y]]),
            None => parts.push([a, b]),
        }
    }
    let its = |[a, b]: Vec2| on.iter().filter(move |f| f.rows[0] >= a - TOL && f.rows[1] <= b + TOL && f.rows[0] + f.rows[1] >= 2.0 * a && f.rows[0] + f.rows[1] < 2.0 * b);
    // Each part's rows as it was cut, and those its faces show.
    let mut found: Vec<[Vec2; 2]> = vec![];
    for [a, b] in parts {
        let cut = [a as f64, b as f64];
        let [top, bottom] = its(cut).fold([f64::INFINITY, 0.0], |r, f| [js_min(r[0], f.rows[0]), js_max(r[1], f.rows[1])]).map(js_round);
        let top = js_max(top, found.last().map_or(0.0, |x| x[1][1]));
        // None shows it, or a few faces on one plain color of the picture, which is no strip.
        if bottom - top >= LEAST as f64 {
            found.push([cut, [top, bottom]]);
        }
    }
    let apart = |a: &[Vec2; 2], b: &[Vec2; 2]| b[1][0] - a[1][1] >= 1.0;
    if found.windows(2).filter(|p| apart(&p[0], &p[1])).count() * 2 > found.len().saturating_sub(1) {
        let mut joined: Vec<[Vec2; 2]> = vec![];
        for x in found {
            match joined.last_mut() {
                Some(l) if !apart(l, &x) => (l[0][1], l[1][1]) = (x[0][1], x[1][1]),
                _ => joined.push(x),
            }
        }
        found = joined;
    }
    let used = found.iter().map(|x| its(x[0]).count()).sum::<usize>();
    let islands = islands_on(faces, size);
    let mut rows: Vec<Vec2> = vec![];
    let mut boxes: Vec<[f64; 4]> = vec![];
    for [cut, shown] in found {
        let its: Vec<[f64; 4]> = islands.iter().filter(|b| (2.0 * cut[0]..2.0 * cut[1]).contains(&(b[1] + b[3]))).copied().collect();
        if its.iter().all(|b| b[0] >= TOL && b[2] <= size[0] - TOL) && !its.is_empty() {
            boxes.extend(pieces(its));
        } else {
            rows.push(shown);
        }
    }
    rows.truncate(MOST_MARKED);
    if boxes.len() > MOST_MARKED {
        boxes.sort_by(|a, b| box_area(b).total_cmp(&box_area(a)));
        boxes.truncate(MOST_MARKED);
    }
    let bands = named(rows);
    let first = bands.len();
    // Outward to whole px, but for what an f32 is off by.
    let whole = |[l, t, r, b]: [f64; 4]| {
        let ([l, t], [r, b]) = ([l, t].map(|x| js_max(0.0, (x + 1e-3).floor())), [js_min(size[0], (r - 1e-3).ceil()), js_min(size[1], (b - 1e-3).ceil())]);
        [l, t, r - l, b - t]
    };
    let mut rects: Vec<[f64; 4]> = boxes.into_iter().map(whole).collect();
    rects.sort_by(|a, b| a[1].total_cmp(&b[1]).then(a[0].total_cmp(&b[0])));
    let piece = |(i, r): (usize, [f64; 4])| TrimBox { id: format!("box-{}", first + i + 1).into(), name: format!("Piece {}", i + 1).into(), rect: r.map(|x| x as u16) };
    let boxes = rects.into_iter().enumerate().map(piece).collect();
    let across = past + on.len() - used;
    FromFaces { bands: TrimBands { size: size.map(|x| x as u16), px_per_ft: density(faces), bands, boxes }, used, across, tiled }
}

/// The islands' boxes, left, top, right and bottom, each on the sheet that its middle is on. Those that show next to nothing are left out.
fn islands_on(faces: &[Face], size: Vec2) -> Vec<[f64; 4]> {
    let n = faces.iter().map(|f| f.island + 1).max().unwrap_or(0);
    let mut out = vec![[f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY]; n];
    for f in faces {
        let b = &mut out[f.island];
        *b = [js_min(b[0], f.columns[0]), js_min(b[1], f.rows[0]), js_max(b[2], f.columns[1]), js_max(b[3], f.rows[1])];
    }
    out.retain(|b| b.iter().all(|x| x.is_finite()) && b[2] - b[0] >= 2.0 && b[3] - b[1] >= 2.0);
    for [l, t, r, b] in &mut out {
        let off = |lo: f64, hi: f64, of: f64| ((lo + hi) / 2.0 / of).floor() * of;
        let (x, y) = (off(*l, *r, size[0]), off(*t, *b, size[1]));
        (*l, *r, *t, *b) = (*l - x, *r - x, *t - y, *b - y);
    }
    out
}

fn box_area([l, t, r, b]: &[f64; 4]) -> f64 {
    (r - l) * (b - t)
}

/// The pieces that these islands show, each perhaps many times: the largest first, and one that a piece covers by more than half is that
/// piece again. No more than a picture may have.
fn pieces(mut islands: Vec<[f64; 4]>) -> Vec<[f64; 4]> {
    islands.sort_by(|a, b| box_area(b).total_cmp(&box_area(a)));
    let mut out: Vec<[f64; 4]> = vec![];
    for i in islands {
        let covers = |p: &&mut [f64; 4]| {
            let (w, h) = (js_min(p[2], i[2]) - js_max(p[0], i[0]), js_min(p[3], i[3]) - js_max(p[1], i[1]));
            w > 0.0 && h > 0.0 && w * h > box_area(&i) / 2.0
        };
        if let Some(p) = out.iter_mut().find(covers) {
            *p = [js_min(p[0], i[0]), js_min(p[1], i[1]), js_max(p[2], i[2]), js_max(p[3], i[3])];
        } else if out.len() < MOST_MARKED {
            out.push(i);
        }
    }
    out
}

// ------------------------------------------------------------------ from the picture

/// How unlike the rows above and below a place are, of 255, for a strip to end there. Grain and fine lines stay under it.
const BREAK: f64 = 24.0;
/// How many places across are compared, each by its mean.
const PLACES: usize = 16;

/// The rows between the picture's own color breaks: where the few rows above differ from the few below, all across. Rows that are all clear
/// are no strip.
fn rows_of(img: &Image) -> Vec<[usize; 2]> {
    let (w, h) = (img.width as usize, img.height as usize);
    let n = PLACES.min(w);
    let wide = w / n;
    // Each row's means, summed from the top.
    let mut sum: Vec<Vec<[f64; 4]>> = vec![vec![[0.0; 4]; n]];
    for y in 0..h {
        let row = img.data[y * w * 4..(y + 1) * w * 4].as_chunks::<4>().0;
        let next = (0..n).map(|g| {
            let mut m = sum[y][g];
            for p in &row[g * wide..(g + 1) * wide] {
                let a = f64::from(p[3]) / 255.0;
                (0..3).for_each(|k| m[k] += f64::from(p[k]) * a / wide as f64);
                m[3] += f64::from(p[3]) / wide as f64;
            }
            m
        });
        let next = next.collect();
        sum.push(next);
    }
    let few = (h / 128).clamp(1, 8);
    let unlike = |y: usize| {
        let at = |g: usize| (0..4).map(|k| ((sum[y][g][k] - sum[y - few][g][k]) - (sum[y + few][g][k] - sum[y][g][k])).abs() / few as f64).fold(0.0, js_max);
        (0..n).map(at).sum::<f64>() / n as f64
    };
    let mut found: Vec<(f64, usize)> = (few..(h + 1).saturating_sub(few)).map(|y| (unlike(y), y)).filter(|x| x.0 >= BREAK).collect();
    found.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    let mut at: Vec<usize> = vec![0, h];
    for (_, y) in found {
        if at.iter().all(|x| x.abs_diff(y) >= 2 * few) {
            at.push(y);
        }
    }
    at.sort_unstable();
    let clear = |a: usize, b: usize| (0..n).all(|g| sum[b][g][3] - sum[a][g][3] <= 0.0);
    let parts: Vec<[usize; 2]> = at.windows(2).map(|p| [p[0], p[1]]).filter(|[a, b]| !clear(*a, *b)).collect();
    parts.into_iter().take(MOST_MARKED).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn face(island: usize, rows: Vec2, columns: Vec2, area: f64) -> Face {
        Face { island, rows, columns, area, px: area * 48.0 * 48.0 }
    }

    fn rows(r: &FromFaces) -> Vec<[u16; 2]> {
        r.bands.bands.iter().map(|b| [b.top, b.bottom]).collect()
    }

    /// Faces that show these rows from the left side on, each an island by itself.
    fn strips(l: &[Vec2]) -> Vec<Face> {
        l.iter().enumerate().map(|(i, r)| face(i, *r, [0.0, 64.0], 10.0)).collect()
    }

    /// Halves and thirds of a strip are that strip, a few faces over two don't join them, and one of the whole sheet is left out.
    #[test]
    fn strips_are_read_from_what_faces_show() {
        let wall = |i, rows| face(i, rows, [0.0, 700.0], 100.0);
        let faces = [wall(0, [1.0, 128.0]), wall(1, [128.0, 255.0]), wall(2, [1.0, 255.0]), wall(3, [86.0, 170.0]), face(4, [320.0, 384.0], [0.0, 90.0], 50.0), face(5, [200.0, 384.0], [0.0, 90.0], 1.0), face(6, [384.0, 388.0], [0.0, 900.0], 0.5), face(7, [0.0, 2048.0], [0.0, 9.0], 80.0)];
        let r = from_faces(&faces, [256.0, 1024.0]);
        assert_eq!(rows(&r), [[1, 255], [320, 384], [384, 388]]);
        assert_eq!((r.used, r.across, r.tiled), (6, 1, 1));
    }

    /// Many small faces at another size don't decide the px a foot.
    #[test]
    fn the_px_a_foot_are_the_large_faces() {
        let mut l = vec![face(0, [0.0, 9.0], [0.0, 9.0], 100.0)];
        l.extend((0..500).map(|_| Face { px: 0.01 * 540.0 * 540.0, ..face(1, [0.0, 9.0], [0.0, 9.0], 0.01) }));
        assert_eq!(density(&l), Some(48.0));
    }

    #[test]
    fn places_beside_each_other_are_pieces_and_a_run_is_a_strip() {
        let vents = [face(0, [0.0, 64.0], [4.0, 60.0], 1.0), face(1, [0.0, 64.0], [4.0, 60.0], 1.0), face(2, [0.0, 32.0], [80.0, 120.0], 1.0), face(3, [0.0, 32.0], [336.0, 376.0], 1.0)];
        let r = from_faces(&vents, [256.0, 64.0]);
        assert_eq!(r.bands.boxes.iter().map(|b| b.rect).collect::<Vec<_>>(), [[4, 0, 56, 64], [80, 0, 40, 32]]);
        assert!(r.bands.bands.is_empty());
        let run = [face(0, [0.0, 64.0], [0.0, 300.0], 1.0), face(1, [0.0, 64.0], [300.0, 420.0], 1.0)];
        assert_eq!(from_faces(&run, [256.0, 64.0]).bands.bands.len(), 1);
    }

    #[test]
    fn where_strips_stand_apart_parts_that_touch_are_one() {
        let r = from_faces(&strips(&[[0.0, 30.0], [30.0, 60.0], [70.0, 100.0], [110.0, 140.0], [150.0, 180.0]]), [64.0, 200.0]);
        assert_eq!(rows(&r), [[0, 60], [70, 100], [110, 140], [150, 180]]);
        assert_eq!(r.used, 5);
    }

    #[test]
    fn where_strips_touch_they_stay_as_found() {
        let r = from_faces(&strips(&[[0.0, 64.0], [64.0, 128.0], [128.0, 192.0]]), [64.0, 256.0]);
        assert_eq!(rows(&r), [[0, 64], [64, 128], [128, 192]]);
    }

    /// One display of two faces, laid twice a px off, another beside it, a speck, and a strip under them.
    #[test]
    fn a_band_that_reaches_no_side_is_pieces() {
        let l = [face(0, [0.0, 60.0], [10.0, 50.0], 5.0), face(0, [0.0, 60.0], [50.0, 90.0], 5.0), face(1, [0.0, 59.0], [11.0, 90.0], 9.0), face(2, [5.0, 55.0], [120.0, 200.0], 8.0), face(3, [20.0, 21.0], [220.0, 221.0], 0.1), face(4, [100.0, 140.0], [0.0, 300.0], 20.0)];
        let r = from_faces(&l, [256.0, 256.0]);
        assert_eq!(rows(&r), [[100, 140]]);
        assert_eq!(r.bands.boxes.iter().map(|b| b.rect).collect::<Vec<_>>(), [[10, 0, 80, 60], [120, 5, 80, 50]]);
    }

    /// The same display laid whole sheets away, which is that piece again.
    #[test]
    fn a_piece_is_found_whichever_sheet_it_was_laid_on() {
        let l = [face(0, [10.0, 60.0], [10.0, 90.0], 5.0), face(1, [-246.0, -196.0], [522.0, 602.0], 5.0)];
        let r = from_faces(&l, [256.0, 256.0]);
        assert_eq!((rows(&r), r.bands.boxes.iter().map(|b| b.rect).collect::<Vec<_>>()), (vec![], vec![[10, 10, 80, 50]]));
        assert_eq!(Found::of(&r.bands), Found::Nothing);
    }

    #[test]
    fn a_picture_gives_its_color_breaks_and_not_its_lines() {
        let mut img = Image::new(64.0, 256.0, None).unwrap();
        for y in 0..256usize {
            // A line of one row in the first strip, and rows that are clear at the end.
            let c = match y { 40 => [90, 90, 90, 255], 0..100 => [120, 120, 120, 255], 100..200 => [40, 40, 160, 255], _ => [0; 4] };
            img.data[y * 256..(y + 1) * 256].as_chunks_mut::<4>().0.iter_mut().for_each(|p| *p = c);
        }
        assert_eq!(rows_of(&img), [[0, 100], [100, 200]]);
    }

    /// A real ship's textures: its interior sheet, made with 22 strips, its sheet of 6 strips and displays, its lettering, and the rest,
    /// none of which is a trim sheet. Reported by hand: `-- --ignored --nocapture`.
    #[test]
    #[ignore = "needs DRYDOCK_SAMPLES"]
    fn a_real_ships_sheet_gives_its_strips() {
        let folder = std::env::var("DRYDOCK_SAMPLES").expect("DRYDOCK_SAMPLES names the folder of sample ships; without it nothing was compared");
        let data = std::fs::read(std::path::Path::new(&folder).join("Normandy.SoH")).unwrap();
        let d = crate::format::design::decode_design(&crate::format::container::unpack_file(&data).unwrap().0).unwrap();
        let entry = surface_of(&d, &Arc::new(Companion::default())).unwrap();
        let by_slot = faces_by_slot(&d, WHAT).unwrap();
        for t in entry.textures.iter() {
            let slot = t.place.unwrap().slot;
            let size = shown_size(d.head.header.slots.get(usize::from(slot)), slot as u8);
            let b = guess_of(&d, slot, size, &on_ships(&d, slot, &by_slot[usize::from(slot)]));
            let rows: Vec<[u16; 2]> = b.bands.iter().map(|b| [b.top, b.bottom]).collect();
            println!("slot {slot}, {size:?}: {} strips, {} pieces, {:?} px a foot {rows:?}", rows.len(), b.boxes.len(), b.px_per_ft);
            match slot {
                2 => {
                    assert_eq!(rows, [[1, 255], [273, 431], [449, 527], [545, 607], [630, 671], [689, 735], [758, 794], [817, 911], [929, 1007], [1027, 1085], [1110, 1146], [1188, 1231], [1254, 1290], [1313, 1407], [1425, 1487], [1505, 1567], [1585, 1647], [1665, 1695], [1736, 1759], [1777, 1839], [1870, 1890], [1934, 1954]]);
                    assert_eq!(b.boxes.len(), 0);
                    assert!(b.px_per_ft.is_some_and(|x| (48.0..=56.0).contains(&x)));
                }
                3 => assert_eq!((rows, b.boxes.len()), (vec![[1, 64], [73, 120], [129, 152], [161, 176], [185, 200], [209, 224]], 25)),
                4 => assert_eq!((rows.len(), b.boxes.len()), (0, 27)),
                _ => assert!(rows.len() < SHEET_STRIPS, "slot {slot} has {} strips", rows.len()),
            }
        }
    }
}
