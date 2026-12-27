// SPDX-License-Identifier: MIT
//! Reading and measuring a picture, a drawing or a photo: its pixels, a region enlarged with a ruler, the edges along a
//! line, and an outline station by station. A picture is a PNG (png.rs) or a JPEG (zune-jpeg), turned upright where a photo
//! says how the camera was held. The picture's top left corner is (0, 0), and pixel n covers n to n + 1. Clear pixels are
//! read as laid over white. Nothing is guessed: what can't be told from the picture is said to be unclear.

use crate::companion::Depth;
use crate::fit::outline::MASK_THRESHOLD;
use crate::format::errors::{room, SohError};
use crate::geometry::png::{decode_png, pixel_rgba, PNG_DECODE_LIMIT_PIXELS, PNG_DECODE_LIMIT_SIDE};
use crate::texture::font::text_width;
use crate::texture::image::{png_size, Image, PngOptions, Rgba};
use crate::vec3::{add, distance, dot, length, sub, Vec3};
use zune_core::bytestream::ZCursor;
use zune_core::colorspace::ColorSpace;
use zune_core::options::DecoderOptions;
use zune_jpeg::errors::DecodeErrors;
use zune_jpeg::JpegDecoder;

/// The longer side of an enlarged region with its ruler, in pixels, when none is asked for; the least and the most.
const ZOOM_SIDE: f64 = 1024.0;
const ZOOM_SIDES: std::ops::RangeInclusive<f64> = 64.0..=2048.0;
/// The most a contrast can be: black against white.
const MOST_CONTRAST: f64 = 441.0;
/// The stations of an outline when none are asked for, and the most.
const STATIONS: usize = 24;
const MOST_STATIONS: f64 = 1000.0;
/// A gap is faint when this share of its pixels differs from the background by a quarter of the contrast; one of a pixel or
/// two is no more than a soft line, and isn't told.
const TRACES: f64 = 0.2;
const FAINT_GAP: f64 = 3.0;
/// Over this share of unsure edge an outline is unclear.
const UNSURE: f64 = 1.0 / 3.0;
/// With more steps between shape and background than this for each pixel, what was found is grain and no shape.
const GRAIN: f64 = 0.3;
/// Pixels of the shape, no more than this many together and nothing else within two pixels of them, are grain of the paper. A
/// thin line is longer.
const SPECK: usize = 4;
/// Under this share of a piece's full color a pixel beside it is ground, and a rise of less than it from one pixel to the next
/// is the piece's own color.
const TAIL: f64 = 0.05;
/// The most pixels an edge is followed into a piece in search of its full color.
const RAMP: usize = 32;
/// Two faint pixels closer than this share of the full color are level with each other.
const LEVEL: f64 = 0.01;

/// RGBA, 4 bytes a pixel, rows from the top: the colors laid over white, the fourth byte the picture's own alpha.
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// One edge a line crosses: its place, how far along the line, and the colors on either side.
pub struct PictureEdge {
    pub at: [f64; 2],
    pub along: f64,
    pub before: [f64; 3],
    pub after: [f64; 3],
}

/// Where the shape is along one row or column of pixels: from and to of each piece, and of each gap between two pieces that
/// holds faint traces of something, so that it may be a pale part of the shape and no gap.
pub struct OutlineStation {
    pub at: f64,
    pub spans: Vec<[f64; 2]>,
    pub faint: Vec<[f64; 2]>,
}

pub struct PictureOutline {
    pub background: [f64; 3],
    /// The share of the edge that is no clear step.
    pub unsure: f64,
    pub stations: Vec<OutlineStation>,
}

pub enum Outlined {
    Clear(PictureOutline),
    Unclear(String),
}

#[derive(Default)]
pub struct OutlineOptions {
    pub columns: bool,
    pub stations: Option<f64>,
    pub every: Option<f64>,
    pub range: Option<[f64; 2]>,
    pub background: Option<[f64; 2]>,
    pub contrast: Option<f64>,
}

fn refused<T>(why: impl Into<String>) -> Result<T, SohError> {
    Err(SohError::new(why))
}

// ------------------------------------------------------------------ reading

pub fn is_jpeg(file: &[u8]) -> bool {
    file.starts_with(&[0xff, 0xd8, 0xff])
}

fn check_size(w: f64, h: f64) -> Result<(), SohError> {
    if w < 1.0 || h < 1.0 {
        return refused("the picture has no pixels");
    }
    if w > PNG_DECODE_LIMIT_SIDE || h > PNG_DECODE_LIMIT_SIDE || w * h > PNG_DECODE_LIMIT_PIXELS {
        return refused(format!("the picture is too large: {w} x {h} pixels, where at most {PNG_DECODE_LIMIT_PIXELS} pixels in all and {PNG_DECODE_LIMIT_SIDE} a side can be read"));
    }
    Ok(())
}

fn not_jpeg(e: &DecodeErrors) -> SohError {
    SohError::new(if e.is_recoverable_eof() { "the JPEG is cut short".to_owned() } else { format!("the JPEG can't be read: {e}") })
}

type Jpeg<'a> = JpegDecoder<ZCursor<&'a [u8]>>;

