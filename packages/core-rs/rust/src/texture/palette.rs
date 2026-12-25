// SPDX-License-Identifier: MIT
//! The palette report: what each of a design's 15 texture slots holds, how many faces use it (the faces of every door,
//! landing gear, lift and turret state included), and what its image costs against the game's limits. Images count against
//! the 120,000,000-byte memory limit at their decoded QImage size (checks/memory.rs palette_image_bytes: 4 bytes a pixel
//! for RGBA, 1 for an indexed PNG, 1 bit for a 1-bit PNG; an image past 2048 px at the 32-bit size Finalize scales it to)
//! and against the 14,000,000-byte compressed limit at about their PNG size; over either blocks Finalize
//! (OpenShoresMain@1c4a45c src/lib/data/designs/auscreport.cpp:389-397, 411-414).

use crate::checks::data::{MAX_COMPRESSED_BYTES, MAX_MEMORY_BYTES};
use crate::checks::memory::palette_image_bytes;
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::header::{shown_slot, DESIGNER_IMAGE_LIMIT_PX, IMAGE_WRITE_LIMIT_PX, LIBRARY_TEXTURE_COUNT};
use crate::format::parts::PartId;
use crate::geometry::png::{decode_png, pixel_rgba};
use crate::js::jsnum::js_max;
use crate::knowledge::textures::library_texture_name;
use crate::planned::Makers;
use crate::render::library::GivenFile;
use crate::texture::image::{byte_of, resize_to_limit};
use crate::texture::image_size::library_size;
use crate::vec3::Vec2;
use std::collections::HashMap;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// One texture palette slot, as slotReport gives it.
#[derive(Clone)]
pub struct SlotRow {
    pub slot: u8,
    /// 'custom': it holds an image; 'library': a library texture; 'empty': no image and an id outside the library.
    pub kind: SlotRowKind,
    /// The library texture id the slot stores (custom slots store one too, usually 0).
    pub lib_id: Option<u16>,
    /// A custom image's [width, height].
    pub size: Option<Vec2>,
    /// A custom image's PNG size in bytes.
    pub bytes: Option<f64>,
    /// A custom image's decoded size in the game (QImage::sizeInBytes): 4 bytes a pixel for RGBA, 1 for indexed, 1 bit for 1-bit; past 2048 px, as Finalize scales it.
    pub memory_bytes: Option<f64>,
    /// memoryBytes as a share (0-1) of the 120,000,000-byte memory limit.
    pub memory_share: Option<f64>,
    /// bytes as a share (0-1) of the 14,000,000-byte compressed-size limit (PNG data barely compresses further).
    pub compressed_share: Option<f64>,
    /// Faces whose texture index is this slot, counting each door, gear, lift and turret state's faces.
    pub faces: f64,
    /// The image is over 2048 px: the game scales it down to fit 2048 px when it opens or finalizes the design.
    pub over_designer_limit: bool,
    /// The image is over IMAGE_WRITE_LIMIT_PX, the size Drydock writes up to.
    pub over_write_limit: bool,
    /// A custom image that matches library texture `duplicateOfLibrary` (pixel for pixel, or by perceptual hash when the sizes differ and it is at least 9 x 8).
    pub duplicate_of_library: Option<f64>,
    /// About the slot: a library match, or that the library wasn't there to check against.
    pub note: Option<String>,
}

named! {
    /// One texture palette slot, as slotReport gives it.
    pub enum SlotRowKind {
        Library = "library",
        Custom = "custom",
        Empty = "empty",
    }
}

/// A library texture's file by id, None when the id has none (render/library.rs `bundled_library_texture`).
pub type LibraryLookup<'a> = Box<dyn Fn(PartId) -> Option<Arc<GivenFile>> + 'a>;

pub struct SlotReportOpts<'a> {
    pub library: Option<Option<LibraryLookup<'a>>>,
}

