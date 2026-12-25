// SPDX-License-Identifier: MIT
//! The canvas of the station panels and of a ship's screens: small opaque pictures, painted pixel by pixel as the game's Qt painter paints them on the CPU, and the screen they are put on.
//!
//! Seven commands make every panel of the game: `fill`, `picture` (and `picture_in`), `line`, `ellipse`, `polygon`, `text` (and `text_at`), and `Screen::put`. None is antialiased but the letters.
//! `rect` is Qt's drawRect, which is a fill and four lines.
//!
//! **Places** count from the top left in a pane, as the game's painting does, and from the bottom left on a screen, as its textures and buttons do. **All drawing is clipped before it is walked,** so a
//! circle or a line of a million pixels costs what the pane does: the scopes' axes grow without limit as one zooms in.
//!
//! **Which rounding** is the caller's: the scopes round (`rounded`), navigation cuts off (`cut`). A place is whole by the time it comes here.
//!
//! What is read out of the game is the calls and their numbers. How Qt fills them in is reasoned from its documentation and not compared: a line's pixels where it passes just between two, the outline
//! of an ellipse, and the letters, whose shapes Windows changes at these sizes.

use crate::js::jsnum::js_round;
use crate::render::sampler::{from_rgba, game_image, Texture};
use crate::texture::font::{panel_font, rasterise_text, OutlineFont, RasteriseTextOpts, RasteriseTextResult};
use std::sync::Arc;

pub type Rgb8 = [u8; 3];
pub type Rgba8 = [u8; 4];
/// x to the right, y down.
pub type At = [i32; 2];

/// round() of the C library, half away from zero, to a pixel. What no pixel has a number for stays at the end of the numbers.
pub fn rounded(x: f64) -> i32 {
    x.round() as i32
}
/// The (int) cast: toward zero.
pub fn cut(x: f64) -> i32 {
    x as i32
}

/// A color as it is, covering all.
pub const fn solid([r, g, b]: Rgb8) -> Rgba8 {
    [r, g, b, 255]
}

/// A QRect: whole pixels, `w` by `h` of them. Its right() is x + w - 1.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect { x, y, w, h }
    }
    pub fn holds(&self, [x, y]: At) -> bool {
        let within = |p: i32, from: i32, n: i32| (0..i64::from(n)).contains(&(i64::from(p) - i64::from(from)));
        within(x, self.x, self.w) && within(y, self.y, self.h)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Across {
    Left,
    Center,
    Right,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Down {
    Top,
    Center,
    Bottom,
}

/// Which letters. The game's typeface is Arial on Windows (OpenShoresMain@063e763 src/lib/global/core/auglobal.cpp:2095-2115); ours has the same advance widths. **This is the one place that says which.**
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Face {
    Regular,
    Bold,
}

impl Face {
    fn font(self) -> Option<Arc<OutlineFont>> {
        match self {
            Face::Regular => panel_font(false),
            Face::Bold => panel_font(true),
        }
        .ok()
    }
}

/// Letters and their size.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Type {
    pub face: Face,
    pub em_px: f64,
}

impl Type {
    /// A QFont of so many points, at 96 dots an inch.
    pub const fn points(pt: f64) -> Type {
        Type { face: Face::Regular, em_px: pt * 96.0 / 72.0 }
    }
    pub const fn pixels(px: f64) -> Type {
        Type { face: Face::Regular, em_px: px }
    }
    pub const fn bold(self) -> Type {
        Type { face: Face::Bold, ..self }
    }

    /// One line of it; None where the font can't be read or has no such letter.
    fn line(&self, s: &str) -> Option<RasteriseTextResult> {
        let f = self.face.font()?;
        rasterise_text(&f, s, &RasteriseTextOpts { em_px: self.em_px, pad: None, track_em: None }).ok()
    }

    /// How wide a line of it is, in pixels; 0 where it can't be drawn.
    pub fn width(&self, s: &str) -> f64 {
        if s.is_empty() { 0.0 } else { self.line(s).map_or(0.0, |t| t.text_width) }
    }
}

/// How text lies in its rectangle (drawText's flags).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Lies {
    pub across: Across,
    pub down: Down,
    /// TextWordWrap: a line breaks between words where it would be wider than the rectangle. A word wider than that isn't broken.
    pub wrap: bool,
    /// TextDontClip: it may run out of the rectangle, though not out of the pane.
    pub out: bool,
}

