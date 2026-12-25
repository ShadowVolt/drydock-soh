// SPDX-License-Identifier: MIT
//! Starfleet-style texture presets: aztec hull paneling, smooth hull plating, LCARS screens (bars, elbows and rounded caps
//! in orange, peach, lilac and blue on black, lettered in the bundled LCARS-style font), window rows, nacelle grilles,
//! bussard and deflector glows, escape pod hatches, registries, deck labels and warning signs. Original drawings in the
//! style: no studio artwork, font or logo is copied. Each is deterministic for its options and gives { image, tile_ft } as
//! ../generators' do; the tiling ones repeat without seams, and all but the lettered ones keep to 256 colors or fewer.

use crate::format::errors::SohError;
use crate::format::header::IMAGE_WRITE_LIMIT_PX;
use crate::js::jsnum::{js_max, js_min, js_round, to_js_string};
use crate::js::jsstr::to_upper_case;
use crate::js::json::Map;
use crate::js::map::JsMap;
use crate::planned::Makers;
use crate::texture::atlas::{option_number, MaterialFn};
use crate::texture::font::{excerpt, load_font, FontChoice};
use crate::texture::generators::{lettering, paint_coverage, size_ok, text_masks, tile_cells, window_strip, Generated, LetteringOptions, LetteringOptionsShadow, TextMasksO, TileCellsO, WindowStripOpts};
use crate::texture::image::{Image, Rgba};
use crate::texture::materials::index::{
    aztec_pattern, bussard_pattern, deck_pattern, deflector_pattern, escape_pod_pattern, is_whole, nacelle_grille_pattern, pattern_material, positive, render_pattern, smooth_hull_pattern, wall_pattern,
    AztecOptions, AztecOptionsRun, AztecOptionsScale, BussardPatternO, BussardPatternOColor, DeckPatternO, DeflectorPatternO, DeflectorPatternOColor, HatchOptions, NacelleGrillePatternO, Pattern,
    SmoothHullPatternO, WallPatternO,
};
use crate::texture::screens::draw::{rgb, StyleOrName};
use crate::texture::screens::layouts::{render_screen, ScreenLayoutName, ScreenOpts};
use crate::texture::screens::styles::lcars::{lcars_label, LcarsLabelOpts};
use crate::wire::Value;
use std::sync::OnceLock;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// Makes a picture from a preset's options.
pub type Preset = fn(&Map) -> Result<Generated, SohError>;

/// The Starfleet-style presets by name, each taking its options (registry, lcarsLabel, deckLabel and warningSign their `text` among them).
pub fn starfleet_presets() -> &'static JsMap<String, Preset> {
    static ALL: OnceLock<JsMap<String, Preset>> = OnceLock::new();
    ALL.get_or_init(|| {
        let all: [(&str, Preset); 14] = [
            ("aztecPlating", |o| aztec_plating(&Bag(o).aztec("aztecPlating")?)),
            ("hullPlating", |o| smooth_hull_plating(&Bag(o).tiles("hullPlating", "panels", "panelFt")?)),
            ("lcarsPanel", |o| lcars_panel(&Bag(o).panel()?)),
            ("lcarsLabel", |o| {
                let b = Bag(o);
                let opts = LcarsLabelOpts { color: b.color("lcarsLabel", "colour")?, font: b.font("lcarsLabel")?, height_px: b.num("heightPx"), height_ft: b.num("heightFt"), width_px: b.num("widthPx") };
                lcars_label(b.text("text").unwrap_or("LCARS"), &opts)
            }),
            ("windowRow", |o| {
                let b = Bag(o);
                window_row(&WindowStripOpts {
                    seed: b.num("seed"), hull: b.color("windowRow", "hull")?, glow: b.color("windowRow", "glow")?, dark: None, windows: b.num("windows"), lit: b.num("lit"),
                    window_ft: b.num("windowFt"), size_px: b.num("sizePx"), height_px: b.num("heightPx"),
                })
            }),
            ("nacelleGrille", |o| {
                let b = Bag(o);
                nacelle_grille(&NacelleGrilleOptions { slats: b.num("slats"), slat_ft: b.num("slatFt"), glow: b.color("nacelleGrille", "glow")?, size_px: b.num("sizePx"), height_px: b.num("heightPx") })
            }),
            ("bussardGlow", |o| {
                let (color, size) = Bag(o).glow("bussardGlow: colour is 'red' or 'orange'", BussardPatternOColor::from_name)?;
                bussard_glow(color, &size)
            }),
            ("deflectorGlow", |o| {
                let (color, size) = Bag(o).glow("deflectorGlow: colour is 'blue' or 'amber'", DeflectorPatternOColor::from_name)?;
                deflector_glow(color, &size)
            }),
            ("escapePodHatch", |o| {
                let b = Bag(o);
                escape_pod_hatch(&EscapePodHatchOptions {
                    number: b.text("number").map(str::to_string), tone: b.color("escapePodHatch", "tone")?, size_px: b.num("sizePx"), height_px: b.num("heightPx"), width_ft: b.num("widthFt"),
                    font: b.font("escapePodHatch")?,
                })
            }),
            ("deckPlating", |o| deck_plating(&Bag(o).tiles("deckPlating", "tiles", "tileFt")?)),
            ("wallPanels", |o| {
                let b = Bag(o);
                let o = WallPatternO { seed: b.num("seed"), wall: b.color("wallPanels", "wall")?, accent: b.color("wallPanels", "accent")?, panels: b.num("panels"), panel_ft: b.num("panelFt"), wall_ft: b.num("wallFt"), ..WallPatternO::default() };
                wall_panels(&o, b.num("sizePx"))
            }),
            ("registry", |o| registry(Bag(o).text("text").unwrap_or("NCC-2026"), &Bag(o).sign("registry", "shadow")?)),
            ("deckLabel", |o| deck_label(Bag(o).text("text").unwrap_or("DECK 04"), &Bag(o).sign("deckLabel", "plate")?)),
            ("warningSign", |o| {
                let b = Bag(o);
                warning_sign(b.text("text").unwrap_or("CAUTION"), b.font("warningSign")?.as_ref(), b.num("sizePx"), b.num("widthFt"), b.num("depth") == Some(1.0))
            }),
        ];
        all.into_iter().map(|(k, f)| (k.to_string(), f)).collect()
    })
}