/// A JPEG with its header read, its size as stored, and how it is to be turned (EXIF, 1 to 8).
fn open_jpeg(file: &[u8]) -> Result<(Jpeg<'_>, [u32; 2], u8), SohError> {
    // Sizes are refused in our own words, so the reader's limits are the format's.
    let options = DecoderOptions::new_safe().set_max_width(65535).set_max_height(65535).jpeg_set_out_colorspace(ColorSpace::RGBA);
    let mut d = JpegDecoder::new_with_options(ZCursor::new(file), options);
    d.decode_headers().map_err(|e| not_jpeg(&e))?;
    let Some((w, h)) = d.dimensions() else { return refused("the JPEG has no size") };
    check_size(w as f64, h as f64)?;
    let way = d.exif().and_then(|e| orientation(e)).unwrap_or(1);
    Ok((d, [w as u32, h as u32], way))
}

/// How a photo is to be turned, from its EXIF data (a TIFF file whose first list may hold tag 0x112); None when it doesn't say.
fn orientation(exif: &[u8]) -> Option<u8> {
    let big = match exif.get(..4)? {
        b"MM\0*" => true,
        b"II*\0" => false,
        _ => return None,
    };
    let n16 = |at: usize| exif.get(at..at + 2).map(|b| if big { u16::from_be_bytes([b[0], b[1]]) } else { u16::from_le_bytes([b[0], b[1]]) });
    let (a, b) = (n16(4)?, n16(6)?);
    let list = if big { u32::from(a) << 16 | u32::from(b) } else { u32::from(b) << 16 | u32::from(a) } as usize;
    // Past the end, and so far that adding to it could pass the largest address.
    if list >= exif.len() {
        return None;
    }
    let entry = (0..usize::from(n16(list)?)).map(|i| list + 2 + 12 * i).find(|e| n16(*e) == Some(0x112))?;
    u8::try_from(n16(entry + 8)?).ok().filter(|o| (1..=8).contains(o))
}

/// A picture's [width, height] as it is seen, from its header.
pub fn picture_size(file: &[u8]) -> Result<[f64; 2], SohError> {
    if !is_jpeg(file) {
        return png_size(file).map_err(|_| SohError::new("the file isn't a PNG or JPEG picture"));
    }
    let (_, [w, h], way) = open_jpeg(file)?;
    Ok(if way > 4 { [h, w] } else { [w, h] }.map(f64::from))
}

/// The whole picture. Refuses one over png.rs' limits before it is unpacked.
pub fn read(file: &[u8]) -> Result<Picture, SohError> {
    let [w, h] = picture_size(file)?;
    check_size(w, h)?;
    if is_jpeg(file) { read_jpeg(file) } else { read_png(file) }
}

fn read_png(file: &[u8]) -> Result<Picture, SohError> {
    let img = decode_png(file, None)?;
    let n = img.width as usize * img.height as usize * 4;
    room(n, 0)?;
    let mut pixels = Vec::with_capacity(n);
    for (y, row) in img.rows.iter().enumerate() {
        match (img.bit_depth as u8, img.color_type as u8) {
            (8, 2) if img.transparency.is_none() => pixels.extend(row.as_chunks::<3>().0.iter().flat_map(|p| [p[0], p[1], p[2], 255])),
            (8, 6) => pixels.extend(row.as_chunks::<4>().0.iter().flat_map(|p| if p[3] == 255 { *p } else { over_white(p.map(|v| f64::from(v) / 255.0)) })),
            _ => pixels.extend((0..img.width).flat_map(|x| over_white(pixel_rgba(&img, x, y as u32)))),
        }
    }
    Ok(Picture { width: img.width, height: img.height, pixels })
}

fn over_white([r, g, b, a]: [f64; 4]) -> [u8; 4] {
    let c = |v: f64| (255.0 * (v * a + 1.0 - a)).round() as u8;
    [c(r), c(g), c(b), (255.0 * a).round() as u8]
}

fn read_jpeg(file: &[u8]) -> Result<Picture, SohError> {
    let (mut d, [w, h], way) = open_jpeg(file)?;
    let n = w as usize * h as usize * 4;
    // A progressive one is held whole twice over as it is read, at two bytes for each of its (up to four) colors.
    room(n * 2, if d.buffers_all_coefficients() == Some(false) { 0 } else { n * 4 })?;
    // One that ends early is refused, where the reader would otherwise fill the rest with gray.
    d.set_incremental_mode(true);
    let pixels = d.decode().map_err(|e| not_jpeg(&e))?;
    drop(d);
    if pixels.len() != n {
        return refused("the JPEG can't be read: its pixels don't fill its size");
    }
    Ok(upright(Picture { width: w, height: h, pixels }, way))
}

/// A photo turned as its EXIF orientation says: 2 to 4 mirrored or turned half round, 5 to 8 with its sides changed over.
fn upright(p: Picture, way: u8) -> Picture {
    if way < 2 {
        return p;
    }
    let (w, h) = (p.width, p.height);
    let (width, height) = if way > 4 { (h, w) } else { (w, h) };
    let mut pixels = Vec::with_capacity(p.pixels.len());
    for y in 0..height {
        for x in 0..width {
            let (sx, sy) = match way {
                2 => (w - 1 - x, y),
                3 => (w - 1 - x, h - 1 - y),
                4 => (x, h - 1 - y),
                5 => (y, x),
                6 => (y, h - 1 - x),
                7 => (w - 1 - y, h - 1 - x),
                _ => (w - 1 - y, x),
            };
            pixels.extend(p.at(sx as usize, sy as usize));
        }
    }
    Picture { width, height, pixels }
}

impl Picture {
    fn at(&self, x: usize, y: usize) -> [u8; 4] {
        let i = (y * self.width as usize + x) * 4;
        [self.pixels[i], self.pixels[i + 1], self.pixels[i + 2], self.pixels[i + 3]]
    }

