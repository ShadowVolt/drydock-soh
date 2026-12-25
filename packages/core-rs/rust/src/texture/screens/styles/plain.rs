// SPDX-License-Identifier: MIT
//! The plain screen style: a deliberately different second look that proves the layouts assume nothing of LCARS. Angular
//! and duotone: thin chamfered outlines, square buttons (some lit, most outlined), a title tab, tick rules and status
//! squares, in one color and its dim shade on near-black, lettered in the bundled sans (Inter).

use crate::format::errors::SohError;
use crate::js::jsnum::{js_max as max, js_min as min, js_round as round, to_js_string};
use crate::js::map::JsMap;
use crate::planned::Makers;
use crate::texture::font::FontChoice;
use crate::texture::image::Rgba;
use crate::texture::screens::draw::{
    body_cap, box_, draw_text, fill_shape, fit_text, mix, pick, rand_digits, readable, rect_shape, rgb, text_width_at, BarEnds, BarEndsDir, BoxArea, ButtonOpts, Corner, DrawTextO, Filler, FrameSpec,
    ReadoutOpts, ScreenCtx, ScreenMetrics, ScreenPalette, ScreenStyle, Shape, TextAlign, TextTraceRole,
};
use crate::texture::screens::shapes::chamfer_rect;
use std::sync::{Arc, OnceLock};

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

fn pal(bg: Rgba, line: Rgba, text: Rgba) -> ScreenPalette {
    ScreenPalette { background: bg, accents: vec![line], text, ink: bg, dim: mix(&line, &bg, 0.62) }
}

struct Plain {
    /// 'cyan' (the default), 'amber' and 'mono'.
    palettes: JsMap<String, ScreenPalette>,
    red: ScreenPalette,
    yellow: ScreenPalette,
}

const METRICS: ScreenMetrics = ScreenMetrics { side: 3.6, bar: 1.6, gap: 0.6, button: 3.0, min_cap_px: 6.0, tracking: 0.06, upper: true, cut: 1.0 };

/// The style; its `ScreenStyle` is this file's.
pub fn plain_style() -> Arc<dyn ScreenStyle> {
    static STYLE: OnceLock<Arc<Plain>> = OnceLock::new();
    STYLE.get_or_init(|| Arc::new(Plain {
        palettes: [
            ("cyan".to_string(), pal(rgb(8.0, 14.0, 20.0), rgb(96.0, 214.0, 236.0), rgb(214.0, 242.0, 248.0))),
            ("amber".to_string(), pal(rgb(16.0, 12.0, 8.0), rgb(255.0, 178.0, 64.0), rgb(255.0, 228.0, 186.0))),
            ("mono".to_string(), pal(rgb(12.0, 12.0, 14.0), rgb(214.0, 218.0, 224.0), rgb(244.0, 246.0, 248.0))),
        ]
        .into_iter()
        .collect(),
        red: pal(rgb(20.0, 6.0, 6.0), rgb(255.0, 76.0, 60.0), rgb(255.0, 206.0, 198.0)),
        yellow: pal(rgb(18.0, 14.0, 4.0), rgb(255.0, 212.0, 60.0), rgb(255.0, 240.0, 196.0)),
    })).clone()
}

fn line_w(ctx: &ScreenCtx) -> f64 {
    max(1.0, round(ctx.u * 0.18))
}

/// An outline of chamfered rectangle: the outer shape in `line`, the inside `lw` in filled with `fill`.
fn outline(ctx: &mut ScreenCtx, b: &BoxArea, cuts: [f64; 4], line: &Rgba, fill: &Rgba) -> Result<Shape, SohError> {
    let lw = line_w(ctx);
    fill_shape(ctx, &chamfer_rect(b.x, b.y, b.w, b.h, &cuts), b, line)?;
    let k = lw * 0.41; // a cut corner's inner line sits this much further in
    let inner = box_(b.x + lw, b.y + lw, b.w - 2.0 * lw, b.h - 2.0 * lw);
    fill_shape(ctx, &chamfer_rect(inner.x, inner.y, inner.w, inner.h, &cuts.map(|c| if c > 0.0 { max(0.0, c - k) } else { 0.0 })), &inner, fill)
}