/// A preset's options as they were given, read by name.
struct Bag<'o>(&'o Map);

impl<'o> Bag<'o> {
    fn num(&self, key: &str) -> Option<f64> {
        option_number(self.0, key)
    }

    fn text(&self, key: &str) -> Option<&'o str> {
        if let Some(Value::Str(s)) = self.0.get(key) { Some(s) } else { None }
    }

    fn color(&self, what: &str, key: &str) -> Result<Option<Rgba>, SohError> {
        let v = match self.0.get(key) {
            None | Some(Value::Undef | Value::Null) => return Ok(None),
            Some(v) => v,
        };
        let numbers: Option<Vec<f64>> = if let Value::List(l) = v { l.iter().map(|x| if let Value::Num(x) = x { Some(*x) } else { None }).collect() } else { None };
        match numbers.as_deref() {
            Some([r, g, b]) => Ok(Some(rgb(*r, *g, *b))),
            Some([r, g, b, a]) => Ok(Some(Rgba { rgb: [*r, *g, *b], a: Some(*a) })),
            _ => Err(SohError::new(format!("{what}: {key} is an [r, g, b] or [r, g, b, a] color, each 0 to 255"))),
        }
    }

    fn font(&self, what: &str) -> Result<Option<FontChoice>, SohError> {
        Ok(Some(match self.0.get("font") {
            None | Some(Value::Undef | Value::Null) => return Ok(None),
            Some(Value::Bytes(b)) => FontChoice::Own(b.clone()),
            Some(Value::Str(s)) if s == "lcars" => FontChoice::Lcars,
            Some(Value::Str(s)) if s == "sans" => FontChoice::Sans,
            Some(Value::Str(s)) if s == "pixel" => FontChoice::Pixel,
            _ => return Err(SohError::new(format!("{what}: font is 'lcars', 'sans', 'pixel' or a font's bytes"))),
        }))
    }

    /// One of a set of names, refused in the words `refusal`.
    fn one_of<T>(&self, key: &str, from_name: fn(&str) -> Option<T>, refusal: &str) -> Result<Option<T>, SohError> {
        match self.0.get(key) {
            None | Some(Value::Undef | Value::Null) => Ok(None),
            Some(Value::Str(s)) if from_name(s).is_some() => Ok(from_name(s)),
            Some(_) => Err(SohError::new(refusal)),
        }
    }

    fn aztec(&self, what: &str) -> Result<AztecPlatingOptions, SohError> {
        Ok(AztecPlatingOptions {
            seed: self.num("seed"),
            tone: self.color(what, "tone")?,
            cells: self.num("cells"),
            cell_ft: self.num("cellFt"),
            scale: self.one_of("scale", AztecOptionsScale::from_name, "aztec: scale is 'fine', 'standard' or 'broad'")?,
            contrast: self.num("contrast"),
            run: self.one_of("run", AztecOptionsRun::from_name, "aztec: run is 'across' or 'up'")?,
            size_px: self.num("sizePx"),
            height_px: self.num("heightPx"),
        })
    }

    fn tiles(&self, what: &str, count: &str, feet: &str) -> Result<TileOptions, SohError> {
        Ok(TileOptions { seed: self.num("seed"), tone: self.color(what, "tone")?, count: self.num(count), cell_ft: self.num(feet), size_px: self.num("sizePx"), height_px: self.num("heightPx") })
    }

    fn panel(&self) -> Result<LcarsPanelOptions, SohError> {
        const LABELS: &str = "lcarsPanel: labels lists strings";
        let labels = match self.0.get("labels") {
            None | Some(Value::Undef | Value::Null) => None,
            Some(Value::List(l)) => Some(l.iter().map(|x| if let Value::Str(s) = x { Ok(s.clone()) } else { Err(SohError::new(LABELS)) }).collect::<Result<_, _>>()?),
            Some(_) => return Err(SohError::new(LABELS)),
        };
        Ok(LcarsPanelOptions {
            rows: self.num("rows"), labels, title: self.text("title").map(str::to_string), font: self.font("lcarsPanel")?, seed: self.num("seed"), width_px: self.num("widthPx"),
            height_px: self.num("heightPx"), width_ft: self.num("widthFt"),
        })
    }

    fn glow<T>(&self, refusal: &str, from_name: fn(&str) -> Option<T>) -> Result<(Option<T>, GlowSize), SohError> {
        Ok((self.one_of("colour", from_name, refusal)?, GlowSize { size_px: self.num("sizePx"), height_px: self.num("heightPx"), diameter_ft: self.num("diameterFt") }))
    }

    fn sign(&self, what: &str, second: &str) -> Result<SignOptions, SohError> {
        Ok(SignOptions {
            font: self.font(what)?, color: self.color(what, "colour")?, second: self.color(what, second)?, size_px: self.num("sizePx"), size_ft: self.num("sizeFt"), flat: self.num("depth") == Some(1.0),
        })
    }
}

