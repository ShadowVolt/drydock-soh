// SPDX-License-Identifier: MIT
//! A minimal PNG decoder for the images the game stores in parts (QImage written as PNG: silhouettes are 1-bit
//! palette images), geometry/png.ts. It handles non-interlaced PNGs of any standard color type and bit depth; anything
//! else, and broken data, is refused. CRCs and the data's checksum are not checked. Work and memory are bounded by what
//! the header asks for, checked before anything that size is made; no more is inflated than the rows need (past 64 KB of
//! data), and nothing when the data is too short to make them.

use crate::format::errors::{room, SohError};
use crate::planned::Makers;
use zlib_rs::{Inflate, InflateFlush, Status};

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// The most unfiltered image data decode_png takes on: 2^27 bytes, a 4096x8192 image at 8 bits a channel RGBA, or
/// 4096x4096 at 16.
pub const PNG_DECODE_LIMIT_BYTES: f64 = 134217728.0;

/// The most pixels: 2^25, 8192x4096. Packed rows are small beside what is made of them, so the bound is on the RGBA, 2^27
/// bytes, whatever the bit depth.
pub const PNG_DECODE_LIMIT_PIXELS: f64 = 33554432.0;

/// The longest side, in px: rows and columns, 8 times the largest picture Drydock writes (4096, RESIZE_LIMIT_MAX_PX).
pub const PNG_DECODE_LIMIT_SIDE: f64 = 32768.0;

/// Deflate's best: 258 bytes from 2 bits. Data that couldn't make an image even at this isn't inflated.
const DEFLATE_BEST: f64 = 1032.0;
/// Compressed data up to this long is inflated to its end, so what is broken after the image is refused too.
const INFLATE_AT_ONCE_BYTES: usize = 65536;

const SIGNATURE: [u8; 8] = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];

#[derive(Clone)]
pub struct DecodedPng {
    pub width: u32,
    pub height: u32,
    pub bit_depth: f64,
    pub color_type: f64,
    /// Unfiltered scanlines, without the filter byte: ceil(width * bitsPerPixel / 8) bytes each.
    pub rows: Vec<Vec<u8>>,
    /// PLTE as r, g, b triples; null when there is none.
    pub palette: Option<Vec<u8>>,
    /// tRNS contents; null when there is none.
    pub transparency: Option<Vec<u8>>,
}

/// The channels a pixel, for a color type that has this bit depth (PNG spec, table 11.1).
fn channels(color_type: u8, bit_depth: u8) -> Option<u32> {
    match (color_type, bit_depth) {
        (0, 1 | 2 | 4 | 8 | 16) | (3, 1 | 2 | 4 | 8) => Some(1),
        (2, 8 | 16) => Some(3),
        (4, 8 | 16) => Some(2),
        (6, 8 | 16) => Some(4),
        _ => None,
    }
}

