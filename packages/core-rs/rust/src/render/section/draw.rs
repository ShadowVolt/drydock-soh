// SPDX-License-Identifier: MIT
//! A section as a picture: each part filled in its own color (`part_colors::part_color` by its place in the section), what two parts both cover hatched, a ruler in feet along the bottom and the
//! left side, a key of the parts, and, when one is given, a reference's outline as a line. The sheet with its ruler and key is profiles.rs' too.
//!
//! The outline is what Measure Picture reads: `geometry/picture.rs` `picture_outline`, along rows, its pixels put in the ship by `fit/lay.rs`.

use crate::companion::Depth;
use crate::fit::lay::{Lay, LaidPicture};
use crate::format::errors::SohError;
use crate::geometry::picture::{picture_outline, OutlineOptions, OutlineStation, Outlined};
use crate::geometry::section::relate::RelationKind;
use crate::geometry::section::slice::{Section, SectionLoop, SectionPlane};
use crate::js::jsmath::hypot2;
use crate::render::labels::{fit_text, format_number};
use crate::render::part_colors::{part_color, PART_COLORS};
use crate::texture::font::{text_width, TEXT_HEIGHT};
use crate::texture::image::{Image, PngOptions, Rgba};
use crate::vec3::{dot, Vec2, Vec3};

pub struct SectionDrawing<'a> {
    pub section: &'a Section,
    /// What the key calls each part, in the section's order: "12 Nacelle".
    pub names: &'a [String],
    /// Its outline is drawn in. One that doesn't lie square to the plane is refused: "ref-2 is seen from above, and this section from starboard".
    pub reference: Option<&'a LaidPicture>,
    /// Pixels a side, 256 to 2048.
    pub size: u32,
}

/// Dark, so that a gap between two parts, any of whose colors is lighter, shows.
pub(super) const GROUND: [u8; 3] = [24, 26, 32];
pub(super) const INK: [u8; 3] = [225, 228, 235];
const DARK: [u8; 3] = [12, 12, 16];
const OUTLINE: [u8; 3] = [255, 70, 60];
/// How much of its color the edge of a part keeps.
const EDGE: f64 = 0.55;
/// Feet round a section that cuts nothing.
const EMPTY_FT: f64 = 10.0;

pub(super) fn ink(c: [u8; 3]) -> Rgba {
    Rgba { rgb: c.map(f64::from), a: None }
}

/// The part color of place `i`, in bytes.
pub(super) fn color(i: usize) -> [u8; 3] {
    part_color(i).rgb.map(|x| (x * 255.0).round() as u8)
}

/// The least of 1, 2 and 5 times a power of ten (from 0.01 ft) that is at least `least`.
fn step_over(least: f64) -> f64 {
    let mut step = 0.01;
    for by in [2.0, 2.5, 2.0].into_iter().cycle() {
        if step >= least || step > 1e12 {
            break;
        }
        step *= by;
    }
    step
}

/// A line of the key, with its color's swatch when it has one.
pub(super) type KeyLine = (String, Option<[u8; 3]>);

/// A picture with a ruler along the left and the bottom and a key over it.
pub(super) struct Sheet {
    pub img: Image,
    /// 1 or 2: the letters' and lines' size.
    pub k: f64,
    /// Where the drawing is: left, top, right, bottom, in whole pixels.
    pub plot: [f64; 4],
    /// The place at the plot's lower left corner, and pixels a foot.
    lo: Vec2,
    scale: f64,
}

