// SPDX-License-Identifier: MIT
//! A layer's pixels as tiles (texture/paint/raster.ts): TILE_PX square blocks of straight RGBA, None where nothing is
//! painted. An edit makes new tiles for what it changed and shares the rest, so undo steps hold them once and a change is
//! found by comparing pointers (copy-on-write tiles, as raster editors keep their undo).

use crate::companion::{Raster, Rec, Text, Tile, TILE_BYTES};
use crate::format::errors::SohError;
use crate::js::jsnum::to_js_string;
use crate::js::jsstr::cmp_utf16;
use crate::js::map::JsSet;
use crate::planned::Makers;
use crate::rev::Rev;
use crate::texture::image::Image;
use std::sync::{Arc, OnceLock};

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// A tile's side in texels, and the bytes of a row of it.
const SIDE: usize = 64;
const ROW: usize = SIDE * 4;

type Tiles = Vec<Option<Arc<Tile>>>;

/// The stacks' pixels by layer file, as the companion keeps them.
pub type Pixels = Rec<Arc<Raster>>;

/// What changed in one layer file's pixels: its size, and the tiles that differ, by place. A file that is new, or of
/// another size, lists every tile that isn't clear; one that is gone has a size of 0 x 0.
#[derive(Clone)]
pub struct PixelDelta {
    pub file: Text,
    pub w: u32,
    pub h: u32,
    pub tiles: Vec<(u32, Option<Arc<Tile>>)>,
}

/// How many tiles a raster `w` x `h` has across and down.
pub fn tiles_of(w: u32, h: u32) -> [u32; 2] {
    [w.div_ceil(SIDE as u32), h.div_ceil(SIDE as u32)]
}

pub(super) fn raster(w: u32, h: u32, tiles: Tiles) -> Arc<Raster> {
    Arc::new(Raster { rev: Rev::mint(), w, h, tiles: tiles.into() })
}

/// A raster `w` x `h` with nothing on it.
pub fn clear_raster(w: u32, h: u32) -> Arc<Raster> {
    let [tw, th] = tiles_of(w, h);
    raster(w, h, vec![None; tw as usize * th as usize])
}

fn is_clear(t: &[u8]) -> bool {
    t.iter().all(|b| *b == 0)
}

/// Where a tile lies on a raster: its first texel, and how many of its columns and rows are on it.
struct Spot {
    x: usize,
    y: usize,
    cols: usize,
    rows: usize,
}

fn spot(i: usize, w: u32, h: u32) -> Spot {
    let tw = tiles_of(w, h)[0] as usize;
    let (x, y) = (i % tw * SIDE, i / tw * SIDE);
    Spot { x, y, cols: SIDE.min(w as usize - x), rows: SIDE.min(h as usize - y) }
}

/// A new tile of these bytes; None when they are clear.
fn tile(px: [u8; TILE_BYTES]) -> Option<Arc<Tile>> {
    (!is_clear(&px)).then(|| Arc::new(Tile { rev: Rev::mint(), px, sha256: OnceLock::new() }))
}