    fn color(&self, x: usize, y: usize) -> Color {
        let [r, g, b, _] = self.at(x, y);
        [r, g, b].map(f64::from)
    }

    /// A region [x, y, width, height] as whole pixels, x0 y0 x1 y1: those it cuts are in it.
    fn region(&self, r: [f64; 4]) -> Result<[u32; 4], SohError> {
        let [x, y, w, h] = r;
        let said = format!("the region [{x}, {y}, {w}, {h}]");
        if !r.iter().all(|v| v.is_finite()) || w <= 0.0 || h <= 0.0 {
            return refused(format!("{said} has no size; it is [x, y, width, height] in pixels"));
        }
        if x < 0.0 || y < 0.0 || x + w > f64::from(self.width) || y + h > f64::from(self.height) {
            return refused(format!("{said} is not inside the picture, which is {} x {} pixels", self.width, self.height));
        }
        Ok([x.floor() as u32, y.floor() as u32, (x + w).ceil() as u32, (y + h).ceil() as u32])
    }

    /// The pixels x0 y0 x1 y1, shown on `w` x `h` pixels, no more than there are: each new one the average of what it covers.
    fn shrunk(&self, [x0, y0, x1, y1]: [u32; 4], w: u32, h: u32) -> Picture {
        let mut pixels = Vec::with_capacity(w as usize * h as usize * 4);
        if [w, h] == [x1 - x0, y1 - y0] {
            for y in y0..y1 {
                let from = (y as usize * self.width as usize + x0 as usize) * 4;
                pixels.extend_from_slice(&self.pixels[from..from + w as usize * 4]);
            }
            return Picture { width: w, height: h, pixels };
        }
        let (sx, sy) = (f64::from(x1 - x0) / f64::from(w), f64::from(y1 - y0) / f64::from(h));
        for ty in 0..h {
            let (a, b) = (f64::from(ty) * sy, f64::from(ty + 1) * sy);
            for tx in 0..w {
                let (c, d) = (f64::from(tx) * sx, f64::from(tx + 1) * sx);
                let (mut sum, mut area) = ([0.0; 4], 0.0);
                for y in a as u32..(b.ceil() as u32).min(y1 - y0) {
                    let tall = (f64::from(y) + 1.0).min(b) - f64::from(y).max(a);
                    for x in c as u32..(d.ceil() as u32).min(x1 - x0) {
                        let part = tall * ((f64::from(x) + 1.0).min(d) - f64::from(x).max(c));
                        let p = self.at((x0 + x) as usize, (y0 + y) as usize);
                        (0..4).for_each(|k| sum[k] += part * f64::from(p[k]));
                        area += part;
                    }
                }
                pixels.extend(sum.map(|v| (v / area).round() as u8));
            }
        }
        Picture { width: w, height: h, pixels }
    }

    fn holds(&self, p: [f64; 2], what: &str) -> Result<(), SohError> {
        if (0.0..=f64::from(self.width)).contains(&p[0]) && (0.0..=f64::from(self.height)).contains(&p[1]) {
            return Ok(());
        }
        refused(format!("{what} ({}, {}) is outside the picture, which is {} x {} pixels", p[0], p[1], self.width, self.height))
    }
}

/// readPicture: a picture's pixels, or a region's, no more than `max_side` on the longer side.
pub fn read_picture(file: &[u8], region: Option<[f64; 4]>, max_side: Option<f64>) -> Result<Picture, SohError> {
    if let Some(m) = max_side.filter(|m| m.fract() != 0.0 || *m < 1.0) {
        return refused(format!("maxSide is a whole number of pixels from 1, not {m}"));
    }
    let p = read(file)?;
    let r = p.region(region.unwrap_or([0.0, 0.0, f64::from(p.width), f64::from(p.height)]))?;
    let (w, h) = (f64::from(r[2] - r[0]), f64::from(r[3] - r[1]));
    let k = max_side.map_or(1.0, |m| (m / w.max(h)).min(1.0));
    if k == 1.0 && region.is_none() {
        return Ok(p);
    }
    Ok(p.shrunk(r, (w * k).round().max(1.0) as u32, (h * k).round().max(1.0) as u32))
}

// ------------------------------------------------------------------ a region enlarged