impl Sheet {
    /// `bounds`: what has to show, in feet; one scale both ways, centered. `axes`: what the right and up of the ruler are called.
    pub fn new(size: u32, bounds: [Vec2; 2], key: &[KeyLine], axes: [&str; 2]) -> Result<Sheet, SohError> {
        if !(256..=2048).contains(&size) {
            return Err(SohError::new(format!("size is a number of pixels from 256 to 2048, not {size}")));
        }
        let side = f64::from(size);
        let k = if size >= 600 { 2.0 } else { 1.0 };
        let mut img = Image::new(side, side, Some(2048.0))?;
        img.fill(&ink(GROUND));
        let line = (TEXT_HEIGHT + 4.0) * k;

        // The key, flowing from left to right, no taller than a third of the picture.
        let (swatch, gap) = (TEXT_HEIGHT * k, 4.0 * k);
        let rows = ((side / 3.0 / line).floor() as usize).max(1);
        let (mut x, mut row, mut told) = (gap, 0usize, 0usize);
        for (label, c) in key {
            let mark = if c.is_some() { swatch + gap } else { 0.0 };
            let Some((text, s)) = fit_text(label, side - 3.0 * gap - mark, k) else { continue };
            let w = mark + text_width(&text, s) + 3.0 * gap;
            if x + w > side && x > gap {
                (x, row) = (gap, row + 1);
            }
            // Room is left on the last row for what didn't fit.
            if row >= rows || (row + 1 == rows && told + 1 < key.len() && x + w + text_width("and 999 more", k) > side) {
                row = row.min(rows - 1);
                img.text(&format!("and {} more", key.len() - told), x, gap + row as f64 * line, &ink(INK), Some(k));
                break;
            }
            let y = gap + row as f64 * line;
            if let Some(c) = c {
                img.rect(x, y, swatch, swatch, &ink(*c));
            }
            img.text(&text, x + mark, y + (TEXT_HEIGHT * (k - s)) / 2.0, &ink(INK), Some(s));
            x += w;
            told += 1;
        }
        let key_rows = if key.is_empty() { 0.0 } else { (row + 1) as f64 };

        let widest = text_width("-888.8", k);
        let top = (gap + key_rows * line + line).round();
        let plot = [(widest + 8.0 * k).round(), top, (side - 3.0 * gap).round(), (side - 2.0 * line - 6.0 * k).round()];
        let [b0, b1] = bounds;
        let (w, h) = ((b1[0] - b0[0]).max(1e-3), (b1[1] - b0[1]).max(1e-3));
        // A twentieth of the plot stays free all round.
        let scale = 0.9 * ((plot[2] - plot[0]) / w).min((plot[3] - plot[1]) / h);
        let lo = [(b0[0] + b1[0]) / 2.0 - (plot[2] - plot[0]) / scale / 2.0, (b0[1] + b1[1]) / 2.0 - (plot[3] - plot[1]) / scale / 2.0];
        let mut sheet = Sheet { img, k, plot, lo, scale };
        sheet.ruler(axes, widest);
        Ok(sheet)
    }

    /// Where a place in feet is on the picture.
    pub fn px(&self, q: &Vec2) -> Vec2 {
        [self.plot[0] + (q[0] - self.lo[0]) * self.scale, self.plot[3] - (q[1] - self.lo[1]) * self.scale]
    }

    fn ruler(&mut self, axes: [&str; 2], widest: f64) {
        let (k, [x0, y0, x1, y1]) = (self.k, self.plot);
        let c = ink(INK);
        self.img.rect(x0 - k, y0, k, y1 - y0 + k, &c);
        self.img.rect(x0 - k, y1, x1 - x0 + k, k, &c);
        for axis in 0..2 {
            let apart = if axis == 0 { widest + 8.0 * k } else { 4.0 * TEXT_HEIGHT * k };
            let step = step_over(apart / self.scale);
            let from = self.lo[axis];
            let to = from + (if axis == 0 { x1 - x0 } else { y1 - y0 }) / self.scale;
            let first = (from / step).ceil();
            let marks = (0..1000).map(|i| (first + f64::from(i)) * step).take_while(|n| *n <= to);
            for n in marks {
                let label = format_number(if n == 0.0 { 0.0 } else { n });
                let p = self.px(&[n, n]);
                if axis == 0 {
                    self.img.rect(p[0].floor(), y1 + k, k, 4.0 * k, &c);
                    let x = (p[0] - text_width(&label, k) / 2.0).min(x1 - text_width(&label, k));
                    self.img.text(&label, x, y1 + 7.0 * k, &c, Some(k));
                } else {
                    self.img.rect(x0 - 5.0 * k, p[1].floor(), 4.0 * k, k, &c);
                    self.img.text(&label, x0 - 7.0 * k - text_width(&label, k), p[1] - TEXT_HEIGHT * k / 2.0, &c, Some(k));
                }
            }
        }
        let along = format!("{}, ft", axes[0]);
        self.img.text(&along, x1 - text_width(&along, k), y1 + (TEXT_HEIGHT + 11.0) * k, &c, Some(k));
        self.img.text(&format!("{}, ft", axes[1]), 2.0 * k, y0 - (TEXT_HEIGHT + 3.0) * k, &c, Some(k));
    }

