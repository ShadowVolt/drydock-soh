// SPDX-License-Identifier: MIT
//! Where a picture's caption, scale bar, legend and numbers go (render/labels.ts).


use crate::js::jsmath::{log10, pow};
use crate::js::jsnum::{js_max, js_round, to_fixed, to_js_string};
use crate::planned::Makers;
use crate::texture::font::{text_width, TEXT_HEIGHT};
use crate::vec3::{clamp, Vec3};

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

pub type Rgb8 = Vec3;

#[derive(Clone)]
pub struct TextItem {
    pub text: String,
    pub x: f64,
    pub y: f64,
    pub scale: f64,
    pub ink: Vec3,
}

#[derive(Clone)]
pub struct RectItem {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub color: Vec3,
}

pub struct LabelInput<'a> {
    pub size: f64,
    /// The design's name: the caption's first line.
    pub name: String,
    /// The view, in full and short (the short form is used when the full one won't fit): the caption's second line.
    pub view: String,
    pub view_short: String,
    /// The scale bar: pixels per foot and its text for a given length in feet; null for no bar.
    pub scale_bar: Option<LabelInputScaleBar<'a>>,
    pub legend: Vec<(String, Vec3)>,
    /// Problem markers in image pixels, with their problem numbers.
    pub markers: Vec<Vec3>,
    /// Highlighted parts' middles in image pixels, with their ids.
    pub ids: Vec<Vec3>,
}

pub struct LabelInputScaleBar<'a> {
    pub px_per_ft: f64,
    pub text: Box<dyn Fn(f64) -> String + 'a>,
}

#[derive(Clone)]
pub struct LayoutLabelsResult {
    pub texts: Vec<TextItem>,
    pub rects: Vec<RectItem>,
}

/// Three significant figures or so, without trailing zeros after the point: 6.096 gives "6.1", 100 gives "100".
pub fn format_number(x: f64) -> String {
    let s = to_fixed(x, if x >= 100.0 { 0 } else if x >= 10.0 { 1 } else { 2 });
    if !s.contains('.') {
        return s;
    }
    let cut = s.trim_end_matches('0');
    cut.strip_suffix('.').unwrap_or(cut).to_owned()
}

