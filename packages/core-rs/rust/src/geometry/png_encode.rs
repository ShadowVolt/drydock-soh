// SPDX-License-Identifier: MIT
//! A PNG encoder (geometry/png-encode.ts): 8-bit RGB (the renderer's images), 8-bit RGBA and 1- or 8-bit palette (color
//! type 3) images, all non-interlaced, one IDAT deflated with zlib-rs. RGB and RGBA rows use the Sub filter, which suits
//! flat-shaded and drawn images; palette rows are stored unfiltered (differences of palette indices mean nothing). The
//! decoder is png.rs. The original deflates with fflate, so its files have other bytes and the same pixels.

use crate::format::errors::SohError;
use crate::js::json::stringify;
use crate::planned::Makers;
use crate::wire::Value;
use zlib_rs::crc32::crc32 as crc32_from;
use zlib_rs::{Deflate, DeflateFlush};

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// How hard zlib works at a PNG: 6 unless a caller asks, so every file is written as it always was.
pub type PngLevel = f64;

#[derive(Clone, Default)]
pub struct EncodePngRgbaO {
    pub level: Option<PngLevel>,
}

/// CRC-32 (ISO 3309, as PNG uses it).
pub fn crc32(b: &[u8]) -> u32 {
    crc32_from(0, b)
}

/// What the original throws as a RangeError: a caller's mistake, not a refusal.
fn range(message: String) -> SohError {
    SohError { kind: "RangeError", ..SohError::new(message) }
}

/// Adds a chunk: length, type, data, and the CRC of type and data.
fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let from = out.len();
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let crc = crc32(&out[from..]);
    out.extend_from_slice(&crc.to_be_bytes());
}

/// `raw` as a zlib stream.
pub(crate) fn zlib(raw: &[u8], level: PngLevel) -> Vec<u8> {
    let mut z = Deflate::new(level as i32, true, 15);
    let mut scratch = vec![0; 64 << 10];
    let mut out = Vec::with_capacity(raw.len() / 4 + 64);
    loop {
        let (from, to) = (z.total_in() as usize, z.total_out());
        // A fresh stream with room to write into can't fail: an error here is a bug.
        let status = z.compress(&raw[from..], &mut scratch, DeflateFlush::Finish);
        assert!(status.is_ok(), "deflate failed: {status:?}");
        let made = (z.total_out() - to) as usize;
        out.extend_from_slice(&scratch[..made]);
        // With room left over, everything is out.
        if made < scratch.len() {
            return out;
        }
    }
}

/// PNG bytes of IHDR, any `extra` chunks, IDAT of `raw` and IEND.
fn assemble(width: u32, height: u32, color_type: u8, raw: &[u8], extra: &[(&[u8; 4], Vec<u8>)], bit_depth: u8, level: PngLevel) -> Vec<u8> {
    let mut ihdr = [0; 13];
    ihdr[..4].copy_from_slice(&width.to_be_bytes());
    ihdr[4..8].copy_from_slice(&height.to_be_bytes());
    ihdr[8] = bit_depth;
    ihdr[9] = color_type;
    let mut out = vec![0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];
    chunk(&mut out, b"IHDR", &ihdr);
    extra.iter().for_each(|(kind, data)| chunk(&mut out, kind, data));
    chunk(&mut out, b"IDAT", &zlib(raw, level));
    chunk(&mut out, b"IEND", &[]);
    out
}

/// Text as Latin-1 without NUL, one byte a character; None when it isn't.
fn latin1(text: &str) -> Option<Vec<u8>> {
    text.chars().map(|c| u8::try_from(c).ok().filter(|b| *b != 0)).collect()
}

/// `png` with one tEXt chunk (`keyword`, `text`) added straight after IHDR; the image data is untouched. The keyword is
/// 1-79 printable Latin-1 characters without leading, trailing or double spaces, and the text Latin-1 without NUL, as
/// PNG asks (PNG spec 11.3.4.3). The library hook reads `drydock-soh-sha256` to tell which design a thumbnail was made
/// for.
pub fn with_png_text(png: &[u8], keyword: &str, text: &str) -> Result<Vec<u8>, SohError> {
    let is_ihdr = png.len() >= 33 && png.starts_with(&[0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]) && &png[12..16] == b"IHDR" && png[8..12] == 13u32.to_be_bytes();
    if !is_ihdr {
        return Err(range("withPngText: not a PNG that starts with IHDR".into()));
    }
    let printable = |b: &u8| matches!(b, b' '..=b'~' | 0xa1..=0xff);
    let key = latin1(keyword).filter(|k| (1..=79).contains(&k.len()) && k.iter().all(printable) && k[0] != b' ' && !k.ends_with(b" ") && !k.windows(2).any(|w| w == b"  "));
    let Some(mut data) = key else {
        return Err(range(format!("withPngText: {} isn't a PNG text keyword", stringify(&Value::Str(keyword.into()), None))));
    };
    let Some(text) = latin1(text) else { return Err(range("withPngText: the text must be Latin-1 without NUL".into())) };
    data.push(0);
    data.extend_from_slice(&text);
    let mut out = Vec::with_capacity(png.len() + data.len() + 12);
    out.extend_from_slice(&png[..33]);
    chunk(&mut out, b"tEXt", &data);
    out.extend_from_slice(&png[33..]);
    Ok(out)
}

