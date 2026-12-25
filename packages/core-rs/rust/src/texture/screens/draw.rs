// SPDX-License-Identifier: MIT
//! The pieces screen styles draw with: the style interface, boxes, shapes, and lettering fitted to its space
//! (styles/index.rs says how to write a style).

// `!(x > 0)` refuses a NaN too, as the original does.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::format::errors::SohError;
use crate::js::jsmath::{pow, tan};
use crate::js::jsnum::{is_js_whitespace, js_max as max, js_min as min, js_round as round, to_js_string};
use crate::js::jsstr::to_upper_case;
use crate::js::map::JsMap;
use crate::planned::Makers;
use crate::texture::font::{excerpt, fill_paths, layout_text, load_font, require_glyphs, Coverage, FontChoice, OutlineCmd, OutlineFont};
use crate::texture::generators::{paint_coverage, text_masks, TextMasksO};
use crate::texture::image::{Image, Rgba};
use crate::vec3::Vec3;
use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// The least cap height that can be read, in pixels of the player's display: a choice (nothing in the game's source says), the cap height of the 8 point sans its Mission Status screens are lettered in (OpenShoresMain@5972fc2 ...
pub const LEGIBLE_PX: f64 = 8.0;

/// The panel a screen is for when it isn't said: 0.75 ft across its shorter side, as the AEC Starseeker's helm is (its stations and the AEC Draco's are 0.58 to 1.33 ft).
pub const PANEL_FT: f64 = 0.75;

/// How far it is read from: 3.5 ft, the furthest those ships' crews sit from theirs; or 5 ft for a door panel, read standing (a choice).
pub const SEATED_FT: f64 = 3.5;

pub const STANDING_FT: f64 = 5.0;

pub type RGB = Vec3;

/// A color with no alpha given.
pub(crate) const fn rgb(r: f64, g: f64, b: f64) -> Rgba {
    Rgba { rgb: [r, g, b], a: None }
}

/// A box in pixels: its top-left corner and size.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct BoxArea {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

named! {
    pub enum Corner {
        Tl = "tl",
        Tr = "tr",
        Bl = "bl",
        Br = "br",
    }
}

impl Corner {
    pub(crate) fn left(self) -> bool {
        matches!(self, Corner::Tl | Corner::Bl)
    }

    pub(crate) fn top(self) -> bool {
        matches!(self, Corner::Tl | Corner::Tr)
    }
}

/// A style's colors, each [r, g, b] or [r, g, b, a] from 0 to 255 (ScreenOpts.colors, which replaces `accents`, is [r, g, b]).
#[derive(Clone)]
pub struct ScreenPalette {
    pub background: Rgba,
    /// The colors shapes cycle through (replaced by ScreenOpts.colors).
    pub accents: Vec<Rgba>,
    /// Lettering on the background.
    pub text: Rgba,
    /// Lettering on a filled shape.
    pub ink: Rgba,
    /// Faint detail: grid ticks, rules, fills behind outlines.
    pub dim: Rgba,
}

/// Sizes in grid units (ScreenCtx.u), and lettering rules.
#[derive(Clone)]
pub struct ScreenMetrics {
    /// The sidebar's width and the bars' height.
    pub side: f64,
    pub bar: f64,
    /// The space between shapes.
    pub gap: f64,
    /// A button's preferred height.
    pub button: f64,
    /// The smallest cap height lettering may shrink to, in pixels: what a glyph needs to be drawn at all.
    pub min_cap_px: f64,
    /// Ems of space between letters.
    pub tracking: f64,
    /// Lettering upper-cased.
    pub upper: bool,
    /// How much of each cut corner a style that cuts them cuts, 0 (square) to 1.
    pub cut: f64,
}

