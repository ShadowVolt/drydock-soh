// SPDX-License-Identifier: MIT
//! Screen layouts: the structure of a screen (a frame, a menu, a split, a schematic, a readout grid, a keypad, an alert,
//! a door panel, a console strip, a wall display), independent of its look. Each layout places boxes and asks the style
//! (./styles) to draw frames, bars, corners, buttons, labels and readouts in them, so every layout works in every style.
//! Each adapts to the aspect ratio asked for and refuses one it can't fit. Deterministic for a seed.

use crate::format::errors::SohError;
use crate::format::header::IMAGE_WRITE_LIMIT_PX;
use crate::js::jsmath::{acos, cos, sin};
use crate::js::jsnum::{is_js_whitespace, js_max as max, js_min as min, js_round as round, to_fixed, to_js_string};
use crate::js::json::{string_value, stringify};
use crate::js::jsstr::{len_utf16, to_upper_case};
use crate::js::map::{JsMap, JsSet};
use crate::planned::Makers;
use crate::texture::font::{excerpt, fill_paths, require_glyphs, FontChoice, OutlineFont};
use crate::texture::image::{rng, Image, Rgba};
use crate::texture::screens::draw::{
    accent, body_cap, box_, box_json, cap_limit, cap_to_read, check_content, display_px, fit_text, font_for, inset, mix, own_text, readable, text_width_at, BarEnds, BarEndsDir, BarEndsOuter, BoxArea,
    ButtonOpts, Corner, Filler, FrameSpec, FrameSpecJoins, LabelOpts, ReadoutOpts, ScreenCtx, ScreenStyle, StyleOrName, TextAlign, TextTrace, TextTraceRole, LEGIBLE_PX, PANEL_FT, SEATED_FT, STANDING_FT,
};
use crate::texture::screens::shapes::round_rect;
use crate::texture::screens::silhouette::silhouette_mask;
use crate::texture::screens::styles::index::screen_styles;
use crate::vec3::{Vec2, Vec3};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::{Arc, OnceLock};

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// A screen's layout: the shapes it suits (width over height) and its title when none is given.
#[derive(Clone, Copy)]
pub struct ScreenLayout {
    pub aspect: [f64; 2],
    pub title: &'static str,
}

/// The layouts by name, in the order they are listed.
pub fn screen_layouts() -> &'static JsMap<&'static str, ScreenLayout> {
    static ALL: OnceLock<JsMap<&'static str, ScreenLayout>> = OnceLock::new();
    ALL.get_or_init(|| {
        let l = |lo, hi, title| ScreenLayout { aspect: [lo, hi], title };
        [
            ("frame", l(0.25, 4.0, "OPERATIONS")),
            ("header", l(0.25, 8.0, "OPERATIONS")),
            ("sidebarMenu", l(0.25, 4.0, "MAIN MENU")),
            ("split", l(0.25, 4.0, "OPERATIONS")),
            ("schematic", l(0.25, 4.0, "SCHEMATIC")),
            ("readoutGrid", l(0.25, 4.0, "STATUS")),
            ("keypad", l(0.25, 3.0, "ACCESS")),
            ("alert", l(0.2, 6.0, "RED ALERT")),
            ("doorPanel", l(0.15, 2.5, "QUARTERS")),
            ("consoleStrip", l(0.1, 12.0, "CONSOLE")),
            ("wallDisplay", l(0.3, 8.0, "OPERATIONS")),
        ]
        .into_iter()
        .collect()
    })
}

/// A screen's options.
#[derive(Clone)]
pub struct ScreenOpts {
    pub width: f64,
    pub height: f64,
    pub title: Option<String>,
    pub labels: Option<Vec<String>>,
    pub values: Option<Vec<String>>,
    pub palette: Option<String>,
    /// Accent colors in place of the palette's.
    pub colors: Option<Vec<Vec3>>,
    pub font: Option<FontChoice>,
    pub seed: Option<f64>,
    /// The schematic layout's ship: a picture of it on a plain, smoothly shaded or clear background (a rendered top or side view, light or dark).
    pub silhouette: Option<Image>,
    /// Pixels of background kept round the art, so it isn't jammed on the edge (default about a 50th of the shorter side; 0 for none).
    pub margin: Option<f64>,
    /// 'transparent' clears what is outside the screen's outline, for a palette slot that takes alpha; 'filled' (the default) leaves it background.
    pub corners: Option<ScreenOptsCorners>,
    /// What to put in place of a character the font has no glyph for ('' leaves it out).
    pub missing: Option<String>,
    /// The panel the screen goes on: its shorter side in feet (default 0.75, as the AEC Starseeker's helm).
    pub panel_ft: Option<f64>,
    /// How far away it is read from, in feet (default 3.5, a seated crew's; 5 for a door panel).
    pub distance_ft: Option<f64>,
    /// True refuses the screen where the notes would say that text given isn't shown, is shortened, or is too small to read.
    pub strict: Option<bool>,
}

named! {
    /// A screen's options.
    pub enum ScreenOptsCorners {
        Filled = "filled",
        Transparent = "transparent",
    }
}

/// A screen's own shape.
#[derive(Clone)]
pub struct ScreenOutline {
    /// Each corner's radius in pixels, as the art has it and its margin added; 0 is square.
    pub corners: JsMap<Corner, f64>,
    /// The shape in 0..1 UVs (v up), anticlockwise from the bottom left, its curves in straight pieces: a plate cut to it fits the art.
    pub polygon: Vec<Vec2>,
}

#[derive(Clone)]
pub struct RenderedScreen {
    pub image: Image,
    pub outline: ScreenOutline,
    /// A point (u, v) in a patch of plain background, for a plate's rim; null when there is none.
    pub flat: Option<Vec2>,
    /// The pixels of background round the art.
    pub margin: f64,
    /// The text given that isn't shown (how many labels and values), is shortened, or is too small to read from where the screen is read; and what was done with odd characters.
    pub notes: Vec<String>,
}

named! {
    pub enum ScreenLayoutName {
        Alert = "alert",
        ConsoleStrip = "consoleStrip",
        DoorPanel = "doorPanel",
        Frame = "frame",
        Header = "header",
        Keypad = "keypad",
        ReadoutGrid = "readoutGrid",
        Schematic = "schematic",
        SidebarMenu = "sidebarMenu",
        Split = "split",
        WallDisplay = "wallDisplay",
    }
}

/// What every pane of a screen shares.
struct Shared {
    values: Option<Vec<String>>,
    /// The filler values so far: drawn once each, in order, so a value is the same wherever it is shown.
    made: Vec<String>,
    rand: Box<dyn FnMut() -> f64>,
    style: Arc<dyn ScreenStyle>,
    font: Arc<OutlineFont>,
    /// The next of the values given to be shown; every pane of a screen goes on from the last.
    cursor: usize,
    /// What a layout couldn't draw of its own, for the notes.
    lost: Vec<String>,
}

#[derive(Clone)]
struct Resolved<'a> {
    title: String,
    /// Whether the title is the style's filler, so it may be left out, and whether the labels and values were given.
    own_title: bool,
    given: bool,
    given_values: bool,
    labels: Rc<Vec<String>>,
    /// How far on in the values this pane starts.
    turn: usize,
    silhouette: Option<&'a Image>,
    /// Where the layout is a pane of a screen: the edges another pane is against.
    joins: Option<FrameSpecJoins>,
    shared: Rc<RefCell<Shared>>,
}

impl Resolved<'_> {
    fn value(&self, i: usize) -> Result<String, SohError> {
        let i = i + self.turn;
        let s = &mut *self.shared.borrow_mut();
        if let Some(v) = &s.values {
            return Ok(v[i % v.len()].clone());
        }
        while s.made.len() <= i {
            let t = s.style.filler(Filler::Value, &mut s.rand);
            s.made.push(own_text(&s.font, &t)?);
        }
        Ok(s.made[i].clone())
    }

    /// The next value given, or filler's `k`th.
    fn next_value(&self, k: usize) -> Result<String, SohError> {
        let at = if self.given_values { self.shared.borrow().cursor } else { k };
        self.value(at)
    }

    /// Goes on to the next value given.
    fn step(&self) {
        if self.given_values {
            self.shared.borrow_mut().cursor += 1;
        }
    }

    fn lose(&self, what: &str) {
        self.shared.borrow_mut().lost.push(what.to_string());
    }

    fn label(&self, k: usize) -> &str {
        &self.labels[k % self.labels.len()]
    }

    /// The least cap height a value may have: one given is shown whatever it takes.
    fn min_value(&self, ctx: &ScreenCtx) -> f64 {
        if self.given_values { 0.0 } else { readable(ctx) }
    }
}