/// Scanlines of `px` (bpp bytes a pixel), each led by the Sub filter byte.
fn sub_filtered(stride: usize, bpp: usize, px: &[u8]) -> Vec<u8> {
    let mut raw = Vec::with_capacity(px.len() + px.len() / stride);
    for row in px.chunks_exact(stride) {
        raw.push(1); // Sub
        raw.extend_from_slice(&row[..bpp]);
        raw.extend(row[bpp..].iter().zip(row).map(|(x, a)| x.wrapping_sub(*a)));
    }
    raw
}

fn check_size(what: &str, width: u32, height: u32, got: usize, want: u64) -> Result<(), SohError> {
    if width == 0 || height == 0 || got as u64 != want {
        return Err(range(format!("{what}: {got} bytes is not a {width}×{height} image")));
    }
    Ok(())
}

/// PNG bytes of a width × height image from `rgb`, its rows top first, three bytes a pixel.
pub fn encode_png(width: u32, height: u32, rgb: &[u8]) -> Result<Vec<u8>, SohError> {
    if width == 0 || height == 0 || rgb.len() as u64 != u64::from(width) * u64::from(height) * 3 {
        return Err(range(format!("encodePng: {} bytes is not a {width}×{height} RGB image", rgb.len())));
    }
    Ok(assemble(width, height, 2, &sub_filtered(width as usize * 3, 3, rgb), &[], 8, 6.0))
}

/// PNG bytes (color type 6) of a width × height image from `rgba`, its rows top first, four bytes a pixel; `level` is
/// zlib's, 6 when left out.
pub fn encode_png_rgba(width: u32, height: u32, rgba: &[u8], o: &EncodePngRgbaO) -> Result<Vec<u8>, SohError> {
    check_size("encodePngRgba", width, height, rgba.len(), u64::from(width) * u64::from(height) * 4)?;
    Ok(assemble(width, height, 6, &sub_filtered(width as usize * 4, 4, rgba), &[], 8, o.level.unwrap_or(6.0)))
}

/// PNG bytes (color type 3) of a width × height image of palette `indices`, one byte a pixel, rows top first. `palette`
/// is r, g, b, a quadruples, at most 256; a tRNS chunk is written only when some entry isn't opaque, and only up to the
/// last such entry. `bit_depth` (8 when left out) 1 packs eight pixels a byte, high bit first (the palette then holds at
/// most 2); the game decodes that to a 1-bit QImage, an eighth of an 8-bit one's memory.
pub fn encode_png_indexed(width: u32, height: u32, indices: &[u8], palette: &[u8], bit_depth: Option<f64>) -> Result<Vec<u8>, SohError> {
    check_size("encodePngIndexed", width, height, indices.len(), u64::from(width) * u64::from(height))?;
    let depth = bit_depth.unwrap_or(8.0);
    if depth != 1.0 && depth != 8.0 {
        return Err(range(format!("encodePngIndexed: the bit depth is 1 or 8, not {}", crate::js::jsnum::to_js_string(depth))));
    }
    let n = palette.len() / 4;
    let most = if depth == 1.0 { 2 } else { 256 };
    if !palette.len().is_multiple_of(4) || n < 1 || n > most {
        let n = crate::js::jsnum::to_js_string(palette.len() as f64 / 4.0);
        return Err(range(format!("encodePngIndexed: a {depth}-bit palette holds 1 to {most} colors, not {n}")));
    }
    if let Some(i) = indices.iter().find(|i| usize::from(**i) >= n) {
        return Err(range(format!("encodePngIndexed: index {i} is past the {n}-color palette")));
    }
    let entries = palette.as_chunks::<4>().0;
    let mut extra = vec![(b"PLTE", entries.iter().flat_map(|e| [e[0], e[1], e[2]]).collect())];
    if let Some(last) = entries.iter().rposition(|e| e[3] != 255) {
        extra.push((b"tRNS", entries[..=last].iter().map(|e| e[3]).collect()));
    }
    let w = width as usize;
    let mut raw = Vec::with_capacity(indices.len() + height as usize);
    for row in indices.chunks_exact(w) {
        raw.push(0); // no filter; the unused low bits of a packed row's last byte stay 0
        if depth == 1.0 {
            raw.extend(row.chunks(8).map(|c| c.iter().enumerate().fold(0, |b, (x, i)| if *i != 0 { b | 0x80 >> x } else { b })));
        } else {
            raw.extend_from_slice(row);
        }
    }
    Ok(assemble(width, height, 3, &raw, &extra, depth as u8, 6.0))
}