/// The cells across and up a tile, its `cells` checked to be whole and to divide its width.
fn cells_of(what: &str, name: &str, cell: &str, (given, dflt): (Option<f64>, f64), size: f64, height_px: Option<f64>, ok: fn(f64) -> bool) -> Result<(f64, f64), SohError> {
    let r = tile_cells(what, &TileCellsO { size, height_px, given, dflt, name: name.to_string(), cell: cell.to_string(), ok: Box::new(ok) })?;
    Ok((r.across, r.up))
}

// ------------------------------------------------------------------ aztec paneling

/// aztec_plating's options: aztec_pattern's that a tile takes, and its size in pixels (square unless height_px says).
#[derive(Clone, Default)]
pub struct AztecPlatingOptions {
    pub seed: Option<f64>,
    pub tone: Option<Rgba>,
    /// Cells across one repeat each way (default 32).
    pub cells: Option<f64>,
    /// A cell's side in feet (instead of scale).
    pub cell_ft: Option<f64>,
    /// How large the plates are: 'fine' (1 ft cells), 'standard' (1.5 ft, the default) or 'broad' (3 ft).
    pub scale: Option<AztecOptionsScale>,
    /// How far tones, seams and details stand out, 0 (none) to 3 (default 1).
    pub contrast: Option<f64>,
    /// Which way the strakes run in the image: 'across' (along s, the default) or 'up' (along t).
    pub run: Option<AztecOptionsRun>,
    pub size_px: Option<f64>,
    pub height_px: Option<f64>,
}

impl AztecPlatingOptions {
    fn pattern(&self, cells: f64, rows: Option<f64>) -> Result<Pattern<'static>, SohError> {
        aztec_pattern(&AztecOptions {
            seed: self.seed, tone: self.tone, cells: Some(cells), rows, cell_ft: self.cell_ft, scale: self.scale, contrast: self.contrast, run: self.run, weathering: None, insets: None,
        })
    }
}

/// Aztec plating: a hull plated in strakes, rows of long plates of uneven height in tones of `tone` (default a light
/// blue-grey) a hair apart, with thin stepped seams, staggered butt joints and the odd access panel or row of fasteners
/// (../materials aztec_pattern). `scale` is how large the plates are: 'fine' (1 ft cells), 'standard' (1.5 ft, the default)
/// or 'broad' (3 ft), or give `cell_ft`; a plate is 1.25 to 2.75 cells high and 4 to 11 long. `cells` (default 32) is the
/// tile's side in cells, so the default tile is 48 ft. `contrast`, 0 to 3 (default 1), is how far tones and seams stand
/// out; `run: 'up'` turns the strakes to run up the image. `size_px` (default 512) costs a design size_px × size_px bytes
/// of its 120,000,000 as a palette PNG: 262,144 at 512, where a texel is 1.1 in on the default tile and seams are soft from
/// 10 ft; 1,048,576 at 1024 for close detail (or `cells: 16` at 512, a 24 ft tile whose repeat a flat wall shows from
/// afar); 65,536 at 256 with `cells: 16`. From afar, and to the unfocused eye, it is one even tone: no rows, lines or
/// blotches mark the repeat. Tiles; tile_ft = cells × the cell's feet. 256 colors or fewer. `height_px` (square by default)
/// holds whole rows of cells.
pub fn aztec_plating(opts: &AztecPlatingOptions) -> Result<Generated, SohError> {
    // Defaults, choices: the 1.5 ft cell (the 'standard' scale) and 32 cells, a 48 ft tile at 512 px (10.7 px/ft). The
    // community hulls are coarser, as skins: Pelican's 108 ft an image at 2.4 px/ft, Normandy's WallMetal about 246 ft
    //; a tiling plate is meant to read closer than a skin.
    let size = opts.size_px.unwrap_or(512.0);
    if let Some(ft) = opts.cell_ft {
        positive(ft, "aztecPlating: cellFt")?;
    }
    size_ok(size, "aztecPlating: sizePx", None)?;
    let (n, rows) = cells_of("aztecPlating", "cells", "cell", (opts.cells, 32.0), size, opts.height_px, |px| px >= 4.0)?;
    if !is_whole(n) || n < 2.0 || size % n != 0.0 || size / n < 4.0 {
        return Err(SohError::new(format!("aztecPlating: cells is a whole number that divides {} into cells of 4 pixels or more", to_js_string(size))));
    }
    let p = opts.pattern(n, Some(rows))?;
    let tile_ft = p.period_ft[0];
    Ok(Generated { image: render_pattern(&p, size / tile_ft, Some(size), Some(opts.height_px.unwrap_or(size)), None)?, tile_ft })
}