fn same_tile(a: &Option<Arc<Tile>>, b: &Option<Arc<Tile>>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

/// The same bytes.
fn reads_same(a: &Option<Arc<Tile>>, b: &Option<Arc<Tile>>) -> bool {
    same_tile(a, b) || matches!((a, b), (Some(a), Some(b)) if a.px == b.px)
}

/// The tiles of `img`. A tile whose bytes are all 0 is None; color under a clear texel is kept. With `was` (a raster of the
/// same size), a tile that reads the same stays `was`'s own, so only what changed is new.
pub fn raster_of(img: &Image, was: Option<&Arc<Raster>>) -> Arc<Raster> {
    let (w, h) = (img.width, img.height);
    let [tw, th] = tiles_of(w, h);
    let tiles = (0..tw as usize * th as usize).map(|i| {
        let s = spot(i, w, h);
        let mut px = [0; TILE_BYTES];
        for y in 0..s.rows {
            let from = ((s.y + y) * w as usize + s.x) * 4;
            px[y * ROW..][..s.cols * 4].copy_from_slice(&img.data[from..from + s.cols * 4]);
        }
        tile(px)
    });
    shared_raster(&raster(w, h, tiles.collect()), was)
}

/// `r` with each tile that reads the same as `was`'s there as `was`'s own, and `was` itself when all do.
pub fn shared_raster(r: &Arc<Raster>, was: Option<&Arc<Raster>>) -> Arc<Raster> {
    let Some(was) = was.filter(|was| was.w == r.w && was.h == r.h) else { return r.clone() };
    let mut all = true;
    let tiles: Tiles = r
        .tiles
        .iter()
        .zip(was.tiles.iter())
        .map(|(t, had)| {
            let same = reads_same(t, had);
            all &= same;
            if same { had.clone() } else { t.clone() }
        })
        .collect();
    if all { was.clone() } else { raster(r.w, r.h, tiles) }
}

/// Whether any texel of a raster is see-through.
pub fn sees_through(r: &Arc<Raster>) -> bool {
    r.tiles.iter().enumerate().any(|(i, t)| {
        let Some(t) = t else { return true };
        let s = spot(i, r.w, r.h);
        (0..s.rows).any(|y| t.px[y * ROW..][..s.cols * 4].as_chunks::<4>().0.iter().any(|p| p[3] < 255))
    })
}

/// The picture a raster holds.
pub fn image_of(r: &Arc<Raster>) -> Result<Image, SohError> {
    let mut img = Image::new(f64::from(r.w), f64::from(r.h), None)?;
    for (i, t) in r.tiles.iter().enumerate() {
        let Some(t) = t else { continue };
        let s = spot(i, r.w, r.h);
        for y in 0..s.rows {
            let to = ((s.y + y) * r.w as usize + s.x) * 4;
            img.data[to..to + s.cols * 4].copy_from_slice(&t.px[y * ROW..][..s.cols * 4]);
        }
    }
    Ok(img)
}

/// `r` with the tiles `changed` names (by place, row by row) in their new form, a tile's texels outside the raster clear;
/// every other tile stays the same, and so does one given the bytes it already has.
pub fn with_tiles(r: &Arc<Raster>, changed: &[(f64, Option<&[u8]>)]) -> Result<Arc<Raster>, SohError> {
    let mut tiles: Option<Tiles> = None;
    for (at, bytes) in changed {
        if at.fract() != 0.0 || !(0.0..r.tiles.len() as f64).contains(at) {
            return Err(SohError::new(format!("a {} x {} px layer has {} tiles; there is no tile {}", r.w, r.h, r.tiles.len(), to_js_string(*at))));
        }
        let i = *at as usize;
        let next = match bytes {
            None => None,
            Some(b) if b.len() != TILE_BYTES => return Err(SohError::new(format!("a tile is {SIDE} x {SIDE} texels, {TILE_BYTES} bytes, not {}", b.len()))),
            Some(b) => {
                let s = spot(i, r.w, r.h);
                let mut px = [0; TILE_BYTES];
                for y in 0..s.rows {
                    px[y * ROW..][..s.cols * 4].copy_from_slice(&b[y * ROW..][..s.cols * 4]);
                }
                tile(px)
            }
        };
        if !reads_same(&next, &r.tiles[i]) {
            tiles.get_or_insert_with(|| r.tiles.to_vec())[i] = next;
        }
    }
    Ok(tiles.map_or_else(|| r.clone(), |t| raster(r.w, r.h, t)))
}

/// The changes from `before` to `after`, file by file in name order; tiles are compared as pointers, never read.
pub fn pixel_delta(before: Option<&Pixels>, after: Option<&Pixels>) -> Vec<PixelDelta> {
    let files: JsSet<Text> = before.into_iter().chain(after).flat_map(|p| p.iter()).map(|(k, _)| k.clone()).collect();
    let mut files: Vec<(String, Text)> = files.iter().map(|k| (k.to_string(), k.clone())).collect();
    files.sort_by(|a, b| cmp_utf16(&a.0, &b.0));
    let mut out = vec![];
    for (_, file) in files {
        let at = |p: Option<&Pixels>| p.and_then(|p| p.get(&file)).cloned();
        let (p, q) = (at(before), at(after));
        let Some(q) = q else {
            out.push(PixelDelta { file, w: 0, h: 0, tiles: vec![] });
            continue;
        };
        if p.as_ref().is_some_and(|p| Arc::ptr_eq(p, &q)) {
            continue;
        }
        let old = p.filter(|p| p.w == q.w && p.h == q.h);
        let differs = |i: usize, t: &Option<Arc<Tile>>| !same_tile(t, old.as_ref().map_or(&None, |o| &o.tiles[i]));
        let tiles: Vec<_> = q.tiles.iter().enumerate().filter(|(i, t)| differs(*i, t)).map(|(i, t)| (i as u32, t.clone())).collect();
        if old.is_none() || !tiles.is_empty() {
            out.push(PixelDelta { file, w: q.w, h: q.h, tiles });
        }
    }
    out
}

/// `p` after the changes `d` (pixel_delta's): the same pixels, the tiles it didn't change shared.
pub fn apply_pixels(p: Option<&Pixels>, d: &[PixelDelta]) -> Pixels {
    let mut out: Pixels = p.cloned().unwrap_or_else(Rec::new);
    for x in d {
        if x.w == 0 && x.h == 0 {
            out.remove(&x.file);
            continue;
        }
        let base = out.get(&x.file).filter(|h| h.w == x.w && h.h == x.h).cloned().unwrap_or_else(|| clear_raster(x.w, x.h));
        let mut next = base.tiles.to_vec();
        for (i, t) in &x.tiles {
            next[*i as usize].clone_from(t);
        }
        out.insert(x.file.clone(), raster(x.w, x.h, next));
    }
    out
}