fn u32_be(b: &[u8], at: usize) -> u32 {
    u32::from_be_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let (x, y, z) = (i32::from(a), i32::from(b), i32::from(c));
    let p = x + y - z;
    let (pa, pb, pc) = ((p - x).abs(), (p - y).abs(), (p - z).abs());
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

/// The first `need` bytes zlib data inflates to: fewer when it holds fewer, None when it is broken or cut short. The
/// checksum isn't looked at. Up to 64 KB of data is gone through to its end, though nothing past `need` is kept.
fn inflate_up_to(z: &[u8], need: usize) -> Option<Vec<u8>> {
    let [cmf, flg, ..] = *z else { return None };
    let head = u16::from_be_bytes([cmf, flg]);
    if cmf & 15 != 8 || cmf >> 4 > 7 || !head.is_multiple_of(31) || flg & 0x20 != 0 {
        return None;
    }
    let body = &z[2..z.len().max(6) - 4];
    let mut out = vec![0; need];
    let mut spare = Vec::new();
    let mut to = 0;
    let mut d = Inflate::new(false, 15);
    loop {
        let (read, made) = (d.total_in(), d.total_out());
        let into = if to < need {
            &mut out[to..]
        } else if z.len() <= INFLATE_AT_ONCE_BYTES {
            spare.resize(16384, 0);
            &mut spare[..]
        } else {
            return Some(out);
        };
        let status = d.decompress(&body[read as usize..], into, InflateFlush::NoFlush).ok()?;
        to += (d.total_out() - made) as usize;
        if status == Status::StreamEnd {
            out.truncate(to);
            return Some(out);
        }
        if d.total_in() == read && d.total_out() == made {
            return None;
        }
    }
}

/// A PNG's unfiltered rows. Refuses one over the limits above; `max_pixels` (PNG_DECODE_LIMIT_PIXELS when left out)
/// raises or lowers the pixel limit for a caller that makes more, or less, of each pixel than 4 bytes.
pub fn decode_png(png: &[u8], max_pixels: Option<f64>) -> Result<DecodedPng, SohError> {
    let max_pixels = max_pixels.unwrap_or(PNG_DECODE_LIMIT_PIXELS);
    if !png.starts_with(&SIGNATURE) {
        return Err(SohError::new("image is not a PNG"));
    }
    let mut pos = 8;
    let (mut ihdr, mut palette, mut transparency): (Option<&[u8]>, Option<&[u8]>, Option<&[u8]>) = (None, None, None);
    let mut idat_bytes = 0;
    let mut ended = false;
    while !ended {
        if pos + 12 > png.len() {
            return Err(SohError::new("PNG is truncated"));
        }
        let len = u32_be(png, pos) as usize;
        let kind = &png[pos + 4..pos + 8];
        let start = pos + 8;
        if len > png.len() - start - 4 {
            let name: String = kind.iter().map(|b| char::from(*b)).collect();
            return Err(SohError::new(format!("PNG chunk {name} is truncated")));
        }
        let data = &png[start..start + len];
        if ihdr.is_none() && kind != b"IHDR" {
            return Err(SohError::new("PNG does not start with IHDR"));
        }
        match kind {
            // One header only: the size counts made before decoding (pngSize) read the first, so a second can't change it.
            b"IHDR" if ihdr.is_some() => return Err(SohError::new("PNG has more than one IHDR chunk")),
            b"IHDR" => ihdr = Some(data),
            b"PLTE" => palette = Some(data),
            b"tRNS" => transparency = Some(data),
            b"IDAT" => idat_bytes += len,
            b"IEND" => ended = true,
            _ => {}
        }
        pos = start + len + 4;
    }
    let Some(ihdr) = ihdr.filter(|h| h.len() >= 13) else { return Err(SohError::new("PNG has no valid IHDR")) };
    let (width, height) = (u32_be(ihdr, 0), u32_be(ihdr, 4));
    let (bit_depth, color_type) = (ihdr[8], ihdr[9]);
    let Some(channels) = channels(color_type, bit_depth) else {
        return Err(SohError::new(format!("PNG color type {color_type} with bit depth {bit_depth} is not supported")));
    };
    if ihdr[10] != 0 || ihdr[11] != 0 {
        return Err(SohError::new("PNG uses an unknown compression or filter method"));
    }
    if ihdr[12] != 0 {
        return Err(SohError::new("interlaced PNGs are not supported"));
    }
    if width == 0 || height == 0 {
        return Err(SohError::new("PNG has no pixels"));
    }
    if color_type == 3 && palette.is_none_or(|p| !p.len().is_multiple_of(3)) {
        return Err(SohError::new("PNG palette is missing"));
    }

    let bits_per_pixel = u32::from(bit_depth) * channels;
    let (w, h) = (f64::from(width), f64::from(height));
    let stride = (w * f64::from(bits_per_pixel) / 8.0).ceil();
    let size = format!("PNG is too large to decode: {width}x{height}");
    if w > PNG_DECODE_LIMIT_SIDE || h > PNG_DECODE_LIMIT_SIDE {
        return Err(SohError::new(format!("{size} is over {PNG_DECODE_LIMIT_SIDE} pixels on a side")));
    }
    if w * h > max_pixels {
        return Err(SohError::new(format!("{size} is over {max_pixels} pixels")));
    }
    if stride * h > PNG_DECODE_LIMIT_BYTES {
        return Err(SohError::new(format!("{size} at {bits_per_pixel} bits a pixel is over {PNG_DECODE_LIMIT_BYTES} bytes")));
    }
    let too_short = || SohError::new("PNG image data is too short");
    if (stride + 1.0) * h > idat_bytes as f64 * DEFLATE_BEST {
        return Err(too_short());
    }
    let stride = stride as usize;
    let need = (stride + 1) * height as usize;
    room(need, need + idat_bytes)?;
    // The data's chunks, joined; walked again rather than listed, as a file may hold millions of empty ones.
    let mut z = Vec::with_capacity(idat_bytes);
    let mut at = 8;
    while z.len() < idat_bytes {
        let len = u32_be(png, at) as usize;
        if &png[at + 4..at + 8] == b"IDAT" {
            z.extend_from_slice(&png[at + 8..at + 8 + len]);
        }
        at += len + 12;
    }
    let raw = inflate_up_to(&z, need).ok_or_else(|| SohError::new("PNG image data does not inflate"))?;
    drop(z);
    if raw.len() < need {
        return Err(too_short());
    }

    let bpp = (bits_per_pixel as usize >> 3).max(1);
    let mut rows: Vec<Vec<u8>> = Vec::with_capacity(height as usize);
    let none = vec![0; stride];
    for (y, from) in raw.chunks_exact(stride + 1).enumerate() {
        let (filter, mut line) = (from[0], from[1..].to_vec());
        let prev = rows.last().unwrap_or(&none);
        match filter {
            0 => {}
            1 => (bpp..stride).for_each(|i| line[i] = line[i].wrapping_add(line[i - bpp])),
            2 => line.iter_mut().zip(prev).for_each(|(x, b)| *x = x.wrapping_add(*b)),
            3 => {
                for i in 0..stride {
                    let a = if i >= bpp { line[i - bpp] } else { 0 };
                    line[i] = line[i].wrapping_add(((u16::from(a) + u16::from(prev[i])) >> 1) as u8);
                }
            }
            4 => {
                for i in 0..stride {
                    let (a, c) = if i >= bpp { (line[i - bpp], prev[i - bpp]) } else { (0, 0) };
                    line[i] = line[i].wrapping_add(paeth(a, prev[i], c));
                }
            }
            _ => return Err(SohError::new(format!("PNG row {y} has unknown filter type {filter}"))),
        }
        rows.push(line);
    }
    Ok(DecodedPng {
        width,
        height,
        bit_depth: f64::from(bit_depth),
        color_type: f64::from(color_type),
        rows,
        palette: palette.map(<[u8]>::to_vec),
        transparency: transparency.map(<[u8]>::to_vec),
    })
}

/// Sample `i` of an unfiltered row at bit depth `d`.
fn sample_at(row: &[u8], d: u32, i: usize) -> u32 {
    match d {
        16 => u32::from(row[i * 2]) << 8 | u32::from(row[i * 2 + 1]),
        8 => u32::from(row[i]),
        _ => {
            let bit = i * d as usize;
            u32::from(row[bit >> 3]) >> (8 - d - (bit as u32 & 7)) & ((1 << d) - 1)
        }
    }
}

/// Pixel (x, y) as red, green, blue and alpha, each 0 to 1: a sample divided by its bit depth's maximum, so a component
/// is exactly 1 only when its sample is the maximum. A palette index past the palette's end is opaque black. tRNS makes
/// its palette entry partly transparent (type 3), or its one gray level or color fully transparent (types 0 and 2);
/// types 4 and 6 carry their own alpha.
pub fn pixel_rgba(img: &DecodedPng, x: u32, y: u32) -> [f64; 4] {
    let (row, d, x) = (&img.rows[y as usize][..], img.bit_depth as u32, x as usize);
    let max = f64::from((1u32 << d) - 1);
    let s = |i: usize| sample_at(row, d, i);
    let part = |i: usize| f64::from(s(i)) / max;
    // tRNS entry `i` as a 16-bit value (types 0 and 2).
    let t = img.transparency.as_deref();
    let trns = |t: &[u8], i: usize| u32::from(t[2 * i]) << 8 | u32::from(t[2 * i + 1]);
    match img.color_type as u32 {
        3 => {
            let k = s(x) as usize;
            let Some(p) = img.palette.as_deref().and_then(|p| p.get(3 * k..3 * k + 3)) else { return [0.0, 0.0, 0.0, 1.0] };
            let a = t.and_then(|t| t.get(k)).map_or(1.0, |a| f64::from(*a) / 255.0);
            [f64::from(p[0]) / 255.0, f64::from(p[1]) / 255.0, f64::from(p[2]) / 255.0, a]
        }
        0 => {
            let clear = t.is_some_and(|t| t.len() >= 2 && s(x) == trns(t, 0));
            [part(x), part(x), part(x), if clear { 0.0 } else { 1.0 }]
        }
        2 => {
            let clear = t.is_some_and(|t| t.len() >= 6 && (0..3).all(|k| s(3 * x + k) == trns(t, k)));
            [part(3 * x), part(3 * x + 1), part(3 * x + 2), if clear { 0.0 } else { 1.0 }]
        }
        4 => [part(2 * x), part(2 * x), part(2 * x), part(2 * x + 1)],
        _ => [part(4 * x), part(4 * x + 1), part(4 * x + 2), part(4 * x + 3)],
    }
}

/// Whether pixel (x, y) is opaque white: what QImage::pixel(...) == qRgb(255,255,255) tests after Qt loads the PNG. A
/// palette index past the palette's end is not white. tRNS makes its color (or palette entry) transparent.
pub fn is_opaque_white(img: &DecodedPng, x: u32, y: u32) -> bool {
    pixel_rgba(img, x, y) == [1.0; 4]
}