/// What a frame draws: its title, and which of its edges it has, each true unless set false.
#[derive(Clone, Default)]
pub struct FrameSpec {
    pub title: Option<String>,
    /// Leave the title out rather than refuse the screen when it can't be drawn at a size to read (filler titles).
    pub title_optional: Option<bool>,
    pub top: Option<bool>,
    pub bottom: Option<bool>,
    pub side: Option<bool>,
    /// The edges another pane is against, above or below: rounded nothing there, the two sides run on as one.
    pub joins: Option<FrameSpecJoins>,
}

#[derive(Clone, Copy, Default)]
pub struct FrameSpecJoins {
    pub top: Option<bool>,
    pub bottom: Option<bool>,
}

/// How a bar's ends are drawn.
#[derive(Clone, Default)]
pub struct BarEnds {
    pub start: Option<bool>,
    pub end: Option<bool>,
    pub dir: Option<BarEndsDir>,
    pub outer: Option<BarEndsOuter>,
}

named! {
    /// How a bar's ends are drawn.
    pub enum BarEndsDir {
        H = "h",
        V = "v",
    }
}

named! {
    /// How a bar's ends are drawn.
    pub enum BarEndsOuter {
        Top = "top",
        Bottom = "bottom",
    }
}

/// Where a piece of lettering went, and the shape it was fitted to (for the overflow test).
#[derive(Clone)]
pub struct TextTrace {
    pub text: String,
    pub drawn: String,
    /// Its cap height in pixels.
    pub cap: f64,
    /// What it letters: a button, a readout's label (shown whole or not at all) or its value.
    pub role: Option<TextTraceRole>,
    pub ink: Coverage,
    pub ink_x: f64,
    pub ink_y: f64,
    pub shape: Arc<Coverage>,
    pub shape_x: f64,
    pub shape_y: f64,
}

named! {
    /// Where a piece of lettering went, and the shape it was fitted to (for the overflow test).
    pub enum TextTraceRole {
        Button = "button",
        ReadoutLabel = "readout-label",
        ReadoutValue = "readout-value",
    }
}

/// A filled shape's coverage, its pixel (0, 0) at (x, y).
#[derive(Clone)]
pub struct Shape {
    pub cov: Arc<Coverage>,
    pub x: f64,
    pub y: f64,
}

/// A screen being drawn.
pub struct ScreenCtx {
    pub img: Image,
    pub pal: ScreenPalette,
    pub font: Arc<OutlineFont>,
    pub style: Arc<dyn ScreenStyle>,
    /// The unit the measures are in, in pixels.
    pub u: f64,
    /// The box being filled.
    pub area: Option<BoxArea>,
    /// The least capital height text is drawn at.
    pub least: Option<f64>,
    pub edge: Option<JsMap<Corner, f64>>,
    pub rand: Box<dyn FnMut() -> f64 + 'static>,
    /// Where each text went, when a caller asks.
    pub trace: Option<Vec<TextTrace>>,
    /// The accents are the caller's, so none of them is the palette's own text color, even one of the same value.
    pub own_accents: bool,
    /// The box round each glyph measured so far.
    pub(crate) extents: RefCell<HashMap<u32, Option<Extent>>>,
}

#[derive(Clone, Default)]
pub struct LabelOpts {
    pub color: Option<Rgba>,
    pub align: Option<TextAlign>,
    pub max_cap: Option<f64>,
    pub optional: Option<bool>,
}

named! {
    pub enum TextAlign {
        Left = "left",
        Right = "right",
        Centre = "centre",
    }
}

/// A readout's options.
#[derive(Clone, Default)]
pub struct ReadoutOpts {
    pub optional: Option<bool>,
    pub max_cap: Option<f64>,
    /// With `optional`: the least cap height the label may have, and the value.
    pub min_cap: Option<f64>,
    pub min_value: Option<f64>,
    /// The label on a line above its value, for a narrow column, as the game's Mission Status panes have them (OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:15107-15131).
    pub stacked: Option<bool>,
}

/// A button's options.
#[derive(Clone, Default)]
pub struct ButtonOpts {
    pub key: Option<bool>,
}