/// aztec_plating as a procedural material for bake_atlas: the same panels drawn at each texel's world position, so they
/// stay crisp at any px per ft; seams at least a texel wide. Projected along the face's dominant axis.
pub fn aztec_plating_material(opts: &AztecPlatingOptions) -> Result<MaterialFn<'static>, SohError> {
    if let Some(ft) = opts.cell_ft {
        positive(ft, "aztecPlatingMaterial: cellFt")?;
    }
    let n = opts.cells.unwrap_or(32.0);
    if !is_whole(n) || n < 2.0 {
        return Err(SohError::new("aztecPlatingMaterial: cells is a whole number from 2"));
    }
    opts.pattern(n, None).map(pattern_material)
}

/// The options of a tile of square cells (hull plates, deck tiles): how many across, and a cell's side in feet.
#[derive(Clone, Default)]
pub struct TileOptions {
    pub seed: Option<f64>,
    pub tone: Option<Rgba>,
    pub count: Option<f64>,
    pub cell_ft: Option<f64>,
    pub size_px: Option<f64>,
    pub height_px: Option<f64>,
}

/// Starfleet hull plating: smooth light grey with faint panel lines, `count` × `count` plates `cell_ft` feet square
/// (default 4 × 6 ft), every other row offset by half. Tiles; tile_ft = count × cell_ft. 256 colors or fewer. `height_px`
/// (square by default) holds whole rows of plates.
pub fn smooth_hull_plating(opts: &TileOptions) -> Result<Generated, SohError> {
    // Defaults, choices: 4 panels of 6 ft, a 24 ft tile, between the community's room tiles (1-20 ft a repeat) and their
    // hull skins (108-246 ft an image).
    let (panel_ft, size) = (opts.cell_ft.unwrap_or(6.0), opts.size_px.unwrap_or(256.0));
    positive(panel_ft, "hullPlating: panelFt")?;
    size_ok(size, "hullPlating: sizePx", None)?;
    let (panels, rows) = cells_of("hullPlating", "panels", "plate", (opts.count, 4.0), size, opts.height_px, |px| px % 2.0 == 0.0)?;
    if !is_whole(panels) || panels < 1.0 || size % panels != 0.0 || (size / panels) % 2.0 != 0.0 {
        return Err(SohError::new(format!("hullPlating: panels is a whole number that divides {} into an even number of pixels", to_js_string(size))));
    }
    let tone = opts.tone.unwrap_or(rgb(206.0, 208.0, 212.0));
    let p = smooth_hull_pattern(&SmoothHullPatternO { seed: Some(opts.seed.unwrap_or(1.0)), tone: Some(tone), panels: Some(panels), rows: Some(rows), panel_ft: Some(panel_ft), weathering: None })?;
    Ok(Generated { image: render_pattern(&p, size / (panels * panel_ft), Some(size), Some(opts.height_px.unwrap_or(size)), None)?, tile_ft: panels * panel_ft })
}

fn masks_opts(cap_px: f64, pad: f64, tracking: f64) -> TextMasksO {
    TextMasksO { cap_px, pad, tracking: Some(tracking), weight: None, outline_px: None, outline: None, antialias: None, max_width_px: None, max_height_px: None }
}

/// Text in an outline font painted with its baseline at `baseline`, its right end at x.
fn paint_text(img: &mut Image, text: &str, font: &FontChoice, cap_px: f64, [x, baseline]: [f64; 2], color: &Rgba, tracking: f64) -> Result<(), SohError> {
    let f = load_font(if matches!(font, FontChoice::Pixel) { &FontChoice::Lcars } else { font })?;
    let m = text_masks(&to_upper_case(text), &f, &masks_opts(cap_px, 1.0, tracking))?;
    let (ox, oy) = (js_round(x - m.advance - 1.0), js_round(baseline - m.baseline));
    paint_coverage(img, &m.fill, ox - m.left, oy, color)
}

