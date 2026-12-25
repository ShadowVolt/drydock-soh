// SPDX-License-Identifier: MIT
//! The how-to's model style: the least a screen style can be, to copy and make your own. It is compiled and tested like
//! the others, over every layout from 48 pixels up, but it isn't registered.

use crate::format::errors::SohError;
use crate::js::jsnum::{js_max as max, js_min as min, js_round as round};
use crate::js::map::JsMap;
use crate::planned::Makers;
use crate::texture::font::FontChoice;
use crate::texture::image::Rgba;
use crate::texture::screens::draw::{
    body_cap, box_, draw_text, fit_text, pick, rand_digits, readable, rect_shape, rgb, text_width_at, BarEnds, BoxArea, ButtonOpts, Corner, DrawTextO, Filler, FrameSpec, ReadoutOpts, ScreenCtx,
    ScreenMetrics, ScreenPalette, ScreenStyle, TextAlign, TextTraceRole,
};
use std::sync::{Arc, OnceLock};

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

struct Model {
    palettes: JsMap<String, ScreenPalette>,
    red: ScreenPalette,
    yellow: ScreenPalette,
}

const METRICS: ScreenMetrics = ScreenMetrics { side: 3.0, bar: 2.0, gap: 0.6, button: 3.2, min_cap_px: 6.0, tracking: 0.04, upper: true, cut: 1.0 };

/// The style; its `ScreenStyle` is this file's.
pub fn model_style() -> Arc<dyn ScreenStyle> {
    static STYLE: OnceLock<Arc<Model>> = OnceLock::new();
    STYLE.get_or_init(|| Arc::new({
        let (background, ink) = (rgb(0.0, 0.0, 0.0), rgb(0.0, 0.0, 0.0));
        let main = ScreenPalette { background, accents: vec![rgb(90.0, 200.0, 255.0), rgb(120.0, 160.0, 255.0)], text: rgb(230.0, 240.0, 255.0), ink, dim: rgb(30.0, 60.0, 80.0) };
        let red = ScreenPalette { background, accents: vec![rgb(255.0, 80.0, 60.0)], text: rgb(255.0, 210.0, 200.0), ink, dim: rgb(80.0, 24.0, 18.0) };
        let yellow = ScreenPalette { background, accents: vec![rgb(255.0, 210.0, 60.0)], text: rgb(255.0, 240.0, 200.0), ink, dim: rgb(80.0, 64.0, 18.0) };
        Model { palettes: [("main".to_string(), main)].into_iter().collect(), red, yellow }
    })).clone()
}

/// `b` less `d` pixels all round, but never less than a third of it: small boxes keep a middle.
fn within(b: &BoxArea, d: f64) -> BoxArea {
    let (dx, dy) = (min(d, b.w / 3.0), min(d, b.h / 3.0));
    box_(b.x + dx, b.y + dy, b.w - 2.0 * dx, b.h - 2.0 * dy)
}