type Done = Result<(), SohError>;
type Draw = fn(&mut ScreenCtx, &BoxArea, &Resolved<'_>) -> Done;

// ------------------------------------------------------------------ the style, its answers checked

fn frame(ctx: &mut ScreenCtx, b: &BoxArea, spec: &FrameSpec) -> Result<BoxArea, SohError> {
    let st = ctx.style.clone();
    let c = st.frame(ctx, b, spec)?;
    check_content(st.name(), b, &c)?;
    Ok(c)
}

fn bar(ctx: &mut ScreenCtx, b: &BoxArea, i: usize, ends: Option<&BarEnds>) -> Done {
    let (st, color) = (ctx.style.clone(), accent(ctx, i as u32));
    st.bar(ctx, b, &color, ends)
}

fn button_text(ctx: &ScreenCtx, b: &BoxArea, o: &ButtonOpts) -> Result<(BoxArea, f64), SohError> {
    let (q, cap) = ctx.style.button_text(ctx, b, o);
    let ok = [q.x, q.y, q.w, q.h, cap].iter().all(|v| v.is_finite()) && q.w >= 0.0 && q.h >= 0.0 && cap >= 0.0 && q.x >= b.x - 1.0 && q.y >= b.y - 1.0 && q.x + q.w <= b.x + b.w + 1.0 && q.y + q.h <= b.y + b.h + 1.0;
    if ok {
        return Ok((q, cap));
    }
    let n = to_js_string;
    Err(SohError::new(format!(
        "the {} style's buttonText returned {{\"box\":{},\"maxCap\":{}}} for a {}x{} button at ({}, {}), not {{ box, maxCap }}: a box inside the button and the largest cap height",
        ctx.style.name(), box_json(&q), n(cap), n(b.w), n(b.h), n(b.x), n(b.y)
    )))
}

fn button(ctx: &mut ScreenCtx, b: &BoxArea, text: &str, color: &Rgba, max_cap: Option<f64>, o: &ButtonOpts) -> Done {
    let (st, n) = (ctx.style.clone(), ctx.trace.as_ref().map_or(0, Vec::len));
    st.button(ctx, b, text, color, max_cap, o)?;
    for t in ctx.trace.iter_mut().flatten().skip(n) {
        t.role.get_or_insert(TextTraceRole::Button);
    }
    Ok(())
}

fn label(ctx: &mut ScreenCtx, b: &BoxArea, text: &str, align: TextAlign, max_cap: f64, optional: bool) -> Done {
    let (st, color) = (ctx.style.clone(), ctx.pal.text);
    st.label(ctx, b, text, &LabelOpts { color: Some(color), align: Some(align), max_cap: Some(max_cap), optional: Some(optional) })
}

fn readout(ctx: &mut ScreenCtx, b: &BoxArea, label: &str, value: &str, color: &Rgba, o: &ReadoutOpts) -> Result<bool, SohError> {
    let st = ctx.style.clone();
    st.readout(ctx, b, label, value, color, o)
}

fn capped(start: bool, end: bool, outer: Option<BarEndsOuter>) -> BarEnds {
    BarEnds { start: Some(start), end: Some(end), dir: Some(BarEndsDir::H), outer }
}

// ------------------------------------------------------------------ measures

fn gap_of(ctx: &ScreenCtx) -> f64 {
    max(2.0, round(ctx.u * ctx.style.metrics().gap))
}

/// The least height of a button whose lettering reaches body size (styles letter a button at about 0.42 of its height).
fn min_row(ctx: &ScreenCtx) -> f64 {
    (body_cap(ctx) / 0.42).ceil() + 1.0
}

/// Whether what can be read is so large a part of the screen that it has room for one thing at a time (a 16th of its shorter side; by default it is a 25th).
fn from_far(ctx: &ScreenCtx) -> bool {
    readable(ctx) > f64::from(ctx.img.width.min(ctx.img.height)) / 16.0
}

/// The width of an ordinary character at body size.
fn char_w(ctx: &ScreenCtx) -> Result<f64, SohError> {
    Ok((text_width_at(ctx, "ABEINORST0", 100.0)? / 1000.0) * body_cap(ctx))
}

/// Whether `text` fits a button whole at a size to read.
fn reads_on(ctx: &ScreenCtx, b: &BoxArea, text: &str) -> Result<bool, SohError> {
    if b.w < 1.0 || b.h < 1.0 {
        return Ok(false);
    }
    let (q, cap) = button_text(ctx, b, &ButtonOpts::default())?;
    Ok(fit_text(ctx, text, q.w, cap_limit(ctx, &q, Some(cap)), Some(true), Some(q.h), Some(readable(ctx)))?.is_some())
}

/// Whether `text` fits a button whole at `least` (its style's largest for the button, when that is smaller): body size unless given.
fn fits_button(ctx: &ScreenCtx, b: &BoxArea, text: &str, least: Option<f64>) -> Result<bool, SohError> {
    let (q, most) = button_text(ctx, b, &ButtonOpts::default())?;
    let cap = cap_limit(ctx, &q, Some(most));
    let least = least.unwrap_or_else(|| body_cap(ctx));
    Ok(fit_text(ctx, text, q.w, cap, Some(true), Some(q.h), Some(min(cap, least)))?.is_some())
}

type Item = (BoxArea, String);

/// Draws a group of buttons, each in `color(i)`. Buttons side by side are lettered alike, and a long label makes its own
/// row smaller and no other; `alike`, for words chosen to fit (filler, keys), letters them all at one size. By default no
/// two side by side, or one above the other, are the same color.
fn buttons(ctx: &mut ScreenCtx, items: &[Item], alike: bool, color: Option<&dyn Fn(usize) -> u32>, o: &ButtonOpts) -> Done {
    // The cap height that letters each row alike: the smallest any of its buttons needs.
    let mut rows: Vec<(f64, f64)> = vec![];
    for (b, t) in items {
        let at = match rows.iter().position(|r| r.0 == b.y) {
            Some(i) => i,
            None => {
                rows.push((b.y, f64::INFINITY));
                rows.len() - 1
            }
        };
        let (q, most) = button_text(ctx, b, o)?;
        if let Some(f) = fit_text(ctx, t, q.w, cap_limit(ctx, &q, Some(most)), Some(false), Some(q.h), None)? {
            rows[at].1 = min(rows[at].1, f.cap);
        }
    }
    // Rows of short words are kept to the size most rows reach, so only a long label's row stands out.
    let mut sizes: Vec<f64> = rows.iter().map(|r| r.1).filter(|c| c.is_finite()).collect();
    sizes.sort_by(f64::total_cmp);
    let usual = sizes.get(if alike { 0 } else { sizes.len() / 2 }).copied().unwrap_or(f64::INFINITY);
    let most = if alike { usual } else { max(usual, body_cap(ctx)) };
    let n = ctx.pal.accents.len();
    let mut used: Vec<(BoxArea, usize)> = vec![];
    let mut last = None;
    for (i, (b, t)) in items.iter().enumerate() {
        let mut k = ((ctx.rand)() * n as f64).floor() as usize;
        let above = used.iter().rev().find(|(u, _)| u.x < b.x + b.w && b.x < u.x + u.w && u.y < b.y).map(|u| u.1);
        let mut tries = 0;
        while tries < n && (Some(k) == last || Some(k) == above) {
            k = (k + 1) % n;
            tries += 1;
        }
        last = Some(k);
        used.push((*b, k));
        let paint = accent(ctx, color.map_or(k as u32, |c| c(i)));
        let cap = rows.iter().find(|r| r.0 == b.y).map(|r| r.1).filter(|c| c.is_finite()).map(|c| min(c, most));
        button(ctx, b, t, &paint, cap, o)?;
    }
    Ok(())
}

/// Buttons lettered from the labels, in as many columns (up to `max_cols`) as show most of them whole at a size to read,
/// and as many rows as there is room for, filling `a`. `n` is how many (all the labels when left out), `stretch` the
/// tallest a button may be, in grid units (6 when left out).
fn button_grid(ctx: &mut ScreenCtx, a: &BoxArea, o: &Resolved<'_>, max_cols: f64, n: Option<f64>, stretch: Option<f64>) -> Done {
    let (gap, least, labels) = (gap_of(ctx), min_row(ctx), &o.labels);
    let (n, stretch) = (n.unwrap_or(labels.len() as f64), stretch.unwrap_or(6.0));
    let cell_w = |cols: f64| (a.w - (cols - 1.0) * gap) / cols;
    let mut cols = max(1.0, max_cols);
    if o.given {
        // Labels given are all shown if they can be, in the columns (the more of them when it makes no odds) that let the
        // longest be largest.
        let holds = |c: f64| c * ((a.h + gap) / (least + gap)).floor() >= n;
        while cols < n && !holds(cols) && cell_w(cols + 1.0) > 3.0 * least {
            cols += 1.0;
        }
        let mut best = -1.0;
        let mut c = cols;
        while c >= 1.0 && holds(c) {
            let rows = (n / c).ceil();
            let (q, most) = button_text(ctx, &box_(0.0, 0.0, cell_w(c), min(ctx.u * stretch, (a.h - (rows - 1.0) * gap) / rows)), &ButtonOpts::default())?;
            let mut cap = 1.25 * body_cap(ctx);
            for l in labels.iter() {
                cap = min(cap, fit_text(ctx, l, q.w, cap_limit(ctx, &q, Some(most)), Some(true), Some(q.h), None)?.map_or(0.0, |f| f.cap));
            }
            if cap > best {
                best = cap;
                cols = c;
            }
            c -= 1.0;
        }
    } else {
        while cols > 1.0 {
            let mut long = 0;
            for l in labels.iter() {
                long += usize::from(!fits_button(ctx, &box_(0.0, 0.0, cell_w(cols), least), l, None)?);
            }
            if long * 3 <= labels.len() {
                break;
            }
            cols -= 1.0;
        }
    }
    // Filler gets a comfortable height; the labels given are all shown, as long as they can be read.
    let want = if o.given { least } else { max(least, round(ctx.u * ctx.style.metrics().button * 0.85)) };
    let rows = max(1.0, min((n / cols).ceil(), ((a.h + gap) / (want + gap)).floor()));
    let row_h = min(max(least, round(ctx.u * stretch)), ((a.h - (rows - 1.0) * gap) / rows).floor());
    let bw = cell_w(cols);
    // Filler is never shortened, or too small to read: of it, the words that fit, and when none can, nothing.
    let b0 = box_(a.x, a.y, bw, row_h);
    let mut list: Vec<&str> = labels.iter().map(String::as_str).collect();
    if !o.given {
        let mut read: Vec<&str> = vec![];
        let mut good: Vec<&str> = vec![];
        if row_h >= 1.0 {
            for l in list {
                if reads_on(ctx, &b0, l)? {
                    read.push(l);
                    if fits_button(ctx, &b0, l, None)? {
                        good.push(l);
                    }
                }
            }
        }
        list = if good.len() as f64 * 2.0 >= min(n, rows * cols) { good } else { read };
        if list.is_empty() {
            o.lose("a part of it is empty: no button there could be lettered at a size to read");
            return Ok(());
        }
    }
    let mut items: Vec<Item> = vec![];
    let (mut next, mut i) = (0, 0.0);
    for r in 0..rows as usize {
        let r = r as f64;
        for c in 0..cols as usize {
            if i >= n {
                break;
            }
            i += 1.0;
            // A short last row is spread over the width.
            let in_row = min(cols, n - r * cols);
            let w = (a.w - (in_row - 1.0) * gap) / in_row;
            let b = box_(a.x + c as f64 * (w + gap), a.y + r * (row_h + gap), w, row_h);
            // A button can come out a pixel narrower than the first: the next word that fits this one.
            let mut k = next;
            if !o.given {
                while k < next + list.len() && !reads_on(ctx, &b, list[k % list.len()])? {
                    k += 1;
                }
                if k == next + list.len() {
                    continue;
                }
            }
            items.push((b, list[k % list.len()].to_string()));
            next = k + 1;
        }
    }
    buttons(ctx, &items, !o.given, None, &ButtonOpts::default())
}

/// How a block of readouts is laid out: its columns, its rows, and whether labels go over their values.
struct ReadoutShape {
    cols: f64,
    lines: f64,
    stacked: bool,
    w: f64,
    row_h: f64,
    gutter: f64,
    cap: f64,
}

fn readout_shape(ctx: &ScreenCtx, a: &BoxArea, o: &Resolved<'_>, labelled: bool) -> Result<ReadoutShape, SohError> {
    let (body, cw, gutter) = (body_cap(ctx), char_w(ctx)?, round(2.4 * ctx.u));
    // An inline row has room for a label of ten characters and a value of six or so, with a gap.
    let (inline, over) = (cw * 16.5 + 1.5 * ctx.u, cw * 10.5);
    let columns = |w: f64| max(1.0, ((a.w + gutter) / (w + gutter)).floor());
    // One column much wider than that would part the labels from their values: several narrow ones instead.
    let stacked = labelled && (a.w < inline || (columns(inline) == 1.0 && a.w > 1.7 * inline && columns(over) > 1.0 && a.h >= 2.0 * 3.4 * body));
    let mut cols = columns(if labelled { if stacked { over } else { inline } } else { cw * 7.4 });
    let lead = if stacked {
        if a.h >= 2.0 * 4.0 * body { 4.0 } else { 3.4 }
    } else if !labelled {
        2.3
    } else if a.h > 2.0 * a.w {
        2.9
    } else {
        2.5
    };
    let mut lines = max(1.0, (a.h / (lead * body)).floor());
    if labelled && o.given {
        // All the labels given, if they can be shown by closing the rows up a little.
        let n = o.labels.len() as f64;
        cols = min(cols, n);
        lines = min(max(1.0, (a.h / ((if stacked { 3.1 } else { 2.0 }) * body)).floor()), (n / cols).ceil());
    }
    let row_h = min(a.h / lines, lead * body * 1.8);
    let cap = max(ctx.style.metrics().min_cap_px, min(round(body * (if labelled { 1.2 } else { 1.0 })), (row_h / (if stacked { 3.1 } else { 2.1 })).floor()));
    Ok(ReadoutShape { cols, lines, stacked, w: (a.w - (cols - 1.0) * gutter) / cols, row_h, gutter, cap })
}

/// Columns of readouts filling `a`: labelled when `labelled`, each column in its own accent, with a gutter between them.
/// In a column too narrow for a label beside its value, it goes above it. Filler labels that won't fit at the column's
/// size are passed over; labels given are shown whole at the largest size that fits, each once. Rows are as many as can
/// be read, and share the height. `first` is the label, and for filler the value, to start at.
fn readout_columns(ctx: &mut ScreenCtx, a: &BoxArea, o: &Resolved<'_>, labelled: bool, first: usize) -> Done {
    let any = if a.w < 4.0 || a.h < ctx.style.metrics().min_cap_px + 4.0 { false } else { fill_readouts(ctx, a, o, labelled, first)? };
    if !any {
        o.lose("a part of it is empty: no readout there could be lettered at a size to read");
    }
    Ok(())
}

/// Whether it drew any.
fn fill_readouts(ctx: &mut ScreenCtx, a: &BoxArea, o: &Resolved<'_>, labelled: bool, first: usize) -> Result<bool, SohError> {
    let s = readout_shape(ctx, a, o, labelled)?;
    // The label, and for filler the value, a readout is up to; values given are taken in turn, each kept until it is shown.
    let mut k = first;
    let min_value = Some(o.min_value(ctx));
    let mut any = false;
    for c in 0..s.cols as usize {
        let col = accent(ctx, c as u32 + 1);
        for l in 0..s.lines as usize {
            let (y0, y1) = (round(a.y + l as f64 * s.row_h), round(a.y + (l as f64 + 1.0) * s.row_h));
            let b = box_(a.x + c as f64 * (s.w + s.gutter), y0, s.w, y1 - y0 - 1.0);
            if !labelled {
                let ro = ReadoutOpts { optional: Some(true), max_cap: Some(s.cap), min_value, ..ReadoutOpts::default() };
                for _ in 0..6 {
                    let v = o.next_value(k)?;
                    k += 1;
                    let ok = readout(ctx, &b, "", &v, &col, &ro)?;
                    o.step();
                    if ok {
                        any = true;
                        break;
                    }
                }
                continue;
            }
            let ro = |min_cap: f64| ReadoutOpts { optional: Some(true), max_cap: Some(s.cap), min_cap: Some(min_cap), min_value, stacked: Some(s.stacked) };
            if o.given {
                if k - first >= o.labels.len() {
                    return Ok(any);
                }
                // Beside a label given, a value of filler's is another when the first doesn't fit.
                for tries in 0..(if o.given_values { 1 } else { 6 }) {
                    let v = o.next_value(k + 64 * tries)?;
                    if readout(ctx, &b, o.label(k), &v, &col, &ro(0.0))? {
                        any = true;
                        o.step();
                        break;
                    }
                }
                k += 1;
                continue;
            }
            let ro = ro(max(readable(ctx), round(s.cap * (if s.stacked { 0.8 } else { 0.9 }))));
            for tries in 0..o.labels.len() {
                let v = o.next_value(k)?;
                let ok = readout(ctx, &b, o.label(k), &v, &col, &ro)?;
                k += 1;
                if ok {
                    any = true;
                    o.step();
                    break;
                }
                // A value given that fits beside no label is passed over.
                if tries == o.labels.len() - 1 {
                    o.step();
                }
            }
        }
    }
    Ok(any)
}

/// A frame with the screen's title.
fn titled(ctx: &mut ScreenCtx, b: &BoxArea, o: &Resolved<'_>) -> Result<BoxArea, SohError> {
    frame(ctx, b, &FrameSpec { title: Some(o.title.clone()), title_optional: Some(o.own_title), joins: o.joins, ..FrameSpec::default() })
}

// ------------------------------------------------------------------ the layouts

fn frame_only(ctx: &mut ScreenCtx, b: &BoxArea, o: &Resolved<'_>) -> Done {
    titled(ctx, b, o).map(drop)
}

/// A band across the top: a lead bar, the title and an end cap (the title on a line of its own under them when it is too
/// long to be read between them). Returns the y its space ends at.
fn title_band(ctx: &mut ScreenCtx, b: &BoxArea, o: &Resolved<'_>, band_h: f64, most: f64) -> Result<f64, SohError> {
    let (gap, u) = (gap_of(ctx), ctx.u);
    let (cap_w, lead_min) = (round(max(band_h * 1.1, 1.8 * u)), round(max(band_h * 1.6, 2.5 * u)));
    let (x1, room, cap) = (b.x + b.w, b.w - lead_min - cap_w - 2.0 * gap, min(round(band_h * 0.76), max(most, body_cap(ctx))));
    let f = if o.own_title && cap < readable(ctx) { None } else { fit_text(ctx, &o.title, room - 2.0 * gap, cap, Some(true), Some(band_h + 1.0), Some(min(cap, body_cap(ctx))))? };
    bar(ctx, &box_(x1 - cap_w, b.y, cap_w, band_h), 0, Some(&capped(false, true, Some(BarEndsOuter::Top))))?;
    let lead = f.as_ref().map_or(b.w - cap_w - gap, |f| b.w - cap_w - 4.0 * gap - f.width);
    let segs: &[f64] = if lead >= 12.0 * u {
        &[0.5, 0.3, 0.2]
    } else if lead >= 7.0 * u {
        &[0.65, 0.35]
    } else {
        &[1.0]
    };
    let mut x = b.x;
    for (i, p) in segs.iter().enumerate() {
        let w = if i == segs.len() - 1 { b.x + lead - x } else { round((lead - (segs.len() as f64 - 1.0) * gap) * p) };
        bar(ctx, &box_(x, b.y, w, band_h), if i == 0 { 0 } else { i + 1 }, Some(&capped(i == 0, false, Some(BarEndsOuter::Top))))?;
        x += w + gap;
    }
    if let Some(f) = f {
        label(ctx, &box_(x1 - cap_w - 2.0 * gap - f.width, b.y, f.width, band_h), &o.title, TextAlign::Right, cap, false)?;
        return Ok(b.y + band_h);
    }
    let h = min(round(body_cap(ctx) * 2.5), max(0.0, b.h - band_h));
    label(ctx, &box_(b.x + gap, b.y + band_h, b.w - 2.0 * gap, h), &o.title, TextAlign::Left, round(h * 0.54), o.own_title)?;
    Ok(b.y + band_h + h)
}

/// A header band with a row of short bars beneath, readouts under it, and elbows and a bar closing the bottom.
fn header(ctx: &mut ScreenCtx, b: &BoxArea, o: &Resolved<'_>) -> Done {
    let (u, gap) = (ctx.u, gap_of(ctx));
    let band_h = max(min(min_row(ctx), round(b.h * 0.2)), round(min(b.h * 0.14, u * 3.2)));
    let row_y = title_band(ctx, b, o, band_h, round(2.4 * u))? + gap;
    let row_h = max(3.0, round(band_h * 0.32));
    let n = max(2.0, min(6.0, (b.w / (6.0 * u)).floor()));
    let sw = (b.w - (n - 1.0) * gap) / n;
    for i in 0..n as usize {
        bar(ctx, &box_(b.x + i as f64 * (sw + gap), row_y, sw, row_h), i + 1, None)?;
    }
    let y0 = row_y + row_h + gap;
    let (cs, bottom) = (round(min(3.2 * u, (b.y + b.h - y0) * 0.35)), b.y + b.h);
    if cs < 4.0 {
        return Ok(());
    }
    let (cw, bh) = (round(b.w * 0.3), round(cs * 0.4));
    let st = ctx.style.clone();
    let (left, right) = (accent(ctx, 2), accent(ctx, 3));
    st.corner(ctx, &box_(b.x, bottom - cs, cw, cs), Corner::Bl, &left)?;
    st.corner(ctx, &box_(b.x + b.w - cw, bottom - cs, cw, cs), Corner::Br, &right)?;
    bar(ctx, &box_(b.x + cw + gap, bottom - bh, b.w - 2.0 * (cw + gap), bh), 1, None)?;
    let top = y0 + round(u * 0.5);
    readout_columns(ctx, &box_(b.x + round(u * 0.6), top, b.w - round(1.2 * u), bottom - cs - round(u * 0.3) - top), o, true, 0)
}

/// Buttons; on a wide screen, columns of readouts beside.
fn sidebar_menu(ctx: &mut ScreenCtx, b: &BoxArea, o: &Resolved<'_>) -> Done {
    let c = titled(ctx, b, o)?;
    let u = ctx.u;
    let wide = c.w >= c.h * 1.2 && c.w >= 24.0 * u;
    // Labels given that are too long for that have the whole width.
    let part = round(c.w * 0.55);
    let cell = box_(0.0, 0.0, (part - gap_of(ctx)) / 2.0, min_row(ctx));
    let mut beside = wide;
    if wide && o.given {
        for l in o.labels.iter() {
            if !fits_button(ctx, &cell, l, Some(readable(ctx)))? {
                beside = false;
                break;
            }
        }
    }
    let bw = if beside { part } else { c.w };
    button_grid(ctx, &box_(c.x, c.y, bw, c.h), o, if bw >= 16.0 * u { 2.0 } else { 1.0 }, None, Some(4.6))?;
    if beside {
        readout_columns(ctx, &box_(c.x + bw + 2.0 * u, c.y, c.w - bw - 2.0 * u, c.h), o, false, 0)?;
    }
    Ok(())
}

/// Two panes, each framed, so the first's lower elbow and the second's upper one divide them; side by side when wide.
fn split(ctx: &mut ScreenCtx, b: &BoxArea, o: &Resolved<'_>) -> Done {
    let (gap, u) = (gap_of(ctx), ctx.u);
    if b.w >= b.h * 1.6 {
        let lw = round((b.w - gap) * 0.47);
        let l = titled(ctx, &box_(b.x, b.y, lw, b.h), o)?;
        button_grid(ctx, &l, o, 1.0, None, None)?;
        let r = frame(ctx, &box_(b.x + lw + gap, b.y, b.w - lw - gap, b.h), &FrameSpec::default())?;
        return readout_columns(ctx, &r, o, true, 0);
    }
    // Read from far off, two panes one above the other would have room for nothing: one.
    if from_far(ctx) {
        return sidebar_menu(ctx, b, o);
    }
    let th = round((b.h - gap) * 0.4);
    let t = titled(ctx, &box_(b.x, b.y, b.w, th), &Resolved { joins: Some(FrameSpecJoins { top: None, bottom: Some(true) }), ..o.clone() })?;
    readout_columns(ctx, &t, o, false, 0)?;
    let bot = frame(ctx, &box_(b.x, b.y + th + gap, b.w, b.h - th - gap), &FrameSpec { joins: Some(FrameSpecJoins { top: Some(true), bottom: None }), ..FrameSpec::default() })?;
    let bw = round(bot.w * 0.5);
    let rest = box_(bot.x + bw + 1.6 * u, bot.y, bot.w - bw - 1.6 * u, bot.h);
    let wide = rest.w >= char_w(ctx)? * 10.5;
    button_grid(ctx, &if wide { box_(bot.x, bot.y, bw, bot.h) } else { bot }, o, 1.0, None, None)?;
    if wide {
        readout_columns(ctx, &rest, o, true, if o.given { 0 } else { 20 })?;
    }
    Ok(())
}

/// The ship: the pixels of `sil` that are its (silhouette_mask) scaled to fit `a`, filled dim and outlined. Returns its mask.
fn draw_silhouette(ctx: &mut ScreenCtx, a: &BoxArea, sil: &Image, line: &Rgba) -> Result<(Vec<bool>, BoxArea), SohError> {
    let (w, h, ship) = (sil.width as usize, sil.height as usize, silhouette_mask(sil)?);
    // The ship's bounds in the source.
    let (mut sx0, mut sy0, mut sx1, mut sy1) = (w, h, 0, 0);
    for y in 0..h {
        for x in 0..w {
            if ship[y * w + x] == 1 {
                (sx0, sy0, sx1, sy1) = (sx0.min(x), sy0.min(y), sx1.max(x), sy1.max(y));
            }
        }
    }
    let (sw, sh) = ((sx1 - sx0 + 1) as f64, (sy1 - sy0 + 1) as f64);
    let k = min(a.w / sw, a.h / sh);
    let (tw, th) = (max(1.0, (sw * k).floor()), max(1.0, (sh * k).floor()));
    let tb = box_(a.x + (a.w - tw) / 2.0, a.y + (a.h - th) / 2.0, tw, th);
    let (bw, bh) = (tb.w as usize, tb.h as usize);
    let mut inside = vec![false; bw * bh];
    for y in 0..bh {
        for x in 0..bw {
            // Area-sampled: the share of what is under this pixel that is ship.
            let (fx0, fy0) = (sx0 as f64 + x as f64 / k, sy0 as f64 + y as f64 / k);
            let (fx1, fy1) = (fx0 + 1.0 / k, fy0 + 1.0 / k);
            let mut n = 0.0;
            let mut yy = fy0.floor() as usize;
            while (yy as f64) < min(h as f64, fy1) {
                let mut xx = fx0.floor() as usize;
                while (xx as f64) < min(w as f64, fx1) {
                    if ship[yy * w + xx] == 1 {
                        n += (min(fx1, xx as f64 + 1.0) - max(fx0, xx as f64)) * (min(fy1, yy as f64 + 1.0) - max(fy0, yy as f64));
                    }
                    xx += 1;
                }
                yy += 1;
            }
            inside[y * bw + x] = n * k * k >= 0.5;
        }
    }
    let (fill, mid) = (mix(line, &ctx.pal.background, 0.78), mix(line, &ctx.pal.background, 0.55));
    let lw = max(1.0, round(ctx.u * 0.2)) as usize;
    let every = max(3.0, round(ctx.u * 0.8)) as usize;
    for y in 0..bh {
        for x in 0..bw {
            if !inside[y * bw + x] {
                continue;
            }
            let i = y * bw + x;
            let edge = (1..=lw).any(|d| x < d || !inside[i - d] || x + d >= bw || !inside[i + d] || y < d || !inside[i - d * bw] || y + d >= bh || !inside[i + d * bw]);
            // Scan lines across the hull every few pixels.
            let color = if edge {
                line
            } else if y % every == 0 {
                &mid
            } else {
                &fill
            };
            ctx.img.rect(tb.x + x as f64, tb.y + y as f64, 1.0, 1.0, color);
        }
    }
    Ok((inside, tb))
}

/// A frame round the ship's outline (a supplied silhouette), a crosshair grid behind it, and labelled call-outs.
fn schematic(ctx: &mut ScreenCtx, b: &BoxArea, o: &Resolved<'_>) -> Done {
    let Some(sil) = o.silhouette else {
        return Err(SohError::new("schematic: give a silhouette, an Image of the ship on a plain background, such as Image.fromPng(render(design, { view: 'top', textures: 'flat', labels: false })), light or dark behind"));
    };
    let c = titled(ctx, b, o)?;
    let (u, body, cw) = (ctx.u, body_cap(ctx), char_w(ctx)?);
    let wide = c.w >= c.h * 0.9 && c.w >= cw * 20.0;
    // Wide, the call-outs are down the right; else under the ship, in all the room it leaves.
    let col_w = round(min(c.w * 0.45, max(cw * 10.5, c.w * 0.3)));
    let ship_h = if wide { c.h } else { round(min(c.h * 0.52, c.w * 1.25)) };
    let ship = if wide { box_(c.x, c.y, c.w - col_w - 2.6 * u, c.h) } else { box_(c.x, c.y, c.w, ship_h) };
    let side = if wide { box_(c.x + c.w - col_w, c.y, col_w, c.h) } else { box_(c.x, c.y + ship_h + u, c.w, c.h - ship_h - u) };
    // Grid ticks behind the ship.
    let (step, dim) = (max(6.0, round(u * 2.0)), ctx.pal.dim);
    let mut y = ship.y + step;
    while y < ship.y + ship.h {
        let mut x = ship.x + step;
        while x < ship.x + ship.w {
            ctx.img.rect(x, y, 1.0, 1.0, &dim);
            x += step;
        }
        y += step;
    }
    let (cx, cy) = (round(ship.x + ship.w / 2.0), round(ship.y + ship.h / 2.0));
    ctx.img.rect(ship.x, cy, ship.w, 1.0, &dim).rect(cx, ship.y, 1.0, ship.h, &dim);
    let line = accent(ctx, 3);
    let (inside, sb) = draw_silhouette(ctx, &inset(&ship, round(u * 0.6), None), sil, &line)?;
    if !wide {
        return readout_columns(ctx, &side, o, true, 0);
    }
    // Call-outs: a leader from the hull's far edge on a row to a readout, its label above its value.
    let lw = max(1.0, round(u * 0.12));
    let n = max(1.0, min(min(5.0, if o.given { o.labels.len() as f64 } else { 5.0 }), (side.h / (3.3 * body)).floor()));
    let row_h = min(side.h / n, 4.6 * body);
    let ro = ReadoutOpts { optional: Some(true), max_cap: Some(body), min_cap: Some(if o.given { 0.0 } else { readable(ctx) }), min_value: Some(o.min_value(ctx)), stacked: Some(true) };
    let mut k = 0;
    for i in 0..n as usize {
        let (f, col) = ((i as f64 + 0.5) / n, accent(ctx, i as u32));
        let y = round(sb.y + sb.h * (0.12 + 0.76 * f));
        let rb = box_(side.x, side.y + side.h * f - row_h / 2.0, side.w, row_h);
        let mut drawn = false;
        for _ in 0..(if o.given { 1 } else { o.labels.len() }) {
            let v = o.next_value(k)?;
            drawn = readout(ctx, &rb, o.label(k), &v, &col, &ro)?;
            k += 1;
            if drawn {
                break;
            }
        }
        o.step();
        if !drawn {
            continue;
        }
        let row = (y - sb.y) as usize * sb.w as usize;
        let mut x = sb.w as usize - 1;
        while x > 0 && inside.get(row + x) != Some(&true) {
            x -= 1;
        }
        // Leaders turn at their own distances, those going up and those going down in the orders that never cross.
        let (ly, hx) = (rb.y + round(rb.h * 0.34), sb.x + x as f64 + 2.0);
        let ex = round(side.x - 0.8 * u - (if ly < y { n - 1.0 - i as f64 } else { i as f64 }) * max(2.0 * lw + 1.0, 0.4 * u));
        ctx.img
            .rect(hx, y, max(0.0, ex - hx), lw, &col)
            .rect(ex, min(y, ly), lw, (y - ly).abs() + lw, &col)
            .rect(ex, ly, max(1.0, round(side.x - 0.3 * u - ex)), lw, &col);
    }
    Ok(())
}

/// Columns of labelled readouts.
fn readout_grid(ctx: &mut ScreenCtx, b: &BoxArea, o: &Resolved<'_>) -> Done {
    let c = titled(ctx, b, o)?;
    readout_columns(ctx, &c, o, true, 0)
}

/// A code readout and a 3×4 keypad; readouts beside when wide, and beneath when there is room.
fn keypad(ctx: &mut ScreenCtx, b: &BoxArea, o: &Resolved<'_>) -> Done {
    let (gap, u, body, key) = (gap_of(ctx), ctx.u, body_cap(ctx), ButtonOpts { key: Some(true) });
    // Read from far off the keys come first: a title of the screen's own is drawn only where it leaves them room.
    let c = if from_far(ctx) && o.own_title { frame(ctx, b, &FrameSpec::default())? } else { titled(ctx, b, o)? };
    let wide = c.w >= c.h * 1.15 && c.w >= char_w(ctx)? * 20.0;
    let kw = if wide { round(c.w * 0.5) } else { c.w };
    let rest = box_(c.x + kw + 2.0 * u, c.y, c.w - kw - 2.0 * u, c.h);
    let bw = (kw - 2.0 * gap) / 3.0;
    let key_h = |h: f64| min((h - 3.0 * gap) / 4.0, bw * 1.1).floor();
    let reads = |ctx: &ScreenCtx, h: f64, words: &[&str], least: f64| -> Result<bool, SohError> {
        if !(h >= 1.0 && bw >= 1.0) {
            return Ok(false);
        }
        let (q, most) = button_text(ctx, &box_(c.x, c.y, bw, h), &key)?;
        let cap = cap_limit(ctx, &q, Some(most));
        for w in words {
            if fit_text(ctx, w, q.w, cap, Some(true), Some(q.h), Some(max(readable(ctx), min(cap, least))))?.is_none() {
                return Ok(false);
            }
        }
        Ok(true)
    };
    // The code goes over the keys, or, with readouts beside them, over those: the keys then have the whole height. It
    // gives way to keys that could not be read under it.
    let disp_h = round(min(c.h * 0.18, max(body * 2.4, 3.0 * u)));
    let code = wide || reads(ctx, key_h(c.h - disp_h - 2.0 * gap), &["0"], 0.0)?;
    if code {
        let at = if wide { box_(rest.x, rest.y, rest.w, disp_h) } else { box_(c.x, c.y, kw, disp_h) };
        let (v, color) = (o.next_value(0)?, accent(ctx, 0));
        let ro = ReadoutOpts { optional: Some(true), max_cap: Some(round(body * 1.2)), min_cap: Some(readable(ctx)), min_value: Some(o.min_value(ctx)), stacked: None };
        if readout(ctx, &at, "CODE", &v, &color, &ro)? {
            o.step();
        }
    }
    let ky = if wide || !code { c.y } else { c.y + disp_h + gap * 2.0 };
    let bh = key_h(c.y + c.h - ky);
    // Words on keys too narrow to letter them as large as body lettering are made marks.
    let words = reads(ctx, bh, &["CLR", "ENT"], body)?;
    let keys = ["1", "2", "3", "4", "5", "6", "7", "8", "9", if words { "CLR" } else { "*" }, "0", if words { "ENT" } else { "#" }];
    if reads(ctx, bh, &keys, 0.0)? {
        let items: Vec<Item> = keys.iter().enumerate().map(|(i, k)| (box_(c.x + (i % 3) as f64 * (bw + gap), ky + (i / 3) as f64 * (bh + gap), bw, bh), k.to_string())).collect();
        buttons(ctx, &items, true, Some(&|i| if i >= 9 { 0 } else { 1 + i as u32 % 3 }), &key)?;
    } else {
        o.lose("there was no room for its keys at a size to read");
    }
    let used = ky + 4.0 * bh + 3.0 * gap;
    let under = c.y + c.h - used - u;
    if wide {
        readout_columns(ctx, &box_(rest.x, rest.y + disp_h, rest.w, rest.h - disp_h), o, true, 1)?;
    } else if under >= 3.9 * body {
        readout_columns(ctx, &box_(c.x, used + u, c.w, under), o, true, 1)?;
    }
    Ok(())
}

/// Full screen: the title large between stacks of bars narrowing away from it, corners at the edges, in alert colors.
fn alert(ctx: &mut ScreenCtx, a: &BoxArea, o: &Resolved<'_>) -> Done {
    let (u, gap, st) = (ctx.u, gap_of(ctx), ctx.style.clone());
    let cs = round(min(a.w, a.h) * 0.18);
    let first = accent(ctx, 0);
    for w in [Corner::Tl, Corner::Tr, Corner::Bl, Corner::Br] {
        let at = box_(if w.left() { a.x } else { a.x + a.w - cs }, if w.top() { a.y } else { a.y + a.h - cs }, cs, cs);
        st.corner(ctx, &at, w, &first)?;
    }
    // The title, as large as its width and a third of the height let it be, and no wider than the bars next to it; then
    // the bars in what is left.
    let (pad, most) = (round(max(u, cs * 0.4)), round(min(a.h * 0.26, a.w * 0.3)));
    let fit = |ctx: &ScreenCtx, w: f64| fit_text(ctx, &o.title, w, most, Some(false), Some(round(a.h * 0.34)), None).map(|f| f.map_or(most, |f| f.cap));
    let mut w0 = round(min(a.w - 2.0 * pad, a.w * 0.86));
    let mut cap = fit(ctx, w0)?;
    let height_of = |cap: f64| round(cap * 1.3) + 2.0;
    let bar_h = max(2.0, round(min(u * 1.4, a.h * 0.045)));
    if ((a.h - height_of(cap)) / 2.0).floor() - 2.0 * gap - bar_h < cs + gap {
        w0 = min(w0, a.w - 2.0 * cs - 2.0 * u);
        cap = fit(ctx, w0)?;
    }
    let title_h = height_of(cap);
    let ty = round(a.y + (a.h - title_h) / 2.0);
    label(ctx, &box_(a.x + (a.w - w0) / 2.0, ty, w0, title_h), &o.title, TextAlign::Centre, cap, false)?;
    let room = ((a.h - title_h) / 2.0).floor() - gap;
    let n = max(1.0, min(16.0, (room / (bar_h + gap)).floor()));
    let ends = capped(true, true, None);
    for j in 0..n as usize {
        let i = j as f64;
        // Even steps in, clear of the corners' arms.
        let y = gap + (i + 1.0) * bar_h + i * gap;
        let beside = room + gap - y < cs + gap;
        let t = if n > 1.0 { i / (n - 1.0) } else { 0.0 };
        let w = round(min(a.w * (0.86 - 0.56 * t), if beside { a.w - 2.0 * cs - 2.0 * u } else { a.w }));
        let x = round(a.x + (a.w - w) / 2.0);
        if w < bar_h {
            continue;
        }
        bar(ctx, &box_(x, ty - y, w, bar_h), j, Some(&ends))?;
        bar(ctx, &box_(x, ty + title_h + y - bar_h, w, bar_h), j, Some(&ends))?;
    }
    Ok(())
}

/// A wall panel by a door: the room's name, a status readout, and door buttons, in a row when wide; readouts in any room
/// left. On a small panel, or one read from far, what it is for comes first: two buttons or three, then the name, then
/// the status.
fn door_panel(ctx: &mut ScreenCtx, b: &BoxArea, o: &Resolved<'_>) -> Done {
    let c = frame(ctx, b, &FrameSpec::default())?;
    let (u, gap, body, least, row) = (ctx.u, gap_of(ctx), body_cap(ctx), min_row(ctx), b.w > b.h * 1.1);
    let (stacked, names) = (c.w < char_w(ctx)? * 15.0, ["OPEN", "LOCK", "CALL"]);
    // The least each needs, down the panel. A name given is always there.
    let (name_min, status_min) = (round(readable(ctx) * 1.6) + 2.0, round(body * (if stacked { 3.7 } else { 2.3 })));
    let over = |name: bool, status: bool| (if name { name_min + gap } else { 0.0 }, if status { status_min + 2.0 * gap } else { 0.0 });
    let fits_all = |ctx: &ScreenCtx, name: bool, status: bool, n: usize| -> Result<bool, SohError> {
        let (nh, sh) = over(name, status);
        let (h, k) = (c.h - nh - sh, n as f64);
        let at = if row { box_(0.0, 0.0, (c.w - (k - 1.0) * gap) / k, min(h, u * 14.0)) } else { box_(0.0, 0.0, c.w, ((h - (k - 1.0) * gap) / k).floor()) };
        for d in &names[..n] {
            if !reads_on(ctx, &at, d)? {
                return Ok(false);
            }
        }
        Ok(true)
    };
    let plans: &[(bool, bool, usize)] = if o.own_title {
        &[(true, true, 3), (true, false, 3), (true, false, 2), (false, false, 3), (false, false, 2), (true, false, 1)]
    } else {
        &[(true, true, 3), (true, false, 3), (true, false, 2), (true, false, 1)]
    };
    let mut plan = (true, true, 0);
    for p in plans {
        if fits_all(ctx, p.0, p.1, p.2)? {
            plan = *p;
            break;
        }
    }
    let (name, status, n) = plan;
    if n < names.len() {
        let what = if n == 0 { "its buttons".to_string() } else { format!("its {} button{}", names[n..].join(" and "), if n == 2 { "" } else { "s" }) };
        o.lose(&format!("there was no room for {what} at a size to read"));
    }
    // The room over the least goes to the name and status, then to the buttons.
    let k = n as f64;
    let need = if n == 0 {
        0.0
    } else if row {
        least
    } else {
        k * least + (k - 1.0) * gap
    };
    let (nh, sh) = over(name, status);
    let spare = max(0.0, c.h - need - nh - sh);
    let mut top = c.y;
    if name {
        let most = min(min(name_min + spare * 0.5, c.h * 0.22), max(body * 2.0, min(c.h * 0.16, 4.0 * u)));
        let name_h = round(max(name_min, most));
        label(ctx, &box_(c.x, top, c.w, name_h), &o.title, TextAlign::Left, max(readable(ctx), round(name_h * 0.7)), o.own_title)?;
        top += name_h + gap;
    }
    if status {
        let st_h = round(min(max(status_min, c.h * 0.1), c.h * 0.4));
        let (v, color) = (o.next_value(0)?, accent(ctx, 1));
        let ro = ReadoutOpts { optional: Some(true), max_cap: Some(body), min_cap: Some(readable(ctx)), min_value: Some(o.min_value(ctx)), stacked: Some(stacked) };
        if readout(ctx, &box_(c.x, top, c.w, st_h), "STATUS", &v, &color, &ro)? {
            o.step();
        }
        top += st_h + 2.0 * gap;
    }
    if n == 0 {
        return Ok(());
    }
    let (keys, area) = (&names[..n], box_(c.x, top, c.w, c.y + c.h - top));
    if row {
        let (bh, bw) = (round(min(area.h, u * 14.0)), (area.w - (k - 1.0) * gap) / k);
        let items: Vec<Item> = keys.iter().enumerate().map(|(i, d)| (box_(area.x + i as f64 * (bw + gap), area.y, bw, bh), d.to_string())).collect();
        for (r, d) in &items {
            if !reads_on(ctx, r, d)? {
                return Ok(());
            }
        }
        return buttons(ctx, &items, true, Some(&|i| i as u32), &ButtonOpts::default());
    }
    let most = ((area.h - (k - 1.0) * gap) / k).floor();
    let usual = round(min(max(5.5 * u, least), most));
    let rest = area.h - k * usual - (k - 1.0) * gap - 1.5 * u;
    let more = rest >= 3.9 * body;
    let bh = if more { usual } else { min(most, round(7.0 * max(u, least / 3.0))) };
    let items: Vec<Item> = keys.iter().enumerate().map(|(i, d)| (box_(area.x, area.y + i as f64 * (bh + gap), area.w, bh), d.to_string())).collect();
    buttons(ctx, &items, true, None, &ButtonOpts::default())?;
    if more {
        readout_columns(ctx, &box_(area.x, area.y + area.h - rest, area.w, rest), o, true, 1)?;
    }
    Ok(())
}

/// A band with the title, buttons filling the space, and a segmented closing bar.
fn console_strip(ctx: &mut ScreenCtx, a: &BoxArea, o: &Resolved<'_>) -> Done {
    let (gap, u) = (gap_of(ctx), ctx.u);
    let band_h = max(min(min_row(ctx), round(a.h * 0.24)), round(min(u * 2.4, a.h * 0.2)));
    let top = title_band(ctx, a, o, band_h, round(2.0 * u))? + gap;
    let bt = max(3.0, round(min(u * 1.4, a.h * 0.1)));
    let area = box_(a.x, top, a.w, a.y + a.h - bt - gap - top);
    // As near as can be to whole rows: a strip one button tall has one, and a tall one is not left half empty.
    let (rows, cols) = (max(1.0, round((area.h + gap) / (4.6 * u + gap))), max(1.0, ((area.w + gap) / (8.5 * u + gap)).floor()));
    if area.h > 4.0 {
        let n = o.labels.len() as f64;
        button_grid(ctx, &area, o, cols, Some(if o.given { n } else { min(n, rows * cols) }), Some(9.0))?;
    }
    let segs = if a.w >= 14.0 * u { 3 } else { 2 };
    let sl = (a.w - (segs as f64 - 1.0) * gap) / segs as f64;
    for i in 0..segs {
        bar(ctx, &box_(a.x + i as f64 * (sl + gap), a.y + a.h - bt, sl, bt), i + 1, Some(&capped(i == 0, i == segs - 1, Some(BarEndsOuter::Bottom))))?;
    }
    Ok(())
}

/// A wide display in sections: a menu, the ship (or a readout grid) and readouts; stacked when tall.
fn wall_display(ctx: &mut ScreenCtx, b: &BoxArea, o: &Resolved<'_>) -> Done {
    let ship: Draw = if o.silhouette.is_some() { schematic } else { readout_grid };
    if from_far(ctx) && b.w < b.h * 3.2 && b.h < b.w * 3.2 {
        o.lose("it shows one section: more could not be read from there");
        return ship(ctx, b, o);
    }
    let wide = b.w >= b.h * 1.4;
    let gap = gap_of(ctx) * (if wide { 2.0 } else { 1.0 });
    let (long, short) = if wide { (b.w, b.h) } else { (b.h, b.w) };
    let sections: &[(f64, Draw)] = if long >= short * 3.2 {
        &[(0.27, sidebar_menu), (0.43, ship), (0.3, readout_grid)]
    } else if wide {
        &[(0.42, sidebar_menu), (0.58, ship)]
    } else {
        &[(0.46, sidebar_menu), (0.54, ship)]
    };
    let mut s = 0.0;
    for (i, (f, draw)) in sections.iter().enumerate() {
        let l = if i == sections.len() - 1 { long - s } else { round((long - gap * (sections.len() as f64 - 1.0)) * f) };
        let sub = if wide { box_(b.x + s, b.y, l, b.h) } else { box_(b.x, b.y + s, b.w, l) };
        // The other sections are titled from the labels, and start part way through them.
        let mut labels = (*o.labels).clone();
        let n = labels.len();
        labels.rotate_left(if o.given { 0 } else { (i * 11) % n });
        let mut p = Resolved { joins: (!wide).then_some(FrameSpecJoins { top: Some(i > 0), bottom: Some(i < sections.len() - 1) }), labels: Rc::new(labels), turn: o.turn + i * 40, ..o.clone() };
        if i > 0 {
            p.title = o.label(i * 3).to_string();
            p.own_title = true;
        }
        draw(ctx, &sub, &p)?;
        s += l + gap;
    }
    Ok(())
}

fn draw_of(l: ScreenLayoutName) -> Draw {
    match l {
        ScreenLayoutName::Alert => alert,
        ScreenLayoutName::ConsoleStrip => console_strip,
        ScreenLayoutName::DoorPanel => door_panel,
        ScreenLayoutName::Frame => frame_only,
        ScreenLayoutName::Header => header,
        ScreenLayoutName::Keypad => keypad,
        ScreenLayoutName::ReadoutGrid => readout_grid,
        ScreenLayoutName::Schematic => schematic,
        ScreenLayoutName::SidebarMenu => sidebar_menu,
        ScreenLayoutName::Split => split,
        ScreenLayoutName::WallDisplay => wall_display,
    }
}

const MIN_PX: f64 = 48.0;
/// A screen whose least lettering would be over this part of its shorter side shows nothing: a title and a row is the least a layout can be.
const FEWEST: f64 = 7.0;
/// An outline's arcs are in straight pieces that leave them by no more than this many pixels, so no facet shows that the image could.
const ARC_PX: f64 = 0.25;

/// The straight pieces in a quarter circle of radius `r` pixels.
fn arc_pieces(r: f64) -> f64 {
    max(4.0, min(16.0, (std::f64::consts::PI / 4.0 / acos(1.0 - min(0.2, ARC_PX / r))).ceil()))
}

/// To the seventh decimal, from 0 to 1.
fn uv7(x: f64) -> f64 {
    round(x * 1e7) / 1e7
}

/// The polygon of a `w` × `h` pixel rectangle with these corner radii [tl, tr, br, bl], in UVs, anticlockwise from the bottom left.
fn outline_polygon(w: f64, h: f64, [tl, tr, br, bl]: [f64; 4]) -> Vec<Vec2> {
    let mut out: Vec<Vec2> = vec![];
    // Each corner: its radius, its place, and the angle its arc starts at (v up, anticlockwise).
    for (r, cx, cy, from) in [(bl, 0.0, 0.0, 180.0), (br, w, 0.0, 270.0), (tr, w, h, 0.0), (tl, 0.0, h, 90.0)] {
        let (mx, my) = (if cx == 0.0 { r } else { w - r }, if cy == 0.0 { r } else { h - r });
        let n = if r > 0.0 { arc_pieces(r) } else { 0.0 };
        for i in 0..=n as usize {
            let a = ((from + (if n != 0.0 { (90.0 * i as f64) / n } else { 0.0 })) * std::f64::consts::PI) / 180.0;
            let (u, v) = if r > 0.0 { (mx + r * cos(a), my + r * sin(a)) } else { (cx, cy) };
            let p = [min(1.0, max(0.0, uv7(u / w))), min(1.0, max(0.0, uv7(v / h)))];
            if out.last().is_none_or(|l| (l[0] - p[0]).abs() > 1e-6 || (l[1] - p[1]).abs() > 1e-6) {
                out.push(p);
            }
        }
    }
    let (a, z) = (out[0], out[out.len() - 1]);
    if out.len() > 3 && (a[0] - z[0]).abs() < 1e-6 && (a[1] - z[1]).abs() < 1e-6 {
        out.pop();
    }
    out
}

/// The middle of the largest patch of plain background (at least 5 pixels square), opaque and all inside the outline (`within`, its coverage; None is all of it), in UVs.
fn flat_point(img: &Image, bg: &Rgba, within: Option<&[f32]>) -> Option<Vec2> {
    const CAP: u8 = 12;
    let (w, h) = (img.width as usize, img.height as usize);
    let mut d = vec![0u8; w * h];
    let solid = bg.a.unwrap_or(255.0) == 255.0;
    let plain = |i: usize| {
        let p = &img.data[4 * i..4 * i + 4];
        solid && p[3] == 255 && (0..3).all(|k| f64::from(p[k]) == bg.rgb[k]) && within.is_none_or(|c| f64::from(c[i]) > 0.999)
    };
    // Each pixel's distance, across or down, to the nearest one that isn't plain, or the edge.
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            if plain(i) {
                d[i] = if x == 0 || y == 0 || x == w - 1 { 1 } else { CAP.min(1 + d[i - 1].min(d[i - w]).min(d[i - w - 1]).min(d[i - w + 1])) };
            }
        }
    }
    let mut best: Option<usize> = None;
    for y in (0..h).rev() {
        for x in (0..w).rev() {
            let i = y * w + x;
            if d[i] == 0 {
                continue;
            }
            d[i] = if x == 0 || y == h - 1 || x == w - 1 { 1 } else { d[i].min(1 + d[i + 1].min(d[i + w]).min(d[i + w + 1]).min(d[i + w - 1])) };
            if best.is_none_or(|b| d[i] > d[b]) {
                best = Some(i);
            }
        }
    }
    let best = best.filter(|b| d[*b] >= 3)?;
    let (x, y) = ((best % w) as f64, (best / w) as f64);
    Some([uv7((x + 0.5) / w as f64), uv7(1.0 - (y + 0.5) / h as f64)])
}

