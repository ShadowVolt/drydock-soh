// SPDX-License-Identifier: MIT
//! The LCARS screen style: elbows, a sidebar of numbered blocks, pill buttons lettered black at their right, bars with
//! rounded caps, in orange, peach, lilac and blue on black, lettered in the bundled LCARS-style font (Antonio). Also the
//! LCARS colors and lcars_label. Original drawings in the style: no studio artwork, font or logo is copied.

use crate::format::errors::SohError;
use crate::format::header::IMAGE_WRITE_LIMIT_PX;
use crate::js::jsnum::{js_max as max, js_min as min, js_round as round, to_js_string};
use crate::js::jsstr::to_upper_case;
use crate::js::map::JsMap;
use crate::planned::Makers;
use crate::texture::font::{fill_paths, load_font, FontChoice, OutlineCmd};
use crate::texture::generators::{paint_coverage, size_ok, text_masks, Generated, TextMasksO};
use crate::texture::image::{Image, Rgba};
use crate::texture::screens::draw::{
    accent, body_cap, box_, digits, draw_text, fill_shape, fit_text, mix, own_text, pick, rand_digits, readable, rect_shape, rounds_corner, text_width_at, BarEnds, BarEndsDir, BarEndsOuter,
    BoxArea, ButtonOpts, Corner, DrawTextO, Filler, FrameSpec, ReadoutOpts, ScreenCtx, ScreenMetrics, ScreenPalette, ScreenStyle, TextAlign, TextTraceRole,
};
use crate::texture::screens::shapes::{elbow, round_rect};
use std::sync::{Arc, OnceLock};

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// The colors of the LCARS style, red, green and blue.
pub mod lcars_colors {
    pub const ORANGE: [f64; 3] = [255.0, 153.0, 0.0];
    pub const PEACH: [f64; 3] = [255.0, 204.0, 153.0];
    pub const LILAC: [f64; 3] = [204.0, 153.0, 204.0];
    pub const BLUE: [f64; 3] = [153.0, 153.0, 255.0];
    pub const TAN: [f64; 3] = [255.0, 170.0, 120.0];
    pub const VIOLET: [f64; 3] = [153.0, 119.0, 204.0];
    pub const RED: [f64; 3] = [204.0, 102.0, 102.0];
    pub const BLACK: [f64; 3] = [0.0, 0.0, 0.0];
}

const fn of(c: [f64; 3]) -> Rgba {
    Rgba { rgb: c, a: None }
}

const BLACK: Rgba = of(lcars_colors::BLACK);

fn pal(accents: &[[f64; 3]], text: [f64; 3]) -> ScreenPalette {
    ScreenPalette { background: BLACK, accents: accents.iter().map(|c| of(*c)).collect(), text: of(text), ink: BLACK, dim: mix(&of(accents[0]), &BLACK, 0.72) }
}

struct Lcars {
    /// 'classic' (orange, peach, lilac, blue), 'blue' and 'red'.
    palettes: JsMap<String, ScreenPalette>,
    red: ScreenPalette,
    yellow: ScreenPalette,
}

const METRICS: ScreenMetrics = ScreenMetrics { side: 7.0, bar: 2.0, gap: 0.5, button: 3.4, min_cap_px: 7.0, tracking: 0.03, upper: true, cut: 1.0 };