/// Every texture palette slot of `d`, in order: what it holds, the faces that use it and what its image costs.
pub fn slot_report(d: &Arc<Design>, opts: Option<&SlotReportOpts<'_>>) -> Result<Vec<SlotRow>, SohError> {
    let palette = &d.head.header.slots;
    let mut faces = [0u32; 15];
    for m in d.parts.iter().flat_map(|p| p.meshes()) {
        for f in 0..m.faces() {
            faces[slot_of(m.attr(f)) as usize] += 1;
        }
    }
    let library = opts.and_then(|o| o.library.as_ref());
    // The library's files, asked for when first needed.
    let mut had: HashMap<u16, Option<Arc<GivenFile>>> = HashMap::new();
    let mut rows = Vec::with_capacity(palette.len());
    for (k, s) in palette.iter().enumerate() {
        let mut row = SlotRow {
            slot: k as u8,
            kind: if s.tex_lib_id >= LIBRARY_TEXTURE_COUNT { SlotRowKind::Empty } else { SlotRowKind::Library },
            lib_id: Some(s.tex_lib_id),
            size: None,
            bytes: None,
            memory_bytes: None,
            memory_share: None,
            compressed_share: None,
            faces: f64::from(faces[k]),
            over_designer_limit: false,
            over_write_limit: false,
            duplicate_of_library: None,
            note: None,
        };
        if let Some(png) = s.image.as_ref().map(|i| &i.png.bytes).filter(|b| b.len() >= 24) {
            let at = |i: usize| f64::from(u32::from_be_bytes([png[i], png[i + 1], png[i + 2], png[i + 3]]));
            let (w, h, bytes) = (at(16), at(20), png.len() as f64);
            let memory = palette_image_bytes(Some(png));
            match library {
                Some(Some(lookup)) => {
                    if let Some(dup) = library_match(png, lookup, &mut had)? {
                        row.duplicate_of_library = Some(f64::from(dup));
                        row.note = Some(format!("matches library texture {dup} ({}); a library slot stores no image, so it would cost no memory", library_texture_name(dup)));
                    }
                }
                Some(None) => row.note = Some("the bundled library textures couldn't be read, so this image wasn't checked against them".to_owned()),
                None => {}
            }
            let over = |limit: u32| w > f64::from(limit) || h > f64::from(limit);
            row.kind = SlotRowKind::Custom;
            row.size = Some([w, h]);
            row.bytes = Some(bytes);
            row.memory_bytes = Some(memory);
            row.memory_share = Some(memory / MAX_MEMORY_BYTES);
            row.compressed_share = Some(bytes / MAX_COMPRESSED_BYTES);
            row.over_designer_limit = over(DESIGNER_IMAGE_LIMIT_PX);
            row.over_write_limit = over(IMAGE_WRITE_LIMIT_PX);
        }
        rows.push(row);
    }
    Ok(rows)
}

/// The slot a face shows, read in place from its attribute block (m_TexIndex, after the has-what byte and m_ColorTheme).
fn slot_of(attr: &[u8]) -> u8 {
    let has = attr.first().copied().unwrap_or(0);
    shown_slot(if has & 0x02 != 0 { attr.get(if has & 0x01 != 0 { 2 } else { 1 }).copied() } else { None })
}

/// The hash's grid: box averages this many across and down.
const GRID_W: usize = 9;
const GRID_H: usize = 8;

/// An image's size, its perceptual hash (None for one too small to fill the hash's grid) and its mean color. A library
/// file keeps its own (`GivenFile.look`), so that decoding them all is done once and their pixels aren't kept.
#[derive(Clone, Copy, PartialEq)]
pub struct PictureLook {
    w: u32,
    h: u32,
    hash: Option<u64>,
    mean: [f64; 3],
}