/// pictureZoom: a region as a PNG, each of its pixels a square of whole pixels, never smoothed, with a ruler in the
/// picture's own pixels along the top and the left. One with more pixels than there is room for is shown smaller.
pub fn picture_zoom(file: &[u8], region: [f64; 4], max_side: Option<f64>) -> Result<Vec<u8>, SohError> {
    let most = max_side.unwrap_or(ZOOM_SIDE);
    if most.fract() != 0.0 || !ZOOM_SIDES.contains(&most) {
        return refused(format!("maxSide is a whole number of pixels from {} to {}, not {most}", ZOOM_SIDES.start(), ZOOM_SIDES.end()));
    }
    let p = read(file)?;
    let r = p.region(region)?;
    let (w, h) = (f64::from(r[2] - r[0]), f64::from(r[3] - r[1]));
    let font = if most < 512.0 { 1.0 } else { 2.0 };
    let label = |n: f64| text_width(&n.to_string(), font);
    let widest = label(f64::from(r[2].max(r[3])));
    let (left, top) = (widest + 6.0, 13.0 * font);
    let fits = ((most - left) / w).min((most - top) / h);
    // Whole pixels a pixel when enlarged; a share of one when it has to be smaller.
    let k = if fits >= 1.0 { fits.floor() } else { fits };
    let (iw, ih) = ((w * k).round().max(1.0), (h * k).round().max(1.0));
    let shown = p.shrunk(r, if k < 1.0 { iw } else { w } as u32, if k < 1.0 { ih } else { h } as u32);
    let mut out = Image::new(left + iw, top + ih, None)?;
    let ink = |v: f64| Rgba { rgb: [v; 3], a: None };
    out.fill(&ink(255.0));
    let each = k.max(1.0) as usize;
    let (ox, oy, wide) = (left as usize, top as usize, out.width as usize);
    for y in 0..ih as usize {
        for x in 0..iw as usize {
            let [r, g, b, _] = shown.at(x / each, y / each);
            let i = ((oy + y) * wide + ox + x) * 4;
            out.data[i..i + 4].copy_from_slice(&[r, g, b, 255]);
        }
    }
    // Marks at round numbers, far enough apart for their numbers to be read.
    let mut step = 1.0;
    for by in [2.0, 2.5, 2.0].into_iter().cycle() {
        if step * k >= widest + 12.0 {
            break;
        }
        step *= by;
    }
    let black = ink(0.0);
    let marks = |from: u32, to: u32| {
        let first = (f64::from(from) / step).ceil();
        (0..).map(move |i| (first + f64::from(i)) * step).take_while(move |n| *n <= f64::from(to)).map(move |n| (n, (n - f64::from(from)) * k))
    };
    for (n, d) in marks(r[0], r[2]) {
        let x = (left + d).min(left + iw - 1.0);
        out.rect(x, 0.0, 1.0, top - 1.0, &black);
        if x + 3.0 + label(n) <= left + iw {
            out.text(&n.to_string(), x + 3.0, 1.0, &black, Some(font));
        }
    }
    for (n, d) in marks(r[1], r[3]) {
        let y = (top + d).min(top + ih - 1.0);
        out.rect(0.0, y, left - 1.0, 1.0, &black);
        if y + 3.0 + 7.0 * font <= top + ih {
            out.text(&n.to_string(), 1.0, y + 3.0, &black, Some(font));
        }
    }
    out.to_png(&PngOptions { depth: Some(Depth::Auto), ..PngOptions::default() })
}

// ------------------------------------------------------------------ edges along a line

/// Red, green and blue, 0 to 255. How far apart two are is their distance, as maskFromImage has it.
type Color = Vec3;

fn contrast_of(c: Option<f64>) -> Result<f64, SohError> {
    let c = c.unwrap_or(MASK_THRESHOLD);
    if !(1.0..=MOST_CONTRAST).contains(&c) {
        return refused(format!("the contrast is a number from 1 to {MOST_CONTRAST}, not {c}"));
    }
    Ok(c)
}

/// Samples for each pixel of a line's length, and across the pixel-wide band it is read in.
const PER: usize = 8;
const ACROSS: usize = 4;

/// The colors along a line, as sums, so that the average of any stretch is had at once.
struct Profile(Vec<Color>);

impl Profile {
    fn of(p: &Picture, from: [f64; 2], way: [f64; 2], n: usize, step: f64) -> Profile {
        let (w, h) = (p.width as usize - 1, p.height as usize - 1);
        let mut sums = Vec::with_capacity(n + 1);
        let mut sum = [0.0; 3];
        sums.push(sum);
        for i in 0..n {
            let s = (i as f64 + 0.5) * step;
            for j in 0..ACROSS {
                let t = (j as f64 + 0.5) / ACROSS as f64 - 0.5;
                let (x, y) = (from[0] + way[0] * s - way[1] * t, from[1] + way[1] * s + way[0] * t);
                sum = add(&sum, &p.color((x.max(0.0) as usize).min(w), (y.max(0.0) as usize).min(h)));
            }
            sums.push(sum);
        }
        Profile(sums)
    }
    fn end(&self) -> usize {
        self.0.len() - 1
    }
    /// The average color between two places, a before b.
    fn mean(&self, a: usize, b: usize) -> Color {
        sub(&self.0[b], &self.0[a]).map(|v| v / ((b - a) * ACROSS) as f64)
    }
    /// The color about a place, over a pixel's length.
    fn about(&self, i: usize) -> Color {
        self.mean(i.saturating_sub(PER / 2), (i + PER / 2).min(self.end()))
    }
    /// How the color changes from half a pixel before a place to half a pixel after it.
    fn change(&self, i: usize) -> Color {
        sub(&self.about((i + PER / 2).min(self.end())), &self.about(i.saturating_sub(PER / 2)))
    }
}

/// A stretch in which the color changes one way, from sample `a` to sample `b`.
struct Slope {
    a: usize,
    b: usize,
    sum: Color,
}