/// A look for screens: its fonts, colors and how it draws each piece. LCARS and Plain are the two there are.
pub trait ScreenStyle: Send + Sync {
    fn name(&self) -> &str;
    fn description(&self) -> &str;
    fn font(&self) -> FontChoice;
    /// The palette taken when none is named.
    fn palette(&self) -> &str;
    fn palettes(&self) -> &JsMap<String, ScreenPalette>;
    fn alert_red(&self) -> &ScreenPalette;
    fn alert_yellow(&self) -> &ScreenPalette;
    fn metrics(&self) -> &ScreenMetrics;
    /// A title, a label or a value to fill a screen with.
    fn filler(&self, what: Filler, rand: &mut dyn FnMut() -> f64) -> String;
    /// Draws the frame, and gives the box left inside it.
    fn frame(&self, ctx: &mut ScreenCtx, area: &BoxArea, spec: &FrameSpec) -> Result<BoxArea, SohError>;
    fn bar(&self, ctx: &mut ScreenCtx, area: &BoxArea, color: &Rgba, ends: Option<&BarEnds>) -> Result<(), SohError>;
    fn corner(&self, ctx: &mut ScreenCtx, area: &BoxArea, which: Corner, color: &Rgba) -> Result<(), SohError>;
    /// Where a button's text goes, and its largest capital height.
    fn button_text(&self, ctx: &ScreenCtx, area: &BoxArea, opts: &ButtonOpts) -> (BoxArea, f64);
    fn button(&self, ctx: &mut ScreenCtx, area: &BoxArea, text: &str, color: &Rgba, max_cap: Option<f64>, opts: &ButtonOpts) -> Result<(), SohError>;
    /// Lettering on the background, the same in every style there is.
    fn label(&self, ctx: &mut ScreenCtx, area: &BoxArea, text: &str, opts: &LabelOpts) -> Result<(), SohError> {
        let container = rect_shape(ctx, area, None);
        let o = DrawTextO { color: opts.color.unwrap_or(ctx.pal.text), align: opts.align, max_cap: opts.max_cap, optional: opts.optional, ..DrawTextO::on(container) };
        draw_text(ctx, text, area, &o).map(drop)
    }
    /// Whether there was room for it.
    fn readout(&self, ctx: &mut ScreenCtx, area: &BoxArea, label: &str, value: &str, color: &Rgba, opts: &ReadoutOpts) -> Result<bool, SohError>;
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Filler {
    Title,
    Label,
    Value,
}

#[derive(Clone)]
pub struct FitTextResult {
    pub s: String,
    pub cap: f64,
    pub width: f64,
}

#[derive(Clone)]
pub struct DrawTextO {
    pub color: Rgba,
    pub container: Shape,
    pub align: Option<TextAlign>,
    pub max_cap: Option<f64>,
    pub baseline: Option<f64>,
    pub optional: Option<bool>,
    pub whole: Option<bool>,
    pub role: Option<TextTraceRole>,
}

impl DrawTextO {
    /// Black, on this shape, everything else as when left out.
    pub(crate) fn on(container: Shape) -> DrawTextO {
        DrawTextO { color: rgb(0.0, 0.0, 0.0), container, align: None, max_cap: None, baseline: None, optional: None, whole: None, role: None }
    }
}

#[derive(Clone)]
pub struct DrawTextResult {
    pub left: f64,
    pub right: f64,
}

/// A style by its name, or a style.
#[derive(Clone)]
pub enum StyleOrName {
    Name(String),
    /// A built-in one, or one of the user's own (texture/sheets/draw.rs `own_style`).
    Style(Arc<dyn ScreenStyle>),
}

/// A box as JSON has it, for a refusal.
pub(crate) fn box_json(b: &BoxArea) -> String {
    let n = |x: f64| if x.is_finite() { to_js_string(x) } else { "null".to_owned() };
    format!("{{\"x\":{},\"y\":{},\"w\":{},\"h\":{}}}", n(b.x), n(b.y), n(b.w), n(b.h))
}

/// Checks a frame's content box is inside the box it was given.
pub fn check_content(style: &str, b: &BoxArea, c: &BoxArea) -> Result<(), SohError> {
    let ok = [c.x, c.y, c.w, c.h].iter().all(|v| v.is_finite() && v.fract() == 0.0) && c.w >= 1.0 && c.h >= 1.0 && c.x >= b.x && c.y >= b.y && c.x + c.w <= b.x + b.w && c.y + c.h <= b.y + b.h;
    if ok {
        return Ok(());
    }
    let n = to_js_string;
    Err(SohError::new(format!("the {style} style's frame returned {}, not a content box inside its {}x{} box at ({}, {}) and at least a pixel each way", box_json(c), n(b.w), n(b.h), n(b.x), n(b.y))))
}

/// One of a list, by the random source.
pub fn pick<'l, T>(list: &'l [T], rand: &mut dyn FnMut() -> f64) -> &'l T {
    &list[(rand() * list.len() as f64).floor() as usize % list.len()]
}