impl Lies {
    pub const TOP_LEFT: Lies = Lies { across: Across::Left, down: Down::Top, wrap: false, out: false };
    pub const BOTTOM_RIGHT: Lies = Lies { across: Across::Right, down: Down::Bottom, wrap: false, out: false };
    pub const fn wrapped(self) -> Lies {
        Lies { wrap: true, ..self }
    }
    pub const fn let_out(self) -> Lies {
        Lies { out: true, ..self }
    }
}

/// x / 255 to the nearest, as Qt works it out in whole numbers.
fn of_255(x: u32) -> u32 {
    (x + (x >> 8) + 0x80) >> 8
}

/// Source over an opaque pixel.
fn over(p: &mut Rgb8, [r, g, b, a]: Rgba8) {
    let a = u32::from(a);
    if a == 255 {
        *p = [r, g, b];
    } else if a > 0 {
        for (d, s) in p.iter_mut().zip([r, g, b]) {
            *d = (of_255(u32::from(s) * a) + of_255(u32::from(*d) * (255 - a))).min(255) as u8;
        }
    }
}

/// Opaque pixels, top row first (a QPixmap that began filled, or as an opaque picture).
#[derive(Clone, PartialEq, Debug)]
pub struct Pane {
    w: i32,
    h: i32,
    px: Vec<Rgb8>,
}

impl Pane {
    pub fn new(w: i32, h: i32, fill: Rgb8) -> Pane {
        let (w, h) = (w.max(0), h.max(0));
        Pane { w, h, px: vec![fill; w as usize * h as usize] }
    }

    /// One of the game's pictures to paint on or to put as it is. Its alpha is left out: a pane is opaque. Empty where the picture isn't there, and then nothing is put.
    pub fn of_picture(file: &str) -> Pane {
        game_image(file).map_or(Pane::new(0, 0, [0; 3]), |t| Pane { w: t.w as i32, h: t.h as i32, px: t.px.as_chunks::<4>().0.iter().map(|[r, g, b, _]| [*r, *g, *b]).collect() })
    }

    pub fn w(&self) -> i32 {
        self.w
    }
    pub fn h(&self) -> i32 {
        self.h
    }
    pub fn all(&self) -> Rect {
        Rect::new(0, 0, self.w, self.h)
    }

    pub fn pixel(&self, [x, y]: At) -> Option<Rgb8> {
        self.all().holds([x, y]).then(|| self.px[self.w as usize * y as usize + x as usize])
    }

    /// drawPoint and setPixel.
    pub fn dot(&mut self, [x, y]: At, c: Rgba8) {
        if self.all().holds([x, y]) {
            over(&mut self.px[self.w as usize * y as usize + x as usize], c);
        }
    }

    /// The pixels of row `y` from `from` to `to`, both of them included.
    fn run(&mut self, y: i32, from: i32, to: i32, c: Rgba8) {
        let (from, to) = (from.max(0), to.min(self.w - 1));
        if (0..self.h).contains(&y) && from <= to {
            let row = self.w as usize * y as usize;
            self.px[row + from as usize..=row + to as usize].iter_mut().for_each(|p| over(p, c));
        }
    }

    /// fillRect, and drawRect without a pen.
    pub fn fill(&mut self, r: Rect, c: Rgba8) {
        for y in r.y.max(0)..r.y.saturating_add(r.h).min(self.h) {
            self.run(y, r.x, r.x.saturating_add(r.w).saturating_sub(1), c);
        }
    }

