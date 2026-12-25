// SPDX-License-Identifier: MIT
//! Which part of its source picture a packed piece holds. Pack crops a piece to the part its faces use, and from then on
//! the faces' UVs are measured on the piece; the source file beside the design is still the whole picture. The list says
//! which part (SurfaceTexture.crop), all of it included. A list from before 2026-12-20 doesn't, so the part is found by
//! its pixels, exactly and in one place only, or not at all.

use crate::companion::surface::pictures_moved;
use crate::companion::{SourceCrop, SurfaceTexture, Text, TexturePlace, TextureSource};
use crate::format::errors::SohError;
use crate::js::jsnum::{js_max, js_min, js_round};
use crate::js::map::JsMap;
use crate::planned::Makers;
use crate::texture::image::Image;
use crate::vec3::Vec2;
use std::sync::{Mutex, PoisonError};

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// A part of a whole picture: the whole's size, and the part's rect in it.
#[derive(Clone)]
pub struct Part {
    pub size: Vec2,
    pub rect: [f64; 4],
}

pub type Rect = [f64; 4];

#[derive(Clone)]
pub struct RepackedPlaces {
    pub slot: u8,
    pub rect: Option<[f64; 4]>,
}

/// Where a piece lies in a whole picture: its rect, 'several' when more than one place holds its texels, or null for none.
#[derive(Clone)]
pub enum Found {
    F644([f64; 4]),
    Several,
}

/// The px box of a picture of w x h that the UV region [u0, v0, u1, v1] covers, [x0, y0, x1, y1], y down: how the planner crops.
pub fn crop_box(region: &[f64; 4], w: u32, h: u32) -> [f64; 4] {
    let (w, h) = (f64::from(w), f64::from(h));
    [(region[0] * w).floor(), ((1.0 - region[3]) * h).floor(), (region[2] * w).ceil(), ((1.0 - region[1]) * h).ceil()]
}

/// Rect `r` of `img` (within it), as an image.
pub fn cut(img: &Image, o: &[f64; 4]) -> Result<Image, SohError> {
    let mut out = Image::new(o[2], o[3], None)?;
    let (x, y, w) = (o[0] as usize, o[1] as usize, out.width as usize * 4);
    for (row, to) in out.data.chunks_exact_mut(w).enumerate() {
        let at = ((y + row) * img.width as usize + x) * 4;
        to.copy_from_slice(&img.data[at..at + w]);
    }
    Ok(out)
}

/// The part the list records for `t`, when it was measured on the file `t` names now and is as large as the piece, w x h.
pub fn recorded_part(t: &SurfaceTexture, w: u32, h: u32) -> Option<Part> {
    let c = t.crop.as_ref()?;
    let same = file_of(t) == Some(&c.file) && u32::from(c.rect[2]) == w && u32::from(c.rect[3]) == h;
    same.then(|| Part { size: c.size.map(f64::from), rect: c.rect.map(f64::from) })
}

/// The same part of a picture of another size: its edges at the same shares of it, to the nearest texel, one texel at least.
pub fn part_at(p: &Part, w: u32, h: u32) -> [f64; 4] {
    let along = |at: f64, len: f64, was: f64, now: f64| {
        let a = js_min(now - 1.0, js_round((at * now) / was));
        [a, js_max(1.0, js_min(now, js_round(((at + len) * now) / was)) - a)]
    };
    let [x, pw] = along(p.rect[0], p.rect[2], p.size[0], f64::from(w));
    let [y, ph] = along(p.rect[1], p.rect[3], p.size[1], f64::from(h));
    [x, y, pw, ph]
}

/// All of a picture of w x h.
pub fn whole_part(w: u32, h: u32) -> Part {
    let (w, h) = (f64::from(w), f64::from(h));
    Part { size: [w, h], rect: [0.0, 0.0, w, h] }
}

/// Whether `p` is less than its whole picture.
pub fn is_cropped(p: &Part) -> bool {
    p.rect[2] != p.size[0] || p.rect[3] != p.size[1]
}

/// `t`, at its new place already, with the part its piece holds written on it.
pub fn with_part(t: &SurfaceTexture, p: Option<&Part>) -> SurfaceTexture {
    let shared = t.place.as_ref().is_some_and(|p| p.rect.is_some());
    let crop = p.filter(|p| shared || is_cropped(p)).zip(file_of(t)).map(|(p, file)| SourceCrop { file: file.clone(), size: p.size.map(|v| v as u16), rect: p.rect.map(|v| v as u16) });
    SurfaceTexture { crop, ..t.clone() }
}

