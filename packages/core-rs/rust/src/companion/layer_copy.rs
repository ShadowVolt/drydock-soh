// SPDX-License-Identifier: MIT
//! Paint layers in a recovery copy (companion/layer-copy.ts): the pixels of the layers whose files on disk don't hold them
//! yet, kept in the copy's companion as deflated tiles in base64 (surface.unsavedLayers), beside the unsaved source images.
//! A tile is packed once for as long as it lives, so a copy made every minute and a half costs only the tiles changed since
//! the one before. A save never writes this, and it is read back only from a copy the host trusts, as the unsaved images
//! are: what it holds ends up in the textures folder. The deflated bytes are zlib-rs's, not fflate's; the tiles are the same.

use super::given::{list, num_list, obj, Out};
use super::placed_props::{from_base64, to_base64};
use super::surface_paint::{is_base64_text, is_layer_file, stack_files};
use crate::companion::{Raster, Rec, SurfaceEntry, Text, Tile, TILE_BYTES};
use crate::format::header::IMAGE_WRITE_LIMIT_PX;
use crate::js::json::{stringify, Key, Map};
use crate::js::jsstr::cmp_utf16_units;
use crate::model::args::is_int;
use crate::planned::Makers;
use crate::rev::Rev;
use crate::wire::Value;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock, PoisonError, Weak};
use zlib_rs::{Deflate, DeflateFlush, Inflate, InflateFlush, Status};

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// The most layer pixels one copy carries once unpacked: past it, the layers after it are left out.
pub const LAYER_COPY_BYTES: f64 = 512.0 * 1024.0 * 1024.0;
/// The most its text takes, a third again of 256 MB.
const LAYER_COPY_TEXT: f64 = (256_u64 * 1024 * 1024).div_ceil(3) as f64 * 4.0;
/// A tile that won't pack takes its own length, deflate's few bytes a block more, and a third again as base64.
const TILE_TEXT: usize = (TILE_BYTES + 256).div_ceil(3) * 4;
const TILE_PX: u32 = 64;
/// No zlib header, and deflate's own window.
const WINDOW_BITS: u8 = 15;

/// The most a copy's layers take as text.
pub fn layer_copy_text() -> f64 {
    LAYER_COPY_TEXT
}

#[derive(Clone, Default)]
pub struct PackLayersO {
    pub bytes: Option<f64>,
    pub text: Option<f64>,
}

#[derive(Clone)]
pub struct PackLayersResult {
    pub layers: Map,
    pub left: Vec<Text>,
}

/// The packed text of each tile that still lives, by its number.
struct Packed {
    of: HashMap<Rev, (Weak<Tile>, Arc<str>)>,
    /// How many there may be before those of dead tiles are cleared out.
    most: usize,
}

fn packed() -> &'static Mutex<Packed> {
    static PACKED: OnceLock<Mutex<Packed>> = OnceLock::new();
    PACKED.get_or_init(|| Mutex::new(Packed { of: HashMap::new(), most: 1024 }))
}

/// A tile's deflated bytes as base64, worked out once.
fn packed_tile(t: &Arc<Tile>) -> Arc<str> {
    let mut p = packed().lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((_, s)) = p.of.get(&t.rev) {
        return s.clone();
    }
    if p.of.len() >= p.most {
        p.of.retain(|_, (t, _)| t.strong_count() > 0);
        p.most = (p.of.len() * 2).max(1024);
    }
    let s: Arc<str> = to_base64(&deflated(&t.px)).into();
    p.of.insert(t.rev, (Arc::downgrade(t), s.clone()));
    s
}

/// A tile's bytes as a bare deflate stream.
pub(crate) fn deflated(px: &[u8]) -> Vec<u8> {
    let mut z = Deflate::new(1, false, WINDOW_BITS);
    let (mut out, mut scratch) = (vec![], vec![0; TILE_BYTES + 256]);
    loop {
        let (from, to) = (z.total_in() as usize, z.total_out());
        // A fresh stream with room to write into can't fail: an error here is a bug.
        let status = z.compress(&px[from..], &mut scratch, DeflateFlush::Finish);
        assert!(status.is_ok(), "deflate failed: {status:?}");
        out.extend_from_slice(&scratch[..(z.total_out() - to) as usize]);
        if status == Ok(Status::StreamEnd) {
            return out;
        }
    }
}

/// How many tiles of `pixels`' layers `files` packLayers still has to pack: those not packed before, about a millisecond each.
pub fn tiles_to_pack(pixels: Option<&Rec<Arc<Raster>>>, files: &[Text]) -> f64 {
    let p = packed().lock().unwrap_or_else(PoisonError::into_inner);
    let tiles = files.iter().filter_map(|f| pixels?.get(f)).flat_map(|r| r.tiles.iter().flatten());
    tiles.map(|t| t.rev).filter(|r| !p.of.contains_key(r)).collect::<HashSet<Rev>>().len() as f64
}