/// pictureEdges: the edges a line crosses, in order. Stretches where the color changes steadily one way are found first; one
/// is an edge when the level areas on its two sides differ by the contrast. Its place is where a clean step between the two
/// would hold as much of either color, so an edge that covers 0.3 of a pixel is told to that pixel's tenth.
pub fn picture_edges(file: &[u8], from: [f64; 2], to: [f64; 2], contrast: Option<f64>) -> Result<Vec<PictureEdge>, SohError> {
    let contrast = contrast_of(contrast)?;
    let p = read(file)?;
    p.holds(from, "the point")?;
    p.holds(to, "the point")?;
    let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
    let long = (dx * dx + dy * dy).sqrt();
    if long < 1e-6 {
        return refused("the line's two points are at the same place");
    }
    let way = [dx / long, dy / long];
    let n = ((long * PER as f64).round() as usize).max(1);
    let step = long / n as f64;
    let line = Profile::of(&p, from, way, n, step);

    let mut slopes: Vec<Slope> = vec![];
    let mut going = false;
    for i in 0..=n {
        let d = line.change(i);
        if length(&d) < contrast / 8.0 {
            going = false;
            continue;
        }
        match slopes.last_mut() {
            Some(s) if going && dot(&d, &s.sum) > 0.0 => {
                s.b = i;
                s.sum = add(&s.sum, &d);
            }
            _ => slopes.push(Slope { a: i, b: i, sum: d }),
        }
        going = true;
    }
    // Small ups and downs are noise; what they had cut in two is one again.
    let rise = |s: &Slope| distance(&line.about((s.b + PER / 2).min(n)), &line.about(s.a.saturating_sub(PER / 2)));
    slopes.retain(|s| rise(s) >= contrast / 2.0);
    slopes.dedup_by(|next, s| {
        let one = next.a - s.b <= PER / 2 && dot(&next.sum, &s.sum) > 0.9 * length(&next.sum) * length(&s.sum);
        if one {
            s.b = next.b;
            s.sum = add(&s.sum, &next.sum);
        }
        one
    });

    // Each reaches half a pixel past its samples, or half way to the next.
    let ends: Vec<[usize; 2]> = (0..slopes.len())
        .map(|k| {
            let between = |s: &Slope, t: &Slope| if t.a - s.b < PER { Some((s.b + t.a) / 2) } else { None };
            let a = k.checked_sub(1).and_then(|j| between(&slopes[j], &slopes[k])).unwrap_or(slopes[k].a.saturating_sub(PER / 2));
            let b = slopes.get(k + 1).and_then(|t| between(&slopes[k], t)).unwrap_or((slopes[k].b + PER / 2).min(n));
            [a, b]
        })
        .collect();
    let mut out = vec![];
    for (k, &[a, b]) in ends.iter().enumerate() {
        let before_from = a.saturating_sub(2 * PER).max(if k > 0 { ends[k - 1][1] } else { 0 });
        let after_to = (b + 2 * PER).min(ends.get(k + 1).map_or(n, |e| e[0]));
        let before = if a - before_from >= PER / 2 { line.mean(before_from, a) } else { line.about(a) };
        let after = if after_to - b >= PER / 2 { line.mean(b, after_to) } else { line.about(b) };
        if b <= a || distance(&before, &after) < contrast {
            continue;
        }
        let jump = sub(&after, &before);
        let share = (dot(&sub(&line.mean(a, b), &before), &jump) / dot(&jump, &jump)).clamp(0.0, 1.0);
        let along = (b as f64 - share * (b - a) as f64) * step;
        out.push(PictureEdge { at: [from[0] + way[0] * along, from[1] + way[1] * along], along, before: before.map(f64::round), after: after.map(f64::round) });
    }
    Ok(out)
}

// ------------------------------------------------------------------ an outline

/// The middle of the values, for each channel.
fn median(of: &[Color]) -> Color {
    [0, 1, 2].map(|c| {
        let mut v: Vec<f64> = of.iter().map(|k| k[c]).collect();
        v.sort_by(f64::total_cmp);
        (v[(v.len() - 1) / 2] + v[v.len() / 2]) / 2.0
    })
}