impl ScreenStyle for Model {
    fn name(&self) -> &'static str {
        "model"
    }

    fn description(&self) -> &'static str {
        "A line across the top, plain blocks for buttons: the how-to's model."
    }

    fn font(&self) -> FontChoice {
        FontChoice::Sans
    }

    fn palette(&self) -> &'static str {
        "main"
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
        match what {
            Filler::Title => pick(&["STATUS", "OVERVIEW", "CONTROL", "ROUTING"], r).to_string(),
            Filler::Label => format!("{} {}", pick(&["INPUT", "OUTPUT", "LOAD", "FLOW", "TEMP", "LINE"], r), rand_digits(r, 2.0)),
            Filler::Value => rand_digits(r, 3.0),
        }
    }

    fn frame(&self, ctx: &mut ScreenCtx, b: &BoxArea, spec: &FrameSpec) -> Result<BoxArea, SohError> {
        let (line, inner, color) = (max(1.0, round(ctx.u * 0.2)), within(b, round(1.2 * ctx.u)), ctx.pal.accents[0]);
        if spec.top != Some(false) {
            ctx.img.rect(b.x, b.y, b.w, line, &color);
        }
        if spec.bottom != Some(false) {
            ctx.img.rect(b.x, b.y + b.h - line, b.w, line, &color);
        }
        // The title takes a line at the top, if there is room for one; a title given is drawn whatever it takes.
        let line_h = round(body_cap(ctx) * 2.0);
        let title = spec.title.as_deref().unwrap_or("");
        if title.is_empty() || spec.top == Some(false) || (spec.title_optional == Some(true) && inner.h < 2.0 * line_h) {
            return Ok(inner);
        }
        let title_h = min(line_h, max(1.0, inner.h - 1.0));
        let space = box_(inner.x, inner.y, inner.w, title_h);
        let o = DrawTextO { color: ctx.pal.text, max_cap: Some(round(title_h * 0.6)), optional: spec.title_optional, ..DrawTextO::on(rect_shape(ctx, &space, None)) };
        let drawn = draw_text(ctx, title, &space, &o)?;
        Ok(if drawn.is_some() && inner.h > title_h { box_(inner.x, inner.y + title_h, inner.w, inner.h - title_h) } else { inner })
    }

    fn bar(&self, ctx: &mut ScreenCtx, b: &BoxArea, color: &Rgba, _: Option<&BarEnds>) -> Result<(), SohError> {
        ctx.img.rect(b.x, b.y, b.w, b.h, color);
        Ok(())
    }

    fn corner(&self, ctx: &mut ScreenCtx, b: &BoxArea, which: Corner, color: &Rgba) -> Result<(), SohError> {
        let t = max(1.0, round(ctx.u * 0.4));
        ctx.img.rect(b.x, if which.top() { b.y } else { b.y + b.h - t }, b.w, t, color).rect(if which.left() { b.x } else { b.x + b.w - t }, b.y, t, b.h, color);
        Ok(())
    }

    fn button_text(&self, ctx: &ScreenCtx, b: &BoxArea, _: &ButtonOpts) -> (BoxArea, f64) {
        (within(b, max(1.0, round(ctx.u * 0.3))), b.h * 0.45)
    }

    fn button(&self, ctx: &mut ScreenCtx, b: &BoxArea, text: &str, color: &Rgba, max_cap: Option<f64>, opts: &ButtonOpts) -> Result<(), SohError> {
        let shape = rect_shape(ctx, b, Some(color));
        let (space, most) = self.button_text(ctx, b, opts);
        let o = DrawTextO { color: ctx.pal.ink, align: Some(TextAlign::Centre), max_cap: Some(min(most, max_cap.unwrap_or(f64::INFINITY))), ..DrawTextO::on(shape) };
        draw_text(ctx, text, &space, &o).map(drop)
    }

    fn readout(&self, ctx: &mut ScreenCtx, b: &BoxArea, label: &str, value: &str, color: &Rgba, o: &ReadoutOpts) -> Result<bool, SohError> {
        let cap = max(METRICS.min_cap_px, min(o.max_cap.unwrap_or_else(|| round(b.h * 0.5)), b.h - 2.0));
        let space = rect_shape(ctx, b, None);
        let (labelled, stacked, optional) = (!label.is_empty(), o.stacked == Some(true), o.optional == Some(true));
        // The label and value share the line, or take one each when `stacked` asks for it.
        let vw = if labelled { min(round(b.w * 0.48), text_width_at(ctx, value, cap)? + 2.0) } else { b.w };
        let half = round(b.h / 2.0);
        let lb = if stacked { box_(b.x, b.y, b.w, half) } else { box_(b.x, b.y, b.w - vw - round(ctx.u), b.h) };
        let vb = if !labelled {
            *b
        } else if stacked {
            box_(b.x, b.y + half, b.w, b.h - half)
        } else {
            box_(b.x + b.w - vw, b.y, vw, b.h)
        };
        let lcap = min(max(readable(ctx), round(cap * 0.85)), cap);
        // Asked for whole or not at all, look before drawing anything.
        if optional {
            let fits = |t: &str, w: &BoxArea, c: f64, least: f64| Ok::<bool, SohError>(fit_text(ctx, t, w.w, min(c, w.h - 2.0), Some(true), Some(w.h), Some(least))?.is_some());
            if (labelled && !fits(label, &lb, lcap, min(o.min_cap.unwrap_or(0.0), lcap))?) || !fits(value, &vb, cap, o.min_value.unwrap_or(0.0))? {
                return Ok(false);
            }
        }
        if labelled {
            let role = optional.then_some(TextTraceRole::ReadoutLabel);
            draw_text(ctx, label, &lb, &DrawTextO { color: *color, max_cap: Some(lcap), whole: o.optional, role, ..DrawTextO::on(space.clone()) })?;
        }
        let align = Some(if labelled { TextAlign::Right } else { TextAlign::Left });
        draw_text(ctx, value, &vb, &DrawTextO { color: ctx.pal.text, align, max_cap: Some(cap), whole: o.optional, role: Some(TextTraceRole::ReadoutValue), ..DrawTextO::on(space) })?;
        Ok(true)
    }
}