/// How much of each chamfer is cut: 1, or 0 for the square corners of an own style.
fn cut_share(ctx: &ScreenCtx) -> f64 {
    ctx.style.metrics().cut
}

fn cut_of(ctx: &ScreenCtx, b: &BoxArea) -> f64 {
    round(min(b.h * 0.3, ctx.u * 1.2) * cut_share(ctx))
}

// Filler: neutral words for any control room, plant or vessel.
const WORDS: &[&str] = &[
    "INPUT", "OUTPUT", "CHANNEL", "NODE", "BUS", "LINK", "QUEUE", "FEED", "MOTOR", "VALVE", "PRESSURE", "FLOW", "LOAD", "TEMP", "VOLTAGE", "CURRENT", "UPTIME", "LATENCY", "SIGNAL", "MODE", "ZONE",
    "PORT", "FILTER", "CYCLE", "BUFFER", "RATE", "LEVEL", "TRACK", "FAN", "HEATER", "INTAKE", "EXHAUST", "TANK", "GATE", "METER", "SWITCH", "ROUTE", "SCHEDULE", "BACKUP", "GRID",
];
const TITLES: &[&str] = &["OVERVIEW", "NETWORK", "POWER BUS", "CONTROL", "MONITOR", "DIAGNOSTICS", "SCHEDULE", "ROUTING", "STATUS", "TELEMETRY", "LOG", "MAP", "DATA"];
const STATES: &[&str] = &["OK", "IDLE", "RUN", "FAULT", "HOLD", "AUTO", "MANUAL", "READY", "OFF"];

/// A whole number from 0 to `n` less 1.
fn whole(r: &mut dyn FnMut() -> f64, n: f64) -> f64 {
    (r() * n).floor()
}