    /// drawRect with a pen: the outline is a pixel wider and taller than the rectangle's size.
    pub fn rect(&mut self, r: Rect, inside: Option<Rgba8>, pen: Rgba8) {
        if let Some(c) = inside {
            self.fill(r, c);
        }
        let (right, bottom) = (r.x.saturating_add(r.w), r.y.saturating_add(r.h));
        self.run(r.y, r.x, right, pen);
        self.run(bottom, r.x, right, pen);
        for y in r.y.saturating_add(1).max(0)..bottom.min(self.h) {
            self.dot([r.x, y], pen);
            self.dot([right, y], pen);
        }
    }

    /// drawPixmap and drawImage at a place, with the picture's alpha.
    pub fn picture(&mut self, at: At, t: &Texture) {
        let from = t.px.as_chunks::<4>().0;
        let (w, h) = (t.w as i32, t.h as i32);
        for y in at[1].max(0)..at[1].saturating_add(h).min(self.h) {
            for x in at[0].max(0)..at[0].saturating_add(w).min(self.w) {
                over(&mut self.px[self.w as usize * y as usize + x as usize], from[w as usize * (y - at[1]) as usize + (x - at[0]) as usize]);
            }
        }
    }

    /// The same by the game's file name; nothing where it isn't there.
    pub fn game_picture(&mut self, at: At, file: &str) {
        if let Some(t) = game_image(file) {
            self.picture(at, &t);
        }
    }

    /// Another pane on this one (drawPixmap of what was painted before).
    pub fn pane(&mut self, at: At, p: &Pane) {
        for y in at[1].max(0)..at[1].saturating_add(p.h).min(self.h) {
            for x in at[0].max(0)..at[0].saturating_add(p.w).min(self.w) {
                self.px[self.w as usize * y as usize + x as usize] = p.px[p.w as usize * (y - at[1]) as usize + (x - at[0]) as usize];
            }
        }
    }

    /// The whole picture scaled into `[x, y, w, h]` (drawImage with a target rectangle): each pixel has the texel under its middle, or `smooth` (SmoothPixmapTransform) the four round it.
    pub fn picture_in(&mut self, [x, y, w, h]: [f64; 4], t: &Texture, smooth: bool) {
        if !(w > 0.0 && h > 0.0 && t.w > 0 && t.h > 0) {
            return;
        }
        let from = t.px.as_chunks::<4>().0;
        let (tw, th) = (t.w as usize, t.h as usize);
        // What of the picture each column and row has: the texel before its middle, the one after, and how much of that.
        let along = |at: f64, size: f64, n: usize, pane: i32| -> Vec<(i32, usize, usize, f64)> {
            let ends = [at, at + size].map(|e| rounded(e).clamp(0, pane));
            let one = |p: i32| {
                let u = (f64::from(p) + 0.5 - at) * n as f64 / size;
                let last = n - 1;
                if smooth {
                    let v = (u - 0.5).clamp(0.0, last as f64);
                    (p, v as usize, (v as usize + 1).min(last), v.fract())
                } else {
                    (p, (u.max(0.0) as usize).min(last), 0, 0.0)
                }
            };
            (ends[0]..ends[1]).map(one).collect()
        };
        let columns = along(x, w, tw, self.w);
        for (py, y0, y1, fy) in along(y, h, th, self.h) {
            for &(px, x0, x1, fx) in &columns {
                let c = if smooth {
                    let four = [(y0, x0, (1.0 - fy) * (1.0 - fx)), (y0, x1, (1.0 - fy) * fx), (y1, x0, fy * (1.0 - fx)), (y1, x1, fy * fx)];
                    let (mut sum, mut a) = ([0.0; 3], 0.0);
                    for (ty, tx, share) in four {
                        let p = from[ty * tw + tx];
                        let of = share * f64::from(p[3]);
                        a += of;
                        (0..3).for_each(|k| sum[k] += of * f64::from(p[k]));
                    }
                    let [r, g, b] = if a > 0.0 { sum.map(|s| (s / a).round() as u8) } else { [0; 3] };
                    [r, g, b, a.round() as u8]
                } else {
                    from[y0 * tw + x0]
                };
                over(&mut self.px[self.w as usize * py as usize + px as usize], c);
            }
        }
    }