/// pictureOutline: where the shape starts and ends at each station, a row or a column of pixels, with every gap between. The
/// shape is what differs from the background by the contrast: the color of the picture's corners (as maskFromImage takes it),
/// or of the point given. Unclear when the corners don't agree, or when much of the edge is no clear step.
pub fn picture_outline(file: &[u8], o: &OutlineOptions) -> Result<Outlined, SohError> {
    let contrast = contrast_of(o.contrast)?;
    if o.stations.is_some() && o.every.is_some() {
        return refused("give stations or every, not both");
    }
    if let Some(s) = o.stations.filter(|s| s.fract() != 0.0 || !(1.0..=MOST_STATIONS).contains(s)) {
        return refused(format!("stations is a whole number from 1 to {MOST_STATIONS}, not {s}"));
    }
    if let Some(e) = o.every.filter(|e| !(e.is_finite() && *e >= 1.0)) {
        return refused(format!("every is a number of pixels from 1, not {e}"));
    }
    let p = read(file)?;
    let (w, h) = (p.width as usize, p.height as usize);
    // Stations lie across `lines` rows (or columns), each `long` pixels.
    let (lines, long) = if o.columns { (w, h) } else { (h, w) };
    if let Some([a, b]) = o.range.filter(|[a, b]| !(*a >= 0.0 && a < b && *b <= lines as f64)) {
        return refused(format!("the range [{a}, {b}] is not a stretch of the picture's {lines} {}", if o.columns { "columns" } else { "rows" }));
    }
    let background = match o.background {
        Some(at) => {
            p.holds(at, "the background point")?;
            let (x, y) = ((at[0] as usize).min(w - 1), (at[1] as usize).min(h - 1));
            let near: Vec<Color> = (y.saturating_sub(1)..(y + 2).min(h)).flat_map(|y| (x.saturating_sub(1)..(x + 2).min(w)).map(move |x| (x, y))).map(|(x, y)| p.color(x, y)).collect();
            median(&near)
        }
        None => {
            let corners = [p.color(0, 0), p.color(w - 1, 0), p.color(0, h - 1), p.color(w - 1, h - 1)];
            if corners.iter().any(|a| corners.iter().any(|b| distance(a, b) > contrast)) {
                return Ok(Outlined::Unclear("the picture's corners differ too much to tell the background from them; give a point on the background".to_owned()));
            }
            median(&corners)
        }
    };
    let [mut lo, mut hi] = o.range.map_or([0, lines], |[a, b]| [a.floor() as usize, b.ceil() as usize]);
    let (mut kinds, mut first, mut last) = match told(&p, o.columns, [lo, hi], background, contrast) {
        Ok(found) => found,
        Err(why) => {
            let way = match working_contrast_of(&p, o.columns, [lo, hi], background, contrast) {
                Some(c) => format!("try contrast {c}"),
                None => "no other contrast reads it either, so measure along a line".to_owned(),
            };
            return Ok(Outlined::Unclear(format!("{}; {way}", why.said())));
        }
    };
    drop_specks(&mut kinds, w, h);
    let place = |line: usize, i: usize| if o.columns { i * w + line } else { line * w + i };
    let solid = |line: usize, i: usize| kinds[place(line, i)] > PALE;
    let color = |line: usize, i: usize| if o.columns { p.color(line, i) } else { p.color(i, line) };
    let filled = |l: &usize| (0..long).any(|i| solid(*l, i));
    (first, last) = ((first..=last).find(filled).unwrap_or(first), (first..=last).rev().find(filled).unwrap_or(last));
    // A soft edge along the stations ends half way too, by the color it comes to when it is followed inward, as in `spans`.
    let strength = |l: usize| (0..long).map(|i| distance(&color(l, i), &background)).fold(0.0, f64::max);
    let half_way = |from: usize, to: usize| {
        let line = |k: usize| if from <= to { from + k } else { from - k };
        let (mut k, mut has) = (0, vec![strength(from)]);
        while k < from.abs_diff(to) && k < RAMP {
            let next = strength(line(k + 1));
            if next - has[k] <= TAIL * next {
                break;
            }
            has.push(next);
            k += 1;
        }
        line(has.iter().position(|s| *s >= 0.5 * has[k]).unwrap_or(k))
    };
    first = half_way(first, last);
    last = half_way(last, first);
    let unsure = unsure_share(&kinds, w, h, if o.columns { [lo, 0, hi, h] } else { [0, lo, w, hi] }).0;
    if o.range.is_none() {
        (lo, hi) = (first, last + 1);
    }
    let at: Vec<usize> = match o.every {
        Some(e) => {
            let n = ((hi - lo) as f64 / e).ceil();
            if n > MOST_STATIONS {
                return refused(format!("every {e} pixels gives {n} stations, where at most {MOST_STATIONS} are told; give a range or a larger spacing"));
            }
            (0..n as usize).map(|i| lo + (i as f64 * e).floor() as usize).filter(|l| *l < hi).collect()
        }
        None => match o.stations.map_or(STATIONS, |s| s as usize).min(hi - lo) {
            1 => vec![(lo + hi) / 2],
            n => (0..n).map(|i| lo + (i as f64 * (hi - lo - 1) as f64 / (n - 1) as f64).round() as usize).collect(),
        },
    };
    let stations = at
        .into_iter()
        .map(|line| {
            let spans = spans(long, background, |i| solid(line, i), |i| color(line, i));
            let traces = |a: f64, b: f64| {
                let gap = a.round() as usize..b.round() as usize;
                let n = gap.len() as f64;
                n >= FAINT_GAP && gap.filter(|i| kinds[place(line, *i)] > 0).count() as f64 >= TRACES * n
            };
            let faint = spans.windows(2).map(|s| [s[0][1], s[1][0]]).filter(|[a, b]| traces(*a, *b)).collect();
            OutlineStation { at: line as f64 + 0.5, spans, faint }
        })
        .collect();
    Ok(Outlined::Clear(PictureOutline { background: background.map(f64::round), unsure, stations }))
}

const PALE: u8 = 2;
const DARK: u8 = 3;

/// Why a shape can't be told at a contrast.
enum NotTold {
    Nothing,
    NoStep,
}

impl NotTold {
    fn said(&self) -> &'static str {
        match self {
            NotTold::Nothing => "nothing there differs enough from the background",
            NotTold::NoStep => "too much of the edge is no clear step between the shape and the background",
        }
    }
}

/// How far each pixel is from the background: up to PALE it is background, over it the shape; PALE and DARK are within a
/// quarter of the contrast, and only 0 is clean background. With it, the first and last of the lines lo to hi that hold any
/// of the shape; or why the shape can't be told at this contrast.
fn told(p: &Picture, columns: bool, [lo, hi]: [usize; 2], background: Color, contrast: f64) -> Result<(Vec<u8>, usize, usize), NotTold> {
    let (w, h) = (p.width as usize, p.height as usize);
    let long = if columns { h } else { w };
    let steps = [0.25 * contrast, 0.75 * contrast, contrast, 1.25 * contrast].map(|t| t * t);
    let kinds: Vec<u8> = p
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .map(|c| {
            let d = sub(&[c[0], c[1], c[2]].map(f64::from), &background);
            let d = dot(&d, &d);
            steps.iter().map(|t| u8::from(d > *t)).sum()
        })
        .collect();
    let filled = |l: &usize| (0..long).any(|i| kinds[if columns { i * w + l } else { l * w + i }] > PALE);
    let (Some(first), Some(last)) = ((lo..hi).find(filled), (lo..hi).rev().find(filled)) else {
        return Err(NotTold::Nothing);
    };
    let (unsure, edges) = unsure_share(&kinds, w, h, if columns { [lo, 0, hi, h] } else { [0, lo, w, hi] });
    if unsure > UNSURE || edges > GRAIN * ((hi - lo) * long) as f64 {
        return Err(NotTold::NoStep);
    }
    Ok((kinds, first, last))
}