impl ScreenStyle for Plain {
    fn name(&self) -> &'static str {
        "plain"
    }

    fn description(&self) -> &'static str {
        "Angular and duotone: thin chamfered outlines, square buttons, tick rules and a title tab, in one color on near-black."
    }

    fn font(&self) -> FontChoice {
        FontChoice::Sans
    }

    fn palette(&self) -> &'static str {
        "cyan"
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
        match what {
            Filler::Title => {
                let k = r();
                if k < 0.3 {
                    format!("ZONE {} / {}", n(1.0 + whole(r, 9.0)), pick(&["NORTH", "SOUTH", "EAST", "WEST", "UPPER", "LOWER"], r))
                } else if k < 0.65 {
                    format!("{} {}", pick(WORDS, r), pick(TITLES, r))
                } else if k < 0.85 {
                    pick(&["SYSTEM OVERVIEW", "PLANT STATUS", "LOAD BALANCE", "FLOW CONTROL", "ALARM SUMMARY", "TREND VIEW"], r).to_string()
                } else {
                    format!("{} STATION {}", pick(WORDS, r), n(1.0 + whole(r, 12.0)))
                }
            }
            Filler::Label => {
                let k = r();
                let w = pick(WORDS, r);
                if k < 0.45 {
                    w.to_string()
                } else if k < 0.7 {
                    format!("{w} {}", rand_digits(r, 2.0))
                } else if k < 0.85 {
                    format!("{w} {}", pick(&["A", "B", "C", "D", "E"], r))
                } else {
                    format!("{} {}", pick(&["CH", "LN", "BAY", "UNIT"], r), n(1.0 + whole(r, 24.0)))
                }
            }
            Filler::Value => {
                let k = r();
                if k < 0.2 {
                    pick(STATES, r).to_string()
                } else if k < 0.45 {
                    format!("{}.{}", n(whole(r, 100.0)), rand_digits(r, 1.0))
                } else if k < 0.6 {
                    format!("{}%", n(whole(r, 100.0)))
                } else if k < 0.8 {
                    let d = 2.0 + whole(r, 3.0);
                    rand_digits(r, d)
                } else {
                    format!("{}.{}", n(whole(r, 10.0)), rand_digits(r, 3.0))
                }
            }
        }
    }

    fn frame(&self, ctx: &mut ScreenCtx, b: &BoxArea, spec: &FrameSpec) -> Result<BoxArea, SohError> {
        let (u, lw, line, dim) = (ctx.u, line_w(ctx), ctx.pal.accents[0], ctx.pal.dim);
        let c = round(min(min(u * 1.6, b.w / 6.0), b.h / 6.0));
        let background = ctx.pal.background;
        let cc = c * cut_share(ctx);
        outline(ctx, b, [cc, 0.0, cc, 0.0], &line, &background)?;
        let (side, top, bottom) = (spec.side != Some(false), spec.top != Some(false), spec.bottom != Some(false));
        let title = spec.title.as_deref().unwrap_or("");
        let title_optional = spec.title_optional == Some(true);
        let body = body_cap(ctx);
        let pad = max(3.0, round(body * 0.5));
        let tab_h = min(round(body * 1.2) + 2.0 * pad, max(readable(ctx) + 6.0, round(b.h * 0.22)));
        // The title in a tab hanging from the top edge, lettered in the background color with room all round it; one too
        // long to be read there goes on a line of its own under the edge.
        let mut tabbed = false;
        if top {
            let (x0, lp, cut) = (b.x + c + round(u * 0.6), max(4.0, round(u * 0.8)), tab_h * 0.6);
            let mut rule_from = b.x + round(b.w * 0.7);
            if !title.is_empty() {
                // Its ink (a slash, an accent) keeps clear of the tab's edges by a fifth of its height or so.
                let most = round(tab_h * 0.52);
                let clear = max(2.0, (most * 0.2).ceil());
                let ink_h = tab_h + lw - 2.0 * clear;
                let try_w = |w: f64, least: f64| fit_text(ctx, title, (w - lp - cut).floor(), most, Some(true), Some(ink_h + 2.0), Some(least));
                let wide = b.w - c - (x0 - b.x) - round(u * 0.4);
                let mut f = try_w(b.w * 0.62, body)?;
                if f.is_none() {
                    f = try_w(wide, readable(ctx))?;
                }
                if let Some(f) = f {
                    tabbed = true;
                    let (tb, tw) = (box_(x0 + lp, b.y + clear - 1.0, f.width, ink_h + 2.0), lp + f.width + cut);
                    let tab = fill_shape(ctx, &chamfer_rect(x0, b.y, tw, tab_h + lw, &[0.0, 0.0, cut * cut_share(ctx), 0.0]), &box_(x0, b.y, tw, tab_h + lw), &line)?;
                    draw_text(ctx, title, &tb, &DrawTextO { color: ctx.pal.ink, align: Some(TextAlign::Left), max_cap: Some(f.cap), ..DrawTextO::on(tab) })?;
                    rule_from = max(rule_from, round(x0 + tw + u));
                }
            }
            // A double rule to the right of the tab.
            let rx = rule_from;
            let rw = b.x + b.w - u - rx;
            if rw > 2.0 * u {
                ctx.img.rect(rx, b.y + round(u * 0.8), rw, lw, &dim);
                ctx.img.rect(rx + u, b.y + round(u * 0.8) + 2.0 * lw + 1.0, rw - u, lw, &dim);
            }
        }
        // A tick rule down the left, numbered every fourth tick.
        if side {
            let (x, y0, y1) = (b.x + round(u * 1.6), b.y + (if top { tab_h + round(1.2 * u) } else { 2.0 * u }), b.y + b.h - 2.0 * u);
            if y1 - y0 > 2.0 * u {
                ctx.img.rect(x, y0, lw, y1 - y0, &dim);
                let step = max(4.0, round(u));
                let (mut y, mut i) = (y0, 0u32);
                while y <= y1 - lw {
                    let (w, color) = if i % 4 == 0 { (u, &line) } else { (round(u / 2.0), &dim) };
                    ctx.img.rect(x - w, y, w, lw, color);
                    y += step;
                    i += 1;
                }
            }
        }
        // Status squares along the bottom right.
        if bottom {
            let s = max(2.0, round(u * 0.7));
            let y = b.y + b.h - c - s - lw;
            for i in 0..4 {
                let x = b.x + b.w - c - (f64::from(i) + 1.0) * (s + round(u * 0.5)) - u;
                if x > b.x + b.w * 0.5 {
                    ctx.img.rect(x, y, s, s, if i == 1 { &line } else { &dim });
                }
            }
        }
        let x0 = b.x + (if side { round(u * 2.8) } else { round(u * 1.4) });
        let top0 = b.y + (if tabbed { tab_h + round(u * 1.1) } else { round(u * 1.8) });
        let x1 = b.x + b.w - round(u * 1.2);
        let y1 = b.y + b.h - (if bottom { c + round(u * 1.3) } else { round(u * 1.2) });
        let mut y0 = top0;
        if top && !title.is_empty() && !tabbed {
            let room = box_(x0, top0, max(1.0, x1 - x0), max(1.0, min(round(body * 2.0), y1 - top0 - 1.0)));
            if !title_optional || room.h * 2.0 <= y1 - top0 {
                let o = DrawTextO { color: ctx.pal.text, align: Some(TextAlign::Left), max_cap: Some(round(body * 1.2)), optional: spec.title_optional, ..DrawTextO::on(rect_shape(ctx, &room, None)) };
                if draw_text(ctx, title, &room, &o)?.is_some() {
                    y0 = min(y1 - 1.0, top0 + room.h + round(u * 0.3));
                }
            }
        }
        Ok(box_(x0, y0, max(1.0, x1 - x0), max(1.0, y1 - y0)))
    }

    /// A bar: a line when thin, else an outline with its first third filled. Angled ends where asked.
    fn bar(&self, ctx: &mut ScreenCtx, b: &BoxArea, color: &Rgba, ends: Option<&BarEnds>) -> Result<(), SohError> {
        if b.w <= 0.0 || b.h <= 0.0 {
            return Ok(());
        }
        let (lw, across) = (line_w(ctx), min(b.w, b.h));
        if across <= 3.0 * lw + 2.0 {
            ctx.img.rect(b.x, b.y, b.w, b.h, color);
            return Ok(());
        }
        let start = ends.is_some_and(|e| e.start == Some(true));
        let end = ends.is_some_and(|e| e.end == Some(true));
        let hz = ends.and_then(|e| e.dir).map_or(b.w >= b.h, |d| d == BarEndsDir::H);
        let k = across * 0.5 * cut_share(ctx);
        let (s, e) = (if start { k } else { 0.0 }, if end { k } else { 0.0 });
        let background = ctx.pal.background;
        outline(ctx, b, if hz { [s, e, 0.0, 0.0] } else { [s, 0.0, e, 0.0] }, color, &background)?;
        let f = if hz {
            box_(b.x + 2.0 * lw, b.y + 2.0 * lw, (b.w - 4.0 * lw) * 0.34, b.h - 4.0 * lw)
        } else {
            box_(b.x + 2.0 * lw, b.y + 2.0 * lw, b.w - 4.0 * lw, (b.h - 4.0 * lw) * 0.34)
        };
        if !start {
            ctx.img.rect(f.x, f.y, f.w, f.h, &mix(color, &background, 0.45));
        }
        Ok(())
    }

    /// A corner bracket: two thin arms meeting at the corner, a short heavy tick at the bend.
    fn corner(&self, ctx: &mut ScreenCtx, b: &BoxArea, which: Corner, color: &Rgba) -> Result<(), SohError> {
        let (lw, u) = (line_w(ctx), ctx.u);
        let t = lw * 2.0;
        let (right, low) = (!which.left(), !which.top());
        let (x, y) = (if right { b.x + b.w - t } else { b.x }, if low { b.y + b.h - t } else { b.y });
        ctx.img.rect(b.x, y, b.w, lw, color).rect(x, b.y, lw, b.h, color);
        ctx.img.rect(if right { b.x + b.w - u } else { b.x }, y, u, t, color).rect(x, if low { b.y + b.h - u } else { b.y }, t, u, color);
        Ok(())
    }

    fn button_text(&self, ctx: &ScreenCtx, b: &BoxArea, o: &ButtonOpts) -> (BoxArea, f64) {
        // The cut corner is kept clear of on both sides, so the lettering is in the middle.
        let (lw, key) = (line_w(ctx), o.key == Some(true));
        let p = lw + max(2.0, round(ctx.u * 0.5)) + round(cut_of(ctx, b) * (if key { 0.3 } else { 0.4 }));
        (box_(b.x + p, b.y + lw + 1.0, b.w - 2.0 * p, b.h - 2.0 * lw - 2.0), round(b.h * (if key { 0.56 } else { 0.42 })))
    }

    /// A square button with one chamfered corner: most outlined and lettered in the line color, some lit.
    fn button(&self, ctx: &mut ScreenCtx, b: &BoxArea, text: &str, color: &Rgba, max_cap: Option<f64>, o: &ButtonOpts) -> Result<(), SohError> {
        let lit = (ctx.rand)() < 0.28;
        let fill = if lit { *color } else { mix(color, &ctx.pal.background, 0.86) };
        let cuts = [0.0, cut_of(ctx, b), 0.0, 0.0];
        let s = outline(ctx, b, cuts, color, &fill)?;
        let (space, most) = self.button_text(ctx, b, o);
        let to = DrawTextO { color: if lit { ctx.pal.ink } else { *color }, align: Some(TextAlign::Centre), max_cap: Some(min(most, max_cap.unwrap_or(f64::INFINITY))), ..DrawTextO::on(s) };
        draw_text(ctx, text, &space, &to).map(drop)
    }

    fn readout(&self, ctx: &mut ScreenCtx, b: &BoxArea, label: &str, value: &str, color: &Rgba, o: &ReadoutOpts) -> Result<bool, SohError> {
        let lw = line_w(ctx);
        let body = box_(b.x, b.y, b.w, max(1.0, b.h - lw - 1.0));
        let space = rect_shape(ctx, b, None);
        let cap = max(METRICS.min_cap_px, min(o.max_cap.unwrap_or_else(|| round(b.h * 0.46)), body.h - 2.0));
        // Labels are read too: smaller than the values, but never under what is readable.
        let lcap = max(readable(ctx), round(cap * 0.84));
        let least = min(o.min_cap.unwrap_or(0.0), lcap);
        let optional = o.optional == Some(true);
        let whole = optional.then_some(true);
        let labelled = !label.is_empty();
        let (mut lb, mut vb) = (body, body);
        if labelled && o.stacked == Some(true) {
            let (lh, vh) = (round(lcap * 1.5), round(cap * 1.5));
            let y = body.y + max(0.0, ((body.h - lh - vh) / 2.0).floor());
            lb = box_(b.x, y, b.w, lh);
            vb = box_(b.x, y + lh, b.w, max(1.0, min(vh, body.y + body.h - y - lh)));
        } else if labelled {
            let vw = min(round(b.w * 0.48), text_width_at(ctx, value, cap)? + 2.0);
            lb = box_(b.x, body.y, max(0.0, b.w - vw - round(ctx.u)), body.h);
            vb = box_(b.x + b.w - vw, body.y, vw, body.h);
        }
        if optional {
            let fits = |t: &str, w: &BoxArea, c: f64, least: f64| Ok::<bool, SohError>(fit_text(ctx, t, w.w, min(c, w.h - 2.0), Some(true), Some(w.h), Some(least))?.is_some());
            if (labelled && !fits(label, &lb, lcap, least)?) || !fits(value, &vb, cap, o.min_value.unwrap_or(0.0))? {
                return Ok(false);
            }
        }
        let (dim, background) = (ctx.pal.dim, ctx.pal.background);
        ctx.img.rect(b.x, b.y + b.h - lw, b.w, lw, &dim);
        if labelled {
            let role = optional.then_some(TextTraceRole::ReadoutLabel);
            draw_text(ctx, label, &lb, &DrawTextO { color: mix(color, &background, 0.25), align: Some(TextAlign::Left), max_cap: Some(lcap), whole, role, ..DrawTextO::on(space.clone()) })?;
        }
        let to = DrawTextO { color: ctx.pal.text, align: Some(TextAlign::Right), max_cap: Some(cap), whole, role: Some(TextTraceRole::ReadoutValue), ..DrawTextO::on(space) };
        draw_text(ctx, value, &vb, &to)?;
        Ok(true)
    }
}