/// The textures a sheet packed again moved, at their new `places`, each with the part it holds now (`parts`; none: not known).
pub fn repacked(textures: &[SurfaceTexture], places: &JsMap<String, Option<RepackedPlaces>>, parts: &JsMap<String, Part>) -> Vec<SurfaceTexture> {
    let of = |t: &SurfaceTexture| {
        let id = t.id.as_str()?.to_owned();
        let place = places.get(&id)?.as_ref().map(|p| TexturePlace { slot: p.slot.into(), rect: p.rect.map(|r| r.map(|v| v as u16)) });
        Some(with_part(&SurfaceTexture { place, pictures: pictures_moved(t, place), ..t.clone() }, parts.get(&id)))
    };
    textures.iter().map(|t| of(t).unwrap_or_else(|| t.clone())).collect()
}

/// Where `piece` lies in `whole`, texel for texel: null when it lies nowhere (its colors were reduced to share a sheet, or the file is another picture now), 'several' when more than one place holds it, so which one it was cut from ...
pub fn find_piece(whole: &Image, piece: &Image) -> Result<Option<Found>, SohError> {
    if piece.width > whole.width || piece.height > whole.height {
        return Ok(None);
    }
    type Texels = [u64; 2];
    static ANSWERS: Mutex<Vec<([Texels; 2], Option<Found>)>> = Mutex::new(Vec::new());
    let words = |im: &Image| -> Vec<u32> { im.data.as_chunks::<4>().0.iter().map(|p| u32::from_le_bytes(*p)).collect() };
    let (a, b) = (words(whole), words(piece));
    let key = [name_of(&a, whole.width), name_of(&b, piece.width)];
    let had = ANSWERS.lock().unwrap_or_else(PoisonError::into_inner).iter().find(|e| e.0 == key).map(|e| e.1.clone());
    if let Some(had) = had {
        return Ok(had);
    }
    let found = search(&a, [whole.width as usize, whole.height as usize], &b, [piece.width as usize, piece.height as usize]);
    let mut kept = ANSWERS.lock().unwrap_or_else(PoisonError::into_inner);
    if kept.len() >= KEPT_ANSWERS {
        kept.remove(0);
    }
    kept.push((key, found.clone()));
    Ok(found)
}

/// Texels compared, at most, before a search gives up: well under a second's work, reached only on large pictures that
/// nearly repeat themselves.
const SEARCH_TEXELS: i64 = 1 << 28;
/// The answers kept, so a preview and the edit after it don't search again for the same texels.
const KEPT_ANSWERS: usize = 64;

/// The size of `words` as a picture `w` wide, and 64 bits of hash of its texels.
fn name_of(words: &[u32], w: u32) -> [u64; 2] {
    let (mut a, mut b) = (0x811c_9dc5_u32, 0x9e37_79b9_u32);
    for x in words {
        a = (a ^ x).wrapping_mul(0x85eb_ca6b);
        a ^= a >> 15;
        b = (b ^ x).wrapping_mul(0xc2b2_ae35);
        b ^= b >> 13;
    }
    [u64::from(w) << 32 | words.len() as u64, u64::from(a) << 32 | u64::from(b)]
}

/// The search, from the piece's texel whose color is rarest in the whole. Colors are counted in 2^20 buckets, not one by
/// one: a full-color picture has millions of them, and two sharing a bucket only make the start a little less rare.
fn search(a: &[u32], [big_w, big_h]: [usize; 2], b: &[u32], [w, h]: [usize; 2]) -> Option<Found> {
    let bucket = |c: u32| (c.wrapping_mul(0x9e37_79b1) >> 12) as usize;
    let mut counts = vec![0u32; 1 << 20];
    a.iter().for_each(|c| counts[bucket(*c)] += 1);
    let (mut at, mut fewest) = (0, u32::MAX);
    for (i, c) in b.iter().enumerate() {
        let n = counts[bucket(*c)];
        if n == 0 {
            return None;
        }
        if n < fewest {
            (at, fewest) = (i, n);
        }
    }
    let (ax, ay, rare) = (at % w, at / w, b[at]);
    let mut left = SEARCH_TEXELS;
    let mut first = None;
    for y in 0..=big_h - h {
        for x in 0..=big_w - w {
            if a[(y + ay) * big_w + x + ax] != rare {
                continue;
            }
            let mut same = 0;
            for (row, want) in b.chunks_exact(w).enumerate() {
                let off = (y + row) * big_w + x;
                let n = a[off..off + w].iter().zip(want).take_while(|(p, q)| p == q).count();
                same += n;
                if n < w {
                    break;
                }
            }
            if same == b.len() {
                if first.is_some() {
                    return Some(Found::Several);
                }
                first = Some(Found::F644([x, y, w, h].map(|v| v as f64)));
            }
            // Out of work: one place found, but not shown to be the only one, can't be told from several.
            left -= same as i64 + 1;
            if left < 0 {
                return first.map(|_| Found::Several);
            }
        }
    }
    first
}

/// The file a texture is read from.
fn file_of(t: &SurfaceTexture) -> Option<&Text> {
    match &t.source {
        TextureSource::File { file, .. } => Some(file),
        _ => None,
    }
}