/// A contrast at which the shape can be told, found by trying: lower ones where nothing was found, and both ways where no clear step was.
fn working_contrast_of(p: &Picture, columns: bool, range: [usize; 2], background: Color, contrast: f64) -> Option<f64> {
    let at = |k: f64| (contrast * k).round().clamp(1.0, MOST_CONTRAST);
    let tries: &[f64] = match told(p, columns, range, background, contrast) {
        Err(NotTold::NoStep) => &[1.5, 0.5, 2.0, 2.5, 0.25, 3.0, 4.0, 0.125],
        _ => &[0.5, 0.25, 0.125, 0.05],
    };
    tries.iter().map(|k| at(*k)).find(|c| *c != contrast && told(p, columns, range, background, *c).is_ok())
}

/// A contrast at which a picture's shape can be told against the color of its corners, or of its pixel at `background`: for a refusal to name.
pub fn working_contrast(file: &[u8], background: Option<[f64; 2]>, contrast: Option<f64>) -> Option<f64> {
    let p = read(file).ok()?;
    let (w, h) = (p.width as usize, p.height as usize);
    let ground = match background {
        Some([x, y]) => p.color((x.max(0.0) as usize).min(w - 1), (y.max(0.0) as usize).min(h - 1)),
        None => median(&[p.color(0, 0), p.color(w - 1, 0), p.color(0, h - 1), p.color(w - 1, h - 1)]),
    };
    working_contrast_of(&p, false, [0, h], ground, contrast.unwrap_or(MASK_THRESHOLD))
}

/// Takes the grain out: a group of no more than SPECK pixels of the shape, with no other within two pixels of any of them, is ground.
fn drop_specks(kinds: &mut [u8], w: usize, h: usize) {
    let mut group: Vec<usize> = vec![];
    for p in 0..w * h {
        if kinds[p] <= PALE {
            continue;
        }
        let (x, y) = (p % w, p / w);
        // Inside a shape.
        if x > 0 && x + 1 < w && y > 0 && y + 1 < h && [p - 1, p + 1, p - w, p + w].iter().all(|q| kinds[*q] > PALE) {
            continue;
        }
        group.clear();
        group.push(p);
        let mut k = 0;
        while k < group.len() && group.len() <= SPECK {
            let (x, y) = (group[k] % w, group[k] / w);
            for j in y.saturating_sub(2)..(y + 3).min(h) {
                for i in x.saturating_sub(2)..(x + 3).min(w) {
                    let q = j * w + i;
                    if kinds[q] > PALE && !group.contains(&q) {
                        group.push(q);
                    }
                }
            }
            k += 1;
        }
        if group.len() <= SPECK {
            group.iter().for_each(|q| kinds[*q] = 0);
        }
    }
}

/// The share of the edge between shape and background, inside x0 y0 x1 y1, that could as well be a pixel or more away: where
/// the next pixel over is near the limit too, or where a lone pixel makes it; and how many steps from the one to the other the edge has.
fn unsure_share(kinds: &[u8], w: usize, h: usize, [x0, y0, x1, y1]: [usize; 4]) -> (f64, f64) {
    let kind = |x: isize, y: isize| if x < 0 || y < 0 || x >= w as isize || y >= h as isize { None } else { Some(kinds[y as usize * w + x as usize]) };
    let lone = |x: isize, y: isize, of: bool| {
        (-1..=1).all(|dy| (-1..=1).all(|dx| (dx, dy) == (0, 0) || kind(x + dx, y + dy).is_none_or(|k| (k > PALE) != of)))
    };
    let (mut edge, mut unsure) = (0.0, 0.0);
    for y in y0 as isize..y1 as isize {
        for x in x0 as isize..x1 as isize {
            let Some(here) = kind(x, y).filter(|k| *k > PALE) else { continue };
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let Some(there) = kind(x + dx, y + dy).filter(|k| *k <= PALE) else { continue };
                edge += 1.0;
                let soft = (here == DARK && kind(x - dx, y - dy) == Some(DARK)) || (there == PALE && kind(x + 2 * dx, y + 2 * dy) == Some(PALE));
                if soft || lone(x, y, true) || lone(x + dx, y + dy, false) {
                    unsure += 1.0;
                }
            }
        }
    }
    (if edge == 0.0 { 0.0 } else { unsure / edge }, edge)
}