/// `d` random digits from `rand`.
pub fn rand_digits(rand: &mut dyn FnMut() -> f64, d: f64) -> String {
    let s = to_js_string((rand() * pow(10.0, d)).floor());
    format!("{s:0>width$}", width = d as usize)
}

/// The i-th accent color, cycling.
pub fn accent(ctx: &ScreenCtx, i: u32) -> Rgba {
    ctx.pal.accents[i as usize % ctx.pal.accents.len()]
}

/// A random accent color (from the seed).
pub fn pick_accent(ctx: &mut ScreenCtx) -> Rgba {
    let i = ((ctx.rand)() * ctx.pal.accents.len() as f64).floor() as u32;
    accent(ctx, i)
}

/// Text of a style's own (filler, a block's number: never what the caller gave) with each hyphen or middle dot that `font` can't draw made another mark it can, or a space: the screen isn't refused for a separator nobody asked for.
pub fn own_text(font: &Arc<OutlineFont>, text: &str) -> Result<String, SohError> {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if c != '-' && c != '\u{b7}' {
            out.push(c);
            continue;
        }
        let mut found = None;
        for m in [c, '-', '.', '/', ':', '+'] {
            let g = font.glyph_index(m as u32);
            if g != 0 && !font.outline(g)?.is_empty() {
                found = Some(m);
                break;
            }
        }
        out.push(found.unwrap_or(if font.glyph_index(0x20) != 0 { ' ' } else { c }));
    }
    Ok(out)
}

/// `d` random digits (from the seed).
pub fn digits(ctx: &mut ScreenCtx, d: f64) -> String {
    rand_digits(&mut ctx.rand, d)
}

/// The color `t` of the way from `a` to `b`, in whole levels, with no alpha.
pub fn mix(a: &Rgba, b: &Rgba, t: f64) -> Rgba {
    Rgba { rgb: std::array::from_fn(|k| round(a.rgb[k] + (b.rgb[k] - a.rgb[k]) * t)), a: None }
}

/// A box with integer edges.
pub fn box_(x: f64, y: f64, w: f64, h: f64) -> BoxArea {
    let (l, t) = (round(x), round(y));
    BoxArea { x: l, y: t, w: max(0.0, round(x + w) - l), h: max(0.0, round(y + h) - t) }
}

/// The box less `dx` at each side and `dy` above and below (`dy` is dx when left out).
pub fn inset(b: &BoxArea, dx: f64, dy: Option<f64>) -> BoxArea {
    let dy = dy.unwrap_or(dx);
    box_(b.x + dx, b.y + dy, b.w - 2.0 * dx, b.h - 2.0 * dy)
}