/// The style; its `ScreenStyle` is this file's.
pub fn lcars_style() -> Arc<dyn ScreenStyle> {
    static STYLE: OnceLock<Arc<Lcars>> = OnceLock::new();
    STYLE.get_or_init(|| Arc::new({
        use lcars_colors::*;
        let blue = [[153.0, 153.0, 255.0], [204.0, 221.0, 255.0], [102.0, 136.0, 204.0], [119.0, 170.0, 255.0], [170.0, 187.0, 238.0], [85.0, 102.0, 187.0]];
        let red = [[204.0, 102.0, 102.0], [255.0, 170.0, 136.0], [221.0, 136.0, 136.0], [255.0, 119.0, 85.0], [238.0, 187.0, 170.0], [170.0, 68.0, 68.0]];
        Lcars {
            palettes: [
                ("classic".to_string(), pal(&[ORANGE, PEACH, LILAC, BLUE, TAN, VIOLET], ORANGE)),
                ("blue".to_string(), pal(&blue, [170.0, 187.0, 255.0])),
                ("red".to_string(), pal(&red, [255.0, 136.0, 102.0])),
            ]
            .into_iter()
            .collect(),
            red: pal(&[[221.0, 51.0, 51.0], [255.0, 102.0, 85.0], [170.0, 34.0, 34.0], [255.0, 153.0, 136.0]], [255.0, 85.0, 68.0]),
            yellow: pal(&[[255.0, 204.0, 51.0], [255.0, 170.0, 0.0], [221.0, 170.0, 34.0], [255.0, 221.0, 136.0]], [255.0, 204.0, 51.0]),
        }
    })).clone()
}

/// A bar with rounded caps where asked: running the way `dir` says, else along its longer side.
fn bar(ctx: &mut ScreenCtx, b: &BoxArea, color: &Rgba, ends: &BarEnds) -> Result<(), SohError> {
    if b.w <= 0.0 || b.h <= 0.0 {
        return Ok(());
    }
    let (start, end) = (ends.start == Some(true), ends.end == Some(true));
    if !start && !end {
        ctx.img.rect(b.x, b.y, b.w, b.h, color);
        return Ok(());
    }
    let (s, e) = (f64::from(u8::from(start)), f64::from(u8::from(end)));
    let hz = ends.dir.map_or(b.w >= b.h, |d| d == BarEndsDir::H);
    let radii = if let Some(outer) = ends.outer {
        // Rounded by its whole thickness at the outer side alone, as the frame's end caps are.
        let r = min(b.w, b.h);
        if outer == BarEndsOuter::Top { [s * r, e * r, 0.0, 0.0] } else { [0.0, 0.0, e * r, s * r] }
    } else {
        let r = if hz { min(b.h / 2.0, b.w) } else { min(b.w / 2.0, b.h) };
        if hz { [s * r, e * r, e * r, s * r] } else { [s * r, s * r, e * r, e * r] }
    };
    fill_shape(ctx, &round_rect(b.x, b.y, b.w, b.h, &radii), b, color)?;
    for (k, r) in [Corner::Tl, Corner::Tr, Corner::Br, Corner::Bl].into_iter().zip(radii) {
        if r > 0.0 {
            rounds_corner(ctx, b, k, r);
        }
    }
    Ok(())
}

/// A bar capped where the frame's edge starts or ends, at the outer side.
fn cap(start: bool, end: bool, outer: BarEndsOuter) -> BarEnds {
    BarEnds { start: Some(start), end: Some(end), dir: Some(BarEndsDir::H), outer: Some(outer) }
}

/// A number for a block `w` pixels wide, as many digits as fit it: 41-2075, 41-207, 412, 41. Empty when none do.
fn block_number(ctx: &mut ScreenCtx, w: f64, cap: f64) -> Result<String, SohError> {
    let all = format!("{}-{}", digits(ctx, 2.0), digits(ctx, 4.0));
    for t in [all.clone(), all[..6].to_string(), format!("{}{}", &all[..2], &all[3..4]), all[..2].to_string()] {
        let own = own_text(&ctx.font, &t)?;
        if text_width_at(ctx, &own, cap)? <= w {
            return Ok(own);
        }
    }
    Ok(String::new())
}

fn pill(b: &BoxArea) -> bool {
    b.w >= b.h * 1.6
}