    /// A line between two places in feet.
    pub fn line(&mut self, a: &Vec2, b: &Vec2, c: [u8; 3], width: f64) {
        let (a, b) = (self.px(a), self.px(b));
        self.img.line(a, b, &ink(c), Some(width));
    }

    pub fn png(&self) -> Result<Vec<u8>, SohError> {
        self.img.to_png(&PngOptions { depth: Some(Depth::Auto), ..PngOptions::default() })
    }
}

/// The points of an outline, and the edges of it: back to the first when it is closed.
fn edges(l: &SectionLoop) -> impl Iterator<Item = (Vec2, Vec2)> + '_ {
    let pts = l.points.as_chunks::<2>().0;
    let n = pts.len();
    (0..if l.closed { n } else { n.saturating_sub(1) }).map(move |i| (pts[i], pts[(i + 1) % n]))
}

/// What a plane's normal is seen from, as a reader calls it.
fn seen_from(n: &Vec3) -> &'static str {
    const NAMES: [[&str; 2]; 3] = [["from starboard", "from port"], ["from ahead", "from astern"], ["from above", "from below"]];
    (0..3).find(|k| n[*k].abs() > 0.9999).map_or("at a slant", |k| NAMES[k][usize::from(n[k] < 0.0)])
}

/// The names of a plane's right and up.
fn axis_name(v: &Vec3, other: &'static str) -> &'static str {
    (0..3).find(|k| v[*k] > 0.9999).map_or(other, |k| ["x", "y", "z"][k])
}

/// The edge of the shape Measure Picture finds on a picture, as segments in its pixels: the ends of every row's pieces, and where one row has what the next has not.
fn outline_segments(stations: &[OutlineStation], every: f64, height: f64) -> Vec<[Vec2; 2]> {
    let mut out = vec![];
    let mut above: Vec<[f64; 2]> = vec![];
    let mut bottom = 0.0;
    for s in stations {
        let top = s.at - 0.5;
        if top > bottom && !above.is_empty() {
            across(&above, &[], bottom, &mut out);
            above.clear();
        }
        let next = (top + every).min(height);
        across(&above, &s.spans, top, &mut out);
        for x in s.spans.iter().flatten() {
            out.push([[*x, top], [*x, next]]);
        }
        above.clone_from(&s.spans);
        bottom = next;
    }
    across(&above, &[], bottom, &mut out);
    out
}

/// The stretches of a row's edge at `y` that one of the two rows beside it has and the other hasn't.
fn across(above: &[[f64; 2]], below: &[[f64; 2]], y: f64, out: &mut Vec<[Vec2; 2]>) {
    let mut ends: Vec<f64> = above.iter().chain(below).flatten().copied().collect();
    ends.sort_by(f64::total_cmp);
    let has = |spans: &[[f64; 2]], x: f64| spans.iter().any(|s| s[0] < x && x < s[1]);
    for w in ends.windows(2) {
        let middle = (w[0] + w[1]) / 2.0;
        if w[1] > w[0] && has(above, middle) != has(below, middle) {
            out.push([[w[0], y], [w[1], y]]);
        }
    }
}

/// The reference's outline on the section.
fn reference_lines(p: &LaidPicture, plane: &SectionPlane) -> Result<Vec<[Vec2; 2]>, SohError> {
    let lay = Lay::of(p)?;
    if dot(&lay.normal, &plane.normal).abs() < 0.9999 {
        return Err(SohError::new(format!("{} is seen {}, and this section {}", p.name, seen_from(&lay.normal), seen_from(&plane.normal))));
    }
    // At most 1000 rows are told.
    let every = (lay.px[1] / 1000.0).ceil().max(1.0);
    let read = picture_outline(&p.png, &OutlineOptions { columns: false, stations: None, every: Some(every), range: None, background: None, contrast: None })
        .map_err(|e| SohError::new(format!("{}: {}", p.name, e.message)))?;
    match read {
        Outlined::Unclear(why) => Err(SohError::new(format!("{}: its outline can't be read: {why}", p.name))),
        Outlined::Clear(o) => Ok(outline_segments(&o.stations, every, lay.px[1]).iter().map(|s| s.map(|q| plane.on(&lay.to_ship(&q)))).collect()),
    }
}

/// The pixels of the plot a part's closed outlines hold, by the winding of its rings, so that holes are left out.
fn covered(loops: &[SectionLoop], sheet: &Sheet, w: usize, mut fill: impl FnMut(usize)) {
    let [x0, y0, x1, y1] = sheet.plot.map(|v| v as usize);
    let mut rows: Vec<Vec<(f64, i32)>> = vec![vec![]; y1 - y0];
    for l in loops.iter().filter(|l| l.closed) {
        for (a, b) in edges(l) {
            let (a, b) = (sheet.px(&a), sheet.px(&b));
            let (top, low, way) = if a[1] < b[1] { (a, b, 1) } else { (b, a, -1) };
            // The rows whose centers lie from the upper end to the lower one, without it.
            let first = ((top[1] - 0.5).ceil().max(y0 as f64)) as usize;
            let end = ((low[1] - 0.5).ceil().max(0.0) as usize).min(y1);
            for y in first..end {
                let t = (y as f64 + 0.5 - top[1]) / (low[1] - top[1]);
                rows[y - y0].push((top[0] + t * (low[0] - top[0]), way));
            }
        }
    }
    for (row, mut at) in rows.into_iter().enumerate() {
        at.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut winding = 0;
        for pair in at.windows(2) {
            winding += pair[0].1;
            if winding != 0 {
                let from = ((pair[0].0 - 0.5).ceil().max(x0 as f64)) as usize;
                let to = ((pair[1].0 - 0.5).ceil().max(0.0) as usize).min(x1);
                for x in from..to {
                    fill((y0 + row) * w + x);
                }
            }
        }
    }
}

/// The section as a PNG. Framed on the parts, and on the reference's outline when it is larger; one scale both ways. A section that cuts nothing is refused by the caller, not here: an empty one
/// gives the ruler alone.
pub fn draw_section(o: &SectionDrawing<'_>) -> Result<Vec<u8>, SohError> {
    let plane = &o.section.plane;
    let outline = o.reference.map(|p| reference_lines(p, plane)).transpose()?.unwrap_or_default();
    let mut bounds = [[f64::INFINITY; 2], [f64::NEG_INFINITY; 2]];
    let points = o.section.parts.iter().flat_map(|p| &p.loops).flat_map(|l| l.points.as_chunks::<2>().0.iter().copied());
    for q in points.chain(outline.iter().flatten().copied()) {
        for a in 0..2 {
            bounds[0][a] = bounds[0][a].min(q[a]);
            bounds[1][a] = bounds[1][a].max(q[a]);
        }
    }
    if !bounds[0].iter().chain(&bounds[1]).all(|x| x.is_finite()) {
        let at = plane.on(&plane.at);
        bounds = [at.map(|x| x - EMPTY_FT), at.map(|x| x + EMPTY_FT)];
    }

    // With more parts than colors the drawing has their numbers, and the key says no more than how to read them.
    let many = o.section.parts.len() > PART_COLORS;
    let mut key: Vec<KeyLine> = if many { vec![(format!("{} parts, by number, colors repeat", o.section.parts.len()), None)] } else { vec![] };
    key.extend(o.section.parts.iter().enumerate().filter(|_| !many).map(|(i, p)| (o.names.get(i).cloned().unwrap_or_else(|| p.part.0.to_string()), Some(color(i)))));
    if o.section.relations.iter().any(|r| r.kind == RelationKind::Overlap) {
        key.push(("hatched: two parts at once".to_owned(), None));
    }
    if let Some(p) = o.reference {
        key.push((format!("{} outline", p.name), Some(OUTLINE)));
    }
    let mut sheet = Sheet::new(o.size, bounds, &key, [axis_name(&plane.u, "right"), axis_name(&plane.v, "up")])?;
    let own = fill_parts(&mut sheet, o.section);
    for [a, b] in &outline {
        let width = 1.5 * sheet.k;
        sheet.line(a, b, OUTLINE, width);
    }
    if many {
        let left = number_parts(&mut sheet, o.section, &own);
        if left > 0 {
            let (k, [x0, _, x1, y1]) = (sheet.k, sheet.plot);
            let said = format!("{left} more too close to number: give parts");
            if let Some((text, s)) = fit_text(&said, x1 - x0 - 4.0 * k, k) {
                sheet.img.text(&text, x0 + 4.0 * k, y1 - (TEXT_HEIGHT + 3.0) * k, &ink(INK), Some(s));
            }
        }
    }
    sheet.png()
}

/// Puts each part's number in it where it is wide enough, else on its outline, in its own color, where it covers little of another part and no other number. The largest go first. Gives how many
/// parts found no place.
fn number_parts(sheet: &mut Sheet, section: &Section, own: &[[u16; 2]]) -> usize {
    let (k, w) = (sheet.k, sheet.img.width as usize);
    let [x0, y0, x1, y1] = sheet.plot;
    let mut order: Vec<usize> = (0..section.parts.len()).collect();
    let size = |i: usize| section.parts[i].loops.iter().flat_map(edges).map(|(a, b)| hypot2(b[0] - a[0], b[1] - a[1])).sum::<f64>();
    order.sort_by(|a, b| size(*b).total_cmp(&size(*a)));
    // The line at the bottom is kept for what is left out.
    let mut taken: Vec<[f64; 4]> = vec![[x0, y1 - (TEXT_HEIGHT + 6.0) * k, x1, y1]];
    let mut left = 0;
    for i in order {
        let text = section.parts[i].part.0.to_string();
        let (tw, th) = (text_width(&text, k), TEXT_HEIGHT * k);
        let mut best: Option<(f64, [f64; 2], bool)> = None;
        let lines: Vec<(Vec2, Vec2)> = section.parts[i].loops.iter().flat_map(edges).map(|(a, b)| (sheet.px(&a), sheet.px(&b))).collect();
        let around: f64 = lines.iter().map(|(a, b)| hypot2(b[0] - a[0], b[1] - a[1])).sum();
        // Some forty places round it, each tried on the line and a little to its sides.
        let step = (around / 40.0).max(6.0);
        for (a, b) in &lines {
            let n = (hypot2(b[0] - a[0], b[1] - a[1]) / step).ceil().clamp(1.0, 40.0);
            for s in 0..n as usize {
                let t = (s as f64 + 0.5) / n;
                let on = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
                let (dx, dy) = (tw / 2.0 + 4.0 * k, th / 2.0 + 4.0 * k);
                for by in [[0.0, 0.0], [dx, 0.0], [-dx, 0.0], [0.0, dy], [0.0, -dy]] {
                    let c = [on[0] + by[0], on[1] + by[1]];
                    let r = [c[0] - tw / 2.0 - k, c[1] - th / 2.0 - k, c[0] + tw / 2.0 + k, c[1] + th / 2.0 + k];
                    if r[0] < x0 || r[1] < y0 || r[2] > x1 || r[3] > y1 || taken.iter().any(|q| r[0] < q[2] && q[0] < r[2] && r[1] < q[3] && q[1] < r[3]) {
                        continue;
                    }
                    let (mut mine, mut others, mut all) = (0.0, 0.0, 0.0);
                    for y in r[1] as usize..r[3] as usize {
                        for x in r[0] as usize..r[2] as usize {
                            all += 1.0;
                            match own[y * w + x] {
                                [a, NONE] if usize::from(a) == i => mine += 1.0,
                                [NONE, _] => {}
                                _ => others += 1.0,
                            }
                        }
                    }
                    let inside = mine == all;
                    // On open ground a number beside its line could be another's: only on the line itself, or in the part.
                    if !inside && by != [0.0, 0.0] {
                        continue;
                    }
                    let cost = if inside { 0.0 } else { 0.05 + others / all };
                    if cost < 0.3 && best.as_ref().is_none_or(|q| cost < q.0) {
                        best = Some((cost, [r[0], r[1]], inside));
                    }
                }
            }
        }
        let Some((_, [x, y], inside)) = best else {
            left += 1;
            continue;
        };
        let (x, y) = (x.round(), y.round());
        if !inside {
            sheet.img.rect(x, y, tw + 2.0 * k, th + 2.0 * k, &ink(GROUND));
        }
        let own_color = color(i);
        let light = 0.299 * f64::from(own_color[0]) + 0.587 * f64::from(own_color[1]) + 0.114 * f64::from(own_color[2]);
        let letters = if !inside { own_color.map(|c| c.saturating_add(40)) } else if light > 110.0 { DARK } else { INK };
        sheet.img.text(&text, x + k, y + k, &ink(letters), Some(k));
        taken.push([x, y, x + tw + 2.0 * k, y + th + 2.0 * k]);
    }
    left
}

const NONE: u16 = u16::MAX;

/// Fills the parts, and gives the first two that cover each pixel, by their place in the section.
fn fill_parts(sheet: &mut Sheet, section: &Section) -> Vec<[u16; 2]> {
    let (w, h) = (sheet.img.width as usize, sheet.img.height as usize);
    // The first two parts that cover each pixel, by their place in the section.
    let mut own = vec![[NONE; 2]; w * h];
    let mut thin = vec![false; section.parts.len()];
    for (i, part) in section.parts.iter().enumerate().take(usize::from(NONE)) {
        let mut pixels = 0usize;
        covered(&part.loops, sheet, w, |p| {
            pixels += 1;
            let at = &mut own[p];
            at[usize::from(at[0] != NONE)] = i as u16;
        });
        let around: f64 = part.loops.iter().filter(|l| l.closed).flat_map(edges).map(|(a, b)| hypot2(b[0] - a[0], b[1] - a[1]) * sheet.scale).sum();
        // Under a pixel and a half wide on the whole: drawn as lines too, or nothing of it might show.
        thin[i] = 4.0 * (pixels as f64) < 3.0 * around;
    }

    // Two parts with a gap between them may fill pixels side by side when it is under a pixel wide: the first gives its pixel up.
    let gaps: Vec<(u16, u16)> = section
        .relations
        .iter()
        .filter(|r| r.kind == RelationKind::Gap)
        .filter_map(|r| {
            let of = |id| section.parts.iter().position(|p| p.part == id).map(|i| i as u16);
            Some((of(r.a)?, of(r.b)?))
        })
        .collect();
    let [x0, y0, x1, y1] = sheet.plot.map(|v| v as usize);
    let beside = |p: usize| [p - 1, p + 1, p - w, p + w];
    for y in y0..y1 {
        for x in x0..x1 {
            let p = y * w + x;
            let [a, second] = own[p];
            if a == NONE || second != NONE {
                continue;
            }
            if beside(p).iter().any(|&q| own[q][1] == NONE && gaps.contains(&(a, own[q][0]))) {
                own[p] = [NONE; 2];
            }
        }
    }

    let k = sheet.k as usize;
    for y in y0..y1 {
        for x in x0..x1 {
            let p = y * w + x;
            let [a, b] = own[p];
            if a == NONE {
                continue;
            }
            let rgb = if b != NONE {
                // Stripes of the two colors, with a dark line between.
                match (x + y) % (8 * k) {
                    n if n < k => DARK,
                    n if n < 4 * k => color(usize::from(a)),
                    _ => color(usize::from(b)),
                }
            } else if beside(p).iter().any(|&q| !own[q].contains(&a)) {
                color(usize::from(a)).map(|c| (f64::from(c) * EDGE) as u8)
            } else {
                color(usize::from(a))
            };
            sheet.img.rect(x as f64, y as f64, 1.0, 1.0, &ink(rgb));
        }
    }

    for (i, part) in section.parts.iter().enumerate() {
        for l in part.loops.iter().filter(|l| !l.closed || thin.get(i) == Some(&true)) {
            for (a, b) in edges(l) {
                let width = if l.closed { 1.0 } else { 2.0 };
                sheet.line(&a, &b, color(i), width);
            }
        }
    }
    own
}