#[derive(Clone, Default)]
pub struct LcarsPanelOptions {
    pub rows: Option<f64>,
    pub labels: Option<Vec<String>>,
    pub title: Option<String>,
    pub font: Option<FontChoice>,
    pub seed: Option<f64>,
    pub width_px: Option<f64>,
    pub height_px: Option<f64>,
    pub width_ft: Option<f64>,
}

const PANEL_LABELS: [&str; 12] = ["SYSTEMS", "COMMS", "SENSORS", "HELM", "TACTICAL", "POWER", "ENVIRON", "AUX", "MEDICAL", "LIBRARY", "TRANSPORT", "SHIELDS"];

/// An LCARS panel for screens: the sidebarMenu screen layout in the LCARS style (screens/layouts.rs): a top and a bottom
/// elbow joined by a sidebar of numbered blocks, a title, `rows` rows of rounded buttons lettered with `labels` (black on
/// color, in the LCARS font), and columns of readout numbers, in the classic colors on black. Not tiling; tile_ft is its
/// width in feet (default 4). Deterministic for its seed.
pub fn lcars_panel(opts: &LcarsPanelOptions) -> Result<Generated, SohError> {
    let (width, height, rows, width_ft) = (opts.width_px.unwrap_or(512.0), opts.height_px.unwrap_or(320.0), opts.rows.unwrap_or(4.0), opts.width_ft.unwrap_or(4.0));
    size_ok(width, "lcarsPanel: widthPx", Some(128.0))?;
    size_ok(height, "lcarsPanel: heightPx", Some(96.0))?;
    positive(width_ft, "lcarsPanel: widthFt")?;
    if !is_whole(rows) || !(1.0..=12.0).contains(&rows) {
        return Err(SohError::new("lcarsPanel: rows is a whole number from 1 to 12"));
    }
    let labels: Vec<String> = opts.labels.clone().unwrap_or_else(|| PANEL_LABELS.map(str::to_string).to_vec());
    let list = (0..rows as usize * 2).map(|i| if labels.is_empty() { (101 + i * 37).to_string() } else { labels[i % labels.len()].clone() }).collect();
    let font = opts.font.clone().filter(|f| !matches!(f, FontChoice::Pixel)).unwrap_or(FontChoice::Lcars);
    let screen = ScreenOpts {
        width,
        height,
        title: Some(opts.title.clone().unwrap_or_else(|| "LCARS ACCESS".to_string())),
        labels: Some(list),
        values: None,
        palette: None,
        colors: None,
        font: Some(font),
        seed: Some(opts.seed.unwrap_or(1.0)),
        silhouette: None,
        margin: None,
        corners: None,
        missing: None,
        panel_ft: None,
        distance_ft: None,
        strict: None,
    };
    Ok(Generated { image: render_screen(ScreenLayoutName::SidebarMenu, &StyleOrName::Name("lcars".to_string()), &screen)?.image, tile_ft: width_ft })
}

// ------------------------------------------------------------------ lights

/// A row of lit rectangular ports in light hull: Starfleet's warm white windows, most lit. Tiles across; tile_ft = windows
/// × window_ft (default 8 × 3 ft). `dark` is its own.
pub fn window_row(opts: &WindowStripOpts) -> Result<Generated, SohError> {
    window_strip(&WindowStripOpts {
        seed: Some(opts.seed.unwrap_or(1.0)),
        hull: Some(opts.hull.unwrap_or(rgb(200.0, 203.0, 208.0))),
        glow: Some(opts.glow.unwrap_or(rgb(255.0, 240.0, 205.0))),
        dark: Some(rgb(30.0, 36.0, 50.0)),
        windows: Some(opts.windows.unwrap_or(8.0)),
        lit: Some(opts.lit.unwrap_or(0.85)),
        window_ft: Some(opts.window_ft.unwrap_or(3.0)),
        size_px: Some(opts.size_px.unwrap_or(256.0)),
        height_px: opts.height_px,
    })
}

#[derive(Clone, Default)]
pub struct NacelleGrilleOptions {
    pub slats: Option<f64>,
    pub slat_ft: Option<f64>,
    pub size_px: Option<f64>,
    pub height_px: Option<f64>,
    pub glow: Option<Rgba>,
}

/// A nacelle grille: `slats` glowing blue slats across, each brightest along its middle, between dark ribs. For self-
/// illumination 1 and the capacitor effect. Tiles; tile_ft = slats × slat_ft (default 8 × 0.75 ft). 256 colors or fewer.
/// `height_px` (square by default) holds whole slats.
pub fn nacelle_grille(opts: &NacelleGrilleOptions) -> Result<Generated, SohError> {
    let (slat_ft, size, glow) = (opts.slat_ft.unwrap_or(0.75), opts.size_px.unwrap_or(128.0), opts.glow.unwrap_or(rgb(70.0, 140.0, 255.0)));
    positive(slat_ft, "nacelleGrille: slatFt")?;
    size_ok(size, "nacelleGrille: sizePx", None)?;
    let (slats, rows) = cells_of("nacelleGrille", "slats", "slat", (opts.slats, 8.0), size, opts.height_px, |px| px >= 6.0)?;
    if !is_whole(slats) || slats < 1.0 || size % slats != 0.0 || size / slats < 6.0 {
        return Err(SohError::new(format!("nacelleGrille: slats is a whole number that divides {} into slats of 6 pixels or more", to_js_string(size))));
    }
    let p = nacelle_grille_pattern(&NacelleGrillePatternO { slats: Some(slats), rows: Some(rows), slat_ft: Some(slat_ft), glow: Some(glow), seed: None })?;
    Ok(Generated { image: render_pattern(&p, size / (slats * slat_ft), Some(size), Some(opts.height_px.unwrap_or(size)), None)?, tile_ft: slats * slat_ft })
}