/// Fills a path (in image pixels) in `color`, covering only the box `within`; returns its coverage.
pub fn fill_shape(ctx: &mut ScreenCtx, cmds: &[OutlineCmd], within: &BoxArea, color: &Rgba) -> Result<Shape, SohError> {
    let (ox, oy) = (within.x, within.y);
    let moved: Vec<OutlineCmd> = cmds
        .iter()
        .map(|c| match *c {
            OutlineCmd::M { x, y } => OutlineCmd::M { x: x - ox, y: y - oy },
            OutlineCmd::L { x, y } => OutlineCmd::L { x: x - ox, y: y - oy },
            OutlineCmd::Q { cx, cy, x, y } => OutlineCmd::Q { cx: cx - ox, cy: cy - oy, x: x - ox, y: y - oy },
            OutlineCmd::C { c1x, c1y, c2x, c2y, x, y } => OutlineCmd::C { c1x: c1x - ox, c1y: c1y - oy, c2x: c2x - ox, c2y: c2y - oy, x: x - ox, y: y - oy },
        })
        .collect();
    let cov = fill_paths(&moved, max(1.0, within.w), max(1.0, within.h))?;
    paint_coverage(&mut ctx.img, &cov, ox, oy, color)?;
    Ok(Shape { cov: Arc::new(cov), x: ox, y: oy })
}

/// A rectangle as a shape (its coverage all 1), filled in `color` unless that is null.
pub fn rect_shape(ctx: &mut ScreenCtx, b: &BoxArea, color: Option<&Rgba>) -> Shape {
    if let Some(c) = color {
        ctx.img.rect(b.x, b.y, b.w, b.h, c);
    }
    let (w, h) = (max(1.0, b.w), max(1.0, b.h));
    let a = vec![if b.w > 0.0 && b.h > 0.0 { 1f32 } else { 0.0 }; w as usize * h as usize];
    Shape { cov: Arc::new(Coverage { w, h, a }), x: b.x, y: b.y }
}

// ------------------------------------------------------------------ lettering

/// Pixels of the display to a radian, at its middle: a display 1080 pixels tall, a choice, showing the game's default 60
/// degrees from top to bottom (OpenShoresMain@5972fc2 src/lib/global/core/auglobal.cpp:178-180, which WindowFieldOfViewY
/// keeps unless a window is over three times as wide as tall: OpenShoresMain@5972fc2 src/lib/graphics/augleffects.cpp:3824-3835). About 935.
pub fn display_px_per_radian() -> f64 {
    static K: OnceLock<f64> = OnceLock::new();
    *K.get_or_init(|| 540.0 / tan(std::f64::consts::PI / 6.0))
}

/// The pixels of the display that `cap_px` pixels of an image `short_px` across its shorter side cover, on a panel `panel_ft` across that side seen square on from `distance_ft`.
pub fn display_px(cap_px: f64, short_px: f64, panel_ft: f64, distance_ft: f64) -> f64 {
    (cap_px / short_px) * (panel_ft / distance_ft) * display_px_per_radian()
}

/// The least cap height, in an image's pixels, that covers LEGIBLE_PX of the display there. At 0.75 ft and 3.5 ft a 25th of its shorter side; from 5 ft a 17th or so, where the game's own panes are about a 19th.
pub fn cap_to_read(short_px: f64, panel_ft: f64, distance_ft: f64) -> f64 {
    (LEGIBLE_PX / display_px(1.0, short_px, panel_ft, distance_ft) - 1e-9).ceil()
}

/// The least cap height, in the image's pixels, for anything meant to be read: what its panel needs, and no less than the style's min_cap_px.
pub fn readable(ctx: &ScreenCtx) -> f64 {
    let least = ctx.least.unwrap_or_else(|| cap_to_read(f64::from(ctx.img.width.min(ctx.img.height)), PANEL_FT, SEATED_FT));
    max(ctx.style.metrics().min_cap_px, least)
}

/// The cap height body lettering aims for: 1.25 grid units, and never under what is readable.
pub fn body_cap(ctx: &ScreenCtx) -> f64 {
    max(readable(ctx), round(1.25 * ctx.u))
}