/// The labels' texts and filled rectangles, every one inside the image.
pub fn layout_labels(l: &LabelInput<'_>) -> LayoutLabelsResult {
    let (mut texts, mut rects): (Vec<TextItem>, Vec<RectItem>) = (vec![], vec![]);
    let size = l.size;
    if size < MIN_LABEL_SIZE {
        return LayoutLabelsResult { texts, rects };
    }
    let k = if size >= 600.0 { 2.0 } else { 1.0 };
    let m = 6.0 * k;
    let max_w = size - 2.0 * m;
    // Space each text's light panel takes beyond the text (draw_text pads by 2 x scale).
    let pad = |s: f64| 2.0 * s;
    // Caption: the name, then the view (in full when it fits, else short).
    let mut y = m;
    let full = fit_text(&l.view, max_w, k).filter(|t| t.0 == l.view);
    for (text, scale) in [fit_text(&l.name, max_w, k), full.or_else(|| fit_text(&l.view_short, max_w, k))].into_iter().flatten() {
        texts.push(TextItem { text, x: m, y, scale, ink: INK });
        y += (TEXT_HEIGHT + 5.0) * scale;
    }
    let caption_bottom = y;
    // Scale bar, bottom left: [x, y, w, h] of the block it takes.
    let mut bar: Option<[f64; 4]> = None;
    if let Some(b) = l.scale_bar.as_ref().filter(|b| b.px_per_ft > 0.0 && b.px_per_ft.is_finite()) {
        let ft = nice_feet((size * 0.22) / b.px_per_ft);
        let len = js_max(k, js_round(ft * b.px_per_ft));
        let label = fit_text(&(b.text)(ft), max_w, k);
        let s = label.as_ref().map_or(k, |l| l.1);
        let text_y = size - m - TEXT_HEIGHT * s;
        let bar_y = text_y - 5.0 * k;
        rects.push(RectItem { x: m, y: bar_y, w: len, h: 2.0 * k, color: INK });
        rects.push(RectItem { x: m, y: bar_y - 3.0 * k, w: k, h: 5.0 * k, color: INK });
        rects.push(RectItem { x: m + len - k, y: bar_y - 3.0 * k, w: k, h: 5.0 * k, color: INK });
        let w = js_max(len, label.as_ref().map_or(0.0, |l| text_width(&l.0, s) + pad(s)));
        if let Some((text, _)) = label {
            texts.push(TextItem { text, x: m, y: text_y, scale: s, ink: INK });
        }
        let top = bar_y - 3.0 * k - pad(s);
        bar = Some([m - pad(s), top, w + 2.0 * pad(s), size - top]);
    }
    // Legend, bottom right, stacked upwards; above the scale bar where they would meet.
    let (swatch, gap) = (7.0 * k, 3.0 * k);
    let mut ly = size - m;
    let mut moved = false;
    for (label, color) in l.legend.iter().rev() {
        let Some((text, scale)) = fit_text(label, max_w - swatch - gap, k) else { continue };
        let h = TEXT_HEIGHT * scale;
        let w = text_width(&text, scale);
        let x = clamp(size - m - w, m + swatch + gap, size - m - w);
        let mut top = ly - h;
        let around = [x - swatch - gap - pad(scale), top - pad(scale), w + swatch + gap + 2.0 * pad(scale), h + 2.0 * pad(scale)];
        if let Some(b) = bar.filter(|b| !moved && overlaps(&around, b)) {
            ly = b[1] - 2.0 * k;
            top = ly - h;
            moved = true;
        }
        if top - pad(scale) < caption_bottom {
            break;
        }
        texts.push(TextItem { text, x, y: top, scale, ink: INK });
        rects.push(RectItem { x: x - swatch - gap, y: top, w: swatch, h: swatch, color: *color });
        ly = top - 6.0 * k;
    }
    // Problem numbers, then part ids: beside their points, moved inside the image, skipped where they'd cover another.
    let block = |t: &TextItem| [t.x - pad(t.scale), t.y - pad(t.scale), text_width(&t.text, t.scale) + 2.0 * pad(t.scale), TEXT_HEIGHT * t.scale + 2.0 * pad(t.scale)];
    let mut taken: Vec<[f64; 4]> = texts.iter().map(block).collect();
    let markers = l.markers.iter().map(|[x, y, num]| (x + 6.0 * k, y - 3.0 * k, to_js_string(*num), MARKER_INK));
    let ids = l.ids.iter().map(|[x, y, id]| (*x, *y, format!("#{}", to_js_string(*id)), ID_INK));
    for (px, py, text, ink) in markers.chain(ids) {
        let (w, h) = (text_width(&text, k), TEXT_HEIGHT * k);
        if !px.is_finite() || !py.is_finite() || w + 2.0 * pad(k) > size || h + 2.0 * pad(k) > size {
            continue;
        }
        let item = TextItem { text, x: clamp(js_round(px), pad(k), size - w - pad(k)), y: clamp(js_round(py), pad(k), size - h - pad(k)), scale: k, ink };
        let around = block(&item);
        if !taken.iter().any(|b| overlaps(&around, b)) {
            taken.push(around);
            texts.push(item);
        }
    }
    LayoutLabelsResult { texts, rects }
}

/// Images smaller than this get no labels: nothing would be legible.
pub const MIN_LABEL_SIZE: f64 = 48.0;
const INK: Rgb8 = [20.0, 24.0, 32.0];
const MARKER_INK: Rgb8 = [150.0, 0.0, 0.0];
const ID_INK: Rgb8 = [140.0, 60.0, 0.0];

/// A scale bar length near a fifth of the image: 1, 2 or 5 times a power of ten feet.
fn nice_feet(target: f64) -> f64 {
    let p = pow(10.0, log10(target).floor());
    [5.0, 2.0, 1.0].into_iter().find(|m| m * p <= target).map_or(p, |m| m * p)
}

/// `text` fitted to `maxW` pixels: at scale `k` if it fits, else at scale 1, else cut at scale 1 to end with "…". Null
/// when not even "…" fits.
pub fn fit_text(text: &str, max_w: f64, k: f64) -> Option<(String, f64)> {
    for scale in [k, 1.0] {
        if text_width(text, scale) <= max_w {
            return Some((text.to_owned(), scale));
        }
    }
    let ends = text.char_indices().rev().map(|(at, _)| at);
    ends.map(|at| format!("{}\u{2026}", text[..at].trim_end())).find(|cut| text_width(cut, 1.0) <= max_w).map(|cut| (cut, 1.0))
}

fn overlaps(a: &[f64; 4], b: &[f64; 4]) -> bool {
    a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3]
}
