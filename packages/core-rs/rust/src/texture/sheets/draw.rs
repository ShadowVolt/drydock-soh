// SPDX-License-Identifier: MIT
//! Recipe layers drawn (job 1): each a picture of its stack's size, clear outside its box. The strips' drawing is trim.rs's `draw_strips`.
//! A picture is kept by its key, so drawing a stack again costs nothing. No recipe reads a light, a normal or occlusion.
//! A text takes the largest capitals that fit its box and is never stretched; a display is `render_screen` in a built-in style or in
//! one of the user's own, which is made here from its few choices.

use crate::companion::surface_paint::pixels_at;
use crate::companion::surface_sheets::{
    fonts_of, read_screen_recipe, read_text_recipe, read_trim_recipe, write_recipe, write_screen_style, Align, Corners, FontName, OwnScreenStyle, Recipe, ScreenRecipe, ShipOutline, StyleName,
    TextRecipe,
};
use crate::companion::{LayerColor, PaintLayer, PaintStack, SurfaceEntry, Text};
use crate::format::errors::SohError;
use crate::format::header::IMAGE_WRITE_LIMIT_PX;
use crate::js::json::{string_value, stringify};
use crate::js::jsnum::js_round;
use crate::js::map::JsMap;
use crate::planned::Makers;
use crate::texture::font::{excerpt, load_font, FontChoice, OutlineFont};
use crate::texture::fonts::own_font;
use crate::texture::generators::{text_masks, TextMasksO, TextMasksResult};
use crate::texture::image::{Image, Rgba};
use crate::texture::paint::sha256::sha256_text;
use crate::texture::paint::stamp::hash_of_raster;
use crate::texture::screens::draw::{
    BarEnds, BoxArea, ButtonOpts, Corner, Filler, FrameSpec, LabelOpts, ReadoutOpts, ScreenCtx, ScreenMetrics, ScreenPalette, ScreenStyle, StyleOrName,
};
use crate::texture::screens::layouts::{render_screen, ScreenLayoutName, ScreenOpts};
use crate::texture::screens::styles::lcars::lcars_style;
use crate::texture::screens::styles::plain::plain_style;
use crate::texture::sheets::trim::{draw_strips, trim_trouble};
use crate::wire::Value;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// Why a recipe layer can't be drawn.
#[derive(Clone, PartialEq, Debug)]
pub struct RecipeTrouble {
    /// The end of a sentence about the texture.
    pub why: String,
    /// For want of a file, a font: the sheet waits for it, as for a layer's picture. This answer is never kept.
    pub missing: bool,
}

const SAME: &str = "Nothing was changed.";

/// A name as a refusal quotes it.
fn quoted(t: &Text) -> String {
    stringify(&string_value(&t.to_units()), None)
}

// ------------------------------------------------------------------ what a recipe names

/// A layer color as straight RGBA, or None for a design color the list doesn't have.
pub fn color_of(entry: &SurfaceEntry, c: &LayerColor) -> Option<[u8; 4]> {
    match c {
        LayerColor::Rgba(c) => Some(*c),
        LayerColor::Name(n) => entry.colors.as_ref().and_then(|all| all.get(n)).map(|&[r, g, b]| [r, g, b, 255]),
    }
}

/// The design colors a recipe layer names: a text's and the strips'.
pub fn recipe_color_names(l: &PaintLayer) -> Vec<Text> {
    l.recipe.iter().flat_map(Recipe::colors).filter_map(|c| if let LayerColor::Name(n) = c { Some(n.clone()) } else { None }).collect()
}

fn lost_color(entry: &SurfaceEntry, l: &PaintLayer) -> Option<Text> {
    recipe_color_names(l).into_iter().find(|n| color_of(entry, &LayerColor::Name(n.clone())).is_none())
}

/// The own style a display is in that the design doesn't have.
fn lost_style(entry: &SurfaceEntry, l: &PaintLayer) -> Option<Text> {
    match &l.recipe {
        Some(Recipe::Screen(ScreenRecipe { style: StyleName::Own(name), .. })) if entry.screen_styles.as_ref().and_then(|s| s.get(name)).is_none() => Some(name.clone()),
        _ => None,
    }
}

/// The font file a layer needs and that isn't given.
fn absent_font(entry: &SurfaceEntry, l: &PaintLayer) -> Option<Text> {
    match fonts_of(entry, l) {
        Some(FontName::File { file, sha256 }) if own_font(&sha256.to_string()).is_none() => Some(file.clone()),
        _ => None,
    }
}