// Filler: generic starship-engineering words and codes, original to this project.
const SYSTEMS: &[&str] = &[
    "POWER GRID", "PLASMA FLOW", "COOLANT", "HEAT SINK", "GALLEY", "LIFE SUPPORT", "GRAVITY", "OPTICAL DATA", "THRUSTERS", "UPLINK", "POWER TAP", "SENSOR NET", "COMM ARRAY", "HULL TEMP", "FIELD COILS",
    "RELAY", "HEADING", "TRIM", "VENT", "LOCKOUT", "DIAGNOSTIC", "AUX POWER", "BATTERY", "INTERLOCK", "MANIFOLD", "REGULATOR", "EMITTER", "CONDUIT", "INJECTOR", "TELEMETRY", "CARGO", "AIRLOCK", "HATCH",
    "SCRUBBER", "NAV BEACON", "WINCH", "SHIELD GRID", "SYNC", "FLUX", "MATRIX", "TARGETING", "ATMOSPHERE", "LOGS", "ROUTING",
];
const TASKS: &[&str] = &["ANALYSIS", "STATUS", "CONTROL", "MONITOR", "ROUTING", "LOG", "SCHEMATIC", "DIAGNOSTIC", "SUMMARY", "OVERRIDE"];
const STATES: &[&str] = &["NOMINAL", "STANDBY", "ONLINE", "OFFLINE", "ACTIVE", "LOCKED", "READY", "CYCLING", "HOLD", "SEALED"];

fn section_code(r: &mut dyn FnMut() -> f64) -> String {
    format!("{}-{}", rand_digits(r, 2.0), pick(&["A", "B", "C", "D", "E", "F"], r))
}

/// A whole number from 0 to `n` less 1.
fn whole_to(r: &mut dyn FnMut() -> f64, n: f64) -> f64 {
    (r() * n).floor()
}