/// Records that the art rounds its `which` corner by `r` pixels, when `b`'s corner is that corner of the art.
pub fn rounds_corner(ctx: &mut ScreenCtx, b: &BoxArea, which: Corner, r: f64) {
    let (Some(a), Some(edge)) = (ctx.area, ctx.edge.as_mut()) else { return };
    let x = if which.left() { b.x == a.x } else { b.x + b.w == a.x + a.w };
    let y = if which.top() { b.y == a.y } else { b.y + b.h == a.y + a.h };
    if x && y {
        edge.set(which, max(0.0, min(min(r, a.w / 2.0), a.h / 2.0)));
    }
}

/// The box round a glyph's outline: x from and to, y from and to.
type Extent = [f64; 4];

/// The box round a glyph's outline (its points, so never less than its ink) in font units; None when it has none.
fn extent_of(ctx: &ScreenCtx, g: u32) -> Result<Option<Extent>, SohError> {
    if let Some(e) = ctx.extents.borrow().get(&g) {
        return Ok(*e);
    }
    let mut e = [f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY];
    let mut take = |x: f64, y: f64| e = [min(e[0], x), max(e[1], x), min(e[2], y), max(e[3], y)];
    for c in ctx.font.outline(g)? {
        match c {
            OutlineCmd::M { x, y } | OutlineCmd::L { x, y } => take(x, y),
            OutlineCmd::Q { cx, cy, x, y } => {
                take(x, y);
                take(cx, cy);
            }
            OutlineCmd::C { c1x, c1y, c2x, c2y, x, y } => {
                take(x, y);
                take(c1x, c1y);
                take(c2x, c2y);
            }
        }
    }
    let e = (e[1] >= e[0]).then_some(e);
    ctx.extents.borrow_mut().insert(g, e);
    Ok(e)
}

/// A text's size in font units: from its start, the advance and the ink's left and right, and the ink's depth below the baseline and height above it.
#[derive(Default)]
struct Measure {
    adv: f64,
    x0: f64,
    x1: f64,
    down: f64,
    up: f64,
}

fn measure(ctx: &ScreenCtx, s: &str) -> Result<Measure, SohError> {
    let mut m = Measure::default();
    let l = layout_text(&ctx.font, s, ctx.font.units_per_em, Some(ctx.style.metrics().tracking))?;
    for g in &l.glyphs {
        let Some(e) = extent_of(ctx, g.g as u32)? else { continue };
        m.x0 = min(m.x0, g.x + e[0]);
        m.x1 = max(m.x1, g.x + e[1]);
        m.down = max(m.down, -e[2]);
        m.up = max(m.up, e[3]);
    }
    m.adv = l.width;
    Ok(m)
}

/// The pixels across, ink and advance and a pixel each side, at a cap height.
fn across_at(ctx: &ScreenCtx, m: &Measure, cap: f64) -> f64 {
    (((max(m.adv, m.x1) - m.x0) * cap) / ctx.font.cap_height).ceil() + 2.0
}

/// The pixels of ink past the cap box above and below, at a cap height.
fn past_at(ctx: &ScreenCtx, m: &Measure, cap: f64) -> (f64, f64) {
    let k = cap / ctx.font.cap_height;
    let past = |v: f64| if v > 0.35 { v.ceil() } else { 0.0 };
    (past(m.up * k - cap), past(m.down * k))
}

/// The pixels down at a cap height: the cap box, what reaches past it, and a pixel each side.
fn down_at(ctx: &ScreenCtx, m: &Measure, cap: f64) -> f64 {
    let (a, b) = past_at(ctx, m, cap);
    cap + a + b + 2.0
}

fn cased<'t>(ctx: &ScreenCtx, text: &'t str) -> Cow<'t, str> {
    if ctx.style.metrics().upper { Cow::Owned(to_upper_case(text)) } else { Cow::Borrowed(text) }
}

/// How wide `text` is at a cap height, in pixels.
pub fn text_width_at(ctx: &ScreenCtx, text: &str, cap: f64) -> Result<f64, SohError> {
    Ok(across_at(ctx, &measure(ctx, &cased(ctx, text))?, cap))
}