/// A round glow's size: its image's, and its diameter in feet.
#[derive(Clone, Default)]
pub struct GlowSize {
    pub size_px: Option<f64>,
    pub height_px: Option<f64>,
    pub diameter_ft: Option<f64>,
}

impl GlowSize {
    /// Its width in pixels and its diameter, checked.
    fn checked(&self, what: &str, feet: f64) -> Result<(f64, f64), SohError> {
        let (size, d) = (self.size_px.unwrap_or(128.0), self.diameter_ft.unwrap_or(feet));
        size_ok(size, &format!("{what}: sizePx"), None)?;
        if let Some(h) = self.height_px {
            size_ok(h, &format!("{what}: heightPx"), None)?;
        }
        positive(d, &format!("{what}: diameterFt"))?;
        Ok((size, d))
    }
}

/// A bussard collector's glow: a soft red (or 'orange') dome round a hot core, melting into a dark housing (a hard edge
/// would show every texel as a stair where the image is stretched down a dome's steep side). For self-illumination 1,
/// without the capacitor effect, whose blue cells would cover it. Not tiling: tile_ft is its diameter in feet (default 6).
/// 256 colors or fewer. Another `height_px` than its width draws it as an oval.
pub fn bussard_glow(color: Option<BussardPatternOColor>, o: &GlowSize) -> Result<Generated, SohError> {
    let (size, d) = o.checked("bussardGlow", 6.0)?;
    Ok(Generated { image: drawn_to(&bussard_pattern(&BussardPatternO { color, diameter_ft: Some(d) })?, size, o.height_px)?, tile_ft: d })
}

/// A navigational deflector's glow: blue (or 'amber') with concentric dish rings round a bright core. For self-
/// illumination 1 and the capacitor effect. Not tiling: tile_ft is its diameter in feet (default 10). 256 colors or fewer.
/// Another `height_px` than its width draws it as an oval.
pub fn deflector_glow(color: Option<DeflectorPatternOColor>, o: &GlowSize) -> Result<Generated, SohError> {
    let (size, d) = o.checked("deflectorGlow", 10.0)?;
    Ok(Generated { image: drawn_to(&deflector_pattern(&DeflectorPatternO { color, diameter_ft: Some(d) })?, size, o.height_px)?, tile_ft: d })
}

/// A picture's pattern, one repeat of it, drawn `size` px wide and `high` (the same when left out), to fit.
fn drawn_to(p: &Pattern<'_>, size: f64, high: Option<f64>) -> Result<Image, SohError> {
    let high = high.unwrap_or(size);
    render_pattern(p, size / p.period_ft[0], Some(size), Some(high), (high != size).then_some(p.period_ft[1]))
}

// ------------------------------------------------------------------ hatches and lettering

#[derive(Clone, Default)]
pub struct EscapePodHatchOptions {
    pub number: Option<String>,
    pub tone: Option<Rgba>,
    pub size_px: Option<f64>,
    pub height_px: Option<f64>,
    pub width_ft: Option<f64>,
    pub font: Option<FontChoice>,
}

/// An escape pod hatch: a rounded square hatch in hull grey, a dark recessed seam, a lighter inner door, a small handle
/// recess and the words ESCAPE POD and a number in the signage font. Not tiling; tile_ft is its width (default 5). Another
/// `height_px` than its width draws the hatch to fit, its words at the size the shorter side gives them; words under a
/// pixel high are left out.
pub fn escape_pod_hatch(opts: &EscapePodHatchOptions) -> Result<Generated, SohError> {
    let (size, w) = (opts.size_px.unwrap_or(128.0), opts.width_ft.unwrap_or(5.0));
    size_ok(size, "escapePodHatch: sizePx", None)?;
    let high = opts.height_px.unwrap_or(size);
    let least = js_min(size, high);
    size_ok(high, "escapePodHatch: heightPx", None)?;
    positive(w, "escapePodHatch: widthFt")?;
    let tone = opts.tone.unwrap_or(rgb(200.0, 203.0, 208.0));
    let mut img = drawn_to(&escape_pod_pattern(&HatchOptions { tone: Some(tone), width_ft: Some(w), accent: None, weathering: None })?, size, Some(high))?;
    // The marking band: a dark stripe across the lower third, its words in white.
    let (band, by, words) = (js_round(high * 0.2), js_round(high * 0.62), js_round(js_round(least * 0.2) * 0.38));
    let f = opts.font.clone().unwrap_or(FontChoice::Sans);
    if words >= 1.0 {
        let at = [size / 2.0 + text_half("ESCAPE POD", &f, words)?, by + js_round(band * 0.7)];
        paint_text(&mut img, "ESCAPE POD", &f, words, at, &rgb(245.0, 245.0, 245.0), 0.06)?;
    }
    let (n, digits) = (opts.number.as_deref().unwrap_or("07"), js_round(least * 0.12));
    if digits >= 1.0 {
        let at = [size / 2.0 + text_half(n, &f, digits)?, by - js_round(high * 0.1)];
        paint_text(&mut img, n, &f, digits, at, &rgb(60.0, 64.0, 74.0), 0.04)?;
    }
    Ok(Generated { image: img, tile_ft: w })
}