    /// drawLine, both ends included. `width` 0 and 1 are one pixel; a wider one has square ends that go half its width further.
    pub fn line(&mut self, a: At, b: At, width: u32, c: Rgba8) {
        if width > 1 {
            return self.wide_line(a, b, f64::from(width), c);
        }
        let d = [i64::from(b[0]) - i64::from(a[0]), i64::from(b[1]) - i64::from(a[1])];
        if d == [0, 0] {
            return self.dot(a, c);
        }
        // Along the axis it goes further in, a pixel a step, and only the steps that are in the pane.
        let k = usize::from(d[1].abs() > d[0].abs());
        let from = if d[k] > 0 { a } else { b };
        let (long, short) = (d[k].abs(), d[1 - k] * d[k].signum());
        let size = i64::from([self.w, self.h][k]);
        let start = i64::from(from[k]);
        for i in (-start).max(0)..=long.min(size - 1 - start) {
            // To the nearest, halves up.
            let across = i64::from(from[1 - k]) + (2 * i128::from(i) * i128::from(short) + i128::from(long)).div_euclid(2 * i128::from(long)) as i64;
            let mut at = [0; 2];
            at[k] = (start + i) as i32;
            at[1 - k] = across.clamp(-1, i64::from(i32::MAX)) as i32;
            self.dot(at, c);
        }
    }

    fn wide_line(&mut self, a: At, b: At, width: f64, c: Rgba8) {
        let [a, b] = [a, b].map(|p| p.map(f64::from));
        let d = [b[0] - a[0], b[1] - a[1]];
        let long = d[0].hypot(d[1]);
        let half = width / 2.0;
        // A line of no length is a square of its pen.
        let along = if long > 0.0 { d.map(|x| x / long * half) } else { [half, 0.0] };
        let side = [-along[1], along[0]];
        let corner = |p: [f64; 2], s: f64, t: f64| [p[0] + s * along[0] + t * side[0], p[1] + s * along[1] + t * side[1]];
        self.fill_shape(&[corner(a, -1.0, -1.0), corner(b, 1.0, -1.0), corner(b, 1.0, 1.0), corner(a, -1.0, 1.0)], c);
    }

    /// drawPolygon: filled, then its outline, a pixel wide and closed.
    pub fn polygon(&mut self, points: &[At], inside: Option<Rgba8>, pen: Option<Rgba8>) {
        if let Some(c) = inside {
            let shape: Vec<[f64; 2]> = points.iter().map(|p| p.map(f64::from)).collect();
            self.fill_shape(&shape, c);
        }
        if let (Some(c), Some(last)) = (pen, points.last()) {
            let mut from = *last;
            for p in points {
                self.line(from, *p, 1, c);
                from = *p;
            }
        }
    }

    /// The pixels whose middles are in the shape (OddEvenFill). A middle right on an edge belongs to the shape on its left and above it, so two shapes side by side share none.
    fn fill_shape(&mut self, points: &[[f64; 2]], c: Rgba8) {
        let Some(last) = points.last().copied() else { return };
        let (mut top, mut bottom) = (f64::INFINITY, f64::NEG_INFINITY);
        points.iter().for_each(|p| (top, bottom) = (top.min(p[1]), bottom.max(p[1])));
        let mut met: Vec<f64> = vec![];
        for y in cut((top - 1.0).max(0.0))..cut(bottom + 1.0).min(self.h) {
            let middle = f64::from(y) + 0.5;
            met.clear();
            let mut a = last;
            for &b in points {
                let (up, down) = if a[1] < b[1] { (a, b) } else { (b, a) };
                if up[1] < middle && middle <= down[1] {
                    met.push(up[0] + (down[0] - up[0]) * ((middle - up[1]) / (down[1] - up[1])));
                }
                a = b;
            }
            met.sort_by(f64::total_cmp);
            for two in met.as_chunks::<2>().0 {
                // x + 0.5 over the one and not over the other.
                self.run(y, cut((two[0] - 0.5).clamp(-2.0, 1e9).floor()).saturating_add(1), cut((two[1] - 0.5).clamp(-2.0, 1e9).floor()), c);
            }
        }
    }