/// The pieces of the shape along one line. An end is where the picture is half way between the background and the piece's own
/// full color there, however soft the edge and whatever the contrast: the full color is looked for inward from the first pixel
/// that differs, and the pixels of the fade count by how much of them that color covers, as `picture_edges` places an edge.
fn spans(long: usize, background: Color, solid: impl Fn(usize) -> bool, color: impl Fn(usize) -> Color) -> Vec<[f64; 2]> {
    let far = |k: usize| distance(&color(k), &background);
    let covered = |k: usize, inner: usize| {
        let full = sub(&color(inner), &background);
        (dot(&sub(&color(k), &background), &full) / dot(&full, &full)).clamp(0.0, 1.0)
    };
    // A faint pixel with another like it just outside is a pale area beside the piece, and no part of its fade.
    let level = |c: f64, beyond: Option<usize>, inner: usize| c < 0.5 && beyond.is_some_and(|b| (c - covered(b, inner)).abs() < LEVEL);
    let mut out = vec![];
    let mut i = 0;
    while i < long {
        if !solid(i) {
            i += 1;
            continue;
        }
        let a = i;
        while i < long && solid(i) {
            i += 1;
        }
        let mut q = a;
        while q + 1 < i && q - a < RAMP && far(q + 1) - far(q) > TAIL * far(q + 1) {
            q += 1;
        }
        let (mut from, mut k, mut was) = (q as f64, q, 1.0);
        while k > 0 && q - k < RAMP {
            let c = covered(k - 1, q);
            if c <= TAIL || c > was || level(c, k.checked_sub(2), q) {
                break;
            }
            (from, k, was) = (from - c, k - 1, c);
        }
        let mut q = i - 1;
        while q > a && i - 1 - q < RAMP && far(q - 1) - far(q) > TAIL * far(q - 1) {
            q -= 1;
        }
        let (mut to, mut k, mut was) = ((q + 1) as f64, q + 1, 1.0);
        while k < long && k - q <= RAMP {
            let c = covered(k, q);
            if c <= TAIL || c > was || level(c, (k + 1 < long).then_some(k + 1), q) {
                break;
            }
            (to, k, was) = (to + c, k + 1, c);
        }
        out.push([from, to]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::png_encode::encode_png;

    /// A gray picture of white paper, each pixel `ink` of the way to the shape's gray.
    fn drawn(w: u32, h: u32, ink: impl Fn(u32, u32) -> f64) -> Vec<u8> {
        let rgb: Vec<u8> = (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).flat_map(|(x, y)| [(255.0 - 215.0 * ink(x, y)).round() as u8; 3]).collect();
        encode_png(w, h, &rgb).unwrap()
    }

    fn inside(x: u32, from: u32, to: u32) -> bool {
        x >= from && x < to
    }

    fn outline(png: &[u8], contrast: f64) -> Outlined {
        picture_outline(png, &OutlineOptions { contrast: Some(contrast), ..OutlineOptions::default() }).unwrap()
    }

    #[test]
    fn a_soft_edge_is_read_half_way_whatever_the_contrast_as_a_line_reads_it() {
        // Fading in from 24 to 36 about 30, and out about 70.
        let fade = |v: u32, from: f64, to: f64| ((f64::from(v) + 0.5 - (from - 6.0)) / 12.0).clamp(0.0, 1.0) * ((to + 6.0 - f64::from(v) - 0.5) / 12.0).clamp(0.0, 1.0);
        let png = drawn(100, 100, |x, y| fade(x, 30.0, 70.0) * fade(y, 30.0, 70.0));
        let edges: Vec<f64> = picture_edges(&png, [50.5, 0.0], [50.5, 100.0], None).unwrap().iter().map(|e| e.along).collect();
        assert!(edges.len() == 2 && (edges[0] - 30.0).abs() < 0.3 && (edges[1] - 70.0).abs() < 0.3, "{edges:?}");
        // At a limit so high that three of its pixels are near it the fade is no clear step, and the refusal names a contrast that reads it.
        assert!(matches!(outline(&png, 180.0), Outlined::Unclear(_)));
        for contrast in [10.0, 40.0, 100.0, working_contrast(&png, None, Some(180.0)).unwrap()] {
            let Outlined::Clear(r) = outline(&png, contrast) else { panic!("unclear at {contrast}") };
            // The stations at the two ends lie in the fade across them, and read the same.
            for s in [r.stations.first().unwrap(), r.stations.last().unwrap(), &r.stations[r.stations.len() / 2]] {
                assert!(s.spans.len() == 1 && (s.spans[0][0] - 30.0).abs() < 0.5 && (s.spans[0][1] - 70.0).abs() < 0.5, "at {contrast}: {} {:?}", s.at, s.spans);
            }
            assert!(r.stations.first().unwrap().at > 28.0 && r.stations.last().unwrap().at < 72.0, "at {contrast}");
        }
    }

    #[test]
    fn lone_specks_are_grain_and_thin_lines_are_not() {
        // A box with a mast a pixel wide, a line a pixel thick across the paper, and grain of one to three pixels.
        let png = drawn(200, 100, |x, y| {
            let shape = (inside(x, 60, 140) && inside(y, 50, 80)) || (x == 100 && inside(y, 20, 50)) || (y == 90 && inside(x, 20, 180));
            let grain = (x == 3 && y == 3) || (inside(x, 190, 193) && y == 60) || (x == 10 && inside(y, 95, 97));
            f64::from(u8::from(shape || grain))
        });
        let Outlined::Clear(r) = picture_outline(&png, &OutlineOptions { columns: true, every: Some(1.0), ..OutlineOptions::default() }).unwrap() else { panic!("unclear") };
        assert_eq!((r.stations.first().unwrap().at, r.stations.last().unwrap().at), (20.5, 179.5));
        let mast = r.stations.iter().find(|s| s.at == 100.5).unwrap();
        assert_eq!(mast.spans, [[20.0, 80.0], [90.0, 91.0]]);
    }

    #[test]
    fn a_refusal_names_a_contrast_that_reads_the_picture() {
        let png = drawn(100, 100, |x, y| if inside(x, 20, 80) && inside(y, 20, 80) { 0.1 } else { 0.0 });
        let Outlined::Unclear(why) = outline(&png, 40.0) else { panic!("told") };
        let named: f64 = why.rsplit(' ').next().unwrap().parse().unwrap();
        assert!(matches!(outline(&png, named), Outlined::Clear(_)), "{why}");
        assert_eq!(working_contrast(&png, None, None), Some(named));
    }
}