/// The text to draw and its cap height so `text` fits `w` pixels (and its ink, accents and tails too, `h`) at no more than `max_cap`: the full text as large as fits down to the style's smallest size; only if it can't fit even then, its long words' vowels dropped, and last cut short a character at a time (unless `whole`, or `least` is a size it must not go under). None when nothing fits. (`whole` is false when left out, `h` is Infinity, `least` is 0.)
pub fn fit_text(ctx: &ScreenCtx, text: &str, w: f64, max_cap: f64, whole: Option<bool>, h: Option<f64>, least: Option<f64>) -> Result<Option<FitTextResult>, SohError> {
    let (h, least) = (h.unwrap_or(f64::INFINITY), least.unwrap_or(0.0));
    let t = cased(ctx, text);
    let (min_cap, top) = (max(ctx.style.metrics().min_cap_px, least), max_cap.floor());
    if top < min_cap || t.is_empty() || !(w > 2.0) {
        return Ok(None);
    }
    let try_fit = |s: &str| -> Result<Option<FitTextResult>, SohError> {
        let m = measure(ctx, s)?;
        // Widths go up with the cap height, so the largest that fits is found from the ratio and put right by a pixel.
        let across = max(m.adv, m.x1) - m.x0;
        let mut c = if across > 0.0 { min(top, (((w - 2.0) * ctx.font.cap_height) / across).floor() + 1.0) } else { top };
        while c >= min_cap && (across_at(ctx, &m, c) > w || down_at(ctx, &m, c) > h) {
            c -= 1.0;
        }
        Ok((c >= min_cap).then(|| FitTextResult { s: s.to_string(), cap: c, width: across_at(ctx, &m, c) }))
    };
    let full = try_fit(&t)?;
    if full.is_some() || whole == Some(true) {
        return Ok(full);
    }
    let short = t
        .split(is_js_whitespace)
        .filter(|x| !x.is_empty())
        .map(|x| if x.chars().count() > 4 { x.chars().enumerate().filter(|(i, c)| *i == 0 || !"AEIOUaeiou".contains(*c)).map(|e| e.1).collect() } else { x.to_string() })
        .collect::<Vec<String>>()
        .join(" ");
    if short != *t {
        let f = try_fit(&short)?;
        if f.is_some() {
            return Ok(f);
        }
    }
    // Cut: the longest start of it (whole characters) that fits at the smallest size, measured once along it.
    let chars: Vec<char> = short.chars().collect();
    let (k, track) = (min_cap / ctx.font.cap_height, ctx.style.metrics().tracking * ctx.font.units_per_em);
    let (mut x, mut x0, mut x1, mut n) = (0.0, 0.0, 0.0, 0);
    let mut buf = [0u8; 4];
    for (i, c) in chars.iter().enumerate() {
        let l = layout_text(&ctx.font, c.encode_utf8(&mut buf), ctx.font.units_per_em, None)?;
        for g in &l.glyphs {
            if let Some(e) = extent_of(ctx, g.g as u32)? {
                x0 = min(x0, x + e[0]);
                x1 = max(x1, x + e[1]);
            }
        }
        if ((max(x + l.width, x1) - x0) * k).ceil() + 2.0 > w {
            break;
        }
        x += l.width + track;
        n = i + 1;
    }
    while n >= chars.len().min(3) {
        let s: String = chars[..n].iter().collect();
        let s = s.trim_end_matches(is_js_whitespace);
        if s.is_empty() {
            return Ok(None);
        }
        let f = try_fit(s)?;
        if f.is_some() {
            return Ok(f);
        }
        n -= 1;
    }
    Ok(None)
}

/// The cap height lettering in `b` may reach: `max_cap` (default the box's height less 2), at most the height less 2.
pub fn cap_limit(ctx: &ScreenCtx, b: &BoxArea, max_cap: Option<f64>) -> f64 {
    min(max(max_cap.unwrap_or(b.h - 2.0), ctx.style.metrics().min_cap_px), b.h - 2.0)
}