impl ScreenStyle for Lcars {
    fn name(&self) -> &'static str {
        "lcars"
    }

    fn description(&self) -> &'static str {
        "Elbows, a sidebar of numbered blocks, pill buttons and capped bars in orange, peach, lilac and blue on black."
    }

    fn font(&self) -> FontChoice {
        FontChoice::Lcars
    }

    fn palette(&self) -> &'static str {
        "classic"
    }

    fn palettes(&self) -> &JsMap<String, ScreenPalette> {
        &self.palettes
    }

    fn alert_red(&self) -> &ScreenPalette {
        &self.red
    }

    fn alert_yellow(&self) -> &ScreenPalette {
        &self.yellow
    }

    fn metrics(&self) -> &ScreenMetrics {
        &METRICS
    }

    fn filler(&self, what: Filler, r: &mut dyn FnMut() -> f64) -> String {
        let n = to_js_string;
        let k = r();
        match what {
            Filler::Title => {
                if k < 0.25 {
                    format!("DECK {} \u{b7} {}", n(1.0 + whole_to(r, 12.0)), pick(&["AFT", "FORE", "PORT", "STARBOARD", "DORSAL", "VENTRAL"], r))
                } else if k < 0.65 {
                    format!("{} {}", pick(SYSTEMS, r), pick(TASKS, r))
                } else if k < 0.8 {
                    format!("SECTION {}", section_code(r))
                } else {
                    pick(&["SENSOR ANALYSIS", "POWER DISTRIBUTION", "SYSTEMS STATUS", "ENGINEERING", "OPERATIONS", "ENVIRONMENT"], r).to_string()
                }
            }
            Filler::Label => {
                if k < 0.5 {
                    pick(SYSTEMS, r).to_string()
                } else if k < 0.65 {
                    format!("SEC {}", n(1.0 + whole_to(r, 40.0)))
                } else if k < 0.8 {
                    section_code(r)
                } else {
                    format!("{} {}", pick(SYSTEMS, r).split(' ').next().unwrap_or(""), n(1.0 + whole_to(r, 9.0)))
                }
            }
            Filler::Value => {
                if k < 0.18 {
                    pick(STATES, r).to_string()
                } else if k < 0.4 {
                    format!("{} {}", rand_digits(r, 2.0), rand_digits(r, 3.0))
                } else if k < 0.55 {
                    let d = 2.0 + whole_to(r, 4.0);
                    rand_digits(r, d)
                } else if k < 0.7 {
                    format!("{}-{}", rand_digits(r, 3.0), rand_digits(r, 2.0))
                } else if k < 0.85 {
                    format!("{}.{}", n(whole_to(r, 10.0)), rand_digits(r, 2.0))
                } else {
                    format!("{}{}-{}", rand_digits(r, 1.0), pick(&["A", "B", "C", "K"], r), rand_digits(r, 4.0))
                }
            }
        }
    }

    /// The LCARS frame: top and bottom elbows joined by a sidebar of numbered blocks, segmented bars ending in caps
    /// rounded at their outer corners, the title in black between the bars, or on a line of its own under them when it
    /// is too long to be read there.
    fn frame(&self, ctx: &mut ScreenCtx, b: &BoxArea, spec: &FrameSpec) -> Result<BoxArea, SohError> {
        let u = ctx.u;
        let gap = max(2.0, round(u * 0.5));
        let bar_h = max(4.0, round(min(2.0 * u, b.h * 0.17)));
        let (side, top, bottom) = (spec.side != Some(false), spec.top != Some(false), spec.bottom != Some(false));
        let title = spec.title.as_deref().unwrap_or("");
        let title_optional = spec.title_optional == Some(true);
        let side_w = if side { round(min(b.w * 0.22, max(3.4 * u, min(7.0 * u, b.w * 0.15)))) } else { 0.0 };
        let inner_r = round(bar_h * 0.9);
        let mut top_h = if top { round(max(bar_h + inner_r + 0.8 * u, b.h * 0.2)) } else { 0.0 };
        let mut bot_h = if bottom { round(max(bar_h + inner_r + 0.8 * u, b.h * 0.2)) } else { 0.0 };
        if top_h + bot_h + 2.0 * gap > b.h {
            let k = (b.h - 2.0 * gap) / (top_h + bot_h);
            top_h = (top_h * k).floor();
            bot_h = (bot_h * k).floor();
        }
        // No room for a block between the elbows: their legs run on to meet, a gap apart.
        let between = b.h - top_h - bot_h - (if top { gap } else { 0.0 }) - (if bottom { gap } else { 0.0 });
        if side && between < 1.5 * u {
            let more = max(0.0, between + gap);
            if top {
                top_h += if bottom { (more / 2.0).ceil() } else { more };
            }
            if bottom {
                bot_h += if top { (more / 2.0).floor() } else { more };
            }
        }
        let outer_r = round(min(min(side_w * 0.9, bar_h * 2.4), max(top_h, bot_h)));
        // Against another pane the side runs straight on into that one's, and the caps are square.
        let joins = spec.joins.unwrap_or_default();
        let (jt, jb) = (joins.top == Some(true), joins.bottom == Some(true));
        let cap_w = round(max(bar_h * 1.1, min(1.8 * u, b.w * 0.1)));
        let small = max(readable(ctx), round(body_cap(ctx) * 0.85));
        let r = b.x + b.w;
        let ink = ctx.pal.ink;
        let numbered = |container| DrawTextO { color: ink, align: Some(TextAlign::Right), max_cap: Some(small), optional: Some(true), ..DrawTextO::on(container) };
        let mut head_h = 0.0;
        // Top: the elbow (or a capped bar), segments, the title on black, an end cap.
        if top {
            let least = if side { side_w + inner_r + round(u) } else { round(max(bar_h, b.w * 0.12)) };
            let (end, tcap) = (r - cap_w - gap, (bar_h * 0.76).floor());
            let mut tw = 0.0;
            if !title.is_empty() {
                let room = end - (b.x + least + gap);
                match fit_text(ctx, title, room, tcap, Some(true), Some(bar_h + 1.0), Some(small))? {
                    Some(f) => tw = f.width,
                    None => head_h = round(body_cap(ctx) * 2.1),
                }
            }
            let spare = end - (b.x + least + gap) - (if tw != 0.0 { tw + gap } else { 0.0 });
            let ew = least + round(max(0.0, min(spare, b.w * 0.38 - least)));
            let first = accent(ctx, 0);
            let mut elbow_shape = None;
            if side {
                let cmds = elbow(b.x, b.y, ew, top_h, side_w, bar_h, if jt { 0.0 } else { outer_r }, inner_r, Some(false), None);
                elbow_shape = Some(fill_shape(ctx, &cmds, &box_(b.x, b.y, ew, top_h), &first)?);
            } else {
                bar(ctx, &box_(b.x, b.y, ew, bar_h), &first, &cap(true, false, BarEndsOuter::Top))?;
            }
            if side && !jt {
                rounds_corner(ctx, b, Corner::Tl, outer_r);
            }
            bar(ctx, &box_(r - cap_w, b.y, cap_w, bar_h), &first, &cap(false, !jt, BarEndsOuter::Top))?;
            if !jt {
                rounds_corner(ctx, b, Corner::Tr, min(cap_w, bar_h));
            }
            let mut seg_end = end;
            if tw != 0.0 {
                let tb = box_(end - tw, b.y, tw, bar_h);
                let o = DrawTextO { color: ctx.pal.text, align: Some(TextAlign::Right), max_cap: Some(tcap), ..DrawTextO::on(rect_shape(ctx, &tb, None)) };
                draw_text(ctx, title, &tb, &o)?;
                seg_end = end - tw - gap;
            }
            let mut x = b.x + ew + gap;
            let segs = [accent(ctx, 2), accent(ctx, 1)];
            let room = seg_end - x;
            if room >= 5.0 * u {
                for (i, c) in segs.iter().enumerate() {
                    let w = if i == segs.len() - 1 { seg_end - x } else { round((room - gap) * 0.55) };
                    if w > 3.0 {
                        bar(ctx, &box_(x, b.y, w, bar_h), c, &BarEnds::default())?;
                    }
                    x += w + gap;
                }
            } else if room > 1.2 * u {
                bar(ctx, &box_(x, b.y, room, bar_h), &segs[0], &BarEnds::default())?;
            }
            if let Some(shape) = elbow_shape {
                if top_h - bar_h > small + 4.0 {
                    let nb = box_(b.x + 2.0, b.y + top_h - round(u * 0.5) - small - 3.0, side_w - round(u * 0.5) - 2.0, small + 3.0);
                    let t = block_number(ctx, nb.w, small)?;
                    if !t.is_empty() {
                        draw_text(ctx, &t, &nb, &numbered(shape))?;
                    }
                }
            }
        }
        // Bottom: the elbow turned up, segments, an end cap.
        if bottom {
            let least = if side { side_w + inner_r + round(u) } else { round(max(bar_h, b.w * 0.1)) };
            let ew = max(least, round(b.w * 0.28));
            let (y, by) = (b.y + b.h - bot_h, b.y + b.h - bar_h);
            let color = accent(ctx, 2);
            if side {
                let cmds = elbow(b.x, y, ew, bot_h, side_w, bar_h, if jb { 0.0 } else { outer_r }, inner_r, Some(true), None);
                fill_shape(ctx, &cmds, &box_(b.x, y, ew, bot_h), &color)?;
                if !jb {
                    rounds_corner(ctx, b, Corner::Bl, outer_r);
                }
            } else {
                bar(ctx, &box_(b.x, by, ew, bar_h), &color, &cap(true, false, BarEndsOuter::Bottom))?;
            }
            let mut x = b.x + ew + gap;
            let avail = r - cap_w - x;
            for (f, c) in [(0.3, 3), (0.5, 0), (0.2, 1)] {
                let w = round(avail * f) - gap;
                if w > 3.0 {
                    let c = accent(ctx, c);
                    bar(ctx, &box_(x, by, w, bar_h), &c, &BarEnds::default())?;
                }
                x += w + gap;
            }
            let color = accent(ctx, 3);
            bar(ctx, &box_(r - cap_w, by, cap_w, bar_h), &color, &cap(false, !jb, BarEndsOuter::Bottom))?;
            if !jb {
                rounds_corner(ctx, b, Corner::Br, min(cap_w, bar_h));
            }
        }
        // The sidebar between the elbows: blocks numbered at their bottom right, black on color.
        if side && between >= 1.5 * u {
            let (y0, y1) = (b.y + (if top { top_h + gap } else { 0.0 }), b.y + b.h - (if bottom { bot_h + gap } else { 0.0 }));
            let mid_h = y1 - y0;
            let n = max(1.0, min(6.0, round(mid_h / (4.5 * u))));
            let bh = (mid_h - gap * (n - 1.0)) / n;
            let (n, colors) = (n as usize, ctx.pal.accents.len());
            let mut last = top.then_some(0);
            for i in 0..n {
                let blk = box_(b.x, y0 + i as f64 * (bh + gap), side_w, bh);
                // Never two of a color together, the elbows' among them.
                let mut k = ((ctx.rand)() * colors as f64).floor() as usize;
                let mut t = 0;
                while t < colors && (Some(k) == last || (bottom && i == n - 1 && k == 2 % colors)) {
                    k = (k + 1) % colors;
                    t += 1;
                }
                last = Some(k);
                let color = accent(ctx, k as u32);
                let s = rect_shape(ctx, &blk, Some(&color));
                let nb = box_(blk.x + 2.0, blk.y + blk.h - round(u * 0.4) - small - 3.0, blk.w - round(u * 0.5) - 2.0, small + 3.0);
                let t = block_number(ctx, nb.w, small)?;
                if !t.is_empty() && blk.h > small + u {
                    draw_text(ctx, &t, &nb, &numbered(s))?;
                }
            }
        }
        let (x0, x1) = (b.x + (if side { side_w + round(u * 1.7) } else { u }), r - round(u * 0.8));
        let mut y0 = b.y + (if top { bar_h + round(u * 1.4) } else { u });
        let y1 = b.y + b.h - (if bottom { bar_h + round(u * 1.4) } else { u });
        if head_h != 0.0 && !title.is_empty() {
            // On its own line it leaves the pane most of its space, or, if it needn't be there, isn't.
            let hb = box_(x0, y0, x1 - x0, min(head_h, y1 - y0 - 1.0));
            if (!title_optional || hb.h * 2.0 <= y1 - y0) && hb.w > 0.0 {
                let o = DrawTextO { color: ctx.pal.text, align: Some(TextAlign::Right), max_cap: Some(round(head_h * 0.72)), optional: spec.title_optional, ..DrawTextO::on(rect_shape(ctx, &hb, None)) };
                if draw_text(ctx, title, &hb, &o)?.is_some() {
                    y0 = min(y0 + hb.h + round(u * 0.3), y1 - 1.0);
                }
            }
        }
        if x1 - x0 < 1.0 || y1 - y0 < 1.0 {
            return Err(SohError::new(format!("a {}x{} pixel pane is too small for an LCARS frame", to_js_string(b.w), to_js_string(b.h))));
        }
        Ok(box_(x0, y0, x1 - x0, y1 - y0))
    }

    fn bar(&self, ctx: &mut ScreenCtx, b: &BoxArea, color: &Rgba, ends: Option<&BarEnds>) -> Result<(), SohError> {
        bar(ctx, b, color, ends.unwrap_or(&BarEnds::default()))
    }

    /// A corner elbow filling the box, its arms a third of the box (at most the frame's sidebar and bar).
    fn corner(&self, ctx: &mut ScreenCtx, b: &BoxArea, which: Corner, color: &Rgba) -> Result<(), SohError> {
        let bar_h = max(4.0, round(ctx.u * 2.0));
        let (side_w, bh) = (round(min(b.w * 0.4, 5.0 * ctx.u)), round(min(b.h * 0.4, bar_h)));
        let outer_r = min(side_w, b.h) * 0.75;
        fill_shape(ctx, &elbow(b.x, b.y, b.w, b.h, side_w, bh, outer_r, bh * 1.2, Some(!which.top()), Some(!which.left())), b, color)?;
        rounds_corner(ctx, b, which, outer_r);
        Ok(())
    }

    fn button_text(&self, _: &ScreenCtx, b: &BoxArea, o: &ButtonOpts) -> (BoxArea, f64) {
        if o.key == Some(true) {
            // The same each side, clear of the pill's ends.
            let i = round(if pill(b) { b.h * 0.27 } else { min(b.w, b.h) * 0.11 });
            return (box_(b.x + i, b.y + 1.0, b.w - 2.0 * i, b.h - 2.0), round(b.h * 0.66));
        }
        if pill(b) {
            let (l, r) = (round(b.h * 0.2), round(b.h * 0.34));
            return (box_(b.x + l, b.y + 1.0, b.w - l - r, b.h - 2.0), round(b.h * 0.42));
        }
        let r = min(b.w, b.h) * 0.22;
        (box_(b.x + r * 0.5, b.y + r * 0.3, b.w - r, b.h - r * 0.6), round(b.h * 0.4))
    }

    /// A pill lettered black at its right, low; a key, or a squarer button (a rounded rectangle), in its middle.
    fn button(&self, ctx: &mut ScreenCtx, b: &BoxArea, text: &str, color: &Rgba, max_cap: Option<f64>, o: &ButtonOpts) -> Result<(), SohError> {
        let r = if pill(b) { b.h / 2.0 } else { min(b.w, b.h) * 0.22 };
        let s = fill_shape(ctx, &round_rect(b.x, b.y, b.w, b.h, &[r, r, r, r]), b, color)?;
        let (space, most) = self.button_text(ctx, b, o);
        let mut to = DrawTextO { color: ctx.pal.ink, align: Some(TextAlign::Centre), max_cap: Some(min(most, max_cap.unwrap_or(f64::INFINITY))), ..DrawTextO::on(s) };
        if pill(b) && o.key != Some(true) {
            to.align = Some(TextAlign::Right);
            to.baseline = Some(b.y + b.h - round(b.h * 0.22));
        }
        draw_text(ctx, text, &space, &to).map(drop)
    }

    fn readout(&self, ctx: &mut ScreenCtx, b: &BoxArea, label: &str, value: &str, color: &Rgba, o: &ReadoutOpts) -> Result<bool, SohError> {
        let cap = max(METRICS.min_cap_px, min(o.max_cap.unwrap_or_else(|| round(b.h * 0.5)), b.h - 2.0));
        let space = rect_shape(ctx, b, None);
        let (optional, stacked) = (o.optional == Some(true), o.stacked == Some(true));
        let whole = optional.then_some(true);
        let (least, vleast) = (o.min_cap.unwrap_or(0.0), o.min_value.unwrap_or(0.0));
        let fits = |ctx: &ScreenCtx, t: &str, w: &BoxArea, c: f64, least: f64| Ok::<bool, SohError>(fit_text(ctx, t, w.w, min(c, w.h - 2.0), Some(true), Some(w.h), Some(least))?.is_some());
        let valued = |color, align, space| DrawTextO { color, align: Some(align), max_cap: Some(cap), whole, role: Some(TextTraceRole::ReadoutValue), ..DrawTextO::on(space) };
        if label.is_empty() {
            if optional && !fits(ctx, value, b, cap, vleast)? {
                return Ok(false);
            }
            draw_text(ctx, value, b, &valued(*color, TextAlign::Left, space))?;
            return Ok(true);
        }
        let (lb, vb, mut lcap) = (*b, *b, cap);
        let (lb, vb) = if stacked {
            lcap = max(readable(ctx), round(cap * 0.9));
            let (lh, vh) = (round(lcap * 1.5), round(cap * 1.5));
            let y = lb.y + max(0.0, ((lb.h - lh - vh) / 2.0).floor());
            (box_(b.x, y, b.w, lh), box_(b.x, y + lh, b.w, min(vh, vb.y + vb.h - y - lh)))
        } else {
            let vw = min(round(b.w * 0.48), text_width_at(ctx, value, cap)? + 2.0);
            (box_(b.x, b.y, b.w - vw - round(ctx.u), b.h), box_(b.x + b.w - vw, b.y, vw, b.h))
        };
        if optional && (!fits(ctx, label, &lb, lcap, least)? || !fits(ctx, value, &vb, cap, vleast)?) {
            return Ok(false);
        }
        let role = optional.then_some(TextTraceRole::ReadoutLabel);
        draw_text(ctx, label, &lb, &DrawTextO { color: *color, align: Some(TextAlign::Left), max_cap: Some(lcap), whole, role, ..DrawTextO::on(space.clone()) })?;
        // A value beside a label in the palette's own text color takes the second accent.
        let vcolor = if !ctx.own_accents && ctx.pal.text == *color { ctx.pal.accents.get(1).copied().unwrap_or(*color) } else { ctx.pal.text };
        draw_text(ctx, value, &vb, &valued(vcolor, if stacked { TextAlign::Left } else { TextAlign::Right }, space))?;
        Ok(true)
    }
}