/// The layers `files` of `entry` as a copy keeps them, and the files left out for want of room.
pub fn pack_layers(entry: &Arc<SurfaceEntry>, files: &[Text], o: &PackLayersO) -> PackLayersResult {
    let mut out = PackLayersResult { layers: Map::new(), left: vec![] };
    let mut files: Vec<(Vec<u16>, &Text)> = files.iter().map(|f| (f.to_units(), f)).collect();
    files.sort_by(|a, b| cmp_utf16_units(&a.0, &b.0));
    files.dedup_by(|a, b| a.1 == b.1);
    let (mut bytes, mut text) = (0.0, 0.0);
    for (_, file) in files {
        let Some(r) = entry.pixels.as_ref().and_then(|p| p.get(file)) else { continue };
        let (mut tiles, mut b, mut n) = (Map::new(), 0.0, 0.0);
        for (i, t) in r.tiles.iter().enumerate().filter_map(|(i, t)| Some((i, t.as_ref()?))) {
            let s = packed_tile(t);
            b += TILE_BYTES as f64;
            n += s.len() as f64;
            tiles.insert(i.to_string(), Value::Str(s.to_string()));
        }
        if bytes + b > o.bytes.unwrap_or(LAYER_COPY_BYTES) || text + n > o.text.unwrap_or(LAYER_COPY_TEXT) {
            out.left.push(file.clone());
            continue;
        }
        bytes += b;
        text += n;
        out.layers.insert_key(file.clone(), Out::new().put("size", num_list(&[f64::from(r.w), f64::from(r.h)])).put("tiles", Value::Obj(tiles)).done());
    }
    out
}

/// The pixels of one packed tile. A byte more than a tile is made room for, so data that unpacks to too much shows.
fn unpacked_tile(text: &str) -> Option<Box<[u8; TILE_BYTES]>> {
    let bytes = from_base64(text);
    let mut out = vec![0; TILE_BYTES + 1];
    let mut z = Inflate::new(false, WINDOW_BITS);
    let status = z.decompress(&bytes, &mut out, InflateFlush::Finish).ok()?;
    if status != Status::StreamEnd || z.total_out() != TILE_BYTES as u64 {
        return None;
    }
    out.truncate(TILE_BYTES);
    out.into_boxed_slice().try_into().ok()
}

/// One layer as pack_layers wrote it, or None for anything else. `room`: the bytes it may take unpacked.
fn unpacked(v: &Value, room: f64) -> Option<(Arc<Raster>, f64)> {
    let m = obj(v)?;
    let side = |v: &Value| is_int(Some(v), 1.0, f64::from(IMAGE_WRITE_LIMIT_PX)).map(|x| x as u32);
    let [w, h] = list(m.get("size"))? else { return None };
    let (w, h) = (side(w)?, side(h)?);
    let given = m.get("tiles").and_then(obj)?;
    let count = (w.div_ceil(TILE_PX) * h.div_ceil(TILE_PX)) as usize;
    let mut tiles: Vec<Option<Arc<Tile>>> = vec![None; count];
    let mut bytes = 0.0;
    for (k, text) in given.iter() {
        let at: usize = k.as_str().filter(|k| (1..=4).contains(&k.len()) && k.bytes().all(|b| b.is_ascii_digit()))?.parse().ok()?;
        let Value::Str(text) = text else { return None };
        if at >= count || text.len() > TILE_TEXT || !is_base64_text(text) {
            return None;
        }
        bytes += TILE_BYTES as f64;
        if bytes > room {
            return None;
        }
        tiles[at] = Some(Arc::new(Tile { rev: Rev::mint(), px: *unpacked_tile(text)?, sha256: OnceLock::new() }));
    }
    Some((Arc::new(Raster { rev: Rev::mint(), w, h, tiles: tiles.into() }), bytes))
}

/// Reads a trusted copy's layers for the files `entry`'s stacks name; a warning for each it can't use.
pub fn unpack_layers(raw: &Value, entry: &Arc<SurfaceEntry>, warnings: &mut Vec<String>) -> Rec<Arc<Raster>> {
    let mut out = Rec::new();
    if *raw == Value::Undef {
        return out;
    }
    let Some(raw) = obj(raw) else {
        warnings.push("Left out the unsaved paint layers: they can't be read.".to_owned());
        return out;
    };
    let named: HashSet<Text> = entry.stacks.iter().flat_map(|s| s.values()).flat_map(stack_files).collect();
    let mut room = LAYER_COPY_BYTES;
    for (file, v) in raw.iter() {
        let good = is_layer_file(&super::given::text_value(file)) && named.contains(file);
        match good.then(|| unpacked(v, room)).flatten() {
            Some((raster, bytes)) => {
                room -= bytes;
                out.insert(file.clone(), raster);
            }
            None => warnings.push(format!("Left out the unsaved paint of layer {}: it can't be read.", quoted_key(file))),
        }
    }
    out
}

/// A key as JSON.stringify quotes it.
pub(super) fn quoted_key(k: &Key) -> String {
    stringify(&super::given::text_value(k), None)
}