    /// drawEllipse, and drawArc of a full circle where `inside` is None. With its pen it is a pixel wider and taller than the rectangle's size, as `rect` is.
    pub fn ellipse(&mut self, r: Rect, inside: Option<Rgba8>, pen: Rgba8) {
        if r.w < 0 || r.h < 0 {
            return;
        }
        let [half_w, half_h] = [r.w, r.h].map(|n| f64::from(n) / 2.0);
        let [mx, my] = [f64::from(r.x) + half_w, f64::from(r.y) + half_h];
        // The pixels of a row: those whose middles are in the ellipse half a pixel larger all round.
        let row = |y: i64| -> Option<(i32, i32)> {
            let d = (y as f64 - my) / (half_h + 0.5);
            let reach = (half_w + 0.5) * (1.0 - d * d).max(0.0).sqrt();
            let (from, to) = (rounded((mx - reach).ceil()), rounded((mx + reach).floor()));
            (d.abs() < 1.0 && from <= to).then_some((from, to))
        };
        for y in r.y.max(0)..r.y.saturating_add(r.h).saturating_add(1).min(self.h) {
            let Some((from, to)) = row(i64::from(y)) else { continue };
            if let Some(c) = inside {
                self.run(y, from, to, c);
            }
            match (row(i64::from(y) - 1), row(i64::from(y) + 1)) {
                (Some(up), Some(down)) => {
                    // As far in as the row above or below doesn't reach.
                    let left = up.0.max(down.0).saturating_sub(1).max(from);
                    let right = up.1.min(down.1).saturating_add(1).min(to);
                    if left >= right {
                        self.run(y, from, to, pen);
                    } else {
                        self.run(y, from, left, pen);
                        self.run(y, right, to, pen);
                    }
                }
                _ => self.run(y, from, to, pen),
            }
        }
    }

    /// Letters' coverage laid on, but outside `within`.
    fn ink(&mut self, t: &RasteriseTextResult, at: At, within: Rect, c: Rgb8) {
        let (tw, th) = (t.w as i32, t.h as i32);
        for y in at[1].max(0)..at[1].saturating_add(th).min(self.h) {
            for x in at[0].max(0)..at[0].saturating_add(tw).min(self.w) {
                let a = t.a[tw as usize * (y - at[1]) as usize + (x - at[0]) as usize];
                if a > 0.0 && within.holds([x, y]) {
                    let p = &mut self.px[self.w as usize * y as usize + x as usize];
                    let a = f64::from(a.min(1.0));
                    *p = std::array::from_fn(|k| js_round(f64::from(p[k]) + (f64::from(c[k]) - f64::from(p[k])) * a) as u8);
                }
            }
        }
    }

    /// drawText in a rectangle: lines at '\n', and between words where `lies.wrap`. Left out where the font can't be read.
    pub fn text(&mut self, r: Rect, lies: Lies, s: &str, of: Type, c: Rgb8) {
        let mut lines: Vec<String> = vec![];
        for line in s.split('\n') {
            if lies.wrap {
                lines.extend(wrapped(line, |x| of.width(x) <= f64::from(r.w)));
            } else {
                lines.push(line.to_owned());
            }
        }
        // A line without letters is as high as any.
        let Some((high, baseline)) = of.line("x").map(|t| (t.h as i32, rounded(t.baseline))) else { return };
        let all = high.saturating_mul(lines.len() as i32);
        let mut y = match lies.down {
            Down::Top => r.y,
            Down::Center => r.y + (r.h - all) / 2,
            Down::Bottom => r.y + r.h - all,
        };
        let within = if lies.out { self.all() } else { r };
        for line in lines {
            if let Some(t) = Some(&line).filter(|l| !l.is_empty()).and_then(|l| of.line(l)) {
                let w = t.w as i32;
                let x = match lies.across {
                    Across::Left => r.x,
                    Across::Center => r.x + (r.w - w) / 2,
                    Across::Right => r.x + r.w - w,
                };
                self.ink(&t, [x, y + baseline - rounded(t.baseline)], within, c);
            }
            y += high;
        }
    }