/// Draws a screen: `layout` in `style` (a style, registered or not, or 'lcars' or 'plain'), `width` × `height` pixels.
/// Labels too long for their buttons shrink, then are abbreviated, and the result's notes name those that end up hard to
/// read; a refusal when even the smallest size can't fit, when the font has no glyph for a character (unless `missing`
/// gives one to use), or when the aspect ratio is outside the layout's range. Without `title`, `labels` or `values`, the
/// style's filler text stands in, drawn from the seed. Deterministic for its options and `seed`. The result's outline is
/// the art's own shape, for cutting a plate to.
pub fn render_screen(layout: ScreenLayoutName, style: &StyleOrName, opts: &ScreenOpts) -> Result<RenderedScreen, SohError> {
    render_screen_traced(layout, style, opts).map(|r| r.0)
}

/// render_screen, also giving where each piece of lettering went (for tests).
pub fn render_screen_traced(layout: ScreenLayoutName, style: &StyleOrName, opts: &ScreenOpts) -> Result<(RenderedScreen, Vec<TextTrace>), SohError> {
    let refuse = |m: String| Err(SohError::new(format!("renderScreen: {m}")));
    let n = to_js_string;
    let st: Arc<dyn ScreenStyle> = match style {
        StyleOrName::Style(s) => s.clone(),
        StyleOrName::Name(s) => match screen_styles().into_iter().find(|k| k.0 == s) {
            Some(k) => k.1,
            None => return refuse(format!("style is a ScreenStyle or one of {}", screen_styles().map(|k| k.0).join(", "))),
        },
    };
    let (w, h) = (opts.width, opts.height);
    let whole = |v: f64| v.is_finite() && v.fract() == 0.0;
    for (k, v) in [("width", w), ("height", h)] {
        if !whole(v) || v < MIN_PX || v > f64::from(IMAGE_WRITE_LIMIT_PX) {
            return refuse(format!("{k} is a whole number of pixels from {MIN_PX} to {IMAGE_WRITE_LIMIT_PX}"));
        }
    }
    let name = layout.name();
    let Some(def) = screen_layouts().get(&name) else { unreachable!("every layout is listed") };
    let ar = w / h;
    if ar < def.aspect[0] || ar > def.aspect[1] {
        return refuse(format!("{name} fits an aspect ratio (width ÷ height) from {} to {}; {}x{} is {}", n(def.aspect[0]), n(def.aspect[1]), n(w), n(h), to_fixed(ar, 2)));
    }
    // The palette.
    let mut pal = if layout == ScreenLayoutName::Alert {
        match opts.palette.as_deref().unwrap_or("red") {
            "red" => st.alert_red(),
            "yellow" => st.alert_yellow(),
            _ => return refuse("an alert's palette is 'red' or 'yellow'".to_string()),
        }
    } else {
        match st.palettes().get(&opts.palette.clone().unwrap_or_else(|| st.palette().to_string())) {
            Some(p) => p,
            None => return refuse(format!("the {} style's palette is one of {}", st.name(), st.palettes().keys().map(|k| format!("'{k}'")).collect::<Vec<_>>().join(", "))),
        }
    }
    .clone();
    if let Some(colors) = &opts.colors {
        if colors.is_empty() || !colors.iter().flatten().all(|v| whole(*v) && (0.0..=255.0).contains(v)) {
            return refuse("colours lists [r, g, b] colors, each 0 to 255".to_string());
        }
        pal.accents = colors.iter().map(|c| Rgba { rgb: *c, a: None }).collect();
    }
    for (k, v) in [("labels", &opts.labels), ("values", &opts.values)] {
        if v.as_ref().is_some_and(|v| v.is_empty() || v.iter().any(String::is_empty)) {
            return refuse(format!("{k} lists non-empty strings"));
        }
    }
    if opts.title.as_ref().is_some_and(String::is_empty) {
        return refuse("title is a non-empty string".to_string());
    }
    let seed = opts.seed.unwrap_or(1.0);
    if !seed.is_finite() {
        return refuse("seed is a number".to_string());
    }
    for (k, v) in [("panelFt", opts.panel_ft), ("distanceFt", opts.distance_ft)] {
        if v.is_some_and(|v| !(v.is_finite() && v > 0.0)) {
            return refuse(format!("{k} is a number of feet above 0"));
        }
    }
    let short = min(w, h);
    let panel_ft = opts.panel_ft.unwrap_or(PANEL_FT);
    let distance_ft = opts.distance_ft.unwrap_or(if layout == ScreenLayoutName::DoorPanel { STANDING_FT } else { SEATED_FT });
    let least = cap_to_read(short, panel_ft, distance_ft);
    if least > short / FEWEST {
        return refuse(format!(
            "nothing can be read on a panel {} ft across from {} ft: lettering {LEGIBLE_PX} pixels high there would be over a {FEWEST}th of it. Make panelFt at least {}, or distanceFt less",
            n(panel_ft), n(distance_ft), to_fixed((panel_ft * 100.0 * ((least * FEWEST) / short)).ceil() / 100.0, 2)
        ));
    }
    let margin = opts.margin.unwrap_or_else(|| max(1.0, round(short / 50.0)));
    if !whole(margin) || margin < 0.0 || short - 2.0 * margin < MIN_PX - 8.0 {
        return refuse(format!("margin is a whole number of pixels from 0 to {} on a {}x{} screen", n(((short - MIN_PX + 8.0) / 2.0).floor()), n(w), n(h)));
    }
    // The grid unit: a 32nd of the shorter side, more on a long screen, whose art has more room to be large in.
    let u = max(2.2, min(short / 20.0, max(short / 32.0, (w * h).sqrt() / 34.0)));

    let font = font_for(&opts.font.clone().unwrap_or_else(|| st.font()))?;
    let mut odd: JsSet<String> = JsSet::new();
    let cased = |x: &str| if st.metrics().upper { to_upper_case(x) } else { x.to_string() };
    let mut given = |what: &str, raw: &str| -> Result<String, SohError> {
        let t = seen_text(what, raw, &mut odd)?;
        // Checked whether or not there turns out to be room to draw it.
        let Some(missing) = &opts.missing else {
            require_glyphs(&font, &cased(&t))?;
            return Ok(t);
        };
        require_glyphs(&font, &cased(missing))?;
        let mut out = String::with_capacity(t.len());
        let mut buf = [0u8; 4];
        for c in t.chars() {
            let c: &str = c.encode_utf8(&mut buf);
            out.push_str(if require_glyphs(&font, &cased(c)).is_ok() { c } else { missing });
        }
        if out.chars().all(is_js_whitespace) {
            return Err(SohError::new(format!("renderScreen: nothing is left of {} without the characters the font has no glyph for", excerpt(&t))));
        }
        Ok(out)
    };
    // Filler text has its own random numbers, so content given or not, the drawing's choices are the same.
    let mut fr = rng(seed.floor() * 7919.0 + 104_729.0);
    let labels: Vec<String> = match &opts.labels {
        Some(l) => l.iter().map(|t| given("labels", t)).collect::<Result<_, _>>()?,
        None => filler_labels(&*st, &mut fr).iter().map(|l| own_text(&font, l)).collect::<Result<_, _>>()?,
    };
    let is_alert = layout == ScreenLayoutName::Alert;
    let own_title = opts.title.is_none() && !is_alert;
    let title = if let Some(t) = &opts.title {
        given("title", t)?
    } else if is_alert {
        (if opts.palette.as_deref() == Some("yellow") { "YELLOW ALERT" } else { def.title }).to_string()
    } else {
        // Where it has little room, on a narrow screen or a pane, the shortest of several, which can be lettered large.
        let several = w < 30.0 * u || matches!(layout, ScreenLayoutName::Split | ScreenLayoutName::WallDisplay);
        let mut best: Option<String> = None;
        for _ in 0..(if several { 24 } else { 1 }) {
            let t = own_text(&font, &st.filler(Filler::Title, &mut fr))?;
            if best.as_ref().is_none_or(|b| len_utf16(&t) < len_utf16(b)) {
                best = Some(t);
            }
        }
        best.unwrap_or_default()
    };
    let values: Option<Vec<String>> = match &opts.values {
        Some(v) => Some(v.iter().map(|t| given("values", t)).collect::<Result<_, _>>()?),
        None => None,
    };
    let given_values = values.is_some();
    let shared = Rc::new(RefCell::new(Shared { values, made: vec![], rand: fr, style: st.clone(), font: font.clone(), cursor: 0, lost: vec![] }));
    let o = Resolved { title, own_title, given: opts.labels.is_some(), given_values, labels: Rc::new(labels), turn: 0, silhouette: opts.silhouette.as_ref(), joins: None, shared: shared.clone() };
    let mut img = Image::new(w, h, None)?;
    img.fill(&pal.background);
    let area = box_(margin, margin, w - 2.0 * margin, h - 2.0 * margin);
    const ORDER: [Corner; 4] = [Corner::Tl, Corner::Tr, Corner::Br, Corner::Bl];
    let mut ctx = ScreenCtx {
        img,
        pal,
        font,
        style: st.clone(),
        u,
        area: Some(area),
        least: Some(least),
        edge: Some(ORDER.into_iter().map(|c| (c, 0.0)).collect()),
        rand: rng(seed),
        trace: Some(vec![]),
        own_accents: opts.colors.is_some(),
        extents: RefCell::default(),
    };
    draw_of(layout)(&mut ctx, &area, &o)?;

    let radii = ORDER.map(|c| {
        let r = ctx.edge.as_ref().and_then(|e| e.get(&c)).copied().unwrap_or(0.0);
        if r > 0.0 { round((r + margin) * 100.0) / 100.0 } else { 0.0 }
    });
    let outline = ScreenOutline { corners: ORDER.into_iter().zip(radii).collect(), polygon: outline_polygon(w, h, radii) };
    let cov = if radii.iter().any(|r| *r > 0.0) { Some(fill_paths(&round_rect(0.0, 0.0, w, h, &radii), w, h)?.a) } else { None };
    if let (Some(ScreenOptsCorners::Transparent), Some(cov)) = (opts.corners, &cov) {
        for (px, c) in ctx.img.data.as_chunks_mut::<4>().0.iter_mut().zip(cov) {
            px[3] = round(f64::from(px[3]) * min(1.0, f64::from(*c))) as u8;
        }
    }
    let flat = flat_point(&ctx.img, &ctx.pal.background, cov.as_deref());
    let trace = ctx.trace.take().unwrap_or_default();
    let unshown = content_notes(&ctx, layout, opts, &o, &trace, &|cap| display_px(cap, short, panel_ft, distance_ft), distance_ft);
    if opts.strict == Some(true) && !unshown.is_empty() {
        return refuse(format!("the {} {name} can't show all it was given: {}", st.name(), unshown.join("; ")));
    }
    let lost: JsSet<String> = shared.borrow().lost.iter().cloned().collect();
    let notes = odd.iter().cloned().chain(unshown).chain(lost.iter().cloned()).collect();
    Ok((RenderedScreen { image: ctx.img, outline, flat, margin, notes }, trace))
}