/// The outline font `f` names; None for a file that isn't given.
fn outline_font(f: &FontName) -> Result<Option<Arc<OutlineFont>>, SohError> {
    match f {
        FontName::Lcars => load_font(&FontChoice::Lcars).map(Some),
        FontName::Sans => load_font(&FontChoice::Sans).map(Some),
        FontName::File { sha256, .. } => Ok(own_font(&sha256.to_string())),
    }
}

// ------------------------------------------------------------------ own styles

/// A built-in style's drawing with the user's colors, font and bar thickness.
struct Own {
    base: Arc<dyn ScreenStyle>,
    name: String,
    description: String,
    font: FontChoice,
    palettes: JsMap<String, ScreenPalette>,
    metrics: ScreenMetrics,
}

impl ScreenStyle for Own {
    fn name(&self) -> &str {
        &self.name
    }
    fn description(&self) -> &str {
        &self.description
    }
    fn font(&self) -> FontChoice {
        self.font.clone()
    }
    fn palette(&self) -> &str {
        "own"
    }
    fn palettes(&self) -> &JsMap<String, ScreenPalette> {
        &self.palettes
    }
    fn alert_red(&self) -> &ScreenPalette {
        self.base.alert_red()
    }
    fn alert_yellow(&self) -> &ScreenPalette {
        self.base.alert_yellow()
    }
    fn metrics(&self) -> &ScreenMetrics {
        &self.metrics
    }
    fn filler(&self, what: Filler, rand: &mut dyn FnMut() -> f64) -> String {
        self.base.filler(what, rand)
    }
    fn frame(&self, ctx: &mut ScreenCtx, area: &BoxArea, spec: &FrameSpec) -> Result<BoxArea, SohError> {
        self.base.frame(ctx, area, spec)
    }
    fn bar(&self, ctx: &mut ScreenCtx, area: &BoxArea, color: &Rgba, ends: Option<&BarEnds>) -> Result<(), SohError> {
        self.base.bar(ctx, area, color, ends)
    }
    fn corner(&self, ctx: &mut ScreenCtx, area: &BoxArea, which: Corner, color: &Rgba) -> Result<(), SohError> {
        self.base.corner(ctx, area, which, color)
    }
    fn button_text(&self, ctx: &ScreenCtx, area: &BoxArea, opts: &ButtonOpts) -> (BoxArea, f64) {
        self.base.button_text(ctx, area, opts)
    }
    fn button(&self, ctx: &mut ScreenCtx, area: &BoxArea, text: &str, color: &Rgba, max_cap: Option<f64>, opts: &ButtonOpts) -> Result<(), SohError> {
        self.base.button(ctx, area, text, color, max_cap, opts)
    }
    fn label(&self, ctx: &mut ScreenCtx, area: &BoxArea, text: &str, opts: &LabelOpts) -> Result<(), SohError> {
        self.base.label(ctx, area, text, opts)
    }
    fn readout(&self, ctx: &mut ScreenCtx, area: &BoxArea, label: &str, value: &str, color: &Rgba, opts: &ReadoutOpts) -> Result<bool, SohError> {
        self.base.readout(ctx, area, label, value, color, opts)
    }
}

fn opaque(c: [u8; 3]) -> Rgba {
    Rgba { rgb: c.map(f64::from), a: Some(255.0) }
}

/// A whole style of the user's few choices: rounded corners take LCARS's shapes, cut and square corners the plain style's angular ones
/// (square cutting nothing), in the user's colors and font, with bars and sidebars `bar` times as thick. The built-in style's alert
/// palettes and filler words stay. Refused, naming the file, when its font isn't given.
pub fn own_style(name: &Text, s: &OwnScreenStyle) -> Result<Arc<dyn ScreenStyle>, SohError> {
    let font = match &s.font {
        FontName::Lcars => FontChoice::Lcars,
        FontName::Sans => FontChoice::Sans,
        FontName::File { file, sha256 } => {
            let given = own_font(&sha256.to_string()).ok_or_else(|| SohError::new(format!("the screen style {} can't be drawn: the font file {file} isn't there", quoted(name))))?;
            FontChoice::Own(given.bytes())
        }
    };
    let base = if s.corners == Corners::Round { lcars_style() } else { plain_style() };
    let c = &s.colors;
    let pal = ScreenPalette { background: opaque(c.background), accents: c.accents.iter().map(|a| opaque(*a)).collect(), text: opaque(c.text), ink: opaque(c.ink), dim: opaque(c.dim) };
    let bar = f64::from(s.bar as f32);
    let mut metrics = base.metrics().clone();
    metrics.side = f64::from((metrics.side * bar) as f32);
    metrics.bar = f64::from((metrics.bar * bar) as f32);
    if s.corners == Corners::Square {
        metrics.cut = 0.0;
    }
    Ok(Arc::new(Own {
        base,
        name: name.to_string(),
        description: format!("{name}: an own style, {} corners", s.corners.name()),
        font,
        palettes: [("own".to_owned(), pal)].into_iter().collect(),
        metrics,
    }))
}