    /// drawText at a place: the first letter begins at `x`, and the line stands on `baseline`.
    pub fn text_at(&mut self, [x, baseline]: At, s: &str, of: Type, c: Rgb8) {
        if let Some(t) = Some(s).filter(|s| !s.is_empty()).and_then(|s| of.line(s)) {
            self.ink(&t, [x, baseline - rounded(t.baseline)], self.all(), c);
        }
    }
}

/// A line broken between words, each part as long as `fits` lets it be.
fn wrapped(line: &str, fits: impl Fn(&str) -> bool) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for word in line.split(' ') {
        match out.last_mut() {
            Some(l) if fits(&format!("{l} {word}")) => {
                l.push(' ');
                l.push_str(word);
            }
            _ => out.push(word.to_owned()),
        }
    }
    out
}

/// What a panel's picture is made of: a base, and the panes put on it since. It keeps what was put, as the game's texture does.
#[derive(Clone, PartialEq, Debug)]
pub struct Screen {
    w: i32,
    h: i32,
    px: Vec<Rgba8>,
    changed: bool,
}

/// The size of every panel (each .bmp of theirs).
pub const PANEL_PX: [i32; 2] = [256, 128];

impl Screen {
    pub fn new([w, h]: [i32; 2], fill: Rgb8) -> Screen {
        Screen { w, h, px: vec![solid(fill); w.max(0) as usize * h.max(0) as usize], changed: true }
    }
    pub fn of(base: &Texture) -> Screen {
        Screen { w: base.w as i32, h: base.h as i32, px: base.px.as_chunks::<4>().0.to_vec(), changed: true }
    }

    /// ReplaceSubImage: `p` with its lower left corner at `x`, `y` from the screen's lower left. Nothing is blended. One that doesn't fit isn't put at all, as OpenGL refuses it
    /// (OpenShoresMain@063e763 src/lib/graphics/augleffects.cpp:4034-4077).
    pub fn put(&mut self, x: i32, y: i32, p: &Pane) {
        if x < 0 || y < 0 || p.w == 0 || p.h == 0 || x > self.w - p.w || y > self.h - p.h {
            return;
        }
        for (row, from) in p.px.chunks_exact(p.w as usize).enumerate() {
            let at = self.w as usize * ((self.h - y - p.h) as usize + row) + x as usize;
            for (to, c) in self.px[at..at + p.w as usize].iter_mut().zip(from) {
                let c = solid(*c);
                self.changed |= *to != c;
                *to = c;
            }
        }
    }

    /// One of the game's pictures put as it is; nothing where it isn't there.
    pub fn put_picture(&mut self, x: i32, y: i32, file: &str) {
        self.put(x, y, &Pane::of_picture(file));
    }