/// An image's pixels and its difference hash: a 9×8 box-averaged gray thumbnail, one bit per neighbor pair (left brighter
/// than right), so the same picture at another size hashes the same or within a bit or two. An image under 9 wide or 8
/// high can't fill the grid: its empty cells would hash as dark ones, so it has no hash, and is compared by its own pixels
/// only.
fn pixels_of(png: &[u8]) -> Option<(PictureLook, Vec<u8>)> {
    let img = decode_png(png, Some(4096.0 * 4096.0)).ok()?;
    let (w, h) = (img.width, img.height);
    let mut px = Vec::with_capacity(w as usize * h as usize * 4);
    let (mut gray, mut count) = ([0.0; GRID_W * GRID_H], [0.0; GRID_W * GRID_H]);
    let mut mean = [0.0; 3];
    for y in 0..h {
        for x in 0..w {
            let c = pixel_rgba(&img, x, y).map(|v| byte_of(v * 255.0));
            px.extend(c);
            let cell = (u64::from(y) * 8 / u64::from(h)) as usize * GRID_W + (u64::from(x) * 9 / u64::from(w)) as usize;
            let [r, g, b, a] = c.map(f64::from);
            gray[cell] += (0.299 * r + 0.587 * g + 0.114 * b) * (a / 255.0);
            count[cell] += 1.0;
            for (m, v) in mean.iter_mut().zip([r, g, b]) {
                *m += v;
            }
        }
    }
    let mean = mean.map(|m| m / (f64::from(w) * f64::from(h)));
    let hash = (w as usize >= GRID_W && h as usize >= GRID_H).then(|| {
        let at = |k: usize| gray[k] / js_max(1.0, count[k]);
        (0..64).fold(0u64, |hash, k| hash << 1 | u64::from(at(k / 8 * GRID_W + k % 8) > at(k / 8 * GRID_W + k % 8 + 1)))
    });
    Some((PictureLook { w, h, hash, mean }, px))
}

/// Hashes this close (bits of 64), with mean colors this close (0-255 a channel), count as the same picture.
const HASH_BITS: u32 = 3;
const MEAN_DIFF: f64 = 12.0;

/// A library texture this many times as high as it is wide (122 to 128 are 32 times) is only compared with an image at
/// least this tall: decoding the seven takes twice as long as all the others, and a copy of one, shrunk to the palette's
/// 2048 px, is still a long strip.
const TALL: f64 = 4.0;

/// A library file's pixels; of one over the palette's limit, those a copy in the palette would have, shrunk to it.
fn library_pixels(id: u16, file: &GivenFile) -> Result<Option<(PictureLook, Vec<u8>)>, SohError> {
    let [w, h] = library_size(PartId(id));
    Ok(if js_max(w, h) > f64::from(IMAGE_WRITE_LIMIT_PX) { pixels_of(&resize_to_limit(&file.bytes, None)?.png) } else { pixels_of(&file.bytes) })
}

/// The library texture `png` matches, or None: pixel for pixel at the same size, else by perceptual hash.
fn library_match(png: &[u8], lookup: &LibraryLookup, had: &mut HashMap<u16, Option<Arc<GivenFile>>>) -> Result<Option<u16>, SohError> {
    let Some((me, px)) = pixels_of(png) else { return Ok(None) };
    let mut looks: Vec<(u16, PictureLook, Arc<GivenFile>)> = vec![];
    for id in 0..LIBRARY_TEXTURE_COUNT {
        let [w, h] = library_size(PartId(id));
        if h >= TALL * w && f64::from(me.h) < TALL * f64::from(me.w) {
            continue;
        }
        let Some(file) = had.entry(id).or_insert_with(|| lookup(PartId(id))) else { continue };
        let look = match file.look.get() {
            Some(l) => *l,
            None => {
                let l = library_pixels(id, file)?.map(|(l, _)| l);
                *file.look.get_or_init(|| l)
            }
        };
        looks.extend(look.map(|l| (id, l, file.clone())));
    }
    // The same pixels have the same look, so only one of the same look is decoded again.
    for (id, _, file) in looks.iter().filter(|(_, l, _)| *l == me) {
        if library_pixels(*id, file)?.is_some_and(|(_, theirs)| theirs == px) {
            return Ok(Some(*id));
        }
    }
    let Some(hash) = me.hash else { return Ok(None) };
    let sized = |l: &PictureLook| l.w == me.w && l.h == me.h;
    let alike = |l: &PictureLook| !sized(l) && l.hash.is_some_and(|x| (x ^ hash).count_ones() <= HASH_BITS) && (0..3).all(|k| (l.mean[k] - me.mean[k]).abs() <= MEAN_DIFF);
    Ok(looks.iter().find(|(_, l, _)| alike(l)).map(|(id, ..)| *id))
}