// ------------------------------------------------------------------ text

/// The smallest capitals a text may take, in px: below it no letter can be told from another.
pub const TEXT_MIN_CAP_PX: f64 = 3.0;

fn masks(text: &str, font: &Arc<OutlineFont>, cap: f64, hard: bool, max: [f64; 2]) -> Result<TextMasksResult, SohError> {
    let o = TextMasksO {
        cap_px: cap,
        pad: 0.0,
        tracking: None,
        weight: None,
        outline_px: None,
        outline: None,
        antialias: Some(!hard),
        max_width_px: Some(max[0]),
        max_height_px: Some(max[1]),
    };
    text_masks(text, font, &o)
}

/// Text `r` on a clear picture of `size`: the largest capitals that fit its box, set left, centered or right across it and centered
/// up and down. Refused in words when the font has no glyph for a character, or when even TEXT_MIN_CAP_PX doesn't fit.
fn text_image(entry: &SurfaceEntry, size: [u16; 2], r: &TextRecipe) -> Result<Image, SohError> {
    let font = outline_font(&r.font)?.ok_or_else(|| SohError::new("its font file isn't there"))?;
    let color = color_of(entry, &r.color).ok_or_else(|| SohError::new("it uses a design color the design doesn't have"))?;
    let text = r.text.to_string();
    let [bx, by, bw, bh] = r.rect.map(f64::from);
    let limit = f64::from(IMAGE_WRITE_LIMIT_PX);
    // At the smallest size first, with no limit: what fails here isn't a matter of room.
    let least = masks(&text, &font, TEXT_MIN_CAP_PX, r.hard, [1e9, 1e9]).map_err(|e| {
        let face = match &r.font {
            FontName::Lcars => "the lcars font".to_owned(),
            FontName::Sans => "the sans font".to_owned(),
            FontName::File { file, .. } => file.to_string(),
        };
        SohError { message: format!("{} can't be lettered in {face}: {}", excerpt(&text), e.message), ..e }
    })?;
    let too_long = || SohError::new(format!("{} is too long to letter in one line; give it a shorter text", excerpt(&text)));
    // Measured once at a large size (halved until a long text's mask fits the write limit), then the largest cap that fits found from
    // it, a step down at a time (rounding and the ink's own edges aren't quite in proportion).
    let mut probe_cap = 64.0;
    let probe = loop {
        if let Ok(m) = masks(&text, &font, probe_cap, r.hard, [limit, limit]) {
            break m;
        }
        probe_cap /= 2.0;
        if probe_cap < 1.0 / 64.0 {
            return Err(too_long());
        }
    };
    let mut cap = f64::min(bh * 2.0, probe_cap * f64::min(bw / probe.fill.w, bh / probe.fill.h));
    let mut fit = None;
    for _ in 0..60 {
        if cap < TEXT_MIN_CAP_PX {
            break;
        }
        match masks(&text, &font, cap, r.hard, [bw, bh]) {
            Ok(m) if m.fill.w <= bw && m.fill.h <= bh => {
                fit = Some(m);
                break;
            }
            _ => cap *= 0.97,
        }
    }
    let Some(m) = fit else {
        let (w, h) = (least.fill.w, least.fill.h);
        return Err(SohError::new(format!(
            "{} doesn't fit its box of {bw} x {bh} px: capitals {TEXT_MIN_CAP_PX} px high, the smallest that can be read, need about {w} x {h} px; give it a larger box or a shorter text",
            excerpt(&text)
        )));
    };
    let mut out = Image::new(f64::from(size[0]), f64::from(size[1]), None)?;
    let (w, h) = (m.fill.w, m.fill.h);
    let x0 = bx + match r.align {
        Align::Left => 0.0,
        Align::Right => bw - w,
        Align::Center => ((bw - w) / 2.0).floor(),
    };
    let y0 = by + ((bh - h) / 2.0).floor();
    let cols = w as usize;
    for (i, k) in m.fill.a.iter().enumerate() {
        if !(*k > 0.0) {
            continue;
        }
        let (x, y) = (x0 + (i % cols) as f64, y0 + (i / cols) as f64);
        if x < 0.0 || y < 0.0 || x >= f64::from(size[0]) || y >= f64::from(size[1]) {
            continue;
        }
        let alpha = js_round(f64::from((f64::from(*k).min(1.0) * f64::from(color[3])) as f32)) as u8;
        if alpha == 0 {
            continue;
        }
        let at = (y as usize * usize::from(size[0]) + x as usize) * 4;
        out.data[at..at + 4].copy_from_slice(&[color[0], color[1], color[2], alpha]);
    }
    Ok(out)
}