    pub fn size(&self) -> [i32; 2] {
        [self.w, self.h]
    }
    /// RGBA, top row first.
    pub fn bytes(&self) -> &[u8] {
        self.px.as_flattened()
    }
    /// Whether a pixel is another than at the last call.
    pub fn changes(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }
    pub fn texture(&self) -> Texture {
        from_rgba(self.w as u32, self.h as u32, self.bytes().to_vec())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INK: Rgba8 = [255, 255, 255, 255];

    /// The rows as text: '#' for ink.
    fn drawn(w: i32, h: i32, f: impl FnOnce(&mut Pane)) -> Vec<String> {
        let mut p = Pane::new(w, h, [0; 3]);
        f(&mut p);
        (0..h).map(|y| (0..w).map(|x| if p.pixel([x, y]) == Some([0; 3]) { '.' } else { '#' }).collect()).collect()
    }

    #[test]
    fn a_pen_makes_a_rectangle_one_larger() {
        let r = Rect::new(1, 1, 2, 2);
        assert_eq!(drawn(5, 5, |p| p.fill(r, INK)), [".....", ".##..", ".##..", ".....", "....."]);
        assert_eq!(drawn(5, 5, |p| p.rect(r, None, INK)), [".....", ".###.", ".#.#.", ".###.", "....."]);
    }

    #[test]
    fn a_line_has_both_ends_and_one_past_all_bounds_costs_nothing() {
        assert_eq!(drawn(4, 3, |p| p.line([0, 0], [3, 2], 1, INK)), ["#...", ".##.", "...#"]);
        let far = [i32::MAX, 1];
        assert_eq!(drawn(4, 3, |p| p.line([-far[0], 1], far, 0, INK)), ["....", "####", "...."]);
        // Five wide about its middle, with half of that past each end.
        assert_eq!(drawn(9, 7, |p| p.line([4, 3], [4, 3], 5, INK))[1], "..#####..");
        assert_eq!(drawn(9, 7, |p| p.line([3, 3], [5, 3], 3, INK)), [".........", ".........", "..#####..", "..#####..", "..#####..", ".........", "........."]);
    }

    #[test]
    fn small_and_huge_circles() {
        assert_eq!(drawn(6, 6, |p| p.ellipse(Rect::new(0, 0, 4, 4), None, INK)), [".###..", "#...#.", "#...#.", "#...#.", ".###..", "......"]);
        assert_eq!(drawn(4, 4, |p| p.ellipse(Rect::new(0, 0, 2, 2), Some(INK), INK)), ["###.", "###.", "###.", "...."]);
        // Its left side alone comes through the pane.
        let r = 1_000_000;
        assert_eq!(drawn(3, 2, |p| p.ellipse(Rect::new(1, -r, 2 * r, 2 * r), None, INK)), [".#.", ".#."]);
    }

    #[test]
    fn a_polygon_is_filled_to_its_far_edges_alone() {
        assert_eq!(drawn(4, 4, |p| p.polygon(&[[0, 0], [3, 0], [3, 2], [0, 2]], Some(INK), None)), ["###.", "###.", "....", "...."]);
    }

    #[test]
    fn a_tint_is_blended_and_a_scaled_picture_takes_the_middle_texel() {
        let mut p = Pane::new(1, 1, [100, 0, 200]);
        p.fill(p.all(), [255, 0, 0, 128]);
        assert_eq!(p.pixel([0, 0]), Some([178, 0, 100]));
        let two = from_rgba(2, 1, vec![255, 0, 0, 255, 0, 0, 255, 255]);
        let mut p = Pane::new(4, 1, [0; 3]);
        p.picture_in([0.0, 0.0, 4.0, 1.0], &two, false);
        assert_eq!([0, 1, 2, 3].map(|x| p.pixel([x, 0]).unwrap()[0]), [255, 255, 0, 0]);
    }

    #[test]
    fn what_is_put_counts_from_the_bottom_and_must_fit() {
        let mut s = Screen::new([4, 4], [0; 3]);
        assert!(s.changes() && !s.changes());
        s.put(1, 0, &Pane::new(2, 1, [9; 3]));
        assert_eq!(&s.bytes()[4 * (3 * 4 + 1)..][..4], [9, 9, 9, 255]);
        assert!(s.changes());
        s.put(3, 0, &Pane::new(2, 1, [7; 3]));
        assert!(!s.changes(), "it runs over the edge");
    }

    #[test]
    fn words_go_over_to_the_next_line() {
        assert_eq!(wrapped("a red ship of the line", |l| l.len() <= 8), ["a red", "ship of", "the line"]);
        assert_eq!(wrapped("unbreakable it is", |l| l.len() <= 5), ["unbreakable", "it is"]);
        assert_eq!(wrapped("", |_| true), [""]);
    }
}