/// Lettering: `text` fitted to `b` (fit_text) at no more than `max_cap` (default: the box's height less 2), drawn in
/// `color`, aligned in it and centered down it, or with its baseline at `baseline`; its ink, accents and tails and
/// letters that reach past their advance among it, is kept inside `b`. Recorded in ctx.trace against `container`, the
/// shape it must stay inside: the filled shape it sits on, or for lettering on the background the whole space it was
/// given (rect_shape(ctx, space, None)). Refuses when nothing fits, unless `optional`, when it draws nothing and gives
/// None rather than go under the readable size or shorten it; otherwise gives the ink's left and right edges. `whole`
/// never abbreviates. Text with a character the font has no glyph for is refused, naming it, even where it would have
/// been abbreviated away.
pub fn draw_text(ctx: &mut ScreenCtx, text: &str, b: &BoxArea, o: &DrawTextO) -> Result<Option<DrawTextResult>, SohError> {
    require_glyphs(&ctx.font, &cased(ctx, text))?;
    let optional = o.optional == Some(true);
    let least = if optional { readable(ctx) } else { 0.0 };
    let Some(fit) = fit_text(ctx, text, b.w, cap_limit(ctx, b, o.max_cap), Some(o.whole == Some(true) || optional), Some(b.h), Some(least))? else {
        if optional {
            return Ok(None);
        }
        let n = to_js_string;
        return Err(SohError::new(format!(
            "the {} style: {} can't fit a {}x{} pixel space even at {} pixels high, abbreviated; use a bigger screen or shorter labels",
            ctx.style.name(), excerpt(text), n(b.w), n(b.h), n(ctx.style.metrics().min_cap_px)
        )));
    };
    let mask = text_masks(&fit.s, &ctx.font, &TextMasksO {
        cap_px: fit.cap, pad: 1.0, tracking: Some(ctx.style.metrics().tracking), weight: None, outline_px: None, outline: None, antialias: None, max_width_px: None, max_height_px: None,
    })?;
    let (m, k) = (measure(ctx, &fit.s)?, fit.cap / ctx.font.cap_height);
    // From the text's start, its ink and advance run from -before to tw.
    let before = if m.x0 < 0.0 { (-m.x0 * k).ceil() } else { 0.0 };
    let tw = (max(m.adv, m.x1) * k).ceil();
    let (lo, hi) = (b.x + 1.0 + before, b.x + b.w - 1.0 - tw);
    let left = match o.align.unwrap_or(TextAlign::Left) {
        TextAlign::Left => lo,
        TextAlign::Right => max(lo, hi),
        TextAlign::Centre => max(lo, min(hi, b.x + ((b.w - tw - before) / 2.0).floor() + before)),
    };
    let (above, below) = past_at(ctx, &m, fit.cap);
    let mut baseline = o.baseline.unwrap_or_else(|| b.y + round((b.h + fit.cap) / 2.0));
    if above + below > 0.0 {
        baseline = max(b.y + 1.0 + above + fit.cap, min(baseline, b.y + b.h - 1.0 - below));
    }
    let (ox, oy) = (left - 1.0 - mask.left, round(baseline - mask.baseline));
    paint_coverage(&mut ctx.img, &mask.fill, ox, oy, &o.color)?;
    if let Some(trace) = ctx.trace.as_mut() {
        let c = &o.container;
        trace.push(TextTrace { text: text.to_string(), drawn: fit.s, cap: fit.cap, role: o.role, ink: mask.fill, ink_x: ox, ink_y: oy, shape: c.cov.clone(), shape_x: c.x, shape_y: c.y });
    }
    Ok(Some(DrawTextResult { left: left - before, right: left + tw }))
}

/// The outline font a style or a caller names.
pub fn font_for(f: &FontChoice) -> Result<Arc<OutlineFont>, SohError> {
    load_font(f)
}
