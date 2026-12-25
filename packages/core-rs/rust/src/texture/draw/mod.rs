// SPDX-License-Identifier: MIT
//! drawPicture: a picture from a list of simple steps, for a caller that has no other program to draw with. A step makes a
//! gray from 0 to 1 at every pixel (a noise, lines, shapes), and lays a color on the picture by it. Later steps may use that
//! gray by the step's name: as a mask, or to blur, spread or move it. The few kinds are the ones node-based material tools
//! are built from; what a material is made of is the caller's to put together, so no kind and no option is named for one.
//!
//! - read.rs reads the list, turns lengths into pixels and moves spacings to ones that come out whole;
//! - fields.rs draws what fills the picture (gradients, noise, lines, threads), shapes.rs what has a place, filters.rs
//!   changes a gray or the picture.
//!
//! The picture is kept as 32-bit floats multiplied by alpha until the end, so that many faint steps don't band. Blending is
//! the layers' own (paint/flatten.rs `blended`). The steps know nothing of light.

mod fields;
mod filters;
mod read;
mod shapes;

use crate::checks::memory::qimage_size_in_bytes;
use crate::companion::{Blend, Depth};
use crate::format::errors::SohError;
use crate::texture::image::{area_resize, Image, PngOptions};
use crate::texture::paint::flatten::blended;
use crate::wire::Value;

pub use read::read_picture;

/// A preview's longest side when the caller names none, and the side of the piece shown at its own pixels beside it.
pub const PREVIEW_PX: f64 = 384.0;
const DETAIL_PX: u32 = 256;

/// The picture's size, and whether what runs over its left and right edge, and its top and bottom one, comes round.
#[derive(Clone, Copy)]
struct Frame {
    w: usize,
    h: usize,
    wrap: [bool; 2],
}

impl Frame {
    fn pixels(&self) -> usize {
        self.w * self.h
    }

    fn side(&self, k: usize) -> usize {
        [self.w, self.h][k]
    }

    /// The pixel at `i` along a side: round to the other end, or the last one there is.
    #[inline]
    fn at(&self, k: usize, i: i64) -> usize {
        let n = self.side(k) as i64;
        (if (0..n).contains(&i) {
            i
        } else if self.wrap[k] {
            i.rem_euclid(n)
        } else {
            i.clamp(0, n - 1)
        }) as usize
    }
}

/// A picture as read: lengths in pixels.
pub struct Picture {
    frame: Frame,
    steps: Vec<Step>,
    /// What was moved to come out whole.
    pub notes: Vec<String>,
}

struct Step {
    kind: Kind,
    /// Whether a later step uses its gray, and which one does last.
    last_use: Option<usize>,
    /// None for one that is there for others alone.
    paint: Option<Paint>,
    blend: Blend,
    opacity: f32,
    masks: Vec<Mask>,
}

struct Mask {
    step: usize,
    invert: bool,
}

/// Red, green, blue and alpha, 0 to 1 each.
type Color = [f32; 4];

enum Paint {
    Color(Color),
    /// By place, ascending.
    Ramp(Vec<(f32, Color)>),
}

enum Kind {
    Fill,
    Gradient { from: [f64; 2], to: [f64; 2], round: bool },
    Noise(fields::NoiseField),
    Lines(fields::Lines),
    Threads(fields::Threads),
    Shapes(shapes::Shapes),
    Blur { of: Option<usize>, by: [f64; 2] },
    Levels { of: Option<usize>, levels: filters::Levels },
    Warp { of: Option<usize>, warp: filters::Warp },
}

/// What a step gives: how light each pixel is, and how much of it is there (None: all of it, everywhere).
struct Gray {
    tone: Vec<f32>,
    cover: Option<Vec<f32>>,
}

impl Gray {
    fn whole(tone: Vec<f32>) -> Gray {
        Gray { tone, cover: None }
    }

    #[inline]
    fn cover_at(&self, p: usize) -> f32 {
        self.cover.as_ref().map_or(1.0, |c| c[p])
    }
}

/// A whole number's hash to [0, 1): the same one wherever it is asked for.
fn chance(seed: u32, a: u32, b: u32) -> f32 {
    let mut h = seed.wrapping_mul(0x27d4_eb2d) ^ a.wrapping_mul(0x1656_67b1) ^ b.wrapping_mul(0x9e37_79b1);
    h = (h ^ (h >> 15)).wrapping_mul(0x85eb_ca6b);
    h = (h ^ (h >> 13)).wrapping_mul(0xc2b2_ae35);
    ((h ^ (h >> 16)) >> 8) as f32 / 16_777_216.0
}