/// Half the advance width of `text` (upper-cased) at `cap_px`: right-aligning at the center and this centers it.
fn text_half(text: &str, font: &FontChoice, cap_px: f64) -> Result<f64, SohError> {
    let f = load_font(if matches!(font, FontChoice::Pixel) { &FontChoice::Sans } else { font })?;
    Ok(text_masks(&to_upper_case(text), &f, &masks_opts(cap_px, 0.0, 0.04))?.advance / 2.0)
}

/// A registry's or a deck label's options: its lettering's color, and a second one (a registry's shadow, a label's plate).
#[derive(Clone, Default)]
pub struct SignOptions {
    pub font: Option<FontChoice>,
    pub color: Option<Rgba>,
    pub second: Option<Rgba>,
    pub size_px: Option<f64>,
    pub size_ft: Option<f64>,
    /// Two flat colors, with no soft edges (`depth` 1): a deck label's alone.
    pub flat: bool,
}

/// A registry: `text` in block capitals in our own font (default 'sans', the bundled Inter, set heavy), dark on
/// transparent, with a red drop shadow below right. Not tiling; tile_ft is its width in feet at `size_ft` cap height.
pub fn registry(text: &str, opts: &SignOptions) -> Result<Generated, SohError> {
    let size_px = opts.size_px.unwrap_or(64.0);
    let by = js_max(1.0, js_round(size_px / 16.0));
    lettering(text, &LetteringOptions {
        font: Some(opts.font.clone().unwrap_or(FontChoice::Sans)),
        upper: Some(true),
        size_px: Some(size_px),
        size_ft: Some(opts.size_ft.unwrap_or(3.0)),
        weight: Some(1.3),
        tracking: Some(0.06),
        color: Some(opts.color.unwrap_or(rgb(34.0, 34.0, 42.0))),
        shadow: Some(Some(LetteringOptionsShadow { color: opts.second.unwrap_or(rgb(178.0, 34.0, 40.0)), dx: by, dy: by })),
        ..LetteringOptions::default()
    })
}

/// A deck label: `text` upper-cased in the signage font, light on a dark plate. `flat` draws it in two flat colors (a 1-bit
/// image); the default antialiases its edges (a palette image).
pub fn deck_label(text: &str, opts: &SignOptions) -> Result<Generated, SohError> {
    lettering(text, &LetteringOptions {
        font: Some(opts.font.clone().unwrap_or(FontChoice::Sans)),
        upper: Some(true),
        size_px: Some(opts.size_px.unwrap_or(40.0)),
        size_ft: Some(opts.size_ft.unwrap_or(0.5)),
        tracking: Some(0.08),
        weight: Some(1.2),
        color: Some(opts.color.unwrap_or(rgb(236.0, 238.0, 240.0))),
        background: Some(opts.second.unwrap_or(rgb(40.0, 44.0, 52.0))),
        antialias: Some(!opts.flat),
        ..LetteringOptions::default()
    })
}

/// A warning sign: `text` upper-cased, black on yellow, inside a black-and-yellow hazard-striped border. A palette image;
/// `flat` makes it two flat colors. Not tiling; tile_ft is its width in feet (default 3).
pub fn warning_sign(text: &str, font: Option<&FontChoice>, size_px: Option<f64>, width_ft: Option<f64>, flat: bool) -> Result<Generated, SohError> {
    if text.is_empty() {
        return Err(SohError::new("warningSign: the text is a non-empty string"));
    }
    let (cap_px, width_ft) = (size_px.unwrap_or(40.0), width_ft.unwrap_or(3.0));
    positive(width_ft, "warningSign: widthFt")?;
    let (yellow, black) = (rgb(250.0, 204.0, 20.0), rgb(20.0, 20.0, 20.0));
    let f = load_font(font.filter(|f| !matches!(f, FontChoice::Pixel)).unwrap_or(&FontChoice::Sans))?;
    let m = text_masks(&to_upper_case(text), &f, &TextMasksO { weight: Some(1.4), antialias: Some(!flat), ..masks_opts(cap_px, 0.0, 0.06) })?;
    let (border, inner) = (js_round(cap_px * 0.45), js_round(cap_px * 0.5));
    let (w, h) = ((m.fill.w + 2.0 * (border + inner)).ceil(), (m.fill.h + 2.0 * (border + inner)).ceil());
    let limit = f64::from(IMAGE_WRITE_LIMIT_PX);
    if w > limit || h > limit {
        return Err(SohError::new(format!("warningSign: {} is {}x{} pixels, over {IMAGE_WRITE_LIMIT_PX}; use a smaller sizePx", excerpt(text), to_js_string(w), to_js_string(h))));
    }
    let mut img = Image::new(w, h, None)?;
    img.fill(&yellow);
    let stripe = js_max(4.0, js_round(border * 0.9));
    for y in 0..h as usize {
        for x in 0..w as usize {
            let (fx, fy) = (x as f64, y as f64);
            if (fx < border || fy < border || fx >= w - border || fy >= h - border) && ((fx + fy) / stripe).floor() % 2.0 == 0.0 {
                img.rect(fx, fy, 1.0, 1.0, &black);
            }
        }
    }
    paint_coverage(&mut img, &m.fill, border + inner, border + inner, &black)?;
    Ok(Generated { image: img, tile_ft: width_ft })
}