// ------------------------------------------------------------------ lcars_label

#[derive(Clone, Default)]
pub struct LcarsLabelOpts {
    pub color: Option<Rgba>,
    pub font: Option<FontChoice>,
    pub height_px: Option<f64>,
    pub height_ft: Option<f64>,
    pub width_px: Option<f64>,
}

/// An LCARS label: a bar with a rounded left cap in `color`, a gap, `text` in the same color in the LCARS font, another gap and a rounded right cap, on black. Not tiling; tile_ft is the image's width in feet at `height_ft`.
pub fn lcars_label(text: &str, opts: &LcarsLabelOpts) -> Result<Generated, SohError> {
    if text.is_empty() {
        return Err(SohError::new("lcarsLabel: the text is a non-empty string"));
    }
    let (color, h, height_ft) = (opts.color.unwrap_or(of(lcars_colors::ORANGE)), opts.height_px.unwrap_or(48.0), opts.height_ft.unwrap_or(1.0));
    size_ok(h, "lcarsLabel: heightPx", Some(12.0))?;
    if !(height_ft.is_finite() && height_ft > 0.0) {
        return Err(SohError::new("lcarsLabel: heightFt is a number above 0"));
    }
    let f = load_font(match &opts.font {
        None | Some(FontChoice::Pixel) => &FontChoice::Lcars,
        Some(f) => f,
    })?;
    let cap = round(h * 0.62);
    let text = to_upper_case(text);
    let masks = |pad: f64| text_masks(&text, &f, &TextMasksO { cap_px: cap, pad, tracking: Some(0.04), weight: None, outline_px: None, outline: None, antialias: None, max_width_px: None, max_height_px: None });
    let m = masks(0.0)?;
    let (gap, cap_w) = (round(h * 0.22), round(h * 0.9));
    let w = opts.width_px.unwrap_or_else(|| min(f64::from(IMAGE_WRITE_LIMIT_PX), (cap_w + gap + m.advance + gap + cap_w * 0.6).ceil()));
    size_ok(w, "lcarsLabel: widthPx", Some(16.0))?;
    let mut img = Image::new(w, h, None)?;
    img.fill(&BLACK);
    let tx = w - round(cap_w * 0.6) - gap - m.advance.ceil();
    let paint = |img: &mut Image, cmds: Vec<OutlineCmd>| paint_coverage(img, &fill_paths(&cmds, w, h)?, 0.0, 0.0, &color);
    paint(&mut img, round_rect(0.0, 0.0, max(cap_w, tx - gap), h, &[h / 2.0, 0.0, 0.0, h / 2.0]))?;
    let t = masks(1.0)?;
    paint_coverage(&mut img, &t.fill, round(tx - 1.0) - t.left, round(round(h / 2.0 + cap / 2.0) - t.baseline), &color)?;
    paint(&mut img, round_rect(w - round(cap_w * 0.6), 0.0, round(cap_w * 0.6), h, &[0.0, h / 2.0, h / 2.0, 0.0]))?;
    Ok(Generated { image: img, tile_ft: (height_ft * w) / h })
}