/// How much of a pixel at `d` from the middle of a band `width` wide lies in it, its edges fading over `soft` (a pixel at least).
#[inline]
fn band(d: f32, width: f32, soft: f32) -> f32 {
    let (h, r) = (soft.max(1.0) * 0.5, width * 0.5);
    ((d + h).min(r) - (d - h).max(-r)).max(0.0) / (2.0 * h)
}

fn color_at(stops: &[(f32, Color)], t: f32) -> Color {
    let Some(up) = stops.iter().position(|s| s.0 > t) else { return stops[stops.len() - 1].1 };
    if up == 0 {
        return stops[0].1;
    }
    let ((t0, a), (t1, b)) = (stops[up - 1], stops[up]);
    let f = (t - t0) / (t1 - t0);
    std::array::from_fn(|k| a[k] + (b[k] - a[k]) * f)
}

/// Lays `color` on `to` (multiplied by its alpha) with the strength `a` (W3C Compositing and Blending Level 1).
#[inline]
fn lay(to: &mut Color, color: &Color, a: f32, blend: Blend) {
    if a <= 0.0 {
        return;
    }
    let under = to[3];
    for k in 0..3 {
        let c = if blend == Blend::Normal || under <= 0.0 { color[k] } else { (1.0 - under) * color[k] + under * blended(blend, (to[k] / under).min(1.0), color[k]) };
        to[k] = a * c + (1.0 - a) * to[k];
    }
    to[3] = a + (1.0 - a) * under;
}

/// Draws the picture.
pub fn draw(p: &Picture) -> Result<Image, SohError> {
    let f = p.frame;
    let mut acc: Vec<Color> = vec![[0.0; 4]; f.pixels()];
    let mut kept: Vec<Option<Vec<f32>>> = p.steps.iter().map(|_| None).collect();
    for (n, s) in p.steps.iter().enumerate() {
        {
            let masks: Vec<(&[f32], bool)> = s.masks.iter().filter_map(|m| kept[m.step].as_deref().map(|g| (g, m.invert))).collect();
            let weight = |p: usize| masks.iter().fold(1.0, |w, (g, invert)| w * if *invert { 1.0 - g[p] } else { g[p] });
            let named = |of: usize| kept[of].as_deref().ok_or_else(|| SohError::arg("a step's gray was let go too early"));
            let gray = match &s.kind {
                Kind::Fill => Gray::whole(vec![1.0; f.pixels()]),
                Kind::Gradient { from, to, round } => fields::gradient(&f, *from, *to, *round),
                Kind::Noise(k) => k.draw(&f),
                Kind::Lines(k) => k.draw(&f),
                Kind::Threads(k) => k.draw(&f),
                Kind::Shapes(k) => k.draw(&f, k.place.standing_on().map(named).transpose()?),
                Kind::Blur { of: Some(of), by } => {
                    let mut g = named(*of)?.to_vec();
                    filters::blur(&f, &mut g, *by);
                    Gray::whole(g)
                }
                Kind::Levels { of: Some(of), levels } => Gray::whole(named(*of)?.iter().map(|v| levels.at(*v)).collect()),
                Kind::Warp { of: Some(of), warp } => {
                    let from = named(*of)?;
                    let mut out = vec![0.0; f.pixels()];
                    warp.each(&f, |p, s| out[p] = s.of(|q| from[q]));
                    Gray::whole(out)
                }
                Kind::Blur { of: None, .. } | Kind::Levels { of: None, .. } | Kind::Warp { of: None, .. } => {
                    change(&f, &mut acc, &s.kind, |p| s.opacity * weight(p));
                    continue;
                }
            };
            match &s.paint {
                None => {}
                Some(Paint::Color(c)) => {
                    let a = c[3] * s.opacity;
                    acc.iter_mut().enumerate().for_each(|(p, to)| lay(to, c, a * gray.tone[p] * gray.cover_at(p) * weight(p), s.blend));
                }
                Some(Paint::Ramp(stops)) => acc.iter_mut().enumerate().for_each(|(p, to)| {
                    let w = s.opacity * gray.cover_at(p) * weight(p);
                    if w > 0.0 {
                        let c = color_at(stops, gray.tone[p]);
                        lay(to, &c, c[3] * w, s.blend);
                    }
                }),
            }
            if s.last_use.is_some() {
                let mut g = gray.tone;
                for (p, v) in g.iter_mut().enumerate() {
                    *v *= gray.cover.as_ref().map_or(1.0, |c| c[p]) * weight(p);
                }
                drop(masks);
                kept[n] = Some(g);
            }
        }
        for (was, g) in p.steps[..n].iter().zip(&mut kept) {
            if was.last_use == Some(n) {
                *g = None;
            }
        }
    }
    let mut img = Image::new(f.w as f64, f.h as f64, None)?;
    for (to, c) in img.data.as_chunks_mut::<4>().0.iter_mut().zip(&acc) {
        let a = byte(c[3]);
        if a > 0 {
            *to = [byte(c[0] / c[3]), byte(c[1] / c[3]), byte(c[2] / c[3]), a];
        }
    }
    Ok(img)
}