// ------------------------------------------------------------------ interiors

/// Deck plating for floors: `count` × `count` square tiles `cell_ft` feet (default 4 × 2 ft) with bevelled seams, a dot
/// tread, corner fasteners and scuffs (../materials deck_pattern). Tiles; tile_ft = count × cell_ft. 256 colors or fewer.
/// `height_px` (square by default) holds whole rows of tiles.
pub fn deck_plating(opts: &TileOptions) -> Result<Generated, SohError> {
    // Defaults: 4 tiles of 2 ft (the tile a choice), an 8 ft repeat, inside the community's room range: Normandy 4-16 ft,
    // AEC Draco and Starseeker 1-20, Regalia 3-18.
    let (size, ft) = (opts.size_px.unwrap_or(256.0), opts.cell_ft.unwrap_or(2.0));
    size_ok(size, "deckPlating: sizePx", None)?;
    positive(ft, "deckPlating: tileFt")?;
    let (tiles, rows) = cells_of("deckPlating", "tiles", "tile", (opts.count, 4.0), size, opts.height_px, |_| true)?;
    if !is_whole(tiles) || tiles < 1.0 {
        return Err(SohError::new("deckPlating: tiles is a whole number from 1"));
    }
    let p = deck_pattern(&DeckPatternO { seed: opts.seed, tone: opts.tone, tiles: Some(tiles), rows: Some(rows), tile_ft: Some(ft), weathering: None })?;
    Ok(Generated { image: render_pattern(&p, size / (tiles * ft), Some(size), Some(opts.height_px.unwrap_or(size)), None)?, tile_ft: tiles * ft })
}

/// Interior wall panels: `panels` panels `panel_ft` wide (default 4 × 2.5 ft) a deck `wall_ft` high (default 8): trim, a
/// recessed upper panel, an accent stripe, a ribbed lower panel and a kick plate (../materials wall_pattern). Tiles; the
/// image is `size_px` wide and as high as keeps the feet square; tile_ft = panels × panel_ft. Left out, `size_px` is the
/// first width from 256 at which the wall's height is a whole number of pixels (260 × 208 by default), so a repeat up is
/// exactly `wall_ft`. At a size where it is not, the image is still one whole repeat, drawn to fit, and its height at
/// square feet is off by up to half a pixel (256 × 205 is 8.008 ft). 256 colors or fewer.
pub fn wall_panels(opts: &WallPatternO, size_px: Option<f64>) -> Result<Generated, SohError> {
    // Defaults: 4 panels of 2.5 ft (the panel a choice), a 10 ft repeat, inside the community's room range (4-20 ft,
    // 464); the 8 ft wall is a choice, a deck's height to the overhead. Pass
    // `wall_ft` for a room of another height.
    let (panels, w, hw) = (opts.panels.unwrap_or(4.0), opts.panel_ft.unwrap_or(2.5), opts.wall_ft.unwrap_or(8.0));
    if let Some(s) = size_px {
        size_ok(s, "wallPanels: sizePx", None)?;
    }
    let p = wall_pattern(&WallPatternO { seed: opts.seed, wall: opts.wall, accent: opts.accent, panels: Some(panels), panel_ft: Some(w), wall_ft: Some(hw), ..WallPatternO::default() })?;
    let whole = |s: f64| ((hw * s) / (panels * w) - js_round((hw * s) / (panels * w))).abs() < 1e-9;
    let size = size_px.unwrap_or_else(|| (256..=320).map(f64::from).find(|s| whole(*s)).unwrap_or(256.0));
    let px = size / (panels * w);
    let h = js_round(hw * px);
    size_ok(h, "wallPanels: the image height", None)?;
    Ok(Generated { image: render_pattern(&p, px, Some(size), Some(h), (!whole(size)).then_some(hw))?, tile_ft: panels * w })
}