// ------------------------------------------------------------------ displays

/// The ship a schematic display outlines when its recipe holds none, or one with no area: a plain stand-in, a long rounded body with a
/// wedge at its fore end, light on black, the same for every display, as filler words stand in for text. A recipe's own outline is a
/// snapshot taken when the user asks; it is never read from the design here.
fn stand_in_ship() -> Result<Image, SohError> {
    static SHIP: OnceLock<Image> = OnceLock::new();
    if let Some(s) = SHIP.get() {
        return Ok(s.clone());
    }
    let (w, h) = (160usize, 64usize);
    let mut img = Image::new(w as f64, h as f64, None)?;
    for (i, px) in img.data.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = ((i % w) as f64, (i / w) as f64);
        let (nx, ny) = ((x + 0.5 - 70.0) / 58.0, (y + 0.5 - h as f64 / 2.0) / 18.0);
        let body = nx * nx + ny * ny <= 1.0;
        // The wedge: from the body's fore end to a point, narrowing.
        let wedge = (70.0..150.0).contains(&x) && (y + 0.5 - h as f64 / 2.0).abs() <= 18.0 * (1.0 - (x - 70.0) / 80.0);
        *px = if body || wedge { [200, 200, 200, 255] } else { [0, 0, 0, 255] };
    }
    Ok(SHIP.get_or_init(|| img).clone())
}

/// The longest side, in px, a stored outline is filled at: the largest sheet's, or a large schematic's curves would step.
const OUTLINE_PX: f64 = 2048.0;

/// A polygon's area as the triangles from its first point cover it, in its own units squared. Nearly nothing for one whose points lie
/// nearly on one line, which has no inside to fill.
pub fn polygon_area(p: &[[f64; 2]]) -> f64 {
    let Some(&[ax, ay]) = p.first() else { return 0.0 };
    p.windows(2).skip(1).map(|w| ((w[0][0] - ax) * (w[1][1] - ay) - (w[0][1] - ay) * (w[1][0] - ax)).abs() / 2.0).sum()
}