/// What became of the text given, where it isn't what was asked for. `seen` is the display's pixels of a cap height.
fn content_notes(ctx: &ScreenCtx, layout: ScreenLayoutName, opts: &ScreenOpts, o: &Resolved<'_>, trace: &[TextTrace], seen: &dyn Fn(f64) -> f64, distance_ft: f64) -> Vec<String> {
    let (mut notes, least, n) = (vec![], readable(ctx), to_js_string);
    let title: &[String] = if opts.title.is_some() || layout == ScreenLayoutName::Alert { std::slice::from_ref(&o.title) } else { &[] };
    let shared = o.shared.borrow();
    let values: &[String] = shared.values.as_deref().unwrap_or(&[]);
    let labels: &[String] = if opts.labels.is_some() { &o.labels } else { &[] };
    let texts: HashSet<&String> = title.iter().chain(labels).chain(values).collect();
    let mut said: HashSet<&String> = HashSet::new();
    for t in trace {
        if !texts.contains(&t.text) || said.contains(&t.text) {
            continue;
        }
        let whole = if ctx.style.metrics().upper { t.drawn == to_upper_case(&t.text) } else { t.drawn == t.text };
        if whole && t.cap >= least {
            continue;
        }
        said.insert(&t.text);
        notes.push(format!(
            "{} is {}lettered {} pixels high, {} on a 1080-line display from {} ft, where {LEGIBLE_PX} can be read ({} in the image); use a shorter one, a larger panel or a larger screen",
            excerpt(&t.text),
            if whole { String::new() } else { format!("shown as {} and ", excerpt(&t.drawn)) },
            n(t.cap), to_fixed(seen(t.cap), 1), n(distance_ft), n(least)
        ));
    }
    // How many times each text was shown: one given twice and drawn once is one short, and a title's drawing is no label's.
    let mut say = |what: &str, all: &[String], of_values: bool, less: &[String]| {
        let mut shown: HashMap<&str, i64> = HashMap::new();
        for t in trace.iter().filter(|t| (t.role == Some(TextTraceRole::ReadoutValue)) == of_values) {
            *shown.entry(&t.text).or_default() += 1;
        }
        for t in less {
            *shown.entry(t).or_default() -= 1;
        }
        let gone: Vec<&String> = all
            .iter()
            .filter(|t| {
                let k = shown.entry(t).or_default();
                *k -= 1;
                *k < 0
            })
            .collect();
        if gone.is_empty() {
            return;
        }
        let one = gone.len() == 1;
        notes.push(format!(
            "{} of the {} {what}{} given {} shown ({} had no room for {}, or shows none): {}{}",
            gone.len(), all.len(), if all.len() == 1 { "" } else { "s" }, if one { "isn't" } else { "aren't" }, layout.name(), if one { "it" } else { "them" },
            gone.iter().take(6).map(|t| excerpt(t)).collect::<Vec<_>>().join(", "),
            if gone.len() > 6 { " and more" } else { "" }
        ));
    };
    say("label", labels, false, title);
    say("value", values, true, &[]);
    notes
}