fn byte(v: f32) -> u8 {
    (v * 255.0 + 0.5) as u8
}

/// Blurs, spreads or moves the picture so far, each pixel by its weight.
fn change(f: &Frame, acc: &mut Vec<Color>, kind: &Kind, weight: impl Fn(usize) -> f32) {
    let mut out: Vec<Color>;
    match kind {
        Kind::Blur { by, .. } => {
            out = vec![[0.0; 4]; f.pixels()];
            for k in 0..4 {
                let mut one: Vec<f32> = acc.iter().map(|c| c[k]).collect();
                filters::blur(f, &mut one, *by);
                out.iter_mut().zip(one).for_each(|(c, v)| c[k] = v);
            }
        }
        Kind::Levels { levels, .. } => {
            out = acc.clone();
            for c in out.iter_mut().filter(|c| c[3] > 0.0) {
                let a = c[3];
                c[..3].iter_mut().for_each(|v| *v = levels.at((*v / a).min(1.0)) * a);
            }
        }
        Kind::Warp { warp, .. } => {
            out = vec![[0.0; 4]; f.pixels()];
            warp.each(f, |p, s| out[p] = std::array::from_fn(|k| s.of(|q| acc[q][k])));
        }
        _ => return,
    }
    for (p, (new, was)) in out.iter_mut().zip(&*acc).enumerate() {
        let w = weight(p);
        if w < 1.0 {
            *new = std::array::from_fn(|k| was[k] + (new[k] - was[k]) * w);
        }
    }
    *acc = out;
}

/// What drawPicture answers.
pub struct Drawn {
    pub png: Vec<u8>,
    pub size: [u32; 2],
    pub colors: usize,
    /// What the game holds for it as a texture: with more than 256 colors, once they are reduced to 256.
    pub bytes: f64,
    pub notes: Vec<String>,
    /// The whole picture small, and a piece from its middle at its own pixels when the small one is smaller than it.
    pub preview: Option<(Vec<u8>, Option<Vec<u8>>)>,
}

/// drawPicture(picture, { preview? }): `preview` is the longest side, in pixels, of the small picture that comes with it.
pub fn draw_picture(picture: &Value, preview: Option<f64>) -> Result<Drawn, SohError> {
    if preview.is_some_and(|p| p.fract() != 0.0 || !(16.0..=1024.0).contains(&p)) {
        return Err(SohError::new("drawPicture: preview is the small picture's longest side, a whole number of pixels from 16 to 1024"));
    }
    let p = read_picture(picture)?;
    let img = draw(&p)?;
    let auto = PngOptions { depth: Some(Depth::Auto), ..PngOptions::default() };
    let colors = img.color_count();
    let (w, h) = (f64::from(img.width), f64::from(img.height));
    Ok(Drawn {
        png: img.to_png(&auto)?,
        size: [img.width, img.height],
        colors,
        bytes: qimage_size_in_bytes(w, h, if colors <= 2 { &1.0 } else { &8.0 }),
        preview: preview.map(|most| small(&img, most, &auto)).transpose()?,
        notes: p.notes,
    })
}

fn small(img: &Image, most: f64, o: &PngOptions) -> Result<(Vec<u8>, Option<Vec<u8>>), SohError> {
    let (w, h) = (f64::from(img.width), f64::from(img.height));
    let scale = most / w.max(h);
    if scale >= 1.0 {
        return Ok((img.to_png(o)?, None));
    }
    let at = |x: u32, y: u32| (y as usize * img.width as usize + x as usize) * 4;
    let mut read = |x: u32, y: u32| [0, 1, 2, 3].map(|k| f64::from(img.data[at(x, y) + k]) / 255.0);
    let whole = area_resize(img.width, img.height, &mut read, (w * scale).round().max(1.0), (h * scale).round().max(1.0))?;
    let (dw, dh) = (img.width.min(DETAIL_PX), img.height.min(DETAIL_PX));
    let (x0, y0) = ((img.width - dw) / 2, (img.height - dh) / 2);
    let mut piece = Image::new(f64::from(dw), f64::from(dh), None)?;
    for (y, row) in piece.data.chunks_exact_mut(dw as usize * 4).enumerate() {
        let from = at(x0, y0 + y as u32);
        row.copy_from_slice(&img.data[from..from + dw as usize * 4]);
    }
    Ok((whole.to_png(o)?, Some(piece.to_png(o)?)))
}

#[cfg(test)]
mod tests;