/// A stored outline as the picture a schematic takes: the ship opaque light gray on clear, filled even-odd over all its polygons at
/// once (a polygon inside another is a hole), sampled at pixel centers. Filled at the outline's own aspect, one scale both ways: the
/// display's box sets only how many px, never the shape. A clear px all round, so the ship is told from the background by alpha even
/// where it meets the frame's edge. None when no px of it is filled.
pub fn silhouette_image(sil: &ShipOutline, w: f64, h: f64) -> Result<Option<Image>, SohError> {
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for p in sil.outline.iter().flatten() {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let span = f64::max(hi[0] - lo[0], hi[1] - lo[1]);
    if !(span > 0.0) {
        return Ok(None);
    }
    let k = w.max(h).clamp(64.0, OUTLINE_PX) / span;
    let [iw, ih] = [0, 1].map(|a| js_round((hi[a] - lo[a]) * k).max(1.0));
    let mut img = Image::new(iw + 2.0, ih + 2.0, None)?;
    // One under a px² would fill a px here and there by rounding alone.
    let polys: Vec<Vec<[f64; 2]>> = sil.outline.iter().map(|p| p.iter().map(|&[x, y]| [1.0 + (x - lo[0]) * k, 1.0 + (y - lo[1]) * k]).collect()).filter(|p: &Vec<[f64; 2]>| polygon_area(p) >= 1.0).collect();
    let width = img.width as usize;
    let mut any = false;
    let mut xs: Vec<f64> = vec![];
    for py in 1..=ih as usize {
        let sy = py as f64 + 0.5;
        xs.clear();
        for pts in &polys {
            for (i, a) in pts.iter().enumerate() {
                let b = pts[(i + 1) % pts.len()];
                if (a[1] <= sy) != (b[1] <= sy) {
                    xs.push(a[0] + ((sy - a[1]) / (b[1] - a[1])) * (b[0] - a[0]));
                }
            }
        }
        xs.sort_by(f64::total_cmp);
        for pair in xs.as_chunks::<2>().0 {
            let from = (pair[0] - 0.5).ceil().max(1.0) as usize;
            let to = (pair[1] - 0.5).ceil().min(iw + 1.0).max(0.0) as usize;
            for px in from..to {
                let at = (py * width + px) * 4;
                img.data[at..at + 4].copy_from_slice(&[200, 200, 200, 255]);
                any = true;
            }
        }
    }
    Ok(any.then_some(img))
}

/// The smallest side of a display, px (`render_screen`'s).
pub const SCREEN_MIN_PX: u16 = 48;

/// Display `r` on a clear picture of `size`, in its box.
fn screen_image(entry: &SurfaceEntry, size: [u16; 2], r: &ScreenRecipe) -> Result<Image, SohError> {
    let [bx, by, bw, bh] = r.rect;
    if bw < SCREEN_MIN_PX || bh < SCREEN_MIN_PX {
        return Err(SohError::new(format!("its box is {bw} x {bh} px, and a display is at least {SCREEN_MIN_PX} px each way; give it a larger box or sheet")));
    }
    let style = match &r.style {
        StyleName::Lcars => StyleOrName::Name("lcars".to_owned()),
        StyleName::Plain => StyleOrName::Name("plain".to_owned()),
        StyleName::Own(name) => {
            let s = entry.screen_styles.as_ref().and_then(|s| s.get(name));
            let s = s.ok_or_else(|| SohError::new(format!("it is in the screen style {}, which the design doesn't have", quoted(name))))?;
            StyleOrName::Style(own_style(name, s)?)
        }
    };
    let texts = |l: &Option<Vec<Text>>| l.as_ref().map(|l| l.iter().map(Text::to_string).collect());
    let silhouette = match (r.layout, &r.silhouette) {
        (ScreenLayoutName::Schematic, sil) => Some(match sil.as_ref().map(|s| silhouette_image(s, f64::from(bw), f64::from(bh))).transpose()?.flatten() {
            Some(ship) => ship,
            None => stand_in_ship()?,
        }),
        _ => None,
    };
    let opts = ScreenOpts {
        width: f64::from(bw),
        height: f64::from(bh),
        title: r.title.as_ref().map(Text::to_string),
        labels: texts(&r.labels),
        values: texts(&r.values),
        palette: r.palette.as_ref().map(Text::to_string),
        colors: None,
        font: None,
        seed: Some(r.seed),
        silhouette,
        margin: None,
        corners: None,
        missing: None,
        panel_ft: Some(r.panel_ft),
        distance_ft: Some(r.distance_ft),
        strict: None,
    };
    let shown = render_screen(r.layout, &style, &opts)?;
    let mut out = Image::new(f64::from(size[0]), f64::from(size[1]), None)?;
    let row = usize::from(bw) * 4;
    // A box past the sheet (a recipe read from a file is checked, one a resize scaled too) would be a fault of the caller's.
    if u32::from(bx) + u32::from(bw) > u32::from(size[0]) || u32::from(by) + u32::from(bh) > u32::from(size[1]) {
        return Err(SohError::new("its box reaches past the sheet"));
    }
    for (y, line) in shown.image.data.chunks_exact(row).enumerate() {
        let at = ((usize::from(by) + y) * usize::from(size[0]) + usize::from(bx)) * 4;
        out.data[at..at + row].copy_from_slice(line);
    }
    Ok(out)
}

// ------------------------------------------------------------------ the picture of a recipe layer

/// A font without its file's name: its hash is what it is.
fn nameless(f: &FontName) -> FontName {
    match f {
        FontName::File { sha256, .. } => FontName::File { file: Text::from(""), sha256: sha256.clone() },
        f => f.clone(),
    }
}

/// All that a recipe layer's picture is made from, as text: the size, the recipe with its colors as what they are, the own style, the
/// fonts' hashes and the stamps of its strips' pictures. None for a layer without a recipe. The stamps of a stack take it in. It holds
/// no names (of a style, a color or a file), so a name taken by another in a ship doesn't read as a change.
pub fn recipe_key(entry: &Arc<SurfaceEntry>, size: [u16; 2], layer: &PaintLayer) -> Option<String> {
    let recipe = layer.recipe.as_ref()?;
    let mut shown = recipe.with_colors(&|c| color_of(entry, c).map_or_else(|| c.clone(), LayerColor::Rgba));
    let mut own = Value::Null;
    match &mut shown {
        Recipe::Text(t) => t.font = nameless(&t.font),
        Recipe::Screen(s) => {
            if let StyleName::Own(name) = &s.style {
                if let Some(style) = entry.screen_styles.as_ref().and_then(|all| all.get(name)) {
                    own = write_screen_style(&OwnScreenStyle { font: nameless(&style.font), ..style.clone() });
                    s.style = StyleName::Own(Text::from(""));
                }
            }
        }
        Recipe::Strips(t) => {
            for p in t.strips.iter_mut().filter_map(|s| s.picture.as_mut()) {
                let stamp = pixels_at(entry, &p.file).map_or_else(|| "not loaded".to_owned(), |r| hash_of_raster(&r));
                (p.file, p.sha256) = (Text::from(stamp.as_str()), None);
            }
        }
    }
    let (kind, value) = write_recipe(&shown);
    let parts = vec![Value::Num(1.0), Value::Num(size[0].into()), Value::Num(size[1].into()), Value::Str(kind.to_owned()), value, own];
    Some(stringify(&Value::List(parts), None))
}

/// Pictures of recipe layers last drawn, by a hash of their key, the longest unused first; DRAWN_BYTES at most, the last always kept.
static DRAWN: Mutex<Vec<(String, Result<Arc<Image>, SohError>)>> = Mutex::new(Vec::new());
const DRAWN_BYTES: usize = 96 * 1024 * 1024;

fn held(key: &str, make: impl FnOnce() -> Result<Image, SohError>) -> Result<Arc<Image>, SohError> {
    let k = sha256_text(key);
    let lock = || DRAWN.lock().unwrap_or_else(PoisonError::into_inner);
    let had = lock().iter().find(|(j, _)| *j == k).map(|(_, x)| x.clone());
    let x = had.unwrap_or_else(|| make().map(Arc::new));
    let mut all = lock();
    all.retain(|(j, _)| *j != k);
    all.push((k, x.clone()));
    let size = |x: &Result<Arc<Image>, SohError>| x.as_ref().map_or(0, |i| i.data.len());
    let mut bytes: usize = all.iter().map(|(_, x)| size(x)).sum();
    while bytes > DRAWN_BYTES && all.len() > 1 {
        bytes -= size(&all.remove(0).1);
    }
    x
}

fn draw(entry: &Arc<SurfaceEntry>, size: [u16; 2], recipe: &Recipe) -> Result<Image, SohError> {
    match recipe {
        Recipe::Text(t) => text_image(entry, size, t),
        Recipe::Screen(s) => screen_image(entry, size, s),
        // Their layout says their sheet's size; another would be read past the end of the picture.
        Recipe::Strips(t) => {
            let picture = draw_strips(entry, size, t)?;
            if [picture.width, picture.height] != size.map(u32::from) {
                return Err(SohError::new(format!("its strips make a sheet of {} x {} px, and the layers are {} x {}", picture.width, picture.height, size[0], size[1])));
            }
            Ok(picture)
        }
    }
}

/// A recipe layer's picture; None when a font it needs isn't given (texture/fonts.rs). Refused in words when the recipe can't be drawn.
/// `layer` has a recipe, and the pictures of its strips are loaded (`pixel_trouble`).
pub fn draw_recipe(entry: &Arc<SurfaceEntry>, stack: &PaintStack, layer: &PaintLayer) -> Result<Option<Arc<Image>>, SohError> {
    let (Some(recipe), Some(key)) = (&layer.recipe, recipe_key(entry, stack.size, layer)) else {
        return Err(SohError::arg("a layer that isn't drawn from a recipe"));
    };
    if absent_font(entry, layer).is_some() {
        return Ok(None);
    }
    // What fails for want of a picture isn't kept: the key can't tell one that isn't loaded from another.
    if recipe.pictures().any(|p| pixels_at(entry, &p.file).is_none()) {
        return draw(entry, stack.size, recipe).map(|i| Some(Arc::new(i)));
    }
    held(&key, || draw(entry, stack.size, recipe)).map(Some)
}

/// What a drawing's refusal says, to put in a sentence.
fn said(e: &SohError) -> &str {
    let m = e.message.strip_prefix("renderScreen: ").unwrap_or(&e.message);
    m.strip_suffix('.').unwrap_or(m)
}

/// Why the strips of a trim sheet's layer can't be laid.
fn strips_unlaid(l: &PaintLayer) -> Option<String> {
    if let Some(Recipe::Strips(t)) = &l.recipe { trim_trouble(t) } else { None }
}

/// Why layer `l` can't be drawn, or None when it can or has no recipe.
pub fn recipe_trouble(entry: &Arc<SurfaceEntry>, stack: &PaintStack, l: &PaintLayer) -> Option<RecipeTrouble> {
    l.recipe.as_ref()?;
    let not = |why| Some(RecipeTrouble { why, missing: false });
    if let Some(file) = absent_font(entry, l) {
        return Some(RecipeTrouble { why: format!("the font file {file} isn't there"), missing: true });
    }
    if let Some(n) = lost_color(entry, l) {
        return not(format!("it uses the design color {}, which the design doesn't have", quoted(&n)));
    }
    if let Some(n) = lost_style(entry, l) {
        return not(format!("it is in the screen style {}, which the design doesn't have", quoted(&n)));
    }
    if let Some(why) = strips_unlaid(l) {
        return not(format!("{} can't be drawn: {why}", l.name));
    }
    let e = draw_recipe(entry, stack, l).err()?;
    not(format!("{} can't be drawn: {}", l.name, said(&e)))
}

/// Refuses a recipe that can't be drawn as it is, in the words of the edit `what`: for every edit that writes one.
pub fn check_recipe(entry: &Arc<SurfaceEntry>, stack: &PaintStack, l: &PaintLayer, what: &str) -> Result<(), SohError> {
    let Some(recipe) = &l.recipe else { return Ok(()) };
    let refuse = |why: String| SohError::new(format!("{what}: {why}. {SAME}"));
    // The reader of the file's and the api's recipes says what is wrong with one, its box against the sheet's size too.
    let (kind, value) = write_recipe(recipe);
    match kind {
        "text" => drop(read_text_recipe(&value, Some(stack.size)).map_err(refuse)?),
        "screen" => drop(read_screen_recipe(&value, Some(stack.size)).map_err(refuse)?),
        _ => drop(read_trim_recipe(&value).map_err(refuse)?),
    }
    if let Some(n) = lost_color(entry, l) {
        return Err(refuse(format!("there is no design color {}", quoted(&n))));
    }
    if let Some(n) = lost_style(entry, l) {
        return Err(refuse(format!("there is no screen style {}; add it first", quoted(&n))));
    }
    if let Some(file) = absent_font(entry, l) {
        let other = if matches!(recipe, Recipe::Screen(_)) { "style" } else { "font" };
        return Err(refuse(format!("the font file {file} isn't there. Put that file in the design's textures folder, or give the layer another {other}")));
    }
    if let Some(why) = strips_unlaid(l) {
        return Err(refuse(why));
    }
    match draw_recipe(entry, stack, l) {
        Ok(_) => Ok(()),
        Err(e) if matches!(recipe, Recipe::Screen(_)) => Err(SohError { message: format!("{what}: the display {} can't be drawn: {}. {SAME}", l.name, said(&e)), ..e }),
        Err(e) => Err(SohError { message: format!("{what}: {}. {SAME}", said(&e)), ..e }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_outline_nearly_on_one_line_fills_nothing() {
        let sil = ShipOutline { view: crate::companion::surface_sheets::OutlineView::Top, outline: vec![vec![[0.0, 0.0], [1.0, 1.0], [0.5, 0.500_000_1]]] };
        assert!(silhouette_image(&sil, 100.0, 100.0).unwrap().is_none());
    }
}