/// White space that isn't a space: drawn as one.
fn breaks(c: char) -> bool {
    matches!(c, '\t'..='\r' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

/// A character that shows as nothing: Unicode's Default_Ignorable_Code_Point.
fn invisible(c: char) -> bool {
    matches!(u32::from(c),
        0xAD | 0x34F | 0x61C | 0x115F..=0x1160 | 0x17B4..=0x17B5 | 0x180B..=0x180F | 0x200B..=0x200F | 0x202A..=0x202E | 0x2060..=0x206F | 0x3164
        | 0xFE00..=0xFE0F | 0xFEFF | 0xFFA0 | 0xFFF0..=0xFFF8 | 0x1BCA0..=0x1BCA3 | 0x1D173..=0x1D17A | 0xE0000..=0xE0FFF)
}

/// Text given, with line ends and tabs made spaces and characters that show as nothing taken out, each said in `notes`; a refusal when nothing is left to see.
fn seen_text(what: &str, text: &str, notes: &mut JsSet<String>) -> Result<String, SohError> {
    let mut out = String::with_capacity(text.len());
    let mut none: JsSet<char> = JsSet::new();
    let (mut broken, mut in_break) = (false, false);
    for c in text.chars() {
        let b = breaks(c);
        if b && !in_break {
            out.push(' ');
            broken = true;
        }
        in_break = b;
        if invisible(c) {
            none.add(c);
        } else if !b {
            out.push(c);
        }
    }
    if out.chars().all(|c| is_js_whitespace(c) || c == '\u{2800}') {
        let start: Vec<u16> = text.encode_utf16().take(40).collect();
        return Err(SohError::new(format!("renderScreen: {what} {} has nothing to see in it", stringify(&string_value(&start), None))));
    }
    if broken {
        notes.add(format!("a line end or tab in {} is drawn as a space: lettering is one line", excerpt(&out)));
    }
    if !none.is_empty() {
        let codes: Vec<String> = none.iter().take(6).map(|c| format!("U+{:04X}", u32::from(*c))).collect();
        notes.add(format!("characters that show as nothing are left out of {}: {}", excerpt(&out), codes.join(", ")));
    }
    Ok(out)
}

/// Different filler labels: 36, or as many as 240 draws give.
fn filler_labels(st: &dyn ScreenStyle, r: &mut dyn FnMut() -> f64) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for _ in 0..240 {
        if out.len() >= 36 {
            break;
        }
        let l = st.filler(Filler::Label, r);
        if !out.contains(&l) {
            out.push(l);
        }
    }
    out
}
